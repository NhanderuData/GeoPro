//! Montagem dos dados completos do Relevo 3D (compativel com interface/paginas/relevo).

use crate::bundler::montar_pagina_arquivo;
use crate::config::{
    CaminhosProjeto, PrefeituraInfo, CELULAS_3D_PADRAO, EQUIDISTANCIA_CURVAS_M, KM_POR_GRAU_LAT,
    RAMPA_HIPSOMETRICA,
};
use crate::dem::{filtro_gaussiano, recortar_dem};
use crate::fontes::ler_limite;
use crate::geo_ops::{
    area_km2_utm, arredondar, perimetro_km_utm, ponto_representativo, projetar_multipolygon_utm,
};
use crate::terreno::{gradientes_metros, mascara_poligono_paralela, percentil_ordenado};
use anyhow::{Context, Result};
use chrono::Local;
use geo::BoundingRect;
use serde_json::{json, Value};

pub fn montar_dados_relevo(caminhos: &CaminhosProjeto, slug: &str) -> Result<Value> {
    let arq = caminhos.arquivos_municipio(slug);
    let lim = ler_limite(&arq)?;
    let limite_utm = projetar_multipolygon_utm(&lim.geometria, lim.zona_utm);

    let bbox = lim.geometria.bounding_rect().context("Limite sem bbox")?;
    let bounds = (bbox.min().x, bbox.min().y, bbox.max().x, bbox.max().y);

    let recorte = recortar_dem(caminhos, bounds, CELULAS_3D_PADRAO, true, 1.5)?;
    let h = recorte.linhas;
    let w = recorte.colunas;
    let z_suave = filtro_gaussiano(&recorte.z, h, w, 0.7);
    let dentro = mascara_poligono_paralela(&lim.geometria, &recorte);

    let centro_lon = (bounds.0 + bounds.2) * 0.5;
    let centro_lat = (bounds.1 + bounds.3) * 0.5;
    let km_por_grau_lon = KM_POR_GRAU_LAT * centro_lat.to_radians().cos();

    let x_km: Vec<f64> = recorte
        .lons
        .iter()
        .map(|&lon| arredondar((lon - centro_lon) * km_por_grau_lon, 4))
        .collect();
    let y_km: Vec<f64> = recorte
        .lats
        .iter()
        .map(|&lat| arredondar((lat - centro_lat) * KM_POR_GRAU_LAT, 4))
        .collect();

    let dx_m = recorte.passo_lon * km_por_grau_lon * 1000.0;
    let dy_m = recorte.passo_lat * KM_POR_GRAU_LAT * 1000.0;
    let (gy, gx) = gradientes_metros(&z_suave, h, w, dy_m, dx_m);
    let decliv_deg: Vec<f64> = (0..(h * w))
        .map(|i| gx[i].hypot(gy[i]).atan().to_degrees())
        .collect();

    let mut valores = Vec::new();
    let mut decl_dentro = Vec::new();
    let mut i_max = 0usize;
    let mut i_min = 0usize;
    let mut v_max = f64::NEG_INFINITY;
    let mut v_min = f64::INFINITY;

    for i in 0..(h * w) {
        if dentro[i] {
            let v = z_suave[i];
            valores.push(v);
            decl_dentro.push(decliv_deg[i]);
            if v > v_max {
                v_max = v;
                i_max = i;
            }
            if v < v_min {
                v_min = v;
                i_min = i;
            }
        }
    }
    valores.sort_by(|a, b| a.total_cmp(b));
    decl_dentro.sort_by(|a, b| a.total_cmp(b));

    let n_val = valores.len().max(1) as f64;
    let media = valores.iter().sum::<f64>() / n_val;
    let mediana = percentil_ordenado(&valores, 50.0);
    let desvio = (valores.iter().map(|v| (v - media).powi(2)).sum::<f64>() / n_val).sqrt();
    let amplitude = (v_max - v_min).max(0.0);
    let cmin = percentil_ordenado(&valores, 2.0);
    let cmax = percentil_ordenado(&valores, 98.0);
    let decl_media = decl_dentro.iter().sum::<f64>() / (decl_dentro.len().max(1) as f64);
    let decl_p90 = percentil_ordenado(&decl_dentro, 90.0);

    // Histograma de 24 faixas
    let n_bins = 24usize;
    let passo_bin = (amplitude / n_bins as f64).max(1e-6);
    let bordas: Vec<f64> = (0..=n_bins)
        .map(|b| arredondar(v_min + (b as f64) * passo_bin, 1))
        .collect();
    let mut contagem = vec![0usize; n_bins];
    for &v in &valores {
        let mut b = ((v - v_min) / passo_bin).floor() as usize;
        if b >= n_bins {
            b = n_bins - 1;
        }
        contagem[b] += 1;
    }

    // Amostragem bilinear exata da altitude
    let amostrar_alt = |lon: f64, lat: f64| -> f64 {
        let fc = ((lon - recorte.lons[0]) / recorte.passo_lon).clamp(0.0, (w - 1) as f64);
        let fr = ((recorte.lats[0] - lat) / recorte.passo_lat).clamp(0.0, (h - 1) as f64);
        let c0 = fc.floor() as usize;
        let c1 = (c0 + 1).min(w - 1);
        let r0 = fr.floor() as usize;
        let r1 = (r0 + 1).min(h - 1);
        let tc = fc - c0 as f64;
        let tr = fr - r0 as f64;
        let z00 = z_suave[r0 * w + c0];
        let z01 = z_suave[r0 * w + c1];
        let z10 = z_suave[r1 * w + c0];
        let z11 = z_suave[r1 * w + c1];
        (z00 * (1.0 - tc) + z01 * tc) * (1.0 - tr) + (z10 * (1.0 - tc) + z11 * tc) * tr
    };

    // Contornos do limite sobre o terreno
    let mut contornos = Vec::new();
    for poly in &lim.geometria.0 {
        let mut bx = Vec::new();
        let mut by = Vec::new();
        let mut bz = Vec::new();
        for c in &poly.exterior().0 {
            bx.push(arredondar((c.x - centro_lon) * km_por_grau_lon, 4));
            by.push(arredondar((c.y - centro_lat) * KM_POR_GRAU_LAT, 4));
            bz.push(arredondar(amostrar_alt(c.x, c.y) + 7.0, 1));
        }
        contornos.push(json!({ "x": bx, "y": by, "z": bz }));
    }

    let pref = if slug == "neropolis" {
        PrefeituraInfo::default()
    } else {
        let (cx, cy) = ponto_representativo(&lim.geometria);
        PrefeituraInfo {
            nome: format!("Prefeitura Municipal de {}", lim.nome),
            endereco: "Sede Municipal".to_string(),
            lat: cy,
            lon: cx,
        }
    };
    let px = (pref.lon - centro_lon) * km_por_grau_lon;
    let py = (pref.lat - centro_lat) * KM_POR_GRAU_LAT;
    let pz = amostrar_alt(pref.lon, pref.lat);

    let ponto_idx = |idx: usize| -> Value {
        let r = idx / w;
        let c = idx % w;
        json!({
            "lat": arredondar(recorte.lats[r], 5),
            "lon": arredondar(recorte.lons[c], 5),
            "z": arredondar(z_suave[idx], 1),
        })
    };

    // Matrizes JSON com null fora do limite
    let mut mat_z = Vec::with_capacity(h);
    let mut mat_d = Vec::with_capacity(h);
    for r in 0..h {
        let mut lz = Vec::with_capacity(w);
        let mut ld = Vec::with_capacity(w);
        for c in 0..w {
            let idx = r * w + c;
            if dentro[idx] {
                lz.push(json!(arredondar(z_suave[idx], 1)));
                ld.push(json!(arredondar(decliv_deg[idx], 1)));
            } else {
                lz.push(Value::Null);
                ld.push(Value::Null);
            }
        }
        mat_z.push(Value::Array(lz));
        mat_d.push(Value::Array(ld));
    }

    let ext_x = (x_km.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
        - x_km.iter().cloned().fold(f64::INFINITY, f64::min))
    .max(0.1);
    let ext_y = (y_km.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
        - y_km.iter().cloned().fold(f64::INFINITY, f64::min))
    .max(0.1);

    let rampa_json: Vec<Value> = RAMPA_HIPSOMETRICA.iter().map(|(p, c)| json!([p, c])).collect();
    let lons_round: Vec<f64> = recorte.lons.iter().map(|&v| arredondar(v, 6)).collect();
    let lats_round: Vec<f64> = recorte.lats.iter().map(|&v| arredondar(v, 6)).collect();

    Ok(json!({
        "gerado_em": Local::now().format("%Y-%m-%d").to_string(),
        "municipio": {
            "nome": lim.nome,
            "uf": lim.uf,
            "estado": lim.estado,
            "area_km2": arredondar(area_km2_utm(&limite_utm), 2),
            "perimetro_km": arredondar(perimetro_km_utm(&limite_utm), 2),
        },
        "grade": {
            "x": x_km,
            "y": y_km,
            "lon": lons_round,
            "lat": lats_round,
            "z": mat_z,
            "declividade": mat_d,
            "resolucao_m": arredondar((dx_m + dy_m) * 0.5, 1),
        },
        "estatisticas": {
            "min": arredondar(v_min, 1),
            "max": arredondar(v_max, 1),
            "media": arredondar(media, 1),
            "mediana": arredondar(mediana, 1),
            "desvio": arredondar(desvio, 1),
            "amplitude": arredondar(amplitude, 1),
            "declividade_media": arredondar(decl_media, 2),
            "declividade_p90": arredondar(decl_p90, 2),
            "ponto_mais_alto": ponto_idx(i_max),
            "ponto_mais_baixo": ponto_idx(i_min),
        },
        "histograma": {
            "contagem": contagem,
            "bordas": bordas,
        },
        "cores": {
            "rampa": rampa_json,
            "cmin": arredondar(cmin, 1),
            "cmax": arredondar(cmax, 1),
        },
        "curvas": {
            "inicio": (v_min / EQUIDISTANCIA_CURVAS_M).floor() * EQUIDISTANCIA_CURVAS_M,
            "fim": (v_max / EQUIDISTANCIA_CURVAS_M).ceil() * EQUIDISTANCIA_CURVAS_M,
            "passo": EQUIDISTANCIA_CURVAS_M as i64,
        },
        "limite": contornos,
        "prefeitura": {
            "nome": pref.nome,
            "endereco": pref.endereco,
            "lat": pref.lat,
            "lon": pref.lon,
            "x": arredondar(px, 4),
            "y": arredondar(py, 4),
            "z": arredondar(pz, 1),
        },
        "proporcao": {
            "x": arredondar(ext_x / ext_y, 4),
            "y": 1.0,
            "z_real": arredondar((amplitude / 1000.0) / ext_y, 5),
        },
        "fontes": ["Copernicus GLO-30 © DLR/Airbus", "IBGE (limite municipal)"],
    }))
}

pub fn gerar_relevo_estatico(caminhos: &CaminhosProjeto, slug: &str) -> Result<()> {
    let arq = caminhos.arquivos_municipio(slug);
    let dados = montar_dados_relevo(caminhos, slug)?;
    montar_pagina_arquivo(caminhos, "relevo", &dados, &arq.relevo_html, true)?;
    println!(
        "Altitude: {} a {} m | declividade media {} graus",
        dados["estatisticas"]["min"],
        dados["estatisticas"]["max"],
        dados["estatisticas"]["declividade_media"]
    );
    println!("Relevo criado em: {}", arq.relevo_html.display());
    Ok(())
}
