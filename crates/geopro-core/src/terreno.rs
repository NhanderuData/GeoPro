//! Camadas do terreno para o Painel 2D e Entrada: relevo sombreado (hillshade),
//! declividade EMBRAPA, codificacao PNG RGBA base64 e estatistica zonal paralela por setor.

use crate::config::{CLASSES_DECLIVIDADE, CaminhosProjeto, KM_POR_GRAU_LAT, RAMPA_HIPSOMETRICA};
use crate::dem::{filtro_gaussiano, recortar_dem, RecorteDem};
use crate::geo_ops::arredondar;
use anyhow::Result;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use geo::{BoundingRect, Contains, MultiPolygon, Point};
use rayon::prelude::*;
use serde_json::{json, Value};

pub fn hex_para_rgb(cor: &str) -> [f64; 3] {
    let h = cor.trim_start_matches('#');
    let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0) as f64;
    let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0) as f64;
    let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0) as f64;
    [r, g, b]
}

pub fn cor_rampa_hipsometrica(t: f64) -> [f64; 3] {
    let u = t.clamp(0.0, 1.0);
    for w in RAMPA_HIPSOMETRICA.windows(2) {
        let (p0, c0) = w[0];
        let (p1, c1) = w[1];
        if u <= p1 {
            let f = ((u - p0) / (p1 - p0).max(1e-9)).clamp(0.0, 1.0);
            let rgb0 = hex_para_rgb(c0);
            let rgb1 = hex_para_rgb(c1);
            return [
                rgb0[0] + (rgb1[0] - rgb0[0]) * f,
                rgb0[1] + (rgb1[1] - rgb0[1]) * f,
                rgb0[2] + (rgb1[2] - rgb0[2]) * f,
            ];
        }
    }
    hex_para_rgb(RAMPA_HIPSOMETRICA.last().unwrap().1)
}

pub fn codificar_png_data_uri(rgba: &[u8], largura: usize, altura: usize) -> Result<String> {
    let mut buf = Vec::with_capacity(largura * altura);
    {
        let mut encoder = png::Encoder::new(&mut buf, largura as u32, altura as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Default);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(rgba)?;
    }
    Ok(format!("data:image/png;base64,{}", BASE64.encode(&buf)))
}

/// Calcula gradiente central (g_lin, g_col) em metros sobre uma grade h x w.
pub fn gradientes_metros(z: &[f64], h: usize, w: usize, dy_m: f64, dx_m: f64) -> (Vec<f64>, Vec<f64>) {
    let mut g_lin = vec![0.0f64; h * w];
    let mut g_col = vec![0.0f64; h * w];

    g_lin.par_chunks_mut(w).enumerate().for_each(|(r, out_r)| {
        for c in 0..w {
            out_r[c] = if h == 1 {
                0.0
            } else if r == 0 {
                (z[w + c] - z[c]) / dy_m
            } else if r + 1 == h {
                (z[r * w + c] - z[(r - 1) * w + c]) / dy_m
            } else {
                (z[(r + 1) * w + c] - z[(r - 1) * w + c]) / (2.0 * dy_m)
            };
        }
    });

    g_col.par_chunks_mut(w).enumerate().for_each(|(r, out_r)| {
        let base = r * w;
        for c in 0..w {
            out_r[c] = if w == 1 {
                0.0
            } else if c == 0 {
                (z[base + 1] - z[base]) / dx_m
            } else if c + 1 == w {
                (z[base + c] - z[base + c - 1]) / dx_m
            } else {
                (z[base + c + 1] - z[base + c - 1]) / (2.0 * dx_m)
            };
        }
    });

    (g_lin, g_col)
}

pub fn sombreamento(
    z: &[f64],
    h: usize,
    w: usize,
    dx_m: f64,
    dy_m: f64,
    azimute_deg: f64,
    altura_deg: f64,
    exagero: f64,
) -> Vec<f64> {
    let z_ex: Vec<f64> = z.iter().map(|&v| v * exagero).collect();
    let (g_lin, g_col) = gradientes_metros(&z_ex, h, w, dy_m, dx_m);

    let az = azimute_deg.to_radians();
    let alt = altura_deg.to_radians();
    let lx = alt.cos() * az.sin();
    let ly = alt.cos() * az.cos();
    let lz = alt.sin();

    (0..(h * w))
        .into_par_iter()
        .map(|i| {
            let dzdx = g_col[i];
            let dzdy = -g_lin[i]; // linhas caminham de norte para sul
            let nx = -dzdx;
            let ny = -dzdy;
            let nz = 1.0;
            let norma = (nx * nx + ny * ny + nz * nz).sqrt();
            ((nx * lx + ny * ly + nz * lz) / norma).clamp(0.0, 1.0)
        })
        .collect()
}

