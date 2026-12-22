//! Servidor Web Escalavel do GeoPro (Axum + Tokio + DashMap + Gzip + Sessao HttpOnly).

use anyhow::Result;
use axum::{
    extract::{Path as AxumPath, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use dashmap::DashMap;
use geopro_core::{
    auth::{autenticar_usuario, criar_token_sessao, verificar_token_sessao, ContaPublica},
    bootstrap::{buscar_municipios, garantir_dados_municipio},
    bundler::{json_para_script, montar_pagina_string},
    config::{CaminhosProjeto, SLUG_PADRAO},
    entrada::montar_dados_entrada,
    fontes::ler_limite,
    painel::montar_dados_painel,
    relatorio::{gerar_csv_setores, gerar_geojson_setores_qgis, gerar_html_relatorio_executivo},
    relevo::montar_dados_relevo,
};
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, net::SocketAddr, sync::Arc};
use tower_http::{compression::CompressionLayer, cors::CorsLayer, services::ServeDir};

const COOKIE_SESSAO: &str = "geopro_session";
const DURACAO_SESSAO_SEG: u64 = 7 * 24 * 3600; // 7 dias

#[derive(Clone)]
pub struct AppState {
    pub caminhos: CaminhosProjeto,
    pub segredo_hmac: Arc<Vec<u8>>,
    pub cache_dados: Arc<DashMap<String, Arc<Value>>>,
}

impl AppState {
    pub fn novo(caminhos: CaminhosProjeto) -> Self {
        let segredo = match std::env::var("GEOPRO_SECRET") {
            Ok(s) if s.len() >= 16 => s.into_bytes(),
            _ => {
                let mut k = vec![0u8; 32];
                rand::thread_rng().fill_bytes(&mut k);
                k
            }
        };
        Self {
            caminhos,
            segredo_hmac: Arc::new(segredo),
            cache_dados: Arc::new(DashMap::new()),
        }
    }
}

fn extrair_usuario_cookie(headers: &HeaderMap, segredo: &[u8]) -> Option<ContaPublica> {
    let cookie_hdr = headers.get(header::COOKIE)?.to_str().ok()?;
    for par in cookie_hdr.split(';') {
        let par = par.trim();
        if let Some(val) = par.strip_prefix(&format!("{COOKIE_SESSAO}=")) {
            if let Some(conta) = verificar_token_sessao(val, segredo) {
                return Some(conta);
            }
        }
    }
    None
}

async fn obter_ou_calcular_dados(
    state: &AppState,
    consulta_muni: String,
    uf_opt: Option<String>,
    tipo: &'static str,
) -> Result<(String, Arc<Value>), String> {
    let chave_rapida = format!("{tipo}:{}", consulta_muni.to_lowercase());
    if uf_opt.is_none() {
        if let Some(item) = state.cache_dados.get(&chave_rapida) {
            return Ok((consulta_muni.to_lowercase(), item.clone()));
        }
    }

    let caminhos = state.caminhos.clone();
    let (slug_real, calculado) = tokio::task::spawn_blocking(move || -> anyhow::Result<(String, Value)> {
        let meta = garantir_dados_municipio(&caminhos, &consulta_muni, uf_opt.as_deref(), false)?;
        let chave_slug = meta.slug.clone();
        let val = match tipo {
            "painel" => montar_dados_painel(&caminhos, &chave_slug)?,
            "relevo" => montar_dados_relevo(&caminhos, &chave_slug)?,
            "entrada" => montar_dados_entrada(&caminhos, &chave_slug)?,
            _ => unreachable!(),
        };
        Ok((chave_slug, val))
    })
    .await
    .map_err(|e| format!("Falha em worker thread: {e}"))?
    .map_err(|e| e.to_string())?;

    let arc = Arc::new(calculado);
    state.cache_dados.insert(format!("{tipo}:{slug_real}"), arc.clone());
    Ok((slug_real, arc))
}

/// Injeta autenticacao de servidor na pagina GeoAtlas (remove hashes de senhas do HTML
/// e sincroniza a sessao do usuario autenticado via backend + logout real via /api/auth/logout).
fn adaptar_html_servidor(mut html: String, conta: &ContaPublica, slug: &str) -> String {
    // No modo servidor, nunca expomos hashes de contas no HTML!
    if let Some(ini) = html.find("<script>window.GEOPRO_CONTAS =") {
        if let Some(fim_rel) = html[ini..].find(";</script>") {
            let fim = ini + fim_rel + ";</script>".len();
            let conta_segura = json!({
                "algoritmo": "SERVER-SESSION",
                "iteracoes": 1,
                "contas": [{
                    "nome": conta.nome,
                    "email": conta.email,
                    "organizacao": conta.organizacao,
                    "perfil": conta.perfil,
                    "sal": "",
                    "hash": ""
                }]
            });
            let substituto = format!(
                "<script>window.GEOPRO_CONTAS = {}; try {{ localStorage.setItem('geopro_sessao_v1', JSON.stringify({})); }} catch(_){{}}</script>",
                json_para_script(&conta_segura).unwrap_or_else(|_| "{}".into()),
                serde_json::to_string(conta).unwrap_or_else(|_| "{}".into())
            );
            html.replace_range(ini..fim, &substituto);
        }
    }

    // Reescreve links relativos entre painel <-> relevo para rotas limpas do servidor
    html = html
        .replace(
            &format!("painel_territorial_{slug}.html"),
            &format!("/m/{slug}/painel"),
        )
        .replace(
            "painel_territorial_neropolis.html",
            &format!("/m/{slug}/painel"),
        )
        .replace(
            "mapa_3d_neropolis_sem_vegetacao.html",
            &format!("/m/{slug}/relevo"),
        )
        .replace(
            &format!("mapa_3d_{slug}.html"),
            &format!("/m/{slug}/relevo"),
        );

    // Intercepta botao Sair + adiciona seletor rapido de qualquer municipio do Brasil (5.570 cidades)
    let script_servidor = r###"<script>
      document.addEventListener("DOMContentLoaded", () => {
        const b = document.getElementById("atlasUsuarioBtn");
        if (b) {
          b.addEventListener("click", async (ev) => {
            ev.stopImmediatePropagation();
            try { await fetch("/api/auth/logout", { method: "POST" }); } catch (_) {}
            try { localStorage.removeItem("geopro_sessao_v1"); sessionStorage.removeItem("geopro_sessao_v1"); } catch (_) {}
            window.location.replace("/login");
          }, true);
        }

        // Botao "Trocar cidade" no cabecalho para renderizar qualquer municipio do Brasil sob demanda
        const headerLeft = document.querySelector(".atlas-header-left");
        if (headerLeft) {
          const btnCidade = document.createElement("button");
          btnCidade.className = "atlas-btn";
          btnCidade.type = "button";
          btnCidade.style.cssText = "margin-left:8px;font-size:12px;font-weight:600;padding:5px 10px;";
          const muniAtual = (window.GEOPRO_DADOS && window.GEOPRO_DADOS.municipio)
            ? `${window.GEOPRO_DADOS.municipio.nome} (${window.GEOPRO_DADOS.municipio.uf})`
            : "Trocar cidade";
          btnCidade.textContent = `📍 ${muniAtual} ▾`;
          btnCidade.title = "Buscar e abrir qualquer um dos 5.570 municípios do Brasil";
          headerLeft.appendChild(btnCidade);

          const modal = document.createElement("div");
          modal.hidden = true;
          modal.style.cssText = "position:fixed;inset:0;z-index:99998;background:rgba(0,0,0,.62);backdrop-filter:blur(8px);display:grid;place-items:start center;padding-top:10vh;";
          modal.innerHTML = `
            <div style="width:min(480px,92vw);background:var(--surface-card,#151412);border:1px solid var(--border-medium,#333);border-radius:16px;padding:18px;box-shadow:0 20px 50px rgba(0,0,0,.5);color:var(--text-primary,#fff);">
              <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:10px;">
                <b style="font-size:14px;">Renderizar qualquer município do Brasil (5.570)</b>
                <button id="gpFecharMuni" type="button" class="atlas-btn" style="padding:3px 8px;font-size:12px;">Esc</button>
              </div>
              <input id="gpBuscaMuni" type="text" placeholder="Digite o nome da cidade ou código IBGE (ex.: Pirenópolis, Anápolis, Florianópolis)..."
                     style="width:100%;padding:10px 12px;border-radius:10px;border:1px solid var(--border-medium,#444);background:var(--surface-elevated,#1b1a17);color:inherit;font-size:13px;outline:none;" />
              <div id="gpStatusMuni" style="font-size:11.5px;color:var(--text-muted,#aaa);margin:8px 2px;">Digite pelo menos 2 letras para buscar no catálogo IBGE...</div>
              <div id="gpListaMuni" style="max-height:280px;overflow:auto;display:grid;gap:5px;"></div>
            </div>`;
          document.body.appendChild(modal);

          const input = modal.querySelector("#gpBuscaMuni");
          const lista = modal.querySelector("#gpListaMuni");
          const status = modal.querySelector("#gpStatusMuni");
          const pagAtual = location.pathname.endsWith("/relevo") ? "relevo" : "painel";

          const fechar = () => { modal.hidden = true; modal.style.display = "none"; };
          const abrir = () => { modal.hidden = false; modal.style.display = "grid"; input.value = ""; lista.innerHTML = ""; input.focus(); };
          modal.style.display = "none";
          btnCidade.addEventListener("click", abrir);
          modal.querySelector("#gpFecharMuni").addEventListener("click", fechar);
          modal.addEventListener("click", (e) => { if (e.target === modal) fechar(); });

          let timer = null;
          input.addEventListener("input", () => {
            clearTimeout(timer);
            const q = input.value.trim();
            if (q.length < 2) { lista.innerHTML = ""; status.textContent = "Digite pelo menos 2 letras..."; return; }
            timer = setTimeout(async () => {
              status.textContent = "Buscando no catálogo IBGE...";
              try {
                const r = await fetch(`/api/catalogo?q=${encodeURIComponent(q)}`);
                const d = await r.json();
                lista.innerHTML = "";
                if (!d.resultados || !d.resultados.length) {
                  status.textContent = "Nenhum município encontrado.";
                  return;
                }
                status.textContent = `${d.resultados.length} resultado(s) — clique para baixar dados e renderizar:`;
                d.resultados.forEach((m) => {
                  const item = document.createElement("button");
                  item.type = "button";
                  item.className = "atlas-btn";
                  item.style.cssText = "display:flex;justify-content:space-between;width:100%;padding:9px 12px;text-align:left;font-size:13px;";
                  item.innerHTML = `<span><b>${m.nome}</b> — ${m.estado} (${m.uf})</span><span style="opacity:.6;font-size:11px;">IBGE ${m.codigo_ibge}</span>`;
                  item.addEventListener("click", () => {
                    status.textContent = `⏳ Baixando malhas, Censo 2022, OSM e DEM de ${m.nome} (${m.uf})... aguarde ~10–30s no 1º acesso...`;
                    lista.innerHTML = "";
                    window.location.href = `/m/${m.slug}/${pagAtual}?uf=${m.uf}`;
                  });
                  lista.appendChild(item);
                });
              } catch (_) {
                status.textContent = "Erro ao consultar catálogo.";
              }
            }, 180);
          });
        }
      });
    </script></body>"###;
    html = html.replacen("</body>", script_servidor, 1);
    html
}

/// Adapta a pagina de login para autenticar via POST /api/auth/login no backend (sem hashes no cliente!).
fn adaptar_login_servidor(mut html: String) -> String {
    if let Some(ini) = html.find("<script>window.GEOPRO_CONTAS =") {
        if let Some(fim_rel) = html[ini..].find(";</script>") {
            let fim = ini + fim_rel + ";</script>".len();
            html.replace_range(
                ini..fim,
                "<script>window.GEOPRO_CONTAS = {\"algoritmo\":\"SERVER\",\"iteracoes\":1,\"contas\":[]};</script>",
            );
        }
    }

    let script_srv_auth = r###"<script>
      document.addEventListener("DOMContentLoaded", () => {
        try { localStorage.removeItem("geopro_sessao_v1"); sessionStorage.removeItem("geopro_sessao_v1"); } catch (_) {}
        const form = document.getElementById("atlasLoginForm");
        const emailEl = document.getElementById("atlasLoginEmail");
        const senhaEl = document.getElementById("atlasLoginSenha");
        const lembrarEl = document.getElementById("atlasLoginLembrar");
        const alertaEl = document.getElementById("atlasLoginAlerta");
        const btnEl = document.getElementById("atlasLoginEntrar");
        if (!form) return;

        form.addEventListener("submit", async (e) => {
          e.preventDefault();
          e.stopImmediatePropagation();
          const email = emailEl.value.trim().toLowerCase();
          const senha = senhaEl.value;
          if (!email || !senha) {
            alertaEl.textContent = "Informe e-mail e senha.";
            alertaEl.hidden = false;
            return;
          }
          btnEl.disabled = true;
          try {
            const resp = await fetch("/api/auth/login", {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify({ email, senha, lembrar: lembrarEl ? lembrarEl.checked : true })
            });
            const data = await resp.json();
            if (!resp.ok || !data.ok) {
              alertaEl.textContent = data.mensagem || "E-mail ou senha incorretos.";
              alertaEl.hidden = false;
              senhaEl.select();
              return;
            }
            window.location.replace("/painel");
          } catch (_) {
            alertaEl.textContent = "Falha de comunicação com o servidor.";
            alertaEl.hidden = false;
          } finally {
            btnEl.disabled = false;
          }
        }, true);
      });
    </script></body>"###;
    html = html.replacen("</body>", script_srv_auth, 1);
    html
}

// ---------------------------------------------------------------------------
// Handlers HTTP
// ---------------------------------------------------------------------------

async fn rota_raiz(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_some() {
        Redirect::to("/painel").into_response()
    } else {
        Redirect::to("/login").into_response()
    }
}

async fn rota_login_get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_some() {
        return Redirect::to("/painel").into_response();
    }
    match obter_ou_calcular_dados(&state, SLUG_PADRAO.to_string(), None, "entrada").await {
        Ok((slug_real, dados)) => match montar_pagina_string(&state.caminhos, "entrada", &slug_real, &dados, false) {
            Ok(html) => Html(adaptar_login_servidor(html)).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Erro de template: {e}")).into_response(),
        },
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Erro carregando entrada: {e}")).into_response(),
    }
}

