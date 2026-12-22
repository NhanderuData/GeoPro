//! Uso e Cobertura do Solo por Satelite (ESA WorldCover 10 m — Sentinel-1 & Sentinel-2) via HTTP Range COG!
//!
//! Em vez de baixar GeoTIFFs inteiros de 120–150 MB de `3x3` graus, este modulo le apenas os primeiros
//! 32 KB do cabecalho TIFF (`Range: bytes=0-32767`), identifica exatamente os blocos internos (`1024x1024 px`)
//! que cobrem o municipio (~200–900 KB no total!), faz cache individual de cada sub-bloco em `dados/_cache/uso_solo/`
//! e calcula em paralelo (`Rayon`):
//! 1. Camada raster PNG RGBA de Uso e Cobertura do Solo (10 m) recortada no municipio;
//! 2. Composicao municipal (% Vegetacao Nativa, Agropecuaria/Pastagem, Lavoura, Mancha Urbana, Agua...);
//! 3. Estatistica zonal por setor censitario (% vegetacao nativa, % agropecuaria e % area urbanizada);
//! 4. Diagnostico Ambiental na Faixa Hidrica de 100 m (APP): % preservada com vegetacao nativa vs. % antropizada!

use crate::config::{CaminhosProjeto, KM_POR_GRAU_LAT, URL_ESA_WORLDCOVER_BASE, USER_AGENT};
use crate::geo_ops::arredondar;
use crate::terreno::{codificar_png_data_uri, hex_para_rgb};
use anyhow::{bail, Context, Result};
use flate2::read::ZlibDecoder;
use geo::{BoundingRect, Contains, MultiPolygon, Point};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::Read;

#[derive(Debug, Clone)]
pub struct ClasseUsoSolo {
    pub codigo: u8,
    pub chave: &'static str,
    pub nome: &'static str,
    pub cor: &'static str,
    /// Grupo macro: `"vegetacao"`, `"agro"`, `"urbano"`, `"agua"`, `"outros"`
    pub grupo: &'static str,
}

/// Classes oficiais ESA WorldCover 10 m v200 (Sentinel-1 / Sentinel-2) com paleta cartografica harmonizada.
pub const CLASSES_USO_SOLO: &[ClasseUsoSolo] = &[
    ClasseUsoSolo {
        codigo: 10,
        chave: "floresta",
        nome: "Cobertura arbórea / Mata nativa",
        cor: "#15803d",
        grupo: "vegetacao",
    },
    ClasseUsoSolo {
        codigo: 20,
        chave: "arbustiva",
        nome: "Vegetação arbustiva / Cerrado",
        cor: "#65a30d",
        grupo: "vegetacao",
    },
    ClasseUsoSolo {
        codigo: 30,
        chave: "campestre",
        nome: "Pastagem / Campo gramíneo",
        cor: "#d9f99d",
        grupo: "agro",
    },
    ClasseUsoSolo {
        codigo: 40,
        chave: "lavoura",
        nome: "Agricultura / Lavoura",
        cor: "#f59e0b",
        grupo: "agro",
    },
    ClasseUsoSolo {
        codigo: 50,
        chave: "urbano",
        nome: "Área construída / Mancha urbana",
        cor: "#ef4444",
        grupo: "urbano",
    },
    ClasseUsoSolo {
        codigo: 60,
        chave: "solo_exposto",
        nome: "Solo exposto / Mineração",
        cor: "#a8a29e",
        grupo: "outros",
    },
    ClasseUsoSolo {
        codigo: 80,
        chave: "agua",
        nome: "Corpos d'água permanentes",
        cor: "#0ea5e9",
        grupo: "agua",
    },
    ClasseUsoSolo {
        codigo: 90,
        chave: "umida",
        nome: "Vegetação inundável / Várzea",
        cor: "#14b8a6",
        grupo: "vegetacao",
    },
    ClasseUsoSolo {
        codigo: 95,
        chave: "mangue",
        nome: "Manguezal",
        cor: "#047857",
        grupo: "vegetacao",
    },
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UsoSoloSetor {
    pub pct_vegetacao: f64,
    pub pct_agro: f64,
    pub pct_urbano: f64,
    pub classe_dominante: String,
}

pub struct ResultadoUsoSolo2D {
    pub json_uso_solo: Value,
    pub por_setor: Vec<UsoSoloSetor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CabecalhoCogU8 {
    le: bool,
    largura: usize,
    altura: usize,
    compressao: u16,
    predictor: u16,
    tile_w: usize,
    tile_h: usize,
    offsets: Vec<u64>,
    byte_counts: Vec<u64>,
    escala_x: f64,
    escala_y: f64,
    origem_lon: f64,
    origem_lat: f64,
}

fn ler_u16(b: &[u8], le: bool) -> u16 {
    let arr = [b[0], b[1]];
    if le { u16::from_le_bytes(arr) } else { u16::from_be_bytes(arr) }
}

fn ler_u32(b: &[u8], le: bool) -> u32 {
    let arr = [b[0], b[1], b[2], b[3]];
    if le { u32::from_le_bytes(arr) } else { u32::from_be_bytes(arr) }
}

fn ler_f64(b: &[u8], le: bool) -> f64 {
    let mut arr = [0u8; 8];
    arr.copy_from_slice(&b[..8]);
    if le { f64::from_le_bytes(arr) } else { f64::from_be_bytes(arr) }
}

/// Nome do tile 3x3 graus do ESA WorldCover 10 m v200 a partir do canto inferior-esquerdo multiplo de 3 graus.
pub fn nome_tile_worldcover(lat_sw3: i32, lon_sw3: i32) -> String {
    let ns = if lat_sw3 >= 0 { "N" } else { "S" };
    let ew = if lon_sw3 >= 0 { "E" } else { "W" };
    format!(
        "ESA_WorldCover_10m_2021_v200_{}{:02}{}{:03}_Map",
        ns,
        lat_sw3.abs(),
        ew,
        lon_sw3.abs()
    )
}

fn floor_mult3(v: f64) -> i32 {
    ((v / 3.0).floor() as i32) * 3
}

fn cliente_range() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(45))
        .build()?)
}

