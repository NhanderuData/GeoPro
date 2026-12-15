//! Servidor Web Escalavel do GeoPro (Axum + Tokio + DashMap + Gzip + Sessao HttpOnly).

use anyhow::Result;
use axum::{
    extract::{Path as AxumPath, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use dashmap::DashMap;
use geopro_core::{
    auth::{autenticar_usuario, criar_token_sessao, verificar_token_sessao, ContaPublica},
    bundler::{json_para_script, montar_pagina_string},
    config::{CaminhosProjeto, SLUG_PADRAO},
    entrada::montar_dados_entrada,
    fontes::ler_limite,
    painel::montar_dados_painel,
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
    chave_cache: String,
    slug: String,
    tipo: &'static str,
) -> Result<Arc<Value>, String> {
    if let Some(item) = state.cache_dados.get(&chave_cache) {
        return Ok(item.clone());
    }
    let caminhos = state.caminhos.clone();
    let slug_cl = slug.clone();
    let calculado = tokio::task::spawn_blocking(move || match tipo {
        "painel" => montar_dados_painel(&caminhos, &slug_cl),
        "relevo" => montar_dados_relevo(&caminhos, &slug_cl),
        "entrada" => montar_dados_entrada(&caminhos, &slug_cl),
        _ => unreachable!(),
    })
    .await
    .map_err(|e| format!("Falha em worker thread: {e}"))?
    .map_err(|e| e.to_string())?;

    let arc = Arc::new(calculado);
    state.cache_dados.insert(chave_cache, arc.clone());
    Ok(arc)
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

    // Intercepta botao Sair no cabecalho para encerrar o cookie HttpOnly no backend
    let script_logout = r#"<script>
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
      });
    </script></body>"#;
    html = html.replacen("</body>", script_logout, 1);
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

    let script_srv_auth = r#"<script>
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
    </script></body>"#;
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
    match obter_ou_calcular_dados(
        &state,
        format!("entrada:{SLUG_PADRAO}"),
        SLUG_PADRAO.to_string(),
        "entrada",
    )
    .await
    {
        Ok(dados) => match montar_pagina_string(&state.caminhos, "entrada", &dados, false) {
            Ok(html) => Html(adaptar_login_servidor(html)).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Erro de template: {e}")).into_response(),
        },
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Erro carregando entrada: {e}")).into_response(),
    }
}

async fn rota_painel_padrao(State(state): State<AppState>, headers: HeaderMap) -> Response {
    renderizar_pagina_protegida(state, headers, SLUG_PADRAO.to_string(), "painel").await
}

async fn rota_relevo_padrao(State(state): State<AppState>, headers: HeaderMap) -> Response {
    renderizar_pagina_protegida(state, headers, SLUG_PADRAO.to_string(), "relevo").await
}

async fn rota_painel_municipio(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
) -> Response {
    renderizar_pagina_protegida(state, headers, slug, "painel").await
}

async fn rota_relevo_municipio(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
) -> Response {
    renderizar_pagina_protegida(state, headers, slug, "relevo").await
}

async fn renderizar_pagina_protegida(
    state: AppState,
    headers: HeaderMap,
    slug: String,
    pagina: &'static str,
) -> Response {
    let Some(conta) = extrair_usuario_cookie(&headers, &state.segredo_hmac) else {
        return Redirect::to("/login").into_response();
    };
    let slug_limpo: String = slug
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if slug_limpo.is_empty() {
        return (StatusCode::BAD_REQUEST, "Slug de municipio invalido").into_response();
    }

    let chave = format!("{pagina}:{slug_limpo}");
    match obter_ou_calcular_dados(&state, chave, slug_limpo.clone(), pagina).await {
        Ok(dados) => match montar_pagina_string(&state.caminhos, pagina, &dados, false) {
            Ok(html) => Html(adaptar_html_servidor(html, &conta, &slug_limpo)).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Erro montando pagina: {e}")).into_response(),
        },
        Err(e) => (StatusCode::NOT_FOUND, format!("Municipio '{slug_limpo}' indisponivel: {e}")).into_response(),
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

async fn api_dados_painel(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_none() {
        return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Nao autenticado"}))).into_response();
    }
    match obter_ou_calcular_dados(&state, format!("painel:{slug}"), slug, "painel").await {
        Ok(d) => Json(d.as_ref().clone()).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({"erro": e}))).into_response(),
    }
}

async fn api_dados_relevo(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
) -> Response {
    if extrair_usuario_cookie(&headers, &state.segredo_hmac).is_none() {
        return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Nao autenticado"}))).into_response();
    }
    match obter_ou_calcular_dados(&state, format!("relevo:{slug}"), slug, "relevo").await {
        Ok(d) => Json(d.as_ref().clone()).into_response(),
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
        .route("/m/:slug/painel", get(rota_painel_municipio))
        .route("/m/:slug/relevo", get(rota_relevo_municipio))
        .route("/api/health", get(api_health))
        .route("/api/auth/login", post(api_login))
        .route("/api/auth/logout", post(api_logout))
        .route("/api/auth/me", get(api_me))
        .route("/api/municipios", get(api_municipios))
        .route("/api/municipios/:slug/painel", get(api_dados_painel))
        .route("/api/municipios/:slug/relevo", get(api_dados_relevo))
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