#[derive(Deserialize, Default)]
struct FiltroUfQuery {
    uf: Option<String>,
}

async fn rota_painel_padrao(State(state): State<AppState>, headers: HeaderMap) -> Response {
    renderizar_pagina_protegida(state, headers, SLUG_PADRAO.to_string(), None, "painel").await
}

async fn rota_relevo_padrao(State(state): State<AppState>, headers: HeaderMap) -> Response {
    renderizar_pagina_protegida(state, headers, SLUG_PADRAO.to_string(), None, "relevo").await
}

async fn rota_painel_municipio(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
    Query(q): Query<FiltroUfQuery>,
) -> Response {
    renderizar_pagina_protegida(state, headers, slug, q.uf, "painel").await
}

async fn rota_relevo_municipio(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
    Query(q): Query<FiltroUfQuery>,
) -> Response {
    renderizar_pagina_protegida(state, headers, slug, q.uf, "relevo").await
}

async fn renderizar_pagina_protegida(
    state: AppState,
    headers: HeaderMap,
    consulta: String,
    uf_opt: Option<String>,
    pagina: &'static str,
) -> Response {
    let Some(conta) = extrair_usuario_cookie(&headers, &state.segredo_hmac) else {
        return Redirect::to("/login").into_response();
    };
    if consulta.trim().is_empty() {
        return (StatusCode::BAD_REQUEST, "Informe o municipio").into_response();
    }

    match obter_ou_calcular_dados(&state, consulta.clone(), uf_opt, pagina).await {
        Ok((slug_real, dados)) => match montar_pagina_string(&state.caminhos, pagina, &slug_real, &dados, false) {
            Ok(html) => Html(adaptar_html_servidor(html, &conta, &slug_real)).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Erro montando pagina: {e}")).into_response(),
        },
        Err(e) => (StatusCode::NOT_FOUND, format!("Municipio '{consulta}' indisponivel: {e}")).into_response(),
    }
}

