//! Montagem dos dados completos do Painel Territorial 2D (compativel com interface/paginas/painel).
//! Inclui:
//! - Cobertura por Raio Linear (1,5 km) **e** Isocronas Reais pela Malha Viaria (15 min a pe com declividade Tobler
//!   e 10 min de ambulancia com hierarquia viaria + sentido de mao unica);
//! - Indicadores expandidos do Censo Demografico 2022 por setor (Piramide Etaria, Criancas 0–14, Idosos 60+,
//!   Agua de rede, Esgotamento adequado, Coleta de lixo e Indice de Saneamento);
//! - Uso e Cobertura do Solo por Satelite (ESA WorldCover 10 m) + preservacao de APP na faixa hidrica de 100 m.

use crate::alocacao::{sugerir_locais_otimos, DemandaSetorAlocacao};
use crate::bootstrap::garantir_rede_viaria_osm;
use crate::bundler::montar_pagina_arquivo;
use crate::censo::{garantir_indicadores_censo_2022, FAIXAS_PIRAMIDE};
use crate::config::{
    CaminhosProjeto, FAIXA_HIDRICA_M, LIMIAR_ATENDIDO, LIMIAR_INTERMEDIARIO, RAIO_COBERTURA_M,
};
use crate::fontes::{
    ler_limite, ler_linhas_recortadas, ler_pontos_equipamentos, ler_pontos_saude, ler_prefeitura,
    ler_setores, PontoEquipamento,
};
use crate::geo_ops::{
    area_km2_utm, arredondar, calcular_cobertura_raio, calcular_faixa_ao_redor_linhas,
    classificar_cobertura, multilinestring_para_json, multipolygon_para_json, perimetro_km_utm,
    ponto_representativo, projetar_mls_utm, projetar_multipolygon_utm,
};
use crate::isocronas::{ModoTransporte, RedeViaria};
use crate::proj::lon_lat_para_utm;
use crate::terreno::montar_camadas_terreno_2d;
use crate::texto::texto_limpo;
use crate::uso_solo::{montar_uso_solo_2d, UsoSoloSetor};
use anyhow::Result;
use chrono::Local;
use geo::{BoundingRect, Contains, MultiPolygon, Point};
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

    // Garante malha viaria completa (ruas residenciais, calcadas, vias secundarias e rodovias) p/ isocronas
    garantir_rede_viaria_osm(&arq, &lim.geometria);

    let hidrografia = ler_linhas_recortadas(&arq.hidrografia, &lim.geometria, zona)?;
    let vias = ler_linhas_recortadas(&arq.vias, &lim.geometria, zona)?;
    let malha_viaria = if arq.rede_viaria.exists() {
        let r = ler_linhas_recortadas(&arq.rede_viaria, &lim.geometria, zona)?;
        if r.is_empty() { vias.clone() } else { r }
    } else {
        vias.clone()
    };

    // Indicadores expandidos do Censo 2022 (demografia / piramide etaria + saneamento basico por setor)
    let cod_ibge_u32: u32 = lim.codigo_ibge.parse().unwrap_or(5214507);
    let censo_extra = garantir_indicadores_censo_2022(caminhos, &arq, cod_ibge_u32, false);

    // Faixa indicativa de 100 m ao redor dos cursos d'agua
    let hidro_utm: Vec<_> = hidrografia
        .iter()
        .map(|h| projetar_mls_utm(&h.geometria, zona))
        .collect();
    let (faixa_mp, faixa_km2) =
        calcular_faixa_ao_redor_linhas(&hidro_utm, FAIXA_HIDRICA_M, &limite_utm, zona);

    // Junta todos os pontos (saude, equipamentos OSM, prefeitura) + spatial join acelerado por bbox
    let mut brutos = Vec::new();
    brutos.extend(ler_pontos_saude(&arq)?);
    brutos.extend(ler_pontos_equipamentos(&arq)?);

    let pref = ler_prefeitura(&arq, &lim);
    brutos.push(PontoEquipamento {
        cat: "prefeitura".to_string(),
        nome: pref.nome.clone(),
        tipo: "Sede do Poder Executivo".to_string(),
        endereco: pref.endereco.clone(),
        cnes: String::new(),
        lat: pref.lat,
        lon: pref.lon,
    });

    let bboxes_setores: Vec<_> = setores.iter().map(|s| s.geometria.bounding_rect()).collect();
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
            .enumerate()
            .find(|(idx, s)| {
                bboxes_setores[*idx]
                    .map(|b| {
                        p.lon >= b.min().x
                            && p.lon <= b.max().x
                            && p.lat >= b.min().y
                            && p.lat <= b.max().y
                    })
                    .unwrap_or(false)
                    && s.geometria.contains(&pt_geo)
            })
            .map(|(_, s)| s.id.clone());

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

    // Camadas raster de terreno + estatistica zonal + DEM para ponderar declividade nas isocronas!
    let geoms_wgs: Vec<MultiPolygon<f64>> = setores.iter().map(|s| s.geometria.clone()).collect();
    let (terreno_json, zonal, dem_opt) = match montar_camadas_terreno_2d(caminhos, &lim.geometria, &geoms_wgs) {
        Ok(res) => (res.json_terreno, res.zonal_setores, Some(res.dem_recorte)),
        Err(e) => {
            tracing::warn!("Camadas de terreno indisponiveis ({e}); prosseguindo sem DEM.");
            (Value::Null, vec![(None, None); setores.len()], None)
        }
    };

    // Uso e cobertura do solo via satelite ESA WorldCover 10 m + diagnostico de APP na faixa hidrica!
    let (uso_solo_json, uso_por_setor) =
        match montar_uso_solo_2d(caminhos, &lim.geometria, &geoms_wgs, &faixa_mp) {
            Ok(res) => (res.json_uso_solo, res.por_setor),
            Err(e) => {
                tracing::warn!("Camada de uso do solo indisponivel ({e}); prosseguindo sem WorldCover.");
                (Value::Null, vec![UsoSoloSetor::default(); setores.len()])
            }
        };

    let setores_utm: Vec<MultiPolygon<f64>> = setores
        .iter()
        .map(|s| projetar_multipolygon_utm(&s.geometria, zona))
        .collect();
    let pop_total: i64 = setores.iter().map(|s| s.populacao).sum();

    // 1. Cobertura por Raio Linear (1500 m)
    let (alc_saude_mp, frac_saude, area_saude_km2) =
        calcular_cobertura_raio(&setores_utm, &pts_saude_utm, &limite_utm, RAIO_COBERTURA_M, zona);
    let (alc_edu_mp, frac_edu, area_edu_km2) =
        calcular_cobertura_raio(&setores_utm, &pts_edu_utm, &limite_utm, RAIO_COBERTURA_M, zona);

    // 2. Isocronas Reais pela Malha Viaria (15 min a pe com declividade Tobler + 10 min de ambulancia!)
    let rede = RedeViaria::construir(&malha_viaria, zona, dem_opt.as_ref());
    let (iso_pe_saude_mp, frac_pe_saude, area_pe_saude_km2, tempo_pe_saude) = rede.calcular_isocrona(
        &setores_utm,
        &pts_saude_utm,
        &limite_utm,
        ModoTransporte::Caminhada15Min,
        zona,
    );
    let (iso_pe_edu_mp, frac_pe_edu, area_pe_edu_km2, tempo_pe_edu) = rede.calcular_isocrona(
        &setores_utm,
        &pts_edu_utm,
        &limite_utm,
        ModoTransporte::Caminhada15Min,
        zona,
    );
    let (iso_amb_saude_mp, frac_amb_saude, area_amb_saude_km2, tempo_amb_saude) =
        rede.calcular_isocrona(
            &setores_utm,
            &pts_saude_utm,
            &limite_utm,
            ModoTransporte::Ambulancia10Min,
            zona,
        );
    // Tambem oferecemos modo motorizado 10 min para educacao (transporte escolar / carro 10 min) p/ paridade!
    let (iso_amb_edu_mp, frac_amb_edu, area_amb_edu_km2, tempo_amb_edu) = rede.calcular_isocrona(
        &setores_utm,
        &pts_edu_utm,
        &limite_utm,
        ModoTransporte::Ambulancia10Min,
        zona,
    );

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
            "populacao_abs": pop_pond.round() as i64,
            "classes": classes_cnt,
        })
    };

    let alcance_saude_raio = resumo_alcance(&alc_saude_mp, &frac_saude, area_saude_km2);
    let alcance_edu_raio = resumo_alcance(&alc_edu_mp, &frac_edu, area_edu_km2);
    let alcance_saude_pe = resumo_alcance(&iso_pe_saude_mp, &frac_pe_saude, area_pe_saude_km2);
    let alcance_edu_pe = resumo_alcance(&iso_pe_edu_mp, &frac_pe_edu, area_pe_edu_km2);
    let alcance_saude_amb = resumo_alcance(&iso_amb_saude_mp, &frac_amb_saude, area_amb_saude_km2);
    let alcance_edu_amb = resumo_alcance(&iso_amb_edu_mp, &frac_amb_edu, area_amb_edu_km2);

    // 3. Simulador "Onde Construir?": Alocacao Otima MCLP (Top 3 locais ideais p/ novas UBS e Escolas!)
    let demandas_mclp: Vec<DemandaSetorAlocacao> = setores
        .iter()
        .enumerate()
        .map(|(idx, s)| {
            let ind = censo_extra.setores.get(&s.id);
            DemandaSetorAlocacao {
                id: s.id.clone(),
                situacao: s.situacao.clone(),
                populacao: s.populacao,
                criancas_0_14: ind.map(|x| x.criancas_0_14).unwrap_or(0),
                idosos_60_mais: ind.map(|x| x.idosos_60_mais).unwrap_or(0),
                geom_utm: setores_utm[idx].clone(),
            }
        })
        .collect();

    let sugestoes_saude = sugerir_locais_otimos(
        "saude",
        3,
        &demandas_mclp,
        &pts_saude_utm,
        &frac_pe_saude,
        &rede,
        &limite_utm,
        zona,
    );
    let sugestoes_educacao = sugerir_locais_otimos(
        "educacao",
        3,
        &demandas_mclp,
        &pts_edu_utm,
        &frac_pe_edu,
        &rede,
        &limite_utm,
        zona,
    );
    let grafo_simulador = rede.exportar_grafo_compacto_wgs84(zona);

    // Totais municipais do Censo 2022 expandido (piramide etaria + saneamento)
    let mut tot_criancas = 0i64;
    let mut tot_jovens = 0i64;
    let mut tot_adultos = 0i64;
    let mut tot_idosos = 0i64;
    let mut tot_masc = 0i64;
    let mut tot_fem = 0i64;
    let mut pir_muni_masc = [0i64; 11];
    let mut pir_muni_fem = [0i64; 11];
    let mut tot_dom_san = 0i64;
    let mut tot_agua_rede = 0i64;
    let mut tot_esg_rede = 0i64;
    let mut tot_lixo_col = 0i64;
    let mut tot_banheiro = 0i64;

    // GeoJSON dos setores enriquecidos com todas as metricas!
    let mut features_setores: Vec<Value> = Vec::with_capacity(setores.len());
    for (i, s) in setores.iter().enumerate() {
        let cs_raio = arredondar(frac_saude[i], 4);
        let ce_raio = arredondar(frac_edu[i], 4);
        let cs_pe = arredondar(frac_pe_saude[i], 4);
        let ce_pe = arredondar(frac_pe_edu[i], 4);
        let cs_amb = arredondar(frac_amb_saude[i], 4);
        let ce_amb = arredondar(frac_amb_edu[i], 4);

        let (alt_m, decl_m) = zonal[i];
        let uso_s = &uso_por_setor[i];
        let ind = censo_extra.setores.get(&s.id).cloned().unwrap_or_default();
        let (rep_setor_lon, rep_setor_lat) = ponto_representativo(&s.geometria);

        tot_criancas += ind.criancas_0_14;
        tot_jovens += ind.jovens_15_29;
        tot_adultos += ind.adultos_30_59;
        tot_idosos += ind.idosos_60_mais;
        tot_masc += ind.masc;
        tot_fem += ind.fem;
        for k in 0..11 {
            pir_muni_masc[k] += ind.piramide_masc[k];
            pir_muni_fem[k] += ind.piramide_fem[k];
        }
        tot_dom_san += ind.dom_saneamento;
        tot_agua_rede += ind.dom_agua_rede;
        tot_esg_rede += ind.dom_esgoto_rede;
        tot_lixo_col += ind.dom_coleta_lixo;
        tot_banheiro += ind.dom_banheiro;

        features_setores.push(json!({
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
                "centro_lat": arredondar(rep_setor_lat, 5),
                "centro_lon": arredondar(rep_setor_lon, 5),
                // Cobertura por Raio (padrao retrocompativel + chaves explicitas por modo)
                "cob_saude": cs_raio,
                "cob_educacao": ce_raio,
                "classe_saude": classificar_cobertura(cs_raio),
                "classe_educacao": classificar_cobertura(ce_raio),
                "cob_saude_raio": cs_raio,
                "cob_educacao_raio": ce_raio,
                "classe_saude_raio": classificar_cobertura(cs_raio),
                "classe_educacao_raio": classificar_cobertura(ce_raio),
                // Isocronas 15 min a pe (Tobler + ruas OSM)
                "cob_saude_caminhada": cs_pe,
                "cob_educacao_caminhada": ce_pe,
                "classe_saude_caminhada": classificar_cobertura(cs_pe),
                "classe_educacao_caminhada": classificar_cobertura(ce_pe),
                "tempo_saude_pe_min": tempo_pe_saude[i],
                "tempo_edu_pe_min": tempo_pe_edu[i],
                // Isocronas 10 min ambulancia / veiculo
                "cob_saude_ambulancia": cs_amb,
                "cob_educacao_ambulancia": ce_amb,
                "classe_saude_ambulancia": classificar_cobertura(cs_amb),
                "classe_educacao_ambulancia": classificar_cobertura(ce_amb),
                "tempo_saude_amb_min": tempo_amb_saude[i],
                "tempo_edu_amb_min": tempo_amb_edu[i],
                // Relevo
                "alt_media": alt_m,
                "decl_media": decl_m,
                // Demografia e Piramide Etaria (Censo 2022)
                "criancas_0_14": ind.criancas_0_14,
                "jovens_15_29": ind.jovens_15_29,
                "adultos_30_59": ind.adultos_30_59,
                "idosos_60_mais": ind.idosos_60_mais,
                "pct_criancas": ind.pct_criancas,
                "pct_idosos": ind.pct_idosos,
                "indice_envelhecimento": ind.indice_envelhecimento,
                "piramide_masc": ind.piramide_masc,
                "piramide_fem": ind.piramide_fem,
                // Saneamento Basico (Censo 2022)
                "pct_agua_rede": ind.pct_agua_rede,
                "pct_esgoto_rede": ind.pct_esgoto_rede,
                "pct_coleta_lixo": ind.pct_coleta_lixo,
                "pct_banheiro": ind.pct_banheiro,
                "indice_saneamento": ind.indice_saneamento,
                // Uso e Cobertura do Solo (Satelite 10 m)
                "pct_vegetacao": uso_s.pct_vegetacao,
                "pct_agro": uso_s.pct_agro,
                "pct_urbano_sat": uso_s.pct_urbano,
                "uso_dominante": uso_s.classe_dominante,
            },
            "geometry": multipolygon_para_json(&s.geometria, 6),
        }));
    }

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

    let denom_pop_demo = ((tot_masc + tot_fem).max(pop_total).max(1)) as f64;
    let denom_dom_san = (tot_dom_san.max(1)) as f64;
    let pct_agua_muni = arredondar((tot_agua_rede as f64 / denom_dom_san).clamp(0.0, 1.0), 4);
    let pct_esg_muni = arredondar((tot_esg_rede as f64 / denom_dom_san).clamp(0.0, 1.0), 4);
    let pct_lixo_muni = arredondar((tot_lixo_col as f64 / denom_dom_san).clamp(0.0, 1.0), 4);
    let pct_banh_muni = arredondar((tot_banheiro as f64 / denom_dom_san).clamp(0.0, 1.0), 4);
    let ind_san_muni = arredondar((pct_agua_muni + pct_esg_muni + pct_lixo_muni) / 3.0, 4);

    // Pop de criancas fora da isocrona de 15 min a pe de escolas e idosos fora de 15 min a pe de UBS!
    let criancas_descobertas_pe: i64 = setores
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let c = censo_extra
                .setores
                .get(&s.id)
                .map(|x| x.criancas_0_14)
                .unwrap_or(0) as f64;
            (c * (1.0 - frac_pe_edu[i])).round() as i64
        })
        .sum();
    let idosos_descobertos_pe: i64 = setores
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let id = censo_extra
                .setores
                .get(&s.id)
                .map(|x| x.idosos_60_mais)
                .unwrap_or(0) as f64;
            (id * (1.0 - frac_pe_saude[i])).round() as i64
        })
        .sum();

    let mut fontes_lista = vec![
        "IBGE Censo 2022 (Demografia & Saneamento)",
        if lim.uf == "GO" {
            "CNES/SES-GO"
        } else {
            "OpenStreetMap (Saúde)"
        },
        "© OpenStreetMap (Malha Viária & Equipamentos)",
        "Copernicus GLO-30",
    ];
    if !uso_solo_json.is_null() {
        fontes_lista.push("ESA WorldCover 10 m (Sentinel-1/2)");
    }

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
            "malha_viaria_km": rede.km_mapeados,
            "faixa_km2": arredondar(faixa_km2, 3),
        },
        "censo": {
            "tem_demografia": censo_extra.tem_demografia,
            "tem_saneamento": censo_extra.tem_saneamento,
            "faixas_piramide": FAIXAS_PIRAMIDE,
            "piramide_masc": pir_muni_masc,
            "piramide_fem": pir_muni_fem,
            "criancas_0_14": tot_criancas,
            "jovens_15_29": tot_jovens,
            "adultos_30_59": tot_adultos,
            "idosos_60_mais": tot_idosos,
            "pct_criancas": arredondar((tot_criancas as f64 / denom_pop_demo).clamp(0.0, 1.0), 4),
            "pct_idosos": arredondar((tot_idosos as f64 / denom_pop_demo).clamp(0.0, 1.0), 4),
            "indice_envelhecimento": if tot_criancas > 0 {
                arredondar((tot_idosos as f64 / tot_criancas as f64) * 100.0, 1)
            } else {
                0.0
            },
            "criancas_fora_15min_escola": criancas_descobertas_pe,
            "idosos_fora_15min_saude": idosos_descobertos_pe,
            "saneamento": {
                "domicilios_avaliados": tot_dom_san,
                "pct_agua_rede": pct_agua_muni,
                "pct_esgoto_rede": pct_esg_muni,
                "pct_coleta_lixo": pct_lixo_muni,
                "pct_banheiro": pct_banh_muni,
                "indice_saneamento": ind_san_muni,
            }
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
            // Retrocompatibilidade direta + modos completos de isocrona
            "saude": alcance_saude_raio.clone(),
            "educacao": alcance_edu_raio.clone(),
            "raio_m": RAIO_COBERTURA_M as i64,
            "rede_viaria": {
                "km_mapeados": rede.km_mapeados,
                "nos": rede.total_nos,
                "segmentos": rede.total_segmentos,
            },
            "modos": {
                "raio": {
                    "rotulo": "Raio linear (1,5 km)",
                    "curto": "1,5 km linear",
                    "criterio": "Distância em linha reta (1,5 km)",
                    "saude": alcance_saude_raio,
                    "educacao": alcance_edu_raio,
                },
                "caminhada": {
                    "rotulo": "Caminhada pelas ruas (15 min)",
                    "curto": "15 min a pé",
                    "criterio": "Malha viária OSM + declividade Tobler (15 min a pé)",
                    "tempo_min": 15,
                    "saude": alcance_saude_pe,
                    "educacao": alcance_edu_pe,
                },
                "ambulancia": {
                    "rotulo": "Ambulância / Veículo (10 min)",
                    "curto": "10 min veículo",
                    "criterio": "Malha viária OSM por classe de via + mão única (10 min)",
                    "tempo_min": 10,
                    "saude": alcance_saude_amb,
                    "educacao": alcance_edu_amb,
                }
            },
            "limiares": {
                "atendido": LIMIAR_ATENDIDO,
                "intermediario": LIMIAR_INTERMEDIARIO,
            }
        },
        "terreno": terreno_json,
        "uso_solo": uso_solo_json,
        "simulador": {
            "sugestoes": {
                "saude": sugestoes_saude,
                "educacao": sugestoes_educacao,
            },
            "grafo": grafo_simulador,
        },
        "hidrografia": { "type": "FeatureCollection", "features": features_hidro },
        "vias": { "type": "FeatureCollection", "features": features_vias },
        "faixa_hidrica": { "type": "FeatureCollection", "features": faixa_features },
        "fontes": fontes_lista,
    }))
}

pub fn gerar_painel_estatico(caminhos: &CaminhosProjeto, slug: &str) -> Result<()> {
    let arq = caminhos.arquivos_municipio(slug);
    let dados = montar_dados_painel(caminhos, slug)?;
    montar_pagina_arquivo(caminhos, "painel", slug, &dados, &arq.painel_html, true)?;
    println!(
        "Populacao: {} | Setores: {} | Malha viaria: {} km",
        dados["resumo"]["populacao"],
        dados["resumo"]["setores"],
        dados["resumo"]["malha_viaria_km"]
    );
    println!("Painel criado em: {}", arq.painel_html.display());
    Ok(())
}