fn baixar_range(cli: &reqwest::blocking::Client, url: &str, ini: u64, fim_incl: u64) -> Result<Vec<u8>> {
    let resp = cli
        .get(url)
        .header("Range", format!("bytes={ini}-{fim_incl}"))
        .send()?
        .error_for_status()?;
    Ok(resp.bytes()?.to_vec())
}

/// Le (ou recupera do cache local JSON) o cabecalho IFD de um tile 3x3 do ESA WorldCover usando apenas 64 KB!
fn obter_cabecalho_worldcover(
    caminhos: &CaminhosProjeto,
    cli: &reqwest::blocking::Client,
    nome_tile: &str,
) -> Result<CabecalhoCogU8> {
    let pasta = caminhos.pasta_cache.join("uso_solo").join(nome_tile);
    let arq_meta = pasta.join("header_cog.json");
    if arq_meta.exists() {
        if let Ok(txt) = fs::read_to_string(&arq_meta) {
            if let Ok(m) = serde_json::from_str::<CabecalhoCogU8>(&txt) {
                if !m.offsets.is_empty() {
                    return Ok(m);
                }
            }
        }
    }

    let url = format!("{URL_ESA_WORLDCOVER_BASE}/{nome_tile}.tif");
    let mut buf = baixar_range(cli, &url, 0, 65_535)?;
    if buf.len() < 16 {
        bail!("Cabecalho COG curto em {url}");
    }
    let le = match &buf[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => bail!("TIFF invalido em {url}"),
    };
    if ler_u16(&buf[2..4], le) != 42 {
        bail!("Magic TIFF nao suportado em {url}");
    }
    let ifd_off = ler_u32(&buf[4..8], le) as usize;
    if ifd_off + 2 > buf.len() {
        let extra = baixar_range(cli, &url, 0, (ifd_off + 65_536) as u64)?;
        buf = extra;
    }
    let n_entries = ler_u16(&buf[ifd_off..ifd_off + 2], le) as usize;

    let mut largura = 36_000usize;
    let mut altura = 36_000usize;
    let mut compressao = 8u16;
    let mut predictor = 1u16;
    let mut tile_w = 1024usize;
    let mut tile_h = 1024usize;
    let mut offsets = Vec::new();
    let mut byte_counts = Vec::new();
    let mut escala_x = 1.0 / 12_000.0;
    let mut escala_y = 1.0 / 12_000.0;
    let mut origem_lon = 0.0;
    let mut origem_lat = 0.0;

    let garantir_fatia = |buf: &mut Vec<u8>, off: usize, tam: usize| -> Result<()> {
        if off + tam > buf.len() {
            let novo = baixar_range(cli, &url, 0, (off + tam + 16_384) as u64)?;
            *buf = novo;
        }
        Ok(())
    };

    // Copia as entradas do IFD primeiro para podermos expandir `buf` se algum array estiver alem de 64 KB
    garantir_fatia(&mut buf, ifd_off + 2, n_entries * 12)?;
    let entries_copy = buf[ifd_off + 2..ifd_off + 2 + n_entries * 12].to_vec();

    for i in 0..n_entries {
        let e = &entries_copy[i * 12..(i + 1) * 12];
        let tag = ler_u16(&e[0..2], le);
        let tipo = ler_u16(&e[2..4], le);
        let count = ler_u32(&e[4..8], le) as usize;
        let val_off = &e[8..12];
        let ler_int = || -> u32 {
            if tipo == 3 {
                ler_u16(&val_off[0..2], le) as u32
            } else {
                ler_u32(val_off, le)
            }
        };

        match tag {
            256 => largura = ler_int() as usize,
            257 => altura = ler_int() as usize,
            259 => compressao = ler_int() as u16,
            317 => predictor = ler_int() as u16,
            322 => tile_w = ler_int() as usize,
            323 => tile_h = ler_int() as usize,
            324 | 325 => {
                let elem_sz = if tipo == 3 { 2usize } else { 4usize };
                let tot = elem_sz * count;
                let lista = if tot <= 4 {
                    (0..count)
                        .map(|k| {
                            if elem_sz == 2 {
                                ler_u16(&val_off[k * 2..k * 2 + 2], le) as u64
                            } else {
                                ler_u32(&val_off[k * 4..k * 4 + 4], le) as u64
                            }
                        })
                        .collect::<Vec<_>>()
                } else {
                    let off = ler_u32(val_off, le) as usize;
                    garantir_fatia(&mut buf, off, tot)?;
                    (0..count)
                        .map(|k| {
                            if elem_sz == 2 {
                                ler_u16(&buf[off + k * 2..off + k * 2 + 2], le) as u64
                            } else {
                                ler_u32(&buf[off + k * 4..off + k * 4 + 4], le) as u64
                            }
                        })
                        .collect::<Vec<_>>()
                };
                if tag == 324 {
                    offsets = lista;
                } else {
                    byte_counts = lista;
                }
            }
            33550 if count >= 2 => {
                let off = ler_u32(val_off, le) as usize;
                garantir_fatia(&mut buf, off, count * 8)?;
                escala_x = ler_f64(&buf[off..off + 8], le);
                escala_y = ler_f64(&buf[off + 8..off + 16], le);
            }
            33922 if count >= 6 => {
                let off = ler_u32(val_off, le) as usize;
                garantir_fatia(&mut buf, off, count * 8)?;
                origem_lon = ler_f64(&buf[off + 24..off + 32], le);
                origem_lat = ler_f64(&buf[off + 32..off + 40], le);
            }
            _ => {}
        }
    }

    let cab = CabecalhoCogU8 {
        le,
        largura,
        altura,
        compressao,
        predictor,
        tile_w,
        tile_h,
        offsets,
        byte_counts,
        escala_x,
        escala_y,
        origem_lon,
        origem_lat,
    };
    fs::create_dir_all(&pasta)?;
    fs::write(&arq_meta, serde_json::to_string(&cab)?)?;
    Ok(cab)
}