#[derive(Deserialize)]
struct LoginReq {
    email: String,
    senha: String,
    #[serde(default = "bool_true")]
    lembrar: bool,
}

fn bool_true() -> bool {
    true
}

async fn api_login(State(state): State<AppState>, Json(req): Json<LoginReq>) -> Response {
    let arq_contas = state.caminhos.arquivo_contas();
    let email = req.email.clone();
    let senha = req.senha.clone();

    let res = tokio::task::spawn_blocking(move || autenticar_usuario(&arq_contas, &email, &senha))
        .await
        .ok()
        .and_then(|r| r.ok())
        .flatten();

    let Some(conta) = res else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "ok": false, "mensagem": "E-mail ou senha incorretos." })),
        )
            .into_response();
    };

    let duracao = if req.lembrar { DURACAO_SESSAO_SEG } else { 12 * 3600 };
    let Ok(token) = criar_token_sessao(&conta, &state.segredo_hmac, duracao) else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "mensagem": "Erro ao emitir sessao." })),
        )
            .into_response();
    };

    let cookie = if req.lembrar {
        format!("{COOKIE_SESSAO}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={duracao}")
    } else {
        format!("{COOKIE_SESSAO}={token}; HttpOnly; SameSite=Lax; Path=/")
    };

    (
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Json(json!({ "ok": true, "usuario": conta })),
    )
        .into_response()
}

