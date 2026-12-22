//! Extracao e cache dos indicadores expandidos do Censo Demografico IBGE 2022 por setor censitario:
//! - **Piramide Etaria Completa** (11 faixas etarias por sexo: `V01007`..`V01041` de `Agregados_por_setores_demografia_BR.zip`),
//!   destacando **Criancas (0–14 anos)** para cruzamento com creches/escolas e **Idosos (60+ anos)** para UBS.
//! - **Saneamento Basico & Infraestrutura Domiciliar** (`Agregados_por_setores_caracteristicas_domicilio2_BR_20250417.zip`):
//!   abastecimento por rede geral de agua (`V00111`), agua encanada (`V00199`), esgotamento sanitario adequado
//!   via rede geral ou fossa septica ligada (`V00309 + V00310`), coleta de lixo (`V00397 + V00398`) e banheiro exclusivo (`V00494`).

use crate::config::{
    ArquivosMunicipio, CaminhosProjeto, URL_IBGE_DEMOGRAFIA, URL_IBGE_DOMICILIO2, USER_AGENT,
};
use crate::geo_ops::arredondar;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;

pub const FAIXAS_PIRAMIDE: &[&str] = &[
    "0–4", "5–9", "10–14", "15–19", "20–24", "25–29", "30–39", "40–49", "50–59", "60–69", "70+",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IndicadoresSetorCenso {
    pub pop_demo: i64,
    pub masc: i64,
    pub fem: i64,
    pub criancas_0_14: i64,
    pub jovens_15_29: i64,
    pub adultos_30_59: i64,
    pub idosos_60_mais: i64,
    /// 11 faixas etarias masculinas (0-4 ate 70+)
    pub piramide_masc: [i64; 11],
    /// 11 faixas etarias femininas (0-4 ate 70+)
    pub piramide_fem: [i64; 11],
    pub pct_criancas: f64,
    pub pct_idosos: f64,
    pub indice_envelhecimento: f64,

    /// Domicilios particulares permanentes ocupados avaliados no bloco de saneamento
    pub dom_saneamento: i64,
    pub dom_agua_rede: i64,
    pub dom_agua_encanada: i64,
    pub dom_esgoto_rede: i64,
    pub dom_coleta_lixo: i64,
    pub dom_banheiro: i64,

    pub pct_agua_rede: f64,
    pub pct_esgoto_rede: f64,
    pub pct_coleta_lixo: f64,
    pub pct_banheiro: f64,
    /// Indice composto (media de agua rede + esgoto adequado + coleta de lixo) em [0, 1]
    pub indice_saneamento: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CensoMunicipio2022 {
    pub codigo_ibge: u32,
    pub tem_demografia: bool,
    pub tem_saneamento: bool,
    pub setores: HashMap<String, IndicadoresSetorCenso>,
}

fn baixar_zip_censo(url: &str, destino: &Path, timeout_seg: u64) -> Result<()> {
    if destino.exists() && destino.metadata()?.len() > 100_000 {
        return Ok(());
    }
    if let Some(pai) = destino.parent() {
        fs::create_dir_all(pai)?;
    }
    tracing::info!("Baixando base nacional Censo 2022: {}...", url);
    let cli = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(timeout_seg))
        .build()?;
    let mut resp = cli.get(url).send()?.error_for_status()?;
    let temp = destino.with_extension("zip.part");
    {
        let mut out = File::create(&temp)?;
        std::io::copy(&mut resp, &mut out)?;
        out.flush()?;
    }
    fs::rename(&temp, destino)?;
    Ok(())
}

#[inline]
fn limpar_celula(s: &str) -> &str {
    s.trim().trim_matches('"')
}

#[inline]
fn parse_i64_ibge(s: &str) -> i64 {
    let limpo = limpar_celula(s);
    // No Censo IBGE, "X" indica valor inibido por sigilo estatistico em setores com pouquissimos moradores
    if limpo.is_empty() || limpo == "X" || limpo == "x" || limpo == "-" || limpo == "." {
        0
    } else {
        limpo.parse::<i64>().unwrap_or(0)
    }
}

/// Varre em streaming (uso de RAM < 2 MB!) um ZIP de agregados por setor do IBGE,
/// filtrando apenas as linhas cujo `CD_setor` comeca com os 7 digitos `cod_muni`!
fn extrair_linhas_municipio_zip(
    zip_path: &Path,
    cod_muni: &str,
) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let entry = archive.by_index(0)?;
    let mut reader = BufReader::with_capacity(128 * 1024, entry);

    let mut buf = Vec::with_capacity(4096);
    reader.read_until(b'\n', &mut buf)?;
    let cabecalho_str: String = buf.iter().map(|&b| b as char).collect();
    let sep = if cabecalho_str.contains(';') { ';' } else { ',' };
    let headers: Vec<String> = cabecalho_str
        .trim_end_matches(&['\r', '\n'][..])
        .split(sep)
        .map(|h| limpar_celula(h).to_uppercase())
        .collect();

    let prefixo_aspas = format!("\"{cod_muni}");
    let mut linhas = Vec::new();

    loop {
        buf.clear();
        let lidos = reader.read_until(b'\n', &mut buf)?;
        if lidos == 0 {
            break;
        }
        // Filtro ultra-rapido nos primeiros bytes antes de alocar Strings!
        let bate = (buf.len() >= 7 && &buf[..7] == cod_muni.as_bytes())
            || (buf.len() >= 8 && &buf[..8] == prefixo_aspas.as_bytes());
        if !bate {
            continue;
        }
        let linha_str: String = buf.iter().map(|&b| b as char).collect();
        let cols: Vec<String> = linha_str
            .trim_end_matches(&['\r', '\n'][..])
            .split(sep)
            .map(|c| limpar_celula(c).to_string())
            .collect();
        linhas.push(cols);
    }

    Ok((headers, linhas))
}