/// Baixa (ou le do cache em disco) e descomprime um sub-tile `1024x1024` uint8 do ESA WorldCover (~60 KB comprimido).
fn ler_subtile_worldcover(
    caminhos: &CaminhosProjeto,
    cli: &reqwest::blocking::Client,
    nome_tile: &str,
    cab: &CabecalhoCogU8,
    idx: usize,
) -> Result<Vec<u8>> {
    let cnt = *cab.byte_counts.get(idx).unwrap_or(&0);
    let off = *cab.offsets.get(idx).unwrap_or(&0);
    let esperado = cab.tile_w * cab.tile_h;
    if cnt == 0 {
        return Ok(vec![0u8; esperado]);
    }

    let pasta = caminhos.pasta_cache.join("uso_solo").join(nome_tile);
    let arq_bloco = pasta.join(format!("tile_{idx}.zbin"));
    let comprimido = if arq_bloco.exists() && arq_bloco.metadata()?.len() == cnt {
        fs::read(&arq_bloco)?
    } else {
        fs::create_dir_all(&pasta)?;
        let url = format!("{URL_ESA_WORLDCOVER_BASE}/{nome_tile}.tif");
        let bytes = baixar_range(cli, &url, off, off + cnt - 1)?;
        let _ = fs::write(&arq_bloco, &bytes);
        bytes
    };

    let mut bruto = match cab.compressao {
        1 => comprimido,
        8 | 32946 => {
            let mut dec = ZlibDecoder::new(&comprimido[..]);
            let mut out = Vec::with_capacity(esperado);
            dec.read_to_end(&mut out)?;
            out
        }
        c => bail!("Compressao WorldCover nao suportada: {c}"),
    };

    // TIFF Predictor 2: Horizontal differencing para uint8
    if cab.predictor == 2 {
        let linhas = bruto.len() / cab.tile_w;
        for r in 0..linhas {
            let base = r * cab.tile_w;
            for c in 1..cab.tile_w {
                bruto[base + c] = bruto[base + c].wrapping_add(bruto[base + c - 1]);
            }
        }
    }

    if bruto.len() < esperado {
        bruto.resize(esperado, 0);
    }
    Ok(bruto)
}

