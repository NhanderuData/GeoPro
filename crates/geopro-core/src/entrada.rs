//! Tela de entrada do portal (login.html) com relevo sombreado e contorno SVG.

use crate::bundler::montar_pagina_arquivo;
use crate::config::{CaminhosProjeto, KM_POR_GRAU_LAT};
use crate::dem::recortar_dem;
use crate::fontes::{ler_limite, ler_setores};
use crate::geo_ops::{area_km2_utm, arredondar, projetar_multipolygon_utm};
use crate::terreno::{
    codificar_png_data_uri, cor_rampa_hipsometrica, mascara_poligono_paralela, percentil_ordenado,
    sombreamento,
};
use anyhow::{Context, Result};
use chrono::Local;
use geo::BoundingRect;
use serde_json::{json, Value};

const LARGURA_ARTE: usize = 520;

pub fn montar_dados_entrada(caminhos: &CaminhosProjeto, slug: &str) -> Result<Value> {
    let arq = caminhos.arquivos_municipio(slug);
    let lim = ler_limite(&arq)?;
    let limite_utm = projetar_multipolygon_utm(&lim.geometria, lim.zona_utm);
    let setores = ler_setores(&arq, lim.zona_utm)?;

    let bbox = lim.geometria.bounding_rect().context("Limite sem bbox")?;
    let bounds = (bbox.min().x, bbox.min().y, bbox.max().x, bbox.max().y);

    let recorte = recortar_dem(caminhos, bounds, LARGURA_ARTE, true, 1.2)?;
    let h = recorte.linhas;
    let w = recorte.colunas;
    let dentro = mascara_poligono_paralela(&lim.geometria, &recorte);

    let lat_media = recorte.lats.iter().sum::<f64>() / (h.max(1) as f64);
    let dx_m = recorte.passo_lon * KM_POR_GRAU_LAT * lat_media.to_radians().cos() * 1000.0;
    let dy_m = recorte.passo_lat * KM_POR_GRAU_LAT * 1000.0;

    let mut vals: Vec<f64> = (0..(h * w))
        .filter(|&i| dentro[i])
        .map(|i| recorte.z[i])
        .collect();
    vals.sort_by(|a, b| a.total_cmp(b));
    let alt_min = vals.first().copied().unwrap_or(0.0);
    let alt_max = vals.last().copied().unwrap_or(0.0);
    let cmin = percentil_ordenado(&vals, 2.0);
    let cmax = percentil_ordenado(&vals, 98.0);
    let denom = (cmax - cmin).max(1.0);

    let luz = sombreamento(&recorte.z, h, w, dx_m, dy_m, 315.0, 45.0, 4.0);
    let mut rgba = vec![0u8; h * w * 4];
    for i in 0..(h * w) {
        if dentro[i] {
            let rgb = cor_rampa_hipsometrica((recorte.z[i] - cmin) / denom);
            let f = 0.4 + 0.6 * luz[i];
            rgba[i * 4] = (rgb[0] * f).clamp(0.0, 255.0) as u8;
            rgba[i * 4 + 1] = (rgb[1] * f).clamp(0.0, 255.0) as u8;
            rgba[i * 4 + 2] = (rgb[2] * f).clamp(0.0, 255.0) as u8;
            rgba[i * 4 + 3] = 255;
        }
    }

    // Contorno SVG no sistema de pixels da imagem
    let oeste = recorte.lons[0] - recorte.passo_lon * 0.5;
    let norte = recorte.lats[0] + recorte.passo_lat * 0.5;
    let mut aneis = Vec::new();
    for poly in &lim.geometria.0 {
        let mut pts_svg = Vec::new();
        for c in &poly.exterior().0 {
            let px = (c.x - oeste) / recorte.passo_lon;
            let py = (norte - c.y) / recorte.passo_lat;
            pts_svg.push(format!("{px:.1} {py:.1}"));
        }
        if !pts_svg.is_empty() {
            aneis.push(format!("M{} Z", pts_svg.join(" L")));
        }
    }

    let pop_total: i64 = setores.iter().map(|s| s.populacao).sum();

    Ok(json!({
        "gerado_em": Local::now().format("%Y-%m-%d").to_string(),
        "municipio": { "nome": lim.nome, "uf": lim.uf },
        "numeros": {
            "populacao": pop_total,
            "setores": setores.len(),
            "area_km2": arredondar(area_km2_utm(&limite_utm), 1),
            "alt_min": alt_min.round() as i64,
            "alt_max": alt_max.round() as i64,
        },
        "arte": {
            "imagem": codificar_png_data_uri(&rgba, w, h)?,
            "largura": w,
            "altura": h,
            "contorno": aneis.join(" "),
        }
    }))
}

pub fn gerar_entrada_estatica(caminhos: &CaminhosProjeto, slug: &str) -> Result<()> {
    let arq = caminhos.arquivos_municipio(slug);
    let saida = if slug == "neropolis" {
        arq.entrada_html.clone()
    } else {
        arq.pasta.join(format!("entrada_{slug}.html"))
    };
    let dados = montar_dados_entrada(caminhos, slug)?;
    montar_pagina_arquivo(caminhos, "entrada", slug, &dados, &saida, true)?;
    println!("Entrada criada em: {}", saida.display());
    Ok(())
}