async fn api_logout() -> Response {
    let cookie = format!("{COOKIE_SESSAO}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0");
    (
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Json(json!({ "ok": true })),
    )
        .into_response()
}

async fn api_me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match extrair_usuario_cookie(&headers, &state.segredo_hmac) {
        Some(conta) => Json(json!({ "autenticado": true, "usuario": conta })).into_response(),
        None => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "autenticado": false })),
        )
            .into_response(),
    }
}

async fn api_health(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "motor": "GeoPro Rust Engine",
        "versao": env!("CARGO_PKG_VERSION"),
        "itens_em_cache": state.cache_dados.len(),
    }))
}

async fn api_municipios(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_none() {
        return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Nao autenticado"}))).into_response();
    }
    let mut lista = Vec::new();
    if let Ok(entries) = fs::read_dir(&state.caminhos.pasta_dados) {
        for entry in entries.flatten() {
            let nome_dir = entry.file_name().to_string_lossy().to_string();
            if nome_dir.starts_with('_') || !entry.path().is_dir() {
                continue;
            }
            let arq = state.caminhos.arquivos_municipio(&nome_dir);
            if arq.limite.exists() {
                if let Ok(lim) = ler_limite(&arq) {
                    lista.push(json!({
                        "slug": nome_dir,
                        "nome": lim.nome,
                        "uf": lim.uf,
                        "codigo_ibge": lim.codigo_ibge,
                        "rotas": {
                            "painel_html": format!("/m/{}/painel", arq.slug),
                            "relevo_html": format!("/m/{}/relevo", arq.slug),
                            "painel_json": format!("/api/municipios/{}/painel", arq.slug),
                            "relevo_json": format!("/api/municipios/{}/relevo", arq.slug),
                        }
                    }));
                }
            }
        }
    }
    Json(json!({ "municipios": lista })).into_response()
}