struct GradeUsoSolo {
    classes: Vec<u8>,
    linhas: usize,
    colunas: usize,
    lons: Vec<f64>,
    lats: Vec<f64>,
    passo_lon: f64,
    passo_lat: f64,
}

/// Recorta a janela do municipio nos tiles ESA WorldCover 10 m, reamostrando por voto/vizinho para ate `celulas_max`.
fn recortar_worldcover(
    caminhos: &CaminhosProjeto,
    bounds: (f64, f64, f64, f64),
    celulas_max: usize,
) -> Result<GradeUsoSolo> {
    let (min_lon, min_lat, max_lon, max_lat) = bounds;
    let lat_sw_ini = floor_mult3(min_lat);
    let lat_sw_fim = floor_mult3(max_lat);
    let lon_sw_ini = floor_mult3(min_lon);
    let lon_sw_fim = floor_mult3(max_lon);

    let cli = cliente_range()?;
    let escala = 1.0 / 12_000.0; // 10 m exatos (36.000 px por 3 graus)

    let jan_h_nativo = (((max_lat - min_lat) / escala).ceil() as usize).max(8);
    let jan_w_nativo = (((max_lon - min_lon) / escala).ceil() as usize).max(8);
    let fator = ((jan_h_nativo.max(jan_w_nativo) as f64 / celulas_max.max(64) as f64).ceil() as usize).max(1);

    let nh = (jan_h_nativo / fator).max(4);
    let nw = (jan_w_nativo / fator).max(4);
    let passo_lon = (max_lon - min_lon) / (nw as f64);
    let passo_lat = (max_lat - min_lat) / (nh as f64);

    let lons: Vec<f64> = (0..nw).map(|c| min_lon + (c as f64 + 0.5) * passo_lon).collect();
    let lats: Vec<f64> = (0..nh).map(|r| max_lat - (r as f64 + 0.5) * passo_lat).collect();
    let mut classes = vec![0u8; nh * nw];

    for lat_sw in (lat_sw_ini..=lat_sw_fim).step_by(3) {
        for lon_sw in (lon_sw_ini..=lon_sw_fim).step_by(3) {
            let nome = nome_tile_worldcover(lat_sw, lon_sw);
            let Ok(cab) = obter_cabecalho_worldcover(caminhos, &cli, &nome) else {
                continue;
            };
            let tiles_x = (cab.largura + cab.tile_w - 1) / cab.tile_w;
            let tiles_y = (cab.altura + cab.tile_h - 1) / cab.tile_h;

            // Limites desta folha 3x3 intersectados com o municipio
            let sub_min_lon = min_lon.max(cab.origem_lon);
            let sub_max_lon = max_lon.min(cab.origem_lon + (cab.largura as f64) * cab.escala_x);
            let sub_max_lat = max_lat.min(cab.origem_lat);
            let sub_min_lat = min_lat.max(cab.origem_lat - (cab.altura as f64) * cab.escala_y);
            if sub_min_lon >= sub_max_lon || sub_min_lat >= sub_max_lat {
                continue;
            }

            let col0 = (((sub_min_lon - cab.origem_lon) / cab.escala_x).floor() as isize)
                .clamp(0, cab.largura as isize - 1) as usize;
            let col1 = (((sub_max_lon - cab.origem_lon) / cab.escala_x).ceil() as isize)
                .clamp((col0 + 1) as isize, cab.largura as isize) as usize;
            let lin0 = (((cab.origem_lat - sub_max_lat) / cab.escala_y).floor() as isize)
                .clamp(0, cab.altura as isize - 1) as usize;
            let lin1 = (((cab.origem_lat - sub_min_lat) / cab.escala_y).ceil() as isize)
                .clamp((lin0 + 1) as isize, cab.altura as isize) as usize;

            let tx0 = (col0 / cab.tile_w).min(tiles_x.saturating_sub(1));
            let tx1 = ((col1 - 1) / cab.tile_w).min(tiles_x.saturating_sub(1));
            let ty0 = (lin0 / cab.tile_h).min(tiles_y.saturating_sub(1));
            let ty1 = ((lin1 - 1) / cab.tile_h).min(tiles_y.saturating_sub(1));

            let mut indices = Vec::new();
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    indices.push((tx, ty, ty * tiles_x + tx));
                }
            }

            // Baixa e descomprime apenas os poucos sub-blocos (tipicamente 1 a 6 blocos) em paralelo!
            let blocos: HashMap<(usize, usize), Vec<u8>> = indices
                .into_par_iter()
                .filter_map(|(tx, ty, idx)| {
                    let cli_th = cliente_range().ok()?;
                    let dados = ler_subtile_worldcover(caminhos, &cli_th, &nome, &cab, idx).ok()?;
                    Some(((tx, ty), dados))
                })
                .collect();

            for r in 0..nh {
                let lat = lats[r];
                if lat > sub_max_lat || lat < sub_min_lat {
                    continue;
                }
                let src_r = (((cab.origem_lat - lat) / cab.escala_y).floor() as isize)
                    .clamp(0, cab.altura as isize - 1) as usize;
                let ty = src_r / cab.tile_h;
                let in_r = src_r % cab.tile_h;

                for c in 0..nw {
                    let lon = lons[c];
                    if lon < sub_min_lon || lon > sub_max_lon {
                        continue;
                    }
                    let src_c = (((lon - cab.origem_lon) / cab.escala_x).floor() as isize)
                        .clamp(0, cab.largura as isize - 1) as usize;
                    let tx = src_c / cab.tile_w;
                    let in_c = src_c % cab.tile_w;

                    if let Some(bloco) = blocos.get(&(tx, ty)) {
                        let v = bloco[in_r * cab.tile_w + in_c];
                        if v != 0 {
                            classes[r * nw + c] = v;
                        }
                    }
                }
            }
        }
    }

    if classes.iter().all(|&v| v == 0) {
        bail!("Nenhum pixel de Uso do Solo retornado pelo ESA WorldCover para os limites informados");
    }

    Ok(GradeUsoSolo {
        classes,
        linhas: nh,
        colunas: nw,
        lons,
        lats,
        passo_lon,
        passo_lat,
    })
}

