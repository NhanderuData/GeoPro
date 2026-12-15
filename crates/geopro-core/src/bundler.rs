//! Empacotador GeoAtlas em Rust: monta paginas HTML autocontidas (para GitHub Pages)
//! ou dinamicas sob demanda (para o servidor web Axum).

use crate::auth::carregar_contas;
use crate::config::CaminhosProjeto;
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use regex::{Captures, Regex};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct ManifestoPagina {
    #[serde(default = "modelo_padrao")]
    modelo: String,
    #[serde(default)]
    componentes: Vec<String>,
    #[serde(default)]
    estilos: Vec<String>,
    #[serde(default)]
    scripts: Vec<String>,
    #[serde(default)]
    bibliotecas: Vec<String>,
}

fn modelo_padrao() -> String {
    "pagina.html".to_string()
}

pub fn json_para_script(dados: &Value) -> Result<String> {
    let bruto = serde_json::to_string(dados)?;
    Ok(bruto
        .replace("</", "<\\/")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029"))
}

fn icone_aba(marca_path: &Path) -> Result<String> {
    let bytes = fs::read(marca_path)?;
    Ok(format!(
        "<link rel=\"icon\" type=\"image/svg+xml\" href=\"data:image/svg+xml;base64,{}\">",
        BASE64.encode(bytes)
    ))
}

/// Monta o HTML completo da pagina GeoAtlas (`painel`, `relevo` ou `entrada`).
/// Se `embutir_plotly` for `true` e `dados/_cache/plotly.min.js` existir, embute offline;
/// caso contrario, carrega Plotly via CDN (muito mais leve no servidor HTTP!).
pub fn montar_pagina_string(
    caminhos: &CaminhosProjeto,
    pagina: &str,
    slug: &str,
    dados: &Value,
    embutir_plotly: bool,
) -> Result<String> {
    let base_dir = caminhos.pasta_interface.join("base");
    let comp_dir = caminhos.pasta_interface.join("componentes");
    let pag_dir = caminhos.pasta_interface.join("paginas").join(pagina);
    let marca_path = base_dir.join("marca.svg");

    let manifesto_str = fs::read_to_string(pag_dir.join("pagina.json"))
        .with_context(|| format!("Manifesto nao encontrado para a pagina '{pagina}'"))?;
    let manifesto: ManifestoPagina = serde_json::from_str(&manifesto_str)?;

    for nome in &manifesto.componentes {
        if !comp_dir.join(nome).is_dir() {
            bail!("Componente inexistente: {nome}");
        }
    }

    let modelo_raw = fs::read_to_string(pag_dir.join(&manifesto.modelo))?;
    let re_comp = Regex::new(r"<!--@componente ([\w\-/]+)-->")?;

    let mut erro_comp: Option<String> = None;
    let html_expandido = re_comp
        .replace_all(&modelo_raw, |caps: &Captures| {
            let alvo = &caps[1];
            let (nome, trecho) = match alvo.split_once('/') {
                Some((n, t)) => (n, t),
                None => (alvo, alvo),
            };
            if !manifesto.componentes.iter().any(|c| c == nome) {
                erro_comp = Some(format!(
                    "A pagina '{pagina}' usa o componente '{nome}' sem lista-lo em pagina.json"
                ));
                return String::new();
            }
            let arq = comp_dir.join(nome).join(format!("{trecho}.html"));
            match fs::read_to_string(&arq) {
                Ok(s) => s,
                Err(e) => {
                    erro_comp = Some(format!("Erro lendo {}: {e}", arq.display()));
                    String::new()
                }
            }
        })
        .into_owned();

    if let Some(err) = erro_comp {
        bail!(err);
    }

    // CSS: base + componentes + pagina
    let mut arquivos_css = vec![base_dir.join("tokens.css"), base_dir.join("base.css")];
    for nome in &manifesto.componentes {
        let p = comp_dir.join(nome).join(format!("{nome}.css"));
        if p.exists() {
            arquivos_css.push(p);
        }
    }
    for e in &manifesto.estilos {
        arquivos_css.push(pag_dir.join(e));
    }

    // JS: base + componentes + pagina
    let mut arquivos_js = vec![base_dir.join("nucleo.js")];
    for nome in &manifesto.componentes {
        let p = comp_dir.join(nome).join(format!("{nome}.js"));
        if p.exists() {
            arquivos_js.push(p);
        }
    }
    for s in &manifesto.scripts {
        arquivos_js.push(pag_dir.join(s));
    }

    let montar_bloco = |lista: &[std::path::PathBuf]| -> Result<String> {
        let mut partes = Vec::with_capacity(lista.len());
        for arq in lista {
            let rel = arq
                .strip_prefix(&caminhos.pasta_interface)
                .unwrap_or(arq)
                .to_string_lossy()
                .replace('\\', "/");
            let conteudo = fs::read_to_string(arq)
                .with_context(|| format!("Falha ao ler {}", arq.display()))?;
            partes.push(format!("/* ---- {rel} ---- */\n{conteudo}"));
        }
        Ok(partes.join("\n"))
    };

    let estilos = format!("<style>\n{}\n</style>", montar_bloco(&arquivos_css)?);

    let mut scripts = String::new();
    for bib in &manifesto.bibliotecas {
        if bib == "plotly" {
            let cache_plotly = caminhos.pasta_cache.join("plotly.min.js");
            if embutir_plotly && cache_plotly.exists() {
                let codigo = fs::read_to_string(&cache_plotly)?;
                scripts.push_str(&format!("<script>{codigo}</script>\n"));
            } else {
                scripts.push_str("<script src=\"https://cdn.plot.ly/plotly-2.35.2.min.js\"></script>\n");
            }
        } else {
            bail!("Biblioteca desconhecida no manifesto: {bib}");
        }
    }

    scripts.push_str(&format!(
        "<script>window.GEOPRO_DADOS = {};</script>\n",
        json_para_script(dados)?
    ));

    if manifesto.componentes.iter().any(|c| c == "login") {
        let contas = carregar_contas(&caminhos.arquivo_contas())?;
        let contas_nav = json!({
            "algoritmo": contas.algoritmo,
            "iteracoes": contas.iteracoes,
            "contas": contas.contas,
        });
        scripts.push_str(&format!(
            "<script>window.GEOPRO_CONTAS = {};</script>\n",
            json_para_script(&contas_nav)?
        ));
    }

    scripts.push_str(&format!("<script>\n{}\n</script>", montar_bloco(&arquivos_js)?));

    let mut html = html_expandido
        .replacen("<!--@estilos-->", &estilos, 1)
        .replacen("<!--@scripts-->", &scripts, 1);

    // Ajusta dinamicamente titulos e links de navegacao para qualquer municipio
    let nome_muni = dados
        .pointer("/municipio/nome")
        .and_then(Value::as_str)
        .unwrap_or("Nerópolis");
    let uf_muni = dados
        .pointer("/municipio/uf")
        .and_then(Value::as_str)
        .unwrap_or("GO");
    let rotulo_cidade = format!("{nome_muni} ({uf_muni})");
    if rotulo_cidade != "Nerópolis (GO)" {
        html = html.replace("Nerópolis (GO)", &rotulo_cidade);
    }

    let arq = caminhos.arquivos_municipio(slug);
    let nome_painel = arq
        .painel_html
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let nome_relevo = arq
        .relevo_html
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    if slug != "neropolis" {
        html = html
            .replace("painel_territorial_neropolis.html", &nome_painel)
            .replace("mapa_3d_neropolis_sem_vegetacao.html", &nome_relevo);
        if pagina == "entrada" {
            html = html.replace("data-login-destino=\"index.html\"", &format!("data-login-destino=\"{nome_painel}\""));
        }
    }

    if marca_path.exists() {
        let marca_svg = fs::read_to_string(&marca_path)?.trim().to_string();
        html = html.replace("<!--@marca-->", &marca_svg);
        if !html.contains("rel=\"icon\"") {
            let icone = icone_aba(&marca_path)?;
            html = html.replacen("</head>", &format!("  {icone}\n</head>"), 1);
        }
    }

    Ok(html)
}

pub fn montar_pagina_arquivo(
    caminhos: &CaminhosProjeto,
    pagina: &str,
    slug: &str,
    dados: &Value,
    saida: &Path,
    embutir_plotly: bool,
) -> Result<()> {
    if let Some(pai) = saida.parent() {
        fs::create_dir_all(pai)?;
    }
    let html = montar_pagina_string(caminhos, pagina, slug, dados, embutir_plotly)?;
    fs::write(saida, html)?;
    Ok(())
}