#[derive(Deserialize)]
struct BuscaCatalogoQuery {
    #[serde(default)]
    q: String,
    uf: Option<String>,
}

async fn api_catalogo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<BuscaCatalogoQuery>,
) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_none() {
        return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Nao autenticado"}))).into_response();
    }
    let caminhos = state.caminhos.clone();
    let res = tokio::task::spawn_blocking(move || {
        buscar_municipios(&caminhos, &query.q, query.uf.as_deref(), 20)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));

    match res {
        Ok(lista) => Json(json!({ "resultados": lista })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "erro": e }))).into_response(),
    }
}

async fn api_dados_painel(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
    Query(q): Query<FiltroUfQuery>,
) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_none() {
        return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Nao autenticado"}))).into_response();
    }
    match obter_ou_calcular_dados(&state, slug, q.uf, "painel").await {
        Ok((_, d)) => Json(d.as_ref().clone()).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({"erro": e}))).into_response(),
    }
}

async fn api_dados_relevo(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
    Query(q): Query<FiltroUfQuery>,
) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_none() {
        return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Nao autenticado"}))).into_response();
    }
    match obter_ou_calcular_dados(&state, slug, q.uf, "relevo").await {
        Ok((_, d)) => Json(d.as_ref().clone()).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({"erro": e}))).into_response(),
    }
}

