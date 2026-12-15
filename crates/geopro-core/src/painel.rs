//! Montagem dos dados completos do Painel Territorial 2D (compativel com interface/paginas/painel).

use crate::bundler::montar_pagina_arquivo;
use crate::config::{
    CaminhosProjeto, PrefeituraInfo, FAIXA_HIDRICA_M, LIMIAR_ATENDIDO, LIMIAR_INTERMEDIARIO,
    RAIO_COBERTURA_M,
};
use crate::fontes::{
    ler_limite, ler_linhas_recortadas, ler_pontos_equipamentos, ler_pontos_saude, ler_setores,
    PontoEquipamento,
};
use crate::geo_ops::{
    area_km2_utm, arredondar, calcular_cobertura_raio, calcular_faixa_ao_redor_linhas,
    classificar_cobertura, multilinestring_para_json, multipolygon_para_json, perimetro_km_utm,
    ponto_representativo, projetar_mls_utm, projetar_multipolygon_utm,
};
use crate::proj::lon_lat_para_utm;
use crate::terreno::montar_camadas_terreno_2d;
use crate::texto::texto_limpo;
use anyhow::Result;
use chrono::Local;
use geo::{Contains, MultiPolygon, Point};
use serde_json::{json, Value};
use std::collections::HashMap;

fn nome_ou_tipo(nome: &str, tipo: &str) -> String {
    let n = texto_limpo(nome);
    if n.is_empty() || n.to_lowercase().starts_with("sem nome") {
        let t = texto_limpo(tipo);
        format!("{} (sem nome no OSM)", if t.is_empty() { "Local" } else { &t })
    } else {
        n
    }
}