fn info_classe(cod: u8) -> Option<&'static ClasseUsoSolo> {
    CLASSES_USO_SOLO.iter().find(|c| c.codigo == cod)
}

/// Amostra o codigo de Uso do Solo ESA WorldCover 10 m exatamente nas coordenadas `(lons, lats)`
/// de uma grade 3D (ex.: `400x400` do Relevo 3D), retornando `(matriz_codigos, escala_cores, lista_classes)`.
pub fn amostrar_uso_solo_para_grade_3d(
    caminhos: &CaminhosProjeto,
    lons: &[f64],
    lats: &[f64],
    dentro: &[bool],
) -> Result<(Vec<Vec<Value>>, Vec<Value>, Vec<Value>)> {
    if lons.is_empty() || lats.is_empty() {
        bail!("Grade 3D vazia");
    }
    let min_lon = lons.iter().copied().fold(f64::INFINITY, f64::min);
    let max_lon = lons.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let min_lat = lats.iter().copied().fold(f64::INFINITY, f64::min);
    let max_lat = lats.iter().copied().fold(f64::NEG_INFINITY, f64::max);

    let grade = recortar_worldcover(caminhos, (min_lon, min_lat, max_lon, max_lat), 700)?;
    let gh = grade.linhas;
    let gw = grade.colunas;
    let h = lats.len();
    let w = lons.len();

    // Mapeia cada codigo WorldCover (10..95) para um indice discreto 0..8 p/ colorscale nitido no Plotly Surface 3D!
    let mut idx_por_cod: HashMap<u8, usize> = HashMap::new();
    for (idx, cls) in CLASSES_USO_SOLO.iter().enumerate() {
        idx_por_cod.insert(cls.codigo, idx);
    }

    let mut contagens = vec![0usize; CLASSES_USO_SOLO.len()];
    let mut tot_dentro = 0usize;
    let mut mat = Vec::with_capacity(h);

    for r in 0..h {
        let lat = lats[r];
        let sr = (((grade.lats[0] - lat) / grade.passo_lat).round() as isize)
            .clamp(0, gh as isize - 1) as usize;
        let mut linha = Vec::with_capacity(w);
        for c in 0..w {
            let i = r * w + c;
            if dentro[i] {
                let lon = lons[c];
                let sc = (((lon - grade.lons[0]) / grade.passo_lon).round() as isize)
                    .clamp(0, gw as isize - 1) as usize;
                let cod = grade.classes[sr * gw + sc];
                let idx_cls = idx_por_cod.get(&cod).copied().unwrap_or(2);
                contagens[idx_cls] += 1;
                tot_dentro += 1;
                linha.push(json!(idx_cls));
            } else {
                linha.push(Value::Null);
            }
        }
        mat.push(linha);
    }

    // Colorscale discreto degrau-a-degrau para Plotly Surface (cmin = 0, cmax = N-1)
    let n_cls = CLASSES_USO_SOLO.len();
    let mut rampa_discreta = Vec::with_capacity(n_cls * 2);
    for (idx, cls) in CLASSES_USO_SOLO.iter().enumerate() {
        let p0 = (idx as f64) / (n_cls as f64);
        let p1 = ((idx + 1) as f64) / (n_cls as f64);
        rampa_discreta.push(json!([arredondar(p0, 4), cls.cor]));
        rampa_discreta.push(json!([arredondar(p1, 4), cls.cor]));
    }

    let denom = (tot_dentro.max(1)) as f64;
    let resumo_classes: Vec<Value> = CLASSES_USO_SOLO
        .iter()
        .enumerate()
        .map(|(idx, cls)| {
            json!({
                "indice": idx,
                "codigo": cls.codigo,
                "nome": cls.nome,
                "cor": cls.cor,
                "fracao": arredondar(contagens[idx] as f64 / denom, 4),
            })
        })
        .collect();

    Ok((mat, rampa_discreta, resumo_classes))
}