async fn rota_relatorio_padrao(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_none() {
        return Redirect::to("/login").into_response();
    }
    match obter_ou_calcular_dados(&state, SLUG_PADRAO.to_string(), None, "painel").await {
        Ok((_, d)) => Html(gerar_html_relatorio_executivo(&d)).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, format!("Relatorio indisponivel: {e}")).into_response(),
    }
}

async fn rota_relatorio_municipio(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
    Query(q): Query<FiltroUfQuery>,
) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_none() {
        return Redirect::to("/login").into_response();
    }
    match obter_ou_calcular_dados(&state, slug, q.uf, "painel").await {
        Ok((_, d)) => Html(gerar_html_relatorio_executivo(&d)).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, format!("Relatorio indisponivel: {e}")).into_response(),
    }
}

async fn api_exportar_csv_setores(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
    Query(q): Query<FiltroUfQuery>,
) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_none() {
        return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Nao autenticado"}))).into_response();
    }
    match obter_ou_calcular_dados(&state, slug, q.uf, "painel").await {
        Ok((slug_real, d)) => {
            let csv = gerar_csv_setores(&d);
            let disp = format!("attachment; filename=\"setores_censo2022_{slug_real}.csv\"");
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
                    (header::CONTENT_DISPOSITION, disp),
                ],
                csv,
            )
                .into_response()
        }
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({"erro": e}))).into_response(),
    }
}

async fn api_exportar_geojson_setores(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
    Query(q): Query<FiltroUfQuery>,
) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_none() {
        return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Nao autenticado"}))).into_response();
    }
    match obter_ou_calcular_dados(&state, slug, q.uf, "painel").await {
        Ok((slug_real, d)) => {
            let geo = gerar_geojson_setores_qgis(&d, &slug_real);
            let disp = format!("attachment; filename=\"setores_{slug_real}_qgis.geojson\"");
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/geo+json; charset=utf-8".to_string()),
                    (header::CONTENT_DISPOSITION, disp),
                ],
                serde_json::to_string_pretty(&geo).unwrap_or_else(|_| "{}".into()),
            )
                .into_response()
        }
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({"erro": e}))).into_response(),
    }
}

async fn api_limpar_cache(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(conta) = extrair_usuario_cookie(&headers, &state.segredo_hmac) else {
        return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Nao autenticado"}))).into_response();
    };
    if conta.perfil != "Administrador" {
        return (StatusCode::FORBIDDEN, Json(json!({"erro": "Requer perfil Administrador"}))).into_response();
    }
    let removidos = state.cache_dados.len();
    state.cache_dados.clear();
    Json(json!({ "ok": true, "itens_removidos": removidos })).into_response()
}