/// Carrega (ou extrai e salva em `dados/<slug>/censo_indicadores_<slug>_2022.json`)
/// os indicadores demograficos e de saneamento do Censo 2022 por setor censitario.
pub fn garantir_indicadores_censo_2022(
    caminhos: &CaminhosProjeto,
    arq: &ArquivosMunicipio,
    codigo_ibge: u32,
    forcar: bool,
) -> CensoMunicipio2022 {
    if !forcar && arq.censo_indicadores.exists() {
        if let Ok(txt) = fs::read_to_string(&arq.censo_indicadores) {
            if let Ok(dados) = serde_json::from_str::<CensoMunicipio2022>(&txt) {
                if dados.tem_demografia && dados.tem_saneamento && !dados.setores.is_empty() {
                    return dados;
                }
            }
        }
    }

    let cod_str = codigo_ibge.to_string();
    let mut resultado = CensoMunicipio2022 {
        codigo_ibge,
        tem_demografia: false,
        tem_saneamento: false,
        setores: HashMap::new(),
    };

    // 1. Demografia (Piramide Etaria, Criancas 0-14 e Idosos 60+) — 21.5 MB
    let zip_demo = caminhos.pasta_cache.join("ibge_setores_demografia_2022.zip");
    if zip_demo.exists() || baixar_zip_censo(URL_IBGE_DEMOGRAFIA, &zip_demo, 180).is_ok() {
        if let Ok((hdr, rows)) = extrair_linhas_municipio_zip(&zip_demo, &cod_str) {
            let idx = |nome: &str| hdr.iter().position(|h| h == nome);
            let i_setor = idx("CD_SETOR").unwrap_or(0);
            let i_pop = idx("V01006");
            let i_masc = idx("V01007");
            let i_fem = idx("V01008");

            let vars_m = [
                "V01009", "V01010", "V01011", "V01012", "V01013", "V01014", "V01015", "V01016",
                "V01017", "V01018", "V01019",
            ];
            let vars_f = [
                "V01020", "V01021", "V01022", "V01023", "V01024", "V01025", "V01026", "V01027",
                "V01028", "V01029", "V01030",
            ];
            let vars_t = [
                "V01031", "V01032", "V01033", "V01034", "V01035", "V01036", "V01037", "V01038",
                "V01039", "V01040", "V01041",
            ];
            let idx_m: Vec<Option<usize>> = vars_m.iter().map(|v| idx(v)).collect();
            let idx_f: Vec<Option<usize>> = vars_f.iter().map(|v| idx(v)).collect();
            let idx_t: Vec<Option<usize>> = vars_t.iter().map(|v| idx(v)).collect();

            for r in rows {
                let Some(cd) = r.get(i_setor).map(|s| s.trim().to_string()) else {
                    continue;
                };
                if cd.is_empty() {
                    continue;
                }
                let val = |io: Option<usize>| -> i64 {
                    io.and_then(|i| r.get(i)).map(|s| parse_i64_ibge(s)).unwrap_or(0)
                };

                let mut pm = [0i64; 11];
                let mut pf = [0i64; 11];
                let mut pt = [0i64; 11];
                for k in 0..11 {
                    pm[k] = val(idx_m[k]);
                    pf[k] = val(idx_f[k]);
                    let vt = val(idx_t[k]);
                    pt[k] = if vt > 0 { vt } else { pm[k] + pf[k] };
                }

                let pop_d = val(i_pop).max(pt.iter().sum());
                let masc = val(i_masc).max(pm.iter().sum());
                let fem = val(i_fem).max(pf.iter().sum());
                let criancas = pt[0] + pt[1] + pt[2]; // 0 a 14 anos
                let jovens = pt[3] + pt[4] + pt[5]; // 15 a 29 anos
                let adultos = pt[6] + pt[7] + pt[8]; // 30 a 59 anos
                let idosos = pt[9] + pt[10]; // 60 anos ou mais

                let denom = (pop_d.max(1)) as f64;
                let entry = resultado.setores.entry(cd).or_default();
                entry.pop_demo = pop_d;
                entry.masc = masc;
                entry.fem = fem;
                entry.criancas_0_14 = criancas;
                entry.jovens_15_29 = jovens;
                entry.adultos_30_59 = adultos;
                entry.idosos_60_mais = idosos;
                entry.piramide_masc = pm;
                entry.piramide_fem = pf;
                entry.pct_criancas = arredondar((criancas as f64 / denom).clamp(0.0, 1.0), 4);
                entry.pct_idosos = arredondar((idosos as f64 / denom).clamp(0.0, 1.0), 4);
                entry.indice_envelhecimento = if criancas > 0 {
                    arredondar((idosos as f64 / criancas as f64) * 100.0, 1)
                } else {
                    0.0
                };
            }
            if !resultado.setores.is_empty() {
                resultado.tem_demografia = true;
            }
        }
    }

    // 2. Saneamento Basico & Infraestrutura Domiciliar (Caracteristicas do Domicilio Parte 2) — 80 MB cache unico
    let zip_dom2 = caminhos.pasta_cache.join("ibge_setores_domicilio2_2022.zip");
    if zip_dom2.exists() || baixar_zip_censo(URL_IBGE_DOMICILIO2, &zip_dom2, 300).is_ok() {
        if let Ok((hdr, rows)) = extrair_linhas_municipio_zip(&zip_dom2, &cod_str) {
            let idx = |nome: &str| hdr.iter().position(|h| h == nome);
            let i_setor = idx("CD_SETOR").unwrap_or(0);

            // Abastecimento de agua: V00111 (rede geral) .. V00118 (outra forma) -> soma = DPPO total do setor
            let cols_agua_todas: Vec<Option<usize>> = (111..=118)
                .map(|n| idx(&format!("V{:05}", n)))
                .collect();
            let i_agua_rede = idx("V00111");
            let i_agua_encanada = idx("V00199");
            // Esgotamento adequado: rede geral/pluvial (V00309) + fossa septica ligada a rede (V00310)
            // (tambem soma V00311 fossa septica nao ligada quando em area sem rede, mas mantemos padrao PLANSAB: 309+310+311? No IBGE/SNIS esgotamento adequado inclui fossa septica V00309+V00310+V00311; vamos guardar rede+septica!)
            let i_esg_rede = idx("V00309");
            let i_esg_sept_lig = idx("V00310");
            let i_esg_sept_isol = idx("V00311");
            let cols_esg_todas: Vec<Option<usize>> = (309..=316)
                .map(|n| idx(&format!("V{:05}", n)))
                .collect();
            // Coleta de lixo: coletado no domicilio (V00397) + cacamba de servico de limpeza (V00398)
            let i_lixo_dir = idx("V00397");
            let i_lixo_cac = idx("V00398");
            let cols_lixo_todas: Vec<Option<usize>> = (397..=402)
                .map(|n| idx(&format!("V{:05}", n)))
                .collect();
            // Banheiro de uso exclusivo: V00494 e sem banheiro V00495
            let i_banheiro_com = idx("V00494");
            let i_banheiro_sem = idx("V00495");

            let mut cont_saneamento = 0usize;
            for r in rows {
                let Some(cd) = r.get(i_setor).map(|s| s.trim().to_string()) else {
                    continue;
                };
                if cd.is_empty() {
                    continue;
                }
                let val = |io: Option<usize>| -> i64 {
                    io.and_then(|i| r.get(i)).map(|s| parse_i64_ibge(s)).unwrap_or(0)
                };

                let tot_agua: i64 = cols_agua_todas.iter().map(|&io| val(io)).sum();
                let tot_esg: i64 = cols_esg_todas.iter().map(|&io| val(io)).sum();
                let tot_lixo: i64 = cols_lixo_todas.iter().map(|&io| val(io)).sum();
                let tot_banh = val(i_banheiro_com) + val(i_banheiro_sem);
                let dom_tot = tot_agua.max(tot_esg).max(tot_lixo).max(tot_banh);

                let agua_rede = val(i_agua_rede);
                let agua_enc = val(i_agua_encanada);
                let esg_adequado = val(i_esg_rede) + val(i_esg_sept_lig) + val(i_esg_sept_isol);
                let lixo_col = val(i_lixo_dir) + val(i_lixo_cac);
                let banh_exc = val(i_banheiro_com);

                let entry = resultado.setores.entry(cd).or_default();
                entry.dom_saneamento = dom_tot;
                entry.dom_agua_rede = agua_rede;
                entry.dom_agua_encanada = agua_enc;
                entry.dom_esgoto_rede = esg_adequado;
                entry.dom_coleta_lixo = lixo_col;
                entry.dom_banheiro = banh_exc;

                if dom_tot > 0 {
                    let d = dom_tot as f64;
                    entry.pct_agua_rede = arredondar((agua_rede as f64 / d).clamp(0.0, 1.0), 4);
                    entry.pct_esgoto_rede = arredondar((esg_adequado as f64 / d).clamp(0.0, 1.0), 4);
                    entry.pct_coleta_lixo = arredondar((lixo_col as f64 / d).clamp(0.0, 1.0), 4);
                    entry.pct_banheiro = arredondar((banh_exc as f64 / d).clamp(0.0, 1.0), 4);
                    entry.indice_saneamento = arredondar(
                        ((entry.pct_agua_rede + entry.pct_esgoto_rede + entry.pct_coleta_lixo) / 3.0)
                            .clamp(0.0, 1.0),
                        4,
                    );
                    cont_saneamento += 1;
                }
            }
            if cont_saneamento > 0 {
                resultado.tem_saneamento = true;
            }
        }
    }

    if resultado.tem_demografia || resultado.tem_saneamento {
        if let Some(pai) = arq.censo_indicadores.parent() {
            let _ = fs::create_dir_all(pai);
        }
        if let Ok(json_str) = serde_json::to_string(&resultado) {
            let _ = fs::write(&arq.censo_indicadores, json_str);
        }
    }

    resultado
}