pub fn montar_dados_painel(caminhos: &CaminhosProjeto, slug: &str) -> Result<Value> {
    let arq = caminhos.arquivos_municipio(slug);
    let lim = ler_limite(&arq)?;
    let zona = lim.zona_utm;
    let limite_utm = projetar_multipolygon_utm(&lim.geometria, zona);
    let setores = ler_setores(&arq, zona)?;

    let hidrografia = ler_linhas_recortadas(&arq.hidrografia, &lim.geometria, zona)?;
    let vias = ler_linhas_recortadas(&arq.vias, &lim.geometria, zona)?;

    // Faixa indicativa de 100 m ao redor dos cursos d'agua
    let hidro_utm: Vec<_> = hidrografia
        .iter()
        .map(|h| projetar_mls_utm(&h.geometria, zona))
        .collect();
    let (faixa_mp, faixa_km2) =
        calcular_faixa_ao_redor_linhas(&hidro_utm, FAIXA_HIDRICA_M, &limite_utm, zona);

    // Junta todos os pontos (saude, equipamentos OSM, prefeitura) + spatial join com setores
    let mut brutos = Vec::new();
    brutos.extend(ler_pontos_saude(&arq)?);
    brutos.extend(ler_pontos_equipamentos(&arq)?);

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
    brutos.push(PontoEquipamento {
        cat: "prefeitura".to_string(),
        nome: pref.nome.clone(),
        tipo: "Sede do Poder Executivo".to_string(),
        endereco: pref.endereco.clone(),
        cnes: String::new(),
        lat: pref.lat,
        lon: pref.lon,
    });

    let mut contagem_cat: HashMap<String, usize> = HashMap::new();
    let mut pontos_json = Vec::with_capacity(brutos.len());
    let mut pts_saude_utm = Vec::new();
    let mut pts_edu_utm = Vec::new();

    for p in &brutos {
        let n = contagem_cat.entry(p.cat.clone()).or_insert(0);
        let id_pt = if p.cat == "prefeitura" {
            "pm".to_string()
        } else {
            let prefixo: String = p.cat.chars().take(3).collect();
            format!("{prefixo}{}", *n)
        };
        *n += 1;

        let pt_geo = Point::new(p.lon, p.lat);
        let setor_id = setores
            .iter()
            .find(|s| s.geometria.contains(&pt_geo))
            .map(|s| s.id.clone());

        if p.cat == "saude" {
            pts_saude_utm.push(lon_lat_para_utm(p.lon, p.lat, zona));
        } else if p.cat == "educacao" {
            pts_edu_utm.push(lon_lat_para_utm(p.lon, p.lat, zona));
        }

        pontos_json.push(json!({
            "id": id_pt,
            "cat": p.cat,
            "nome": nome_ou_tipo(&p.nome, &p.tipo),
            "tipo": texto_limpo(&p.tipo),
            "endereco": texto_limpo(&p.endereco),
            "cnes": texto_limpo(&p.cnes),
            "lat": arredondar(p.lat, 6),
            "lon": arredondar(p.lon, 6),
            "setor": setor_id,
        }));
    }

    // Cobertura por raio (1500 m) para Saude e Educacao
    let setores_utm: Vec<MultiPolygon<f64>> = setores
        .iter()
        .map(|s| projetar_multipolygon_utm(&s.geometria, zona))
        .collect();
    let pop_total: i64 = setores.iter().map(|s| s.populacao).sum();

    let (alc_saude_mp, frac_saude, area_saude_km2) =
        calcular_cobertura_raio(&setores_utm, &pts_saude_utm, &limite_utm, RAIO_COBERTURA_M, zona);
    let (alc_edu_mp, frac_edu, area_edu_km2) =
        calcular_cobertura_raio(&setores_utm, &pts_edu_utm, &limite_utm, RAIO_COBERTURA_M, zona);

    let resumo_alcance = |mp: &MultiPolygon<f64>, fracs: &[f64], area_k: f64| -> Value {
        let mut classes_cnt: HashMap<&str, usize> = HashMap::new();
        let mut pop_pond = 0.0;
        for (i, &f) in fracs.iter().enumerate() {
            let cls = classificar_cobertura(f);
            *classes_cnt.entry(cls).or_insert(0) += 1;
            pop_pond += (setores[i].populacao as f64) * f;
        }
        let features_area = if mp.0.is_empty() {
            vec![]
        } else {
            vec![json!({
                "type": "Feature",
                "properties": {},
                "geometry": multipolygon_para_json(mp, 6),
            })]
        };
        json!({
            "area": { "type": "FeatureCollection", "features": features_area },
            "area_km2": arredondar(area_k, 3),
            "populacao": arredondar(pop_pond / (pop_total.max(1) as f64), 4),
            "classes": classes_cnt,
        })
    };

    let alcance_saude_json = resumo_alcance(&alc_saude_mp, &frac_saude, area_saude_km2);
    let alcance_edu_json = resumo_alcance(&alc_edu_mp, &frac_edu, area_edu_km2);

    // Camadas raster de terreno + estatistica zonal
    let geoms_wgs: Vec<MultiPolygon<f64>> = setores.iter().map(|s| s.geometria.clone()).collect();
    let (terreno_json, zonal) = match montar_camadas_terreno_2d(caminhos, &lim.geometria, &geoms_wgs) {
        Ok(res) => (res.json_terreno, res.zonal_setores),
        Err(e) => {
            tracing::warn!("Camadas de terreno indisponiveis ({e}); prosseguindo sem DEM.");
            (Value::Null, vec![(None, None); setores.len()])
        }
    };

    // GeoJSON dos setores enriquecidos
    let features_setores: Vec<Value> = setores
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let cs = arredondar(frac_saude[i], 4);
            let ce = arredondar(frac_edu[i], 4);
            let (alt_m, decl_m) = zonal[i];
            json!({
                "type": "Feature",
                "properties": {
                    "id": s.id,
                    "situacao": s.situacao,
                    "area_km2": arredondar(s.area_km2, 4),
                    "populacao": s.populacao,
                    "domicilios": s.domicilios,
                    "densidade": arredondar(s.densidade, 4),
                    "hab_dom": arredondar(s.hab_dom, 4),
                    "distrito": s.distrito,
                    "cob_saude": cs,
                    "cob_educacao": ce,
                    "classe_saude": classificar_cobertura(cs),
                    "classe_educacao": classificar_cobertura(ce),
                    "alt_media": alt_m,
                    "decl_media": decl_m,
                },
                "geometry": multipolygon_para_json(&s.geometria, 6),
            })
        })
        .collect();

    let features_hidro: Vec<Value> = hidrografia
        .iter()
        .map(|h| {
            json!({
                "type": "Feature",
                "properties": {
                    "nome": h.nome,
                    "tipo": h.tipo,
                    "comprimento_km": arredondar(h.comprimento_km, 4),
                },
                "geometry": multilinestring_para_json(&h.geometria, 6),
            })
        })
        .collect();

    let features_vias: Vec<Value> = vias
        .iter()
        .map(|v| {
            json!({
                "type": "Feature",
                "properties": {
                    "nome": v.nome,
                    "ref": v.referencia,
                    "tipo": v.tipo,
                    "comprimento_km": arredondar(v.comprimento_km, 4),
                },
                "geometry": multilinestring_para_json(&v.geometria, 6),
            })
        })
        .collect();

    let faixa_features = if faixa_mp.0.is_empty() {
        vec![]
    } else {
        vec![json!({
            "type": "Feature",
            "properties": {},
            "geometry": multipolygon_para_json(&faixa_mp, 6),
        })]
    };

    let dom_total: i64 = setores.iter().map(|s| s.domicilios).sum();
    let urbanos: Vec<_> = setores.iter().filter(|s| s.situacao == "Urbana").collect();
    let pop_urbana: i64 = urbanos.iter().map(|s| s.populacao).sum();
    let hidro_km: f64 = hidrografia.iter().map(|h| h.comprimento_km).sum();
    let vias_km: f64 = vias.iter().map(|v| v.comprimento_km).sum();
    let (rep_lon, rep_lat) = ponto_representativo(&lim.geometria);

    Ok(json!({
        "gerado_em": Local::now().format("%Y-%m-%d").to_string(),
        "municipio": {
            "nome": lim.nome,
            "uf": lim.uf,
            "estado": lim.estado,
            "codigo": lim.codigo_ibge,
            "area_km2": arredondar(area_km2_utm(&limite_utm), 3),
            "perimetro_km": arredondar(perimetro_km_utm(&limite_utm), 3),
            "centro": [arredondar(rep_lat, 6), arredondar(rep_lon, 6)],
        },
        "resumo": {
            "populacao": pop_total,
            "domicilios": dom_total,
            "setores": setores.len(),
            "urbanos": urbanos.len(),
            "rurais": setores.len() - urbanos.len(),
            "pop_urbana": pop_urbana,
            "hidro_km": arredondar(hidro_km, 3),
            "vias_km": arredondar(vias_km, 3),
            "faixa_km2": arredondar(faixa_km2, 3),
        },
        "limite": {
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "properties": {},
                "geometry": multipolygon_para_json(&lim.geometria, 6),
            }],
        },
        "setores": { "type": "FeatureCollection", "features": features_setores },
        "pontos": pontos_json,
        "cobertura": {
            "saude": alcance_saude_json,
            "educacao": alcance_edu_json,
            "raio_m": RAIO_COBERTURA_M as i64,
            "limiares": {
                "atendido": LIMIAR_ATENDIDO,
                "intermediario": LIMIAR_INTERMEDIARIO,
            }
        },
        "terreno": terreno_json,
        "hidrografia": { "type": "FeatureCollection", "features": features_hidro },
        "vias": { "type": "FeatureCollection", "features": features_vias },
        "faixa_hidrica": { "type": "FeatureCollection", "features": faixa_features },
        "fontes": ["IBGE Censo 2022", "CNES/SES-GO", "© OpenStreetMap (ODbL)", "Copernicus GLO-30"],
    }))
}

pub fn gerar_painel_estatico(caminhos: &CaminhosProjeto, slug: &str) -> Result<()> {
    let arq = caminhos.arquivos_municipio(slug);
    let dados = montar_dados_painel(caminhos, slug)?;
    montar_pagina_arquivo(caminhos, "painel", &dados, &arq.painel_html, true)?;
    println!(
        "Populacao: {} | Setores: {}",
        dados["resumo"]["populacao"], dados["resumo"]["setores"]
    );
    println!("Painel criado em: {}", arq.painel_html.display());
    Ok(())
}