pub fn criar_router(state: AppState) -> Router {
    let pasta_dados = state.caminhos.pasta_dados.clone();
    Router::new()
        .route("/", get(rota_raiz))
        .route("/login", get(rota_login_get))
        .route("/painel", get(rota_painel_padrao))
        .route("/relevo", get(rota_relevo_padrao))
        .route("/relatorio", get(rota_relatorio_padrao))
        .route("/m/:slug/painel", get(rota_painel_municipio))
        .route("/m/:slug/relevo", get(rota_relevo_municipio))
        .route("/m/:slug/relatorio", get(rota_relatorio_municipio))
        .route("/api/health", get(api_health))
        .route("/api/auth/login", post(api_login))
        .route("/api/auth/logout", post(api_logout))
        .route("/api/auth/me", get(api_me))
        .route("/api/catalogo", get(api_catalogo))
        .route("/api/municipios", get(api_municipios))
        .route("/api/municipios/:slug/painel", get(api_dados_painel))
        .route("/api/municipios/:slug/relevo", get(api_dados_relevo))
        .route("/api/municipios/:slug/setores.csv", get(api_exportar_csv_setores))
        .route("/api/municipios/:slug/setores.geojson", get(api_exportar_geojson_setores))
        .route("/api/cache/limpar", post(api_limpar_cache))
        .nest_service("/dados", ServeDir::new(pasta_dados))
        .layer(CompressionLayer::new())
        .layer(CorsLayer::permissive())
        .with_state(state)
}

pub async fn iniciar_servidor(caminhos: CaminhosProjeto, host: &str, porta: u16) -> Result<()> {
    let state = AppState::novo(caminhos);
    let app = criar_router(state);
    let addr: SocketAddr = format!("{host}:{porta}").parse()?;
    println!("🚀 GeoPro Server (Rust/Axum) rodando em http://{addr}");
    println!("   -> Login protegido no servidor: http://{addr}/login");
    println!("   -> Painel 2D GeoAtlas         : http://{addr}/painel");
    println!("   -> Relevo 3D GeoAtlas         : http://{addr}/relevo");
    println!("   -> Healthcheck & API REST     : http://{addr}/api/health");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tower::ServiceExt;

    #[tokio::test]
    async fn fluxo_completo_auth_e_protecao_rotas() {
        let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        let caminhos = CaminhosProjeto::a_partir_de(&raiz);
        let app = criar_router(AppState::novo(caminhos));

        // 1. Healthcheck publico
        let resp = app
            .clone()
            .oneshot(Request::builder().uri("/api/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // 2. Rota /painel sem sessao redireciona para /login
        let resp = app
            .clone()
            .oneshot(Request::builder().uri("/painel").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::SEE_OTHER);
        assert_eq!(resp.headers().get(header::LOCATION).unwrap(), "/login");

        // 3. Login com credenciais reais de contas.json emite cookie HttpOnly
        let login_body = serde_json::to_vec(&json!({
            "email": "admin@geopro.br",
            "senha": "geopro123",
            "lembrar": true
        }))
        .unwrap();
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(login_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let set_cookie = resp
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(set_cookie.contains("HttpOnly"));
        let cookie_par = set_cookie.split(';').next().unwrap().to_string();

        // 4. /api/auth/me e /api/municipios autenticados com o cookie
        let resp_me = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/me")
                    .header(header::COOKIE, &cookie_par)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_me.status(), StatusCode::OK);
        let bytes = resp_me.into_body().collect().await.unwrap().to_bytes();
        let body_json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body_json["autenticado"], true);
        assert_eq!(body_json["usuario"]["email"], "admin@geopro.br");

        let resp_mun = app
            .oneshot(
                Request::builder()
                    .uri("/api/municipios")
                    .header(header::COOKIE, &cookie_par)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_mun.status(), StatusCode::OK);
    }
}