/// Monta a camada raster PNG RGBA de Uso e Cobertura do Solo (10 m), estatisticas por setor censitario
/// e diagnostico de preservacao ambiental dentro da Faixa Hidrica de 100 m (APP)!
pub fn montar_uso_solo_2d(
    caminhos: &CaminhosProjeto,
    limite: &MultiPolygon<f64>,
    setores_geoms: &[MultiPolygon<f64>],
    faixa_hidrica_wgs: &MultiPolygon<f64>,
) -> Result<ResultadoUsoSolo2D> {
    let bbox = limite.bounding_rect().context("Limite municipal sem bbox")?;
    let bounds = (bbox.min().x, bbox.min().y, bbox.max().x, bbox.max().y);

    // Grade de alta definicao (~900 px no maior eixo -> ~15-25 m/px em cidades medias, leve e nitido!)
    let grade = recortar_worldcover(caminhos, bounds, 900)?;
    let h = grade.linhas;
    let w = grade.colunas;

    // Mascara dentro do limite municipal em paralelo
    let mut dentro = vec![false; h * w];
    dentro.par_chunks_mut(w).enumerate().for_each(|(r, linha)| {
        let lat = grade.lats[r];
        for c in 0..w {
            let lon = grade.lons[c];
            if lon >= bbox.min().x && lon <= bbox.max().x && lat >= bbox.min().y && lat <= bbox.max().y {
                linha[c] = grade.classes[r * w + c] != 0 && limite.contains(&Point::new(lon, lat));
            }
        }
    });

    let mut mapa_cor: HashMap<u8, [u8; 3]> = HashMap::new();
    for cls in CLASSES_USO_SOLO {
        let rgb = hex_para_rgb(cls.cor);
        mapa_cor.insert(cls.codigo, [rgb[0] as u8, rgb[1] as u8, rgb[2] as u8]);
    }

    let mut rgba = vec![0u8; h * w * 4];
    let mut contagem_cod: HashMap<u8, usize> = HashMap::new();
    let mut total_px = 0usize;

    for i in 0..(h * w) {
        if dentro[i] {
            let cod = grade.classes[i];
            if let Some(&c) = mapa_cor.get(&cod) {
                rgba[i * 4] = c[0];
                rgba[i * 4 + 1] = c[1];
                rgba[i * 4 + 2] = c[2];
                rgba[i * 4 + 3] = 225;
                *contagem_cod.entry(cod).or_insert(0) += 1;
                total_px += 1;
            }
        }
    }

    let lat_media = grade.lats.iter().sum::<f64>() / (h.max(1) as f64);
    let dx_km = grade.passo_lon * KM_POR_GRAU_LAT * lat_media.to_radians().cos();
    let dy_km = grade.passo_lat * KM_POR_GRAU_LAT;
    let area_px_km2 = dx_km * dy_km;
    let denom_tot = (total_px.max(1)) as f64;

    let mut px_veg = 0usize;
    let mut px_agro = 0usize;
    let mut px_urb = 0usize;
    let mut px_agua = 0usize;

    let mut distribuicao = Vec::new();
    for cls in CLASSES_USO_SOLO {
        let cnt = contagem_cod.get(&cls.codigo).copied().unwrap_or(0);
        match cls.grupo {
            "vegetacao" => px_veg += cnt,
            "agro" => px_agro += cnt,
            "urbano" => px_urb += cnt,
            "agua" => px_agua += cnt,
            _ => {}
        }
        if cnt > 0 {
            distribuicao.push(json!({
                "codigo": cls.codigo,
                "chave": cls.chave,
                "nome": cls.nome,
                "cor": cls.cor,
                "grupo": cls.grupo,
                "fracao": arredondar(cnt as f64 / denom_tot, 4),
                "area_km2": arredondar((cnt as f64) * area_px_km2, 2),
            }));
        }
    }

    // Cruzamento Ambiental na Faixa Hidrica de 100 m (APP Preservada vs. Antropizada/Degradada!)
    let bbox_faixa = faixa_hidrica_wgs.bounding_rect();
    let (app_preservada, app_agro_urb, app_area_km2) = if let Some(bf) = bbox_faixa {
        let contagens_app: (usize, usize, usize) = (0..h)
            .into_par_iter()
            .map(|r| {
                let lat = grade.lats[r];
                if lat < bf.min().y || lat > bf.max().y {
                    return (0, 0, 0);
                }
                let mut tot = 0usize;
                let mut nat = 0usize;
                let mut ant = 0usize;
                for c in 0..w {
                    let lon = grade.lons[c];
                    if lon < bf.min().x || lon > bf.max().x {
                        continue;
                    }
                    let idx = r * w + c;
                    if dentro[idx] && faixa_hidrica_wgs.contains(&Point::new(lon, lat)) {
                        tot += 1;
                        if let Some(info) = info_classe(grade.classes[idx]) {
                            if matches!(info.grupo, "vegetacao" | "agua") {
                                nat += 1;
                            } else {
                                ant += 1;
                            }
                        }
                    }
                }
                (tot, nat, ant)
            })
            .reduce(|| (0, 0, 0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2));

        let tot = contagens_app.0.max(1) as f64;
        (
            arredondar(contagens_app.1 as f64 / tot, 4),
            arredondar(contagens_app.2 as f64 / tot, 4),
            arredondar((contagens_app.0 as f64) * area_px_km2, 2),
        )
    } else {
        (0.0, 0.0, 0.0)
    };

    // Estatistica zonal de Uso do Solo por Setor Censitario em paralelo
    let por_setor: Vec<UsoSoloSetor> = setores_geoms
        .par_iter()
        .map(|geom| {
            let Some(sb) = geom.bounding_rect() else {
                return UsoSoloSetor::default();
            };
            let mut tot = 0usize;
            let mut veg = 0usize;
            let mut agr = 0usize;
            let mut urb = 0usize;
            let mut por_cod: HashMap<u8, usize> = HashMap::new();

            for r in 0..h {
                let lat = grade.lats[r];
                if lat < sb.min().y || lat > sb.max().y {
                    continue;
                }
                for c in 0..w {
                    let lon = grade.lons[c];
                    if lon < sb.min().x || lon > sb.max().x {
                        continue;
                    }
                    let idx = r * w + c;
                    if dentro[idx] && geom.contains(&Point::new(lon, lat)) {
                        let cod = grade.classes[idx];
                        tot += 1;
                        *por_cod.entry(cod).or_insert(0) += 1;
                        if let Some(info) = info_classe(cod) {
                            match info.grupo {
                                "vegetacao" => veg += 1,
                                "agro" => agr += 1,
                                "urbano" => urb += 1,
                                _ => {}
                            }
                        }
                    }
                }
            }

            // Se setor for minusculo (menor que 1 celula da grade), amostra o centro do bbox
            if tot == 0 {
                let clon = (sb.min().x + sb.max().x) * 0.5;
                let clat = (sb.min().y + sb.max().y) * 0.5;
                let r = (((grade.lats[0] - clat) / grade.passo_lat).round() as isize)
                    .clamp(0, h as isize - 1) as usize;
                let c = (((clon - grade.lons[0]) / grade.passo_lon).round() as isize)
                    .clamp(0, w as isize - 1) as usize;
                let cod = grade.classes[r * w + c];
                if let Some(info) = info_classe(cod) {
                    return UsoSoloSetor {
                        pct_vegetacao: if info.grupo == "vegetacao" { 1.0 } else { 0.0 },
                        pct_agro: if info.grupo == "agro" { 1.0 } else { 0.0 },
                        pct_urbano: if info.grupo == "urbano" { 1.0 } else { 0.0 },
                        classe_dominante: info.nome.to_string(),
                    };
                }
                return UsoSoloSetor::default();
            }

            let d = tot as f64;
            let dom_cod = por_cod
                .into_iter()
                .max_by_key(|&(_, cnt)| cnt)
                .map(|(k, _)| k)
                .unwrap_or(50);
            let classe_dominante = info_classe(dom_cod)
                .map(|i| i.nome.to_string())
                .unwrap_or_else(|| "Misto".to_string());

            UsoSoloSetor {
                pct_vegetacao: arredondar((veg as f64 / d).clamp(0.0, 1.0), 4),
                pct_agro: arredondar((agr as f64 / d).clamp(0.0, 1.0), 4),
                pct_urbano: arredondar((urb as f64 / d).clamp(0.0, 1.0), 4),
                classe_dominante,
            }
        })
        .collect();

    let meia_lon = grade.passo_lon * 0.5;
    let meia_lat = grade.passo_lat * 0.5;
    let norte = grade.lats[0] + meia_lat;
    let oeste = grade.lons[0] - meia_lon;
    let sul = *grade.lats.last().unwrap() - meia_lat;
    let leste = *grade.lons.last().unwrap() + meia_lon;

    // Grade reduzida (~240 celulas) para mostrar a classe de uso do solo sob o cursor na barra de status!
    let passo_cur = ((h.max(w) as f64 / 240.0).ceil() as usize).max(1);
    let mut grade_cur = Vec::new();
    for r in (0..h).step_by(passo_cur) {
        let mut lin = Vec::new();
        for c in (0..w).step_by(passo_cur) {
            let idx = r * w + c;
            if dentro[idx] {
                lin.push(json!(grade.classes[idx]));
            } else {
                lin.push(Value::Null);
            }
        }
        grade_cur.push(Value::Array(lin));
    }

    let json_uso_solo = json!({
        "fonte": "ESA WorldCover 10 m (Sentinel-1/2)",
        "resolucao_m": 10,
        "limites": [[sul, oeste], [norte, leste]],
        "imagem": codificar_png_data_uri(&rgba, w, h)?,
        "classes": distribuicao,
        "resumo": {
            "pct_vegetacao": arredondar(px_veg as f64 / denom_tot, 4),
            "pct_agro": arredondar(px_agro as f64 / denom_tot, 4),
            "pct_urbano": arredondar(px_urb as f64 / denom_tot, 4),
            "pct_agua": arredondar(px_agua as f64 / denom_tot, 4),
            "area_vegetacao_km2": arredondar((px_veg as f64) * area_px_km2, 2),
            "area_agro_km2": arredondar((px_agro as f64) * area_px_km2, 2),
            "area_urbana_km2": arredondar((px_urb as f64) * area_px_km2, 2),
            "app_100m": {
                "area_km2": app_area_km2,
                "pct_preservada": app_preservada,
                "pct_antropizada": app_agro_urb,
            }
        },
        "grade": {
            "norte": norte,
            "oeste": oeste,
            "passo_lat": grade.passo_lat * passo_cur as f64,
            "passo_lon": grade.passo_lon * passo_cur as f64,
            "codigo": grade_cur,
        }
    });

    Ok(ResultadoUsoSolo2D {
        json_uso_solo,
        por_setor,
    })
}