pub fn percentil_ordenado(ordenado: &[f64], p: f64) -> f64 {
    if ordenado.is_empty() {
        return 0.0;
    }
    let pos = (p / 100.0) * ((ordenado.len() - 1) as f64);
    let i0 = pos.floor() as usize;
    let i1 = (i0 + 1).min(ordenado.len() - 1);
    let f = pos - i0 as f64;
    ordenado[i0] * (1.0 - f) + ordenado[i1] * f
}

pub fn mascara_poligono_paralela(limite: &MultiPolygon<f64>, recorte: &RecorteDem) -> Vec<bool> {
    let h = recorte.linhas;
    let w = recorte.colunas;
    let bbox = limite.bounding_rect();

    let mut dentro = vec![false; h * w];
    dentro.par_chunks_mut(w).enumerate().for_each(|(r, linha)| {
        let lat = recorte.lats[r];
        for c in 0..w {
            let lon = recorte.lons[c];
            if let Some(b) = bbox {
                if lon < b.min().x || lon > b.max().x || lat < b.min().y || lat > b.max().y {
                    continue;
                }
            }
            linha[c] = limite.contains(&Point::new(lon, lat));
        }
    });
    dentro
}

fn classe_declividade_idx(pct: f64) -> usize {
    for (i, cls) in CLASSES_DECLIVIDADE.iter().enumerate() {
        if let Some(ate) = cls.ate {
            if pct < ate {
                return i;
            }
        }
    }
    CLASSES_DECLIVIDADE.len() - 1
}

pub struct ResultadoTerreno2D {
    pub json_terreno: Value,
    pub zonal_setores: Vec<(Option<f64>, Option<f64>)>,
    pub dem_recorte: RecorteDem,
}

/// Monta todas as camadas raster e estatisticas zonais do terreno para o Painel 2D.
pub fn montar_camadas_terreno_2d(
    caminhos: &CaminhosProjeto,
    limite: &MultiPolygon<f64>,
    setores_geoms: &[MultiPolygon<f64>],
) -> Result<ResultadoTerreno2D> {
    let bbox = limite
        .bounding_rect()
        .expect("Limite municipal vazio ao calcular terreno");
    let bounds = (bbox.min().x, bbox.min().y, bbox.max().x, bbox.max().y);

    // Resolucao nativa (~30 m) com remocao de dossel
    let recorte = recortar_dem(caminhos, bounds, 100_000, true, 0.0)?;
    let h = recorte.linhas;
    let w = recorte.colunas;

    let z = filtro_gaussiano(&recorte.z, h, w, 2.0);
    let z_detalhe = filtro_gaussiano(&recorte.z, h, w, 1.0);
    let dentro = mascara_poligono_paralela(limite, &recorte);

    let lat_media = recorte.lats.iter().sum::<f64>() / (h.max(1) as f64);
    let dx_m = recorte.passo_lon * KM_POR_GRAU_LAT * lat_media.to_radians().cos() * 1000.0;
    let dy_m = recorte.passo_lat * KM_POR_GRAU_LAT * 1000.0;

    let (g_lin, g_col) = gradientes_metros(&z, h, w, dy_m, dx_m);
    let declividade: Vec<f64> = (0..(h * w))
        .into_par_iter()
        .map(|i| g_lin[i].hypot(g_col[i]) * 100.0)
        .collect();

    let mut valores_dentro: Vec<f64> = (0..(h * w))
        .filter(|&i| dentro[i])
        .map(|i| z[i])
        .collect();
    valores_dentro.sort_by(|a, b| a.total_cmp(b));

    let alt_min = *valores_dentro.first().unwrap_or(&0.0);
    let alt_max = *valores_dentro.last().unwrap_or(&0.0);
    let alt_media = valores_dentro.iter().sum::<f64>() / (valores_dentro.len().max(1) as f64);
    let cmin = percentil_ordenado(&valores_dentro, 2.0);
    let cmax = percentil_ordenado(&valores_dentro, 98.0);
    let denom_cor = (cmax - cmin).max(1.0);

    // Relevo sombreado RGBA
    let luz = sombreamento(&z_detalhe, h, w, dx_m, dy_m, 315.0, 45.0, 3.0);
    let mut hipsometria = vec![0u8; h * w * 4];
    hipsometria
        .par_chunks_mut(4)
        .enumerate()
        .for_each(|(i, px)| {
            if dentro[i] {
                let rgb = cor_rampa_hipsometrica((z[i] - cmin) / denom_cor);
                let fator_luz = 0.45 + 0.55 * luz[i];
                px[0] = (rgb[0] * fator_luz).clamp(0.0, 255.0) as u8;
                px[1] = (rgb[1] * fator_luz).clamp(0.0, 255.0) as u8;
                px[2] = (rgb[2] * fator_luz).clamp(0.0, 255.0) as u8;
                px[3] = 255;
            }
        });

    // Declividade classes EMBRAPA RGBA
    let paleta: Vec<[u8; 3]> = CLASSES_DECLIVIDADE
        .iter()
        .map(|c| {
            let rgb = hex_para_rgb(c.cor);
            [rgb[0] as u8, rgb[1] as u8, rgb[2] as u8]
        })
        .collect();

    let mut classes_px = vec![0usize; h * w];
    let mut decl_rgba = vec![0u8; h * w * 4];
    for i in 0..(h * w) {
        let cls = classe_declividade_idx(declividade[i]);
        classes_px[i] = cls;
        if dentro[i] {
            let c = paleta[cls];
            decl_rgba[i * 4] = c[0];
            decl_rgba[i * 4 + 1] = c[1];
            decl_rgba[i * 4 + 2] = c[2];
            decl_rgba[i * 4 + 3] = 255;
        }
    }

    let total_dentro = valores_dentro.len().max(1) as f64;
    let decl_media = (0..(h * w))
        .filter(|&i| dentro[i])
        .map(|i| declividade[i])
        .sum::<f64>()
        / total_dentro;

    let distribuicao: Vec<Value> = CLASSES_DECLIVIDADE
        .iter()
        .enumerate()
        .map(|(idx, cls)| {
            let cnt = (0..(h * w)).filter(|&i| dentro[i] && classes_px[i] == idx).count() as f64;
            json!({
                "ate": cls.ate,
                "nome": cls.nome,
                "cor": cls.cor,
                "fracao": arredondar(cnt / total_dentro, 4),
            })
        })
        .collect();

    // Estatistica zonal paralela por setor censitario (usando bounding box do setor p/ acelerar 50x!)
    let zonal_setores: Vec<(Option<f64>, Option<f64>)> = setores_geoms
        .par_iter()
        .map(|geom| {
            let sb = geom.bounding_rect()?;
            let mut soma_z = 0.0;
            let mut soma_d = 0.0;
            let mut n = 0usize;
            for r in 0..h {
                let lat = recorte.lats[r];
                if lat < sb.min().y || lat > sb.max().y {
                    continue;
                }
                for c in 0..w {
                    let lon = recorte.lons[c];
                    if lon < sb.min().x || lon > sb.max().x {
                        continue;
                    }
                    let idx = r * w + c;
                    if dentro[idx] && geom.contains(&Point::new(lon, lat)) {
                        soma_z += z[idx];
                        soma_d += declividade[idx];
                        n += 1;
                    }
                }
            }
            if n > 0 {
                Some((
                    Some(arredondar(soma_z / n as f64, 1)),
                    Some(arredondar(soma_d / n as f64, 2)),
                ))
            } else {
                Some((None, None))
            }
        })
        .map(|o| o.unwrap_or((None, None)))
        .collect();

    // Grade reduzida (~240 celulas) para leitura instantanea de altitude/declividade sob o cursor
    let passo = ((h.max(w) as f64 / 240.0).ceil() as usize).max(1);
    let mut grade_alt = Vec::new();
    let mut grade_decl = Vec::new();
    for r in (0..h).step_by(passo) {
        let mut la = Vec::new();
        let mut ld = Vec::new();
        for c in (0..w).step_by(passo) {
            let idx = r * w + c;
            if dentro[idx] {
                la.push(json!(z[idx].round() as i64));
                ld.push(json!(arredondar(declividade[idx], 1)));
            } else {
                la.push(Value::Null);
                ld.push(Value::Null);
            }
        }
        grade_alt.push(Value::Array(la));
        grade_decl.push(Value::Array(ld));
    }

    let meia_lon = recorte.passo_lon * 0.5;
    let meia_lat = recorte.passo_lat * 0.5;
    let norte = recorte.lats[0] + meia_lat;
    let oeste = recorte.lons[0] - meia_lon;
    let sul = *recorte.lats.last().unwrap() - meia_lat;
    let leste = *recorte.lons.last().unwrap() + meia_lon;

    let rampa_json: Vec<Value> = RAMPA_HIPSOMETRICA
        .iter()
        .map(|(p, c)| json!([p, c]))
        .collect();

    let json_terreno = json!({
        "limites": [[sul, oeste], [norte, leste]],
        "hipsometria": codificar_png_data_uri(&hipsometria, w, h)?,
        "declividade": codificar_png_data_uri(&decl_rgba, w, h)?,
        "grade": {
            "norte": norte,
            "oeste": oeste,
            "passo_lat": recorte.passo_lat * passo as f64,
            "passo_lon": recorte.passo_lon * passo as f64,
            "altitude": grade_alt,
            "declividade": grade_decl,
        },
        "estatisticas": {
            "alt_min": arredondar(alt_min, 1),
            "alt_max": arredondar(alt_max, 1),
            "alt_media": arredondar(alt_media, 1),
            "decl_media": arredondar(decl_media, 2),
            "cmin": arredondar(cmin, 1),
            "cmax": arredondar(cmax, 1),
            "resolucao_m": arredondar((dx_m + dy_m) * 0.5, 1),
        },
        "classes_declividade": distribuicao,
        "rampa": rampa_json,
    });

    Ok(ResultadoTerreno2D {
        json_terreno,
        zonal_setores,
        dem_recorte: recorte,
    })
}
