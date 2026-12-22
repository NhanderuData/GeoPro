//! Leitura e atualizacao de fontes de dados (IBGE, CNES, OpenStreetMap) para qualquer municipio.

use crate::config::{
    remover_acentos, ArquivosMunicipio, PrefeituraInfo, OVERPASS_ENDPOINTS, URL_CNES_GOIAS,
    URL_IBGE_SETORES, USER_AGENT,
};
use crate::geo_ops::{
    area_km2_utm, comprimento_km_mls_utm, json_para_multilinestring, json_para_multipolygon,
    json_para_point, ponto_representativo, projetar_mls_utm, projetar_multipolygon_utm,
    recortar_mls_no_limite,
};
use crate::proj::ZonaUtm;
use crate::texto::{nome_proprio, texto_limpo};
use anyhow::{bail, Context, Result};
use geo::{BoundingRect, Contains, Coord, LineString, MultiLineString, MultiPolygon, Point};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct LimiteMunicipal {
    pub nome: String,
    pub uf: String,
    pub estado: String,
    pub codigo_ibge: String,
    pub geometria: MultiPolygon<f64>,
    pub zona_utm: ZonaUtm,
}

#[derive(Debug, Clone)]
pub struct SetorCensitario {
    pub id: String,
    pub situacao: String,
    pub distrito: String,
    pub area_km2: f64,
    pub populacao: i64,
    pub domicilios: i64,
    pub densidade: f64,
    pub hab_dom: f64,
    pub geometria: MultiPolygon<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PontoEquipamento {
    pub cat: String,
    pub nome: String,
    pub tipo: String,
    pub endereco: String,
    pub cnes: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone)]
pub struct FeicaoLinear {
    pub nome: Option<String>,
    pub referencia: Option<String>,
    pub tipo: Option<String>,
    /// Sentido de circulacao OSM: `1` (direto), `-1` (inverso), `0` (mao dupla)
    pub oneway: Option<i8>,
    pub comprimento_km: f64,
    pub geometria: MultiLineString<f64>,
}

fn str_prop(props: &Value, chave: &str) -> String {
    match props.get(chave) {
        Some(Value::String(s)) => texto_limpo(s),
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(f) = n.as_f64() {
                (f.round() as i64).to_string()
            } else {
                String::new()
            }
        }
        _ => String::new(),
    }
}

pub fn ler_limite(arq: &ArquivosMunicipio) -> Result<LimiteMunicipal> {
    let texto = fs::read_to_string(&arq.limite)
        .with_context(|| format!("Arquivo de limite nao encontrado: {}", arq.limite.display()))?;
    let fc: Value = serde_json::from_str(&texto)?;
    let features = fc
        .get("features")
        .and_then(Value::as_array)
        .context("GeoJSON de limite sem features")?;
    if features.is_empty() {
        bail!("GeoJSON de limite vazio");
    }

    let mut polys = Vec::new();
    for feat in features {
        if let Some(geom) = feat.get("geometry").and_then(json_para_multipolygon) {
            polys.extend(geom.0);
        }
    }
    let geometria = MultiPolygon(polys);
    let props = features[0].get("properties").unwrap_or(&Value::Null);
    let nome = {
        let n = str_prop(props, "name_muni");
        if n.is_empty() { arq.slug.clone() } else { n }
    };
    let uf = {
        let u = str_prop(props, "abbrev_state");
        if u.is_empty() { "GO".to_string() } else { u }
    };
    let estado = {
        let e = str_prop(props, "name_state");
        if e.is_empty() { "Goiás".to_string() } else { e }
    };
    let codigo_ibge = {
        let c = str_prop(props, "code_muni");
        if c.is_empty() { "5214507".to_string() } else { c }
    };

    let bbox = geometria.bounding_rect().context("Geometria de limite sem bbox")?;
    let cx = (bbox.min().x + bbox.max().x) * 0.5;
    let cy = (bbox.min().y + bbox.max().y) * 0.5;
    let zona_utm = ZonaUtm::detectar(cx, cy);

    Ok(LimiteMunicipal {
        nome,
        uf,
        estado,
        codigo_ibge,
        geometria,
        zona_utm,
    })
}

fn ler_mapa_populacao(arq: &ArquivosMunicipio) -> Result<HashMap<String, (i64, i64)>> {
    let caminho = if arq.populacao.exists() {
        &arq.populacao
    } else if arq.populacao_alt.exists() {
        &arq.populacao_alt
    } else {
        return Ok(HashMap::new());
    };

    let conteudo = fs::read_to_string(caminho)?;
    let primeira_linha = conteudo.lines().next().unwrap_or("");
    let delimitador = if primeira_linha.contains(';') { b';' } else { b',' };

    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(delimitador)
        .from_reader(conteudo.as_bytes());

    let headers = rdr.headers()?.clone();
    let idx_setor = headers.iter().position(|h| h == "CD_SETOR").unwrap_or(0);
    let idx_pop = headers.iter().position(|h| h == "populacao").unwrap_or(1);
    let idx_dom = headers.iter().position(|h| h == "domicilios").unwrap_or(2);

    let mut mapa = HashMap::new();
    for rec in rdr.records() {
        let r = rec?;
        let cd = r.get(idx_setor).unwrap_or("").trim().replace(".0", "");
        let pop: i64 = r.get(idx_pop).unwrap_or("0").trim().parse().unwrap_or(0);
        let dom: i64 = r.get(idx_dom).unwrap_or("0").trim().parse().unwrap_or(0);
        if !cd.is_empty() {
            mapa.insert(cd, (pop, dom));
        }
    }
    Ok(mapa)
}

pub fn ler_setores(arq: &ArquivosMunicipio, zona_utm: ZonaUtm) -> Result<Vec<SetorCensitario>> {
    let pop_map = ler_mapa_populacao(arq)?;
    let texto = fs::read_to_string(&arq.setores)
        .with_context(|| format!("GeoJSON de setores nao encontrado: {}", arq.setores.display()))?;
    let fc: Value = serde_json::from_str(&texto)?;
    let features = fc
        .get("features")
        .and_then(Value::as_array)
        .context("GeoJSON de setores sem features")?;

    let mut saida = Vec::with_capacity(features.len());
    for feat in features {
        let Some(geometria) = feat.get("geometry").and_then(json_para_multipolygon) else {
            continue;
        };
        let props = feat.get("properties").unwrap_or(&Value::Null);
        let id = str_prop(props, "code_tract");
        let situacao = {
            let s = str_prop(props, "situacao");
            if s.is_empty() { "Urbana".to_string() } else { s }
        };
        let distrito = str_prop(props, "name_district");

        let (populacao, domicilios) = pop_map.get(&id).copied().unwrap_or((0, 0));
        let utm = projetar_multipolygon_utm(&geometria, zona_utm);
        let area_km2 = area_km2_utm(&utm);
        let densidade = if area_km2 > 0.0 {
            populacao as f64 / area_km2
        } else {
            0.0
        };
        let hab_dom = if domicilios > 0 {
            populacao as f64 / domicilios as f64
        } else {
            0.0
        };

        saida.push(SetorCensitario {
            id,
            situacao,
            distrito,
            area_km2,
            populacao,
            domicilios,
            densidade,
            hab_dom,
            geometria,
        });
    }
    Ok(saida)
}

pub fn ler_prefeitura(arq: &ArquivosMunicipio, lim: &LimiteMunicipal) -> PrefeituraInfo {
    if arq.slug == "neropolis" {
        return PrefeituraInfo::default();
    }
    let arq_pref = arq.pasta.join(format!("prefeitura_{}.json", arq.slug));
    if arq_pref.exists() {
        if let Ok(txt) = fs::read_to_string(&arq_pref) {
            if let Ok(info) = serde_json::from_str::<PrefeituraInfo>(&txt) {
                return info;
            }
        }
    }
    let (cx, cy) = ponto_representativo(&lim.geometria);
    PrefeituraInfo {
        nome: format!("Prefeitura Municipal de {}", lim.nome),
        endereco: format!("Centro — {} ({})", lim.nome, lim.uf),
        lat: cy,
        lon: cx,
    }
}

pub fn ler_pontos_saude(arq: &ArquivosMunicipio) -> Result<Vec<PontoEquipamento>> {
    if !arq.saude.exists() {
        return Ok(Vec::new());
    }
    let fc: Value = serde_json::from_str(&fs::read_to_string(&arq.saude)?)?;
    let mut pts = Vec::new();
    if let Some(arr) = fc.get("features").and_then(Value::as_array) {
        for feat in arr {
            let Some(pt) = feat.get("geometry").and_then(json_para_point) else {
                continue;
            };
            let props = feat.get("properties").unwrap_or(&Value::Null);
            pts.push(PontoEquipamento {
                cat: "saude".to_string(),
                nome: nome_proprio(&str_prop(props, "nome")),
                tipo: nome_proprio(&str_prop(props, "tipo")),
                endereco: nome_proprio(&str_prop(props, "endereco")),
                cnes: str_prop(props, "cnes"),
                lat: pt.y(),
                lon: pt.x(),
            });
        }
    }
    Ok(pts)
}

pub fn ler_pontos_equipamentos(arq: &ArquivosMunicipio) -> Result<Vec<PontoEquipamento>> {
    if !arq.equipamentos.exists() {
        return Ok(Vec::new());
    }
    let fc: Value = serde_json::from_str(&fs::read_to_string(&arq.equipamentos)?)?;
    let mut pts = Vec::new();
    if let Some(arr) = fc.get("features").and_then(Value::as_array) {
        for feat in arr {
            let Some(pt) = feat.get("geometry").and_then(json_para_point) else {
                continue;
            };
            let props = feat.get("properties").unwrap_or(&Value::Null);
            let cat = str_prop(props, "cat");
            pts.push(PontoEquipamento {
                cat: if cat.is_empty() { "publicos".to_string() } else { cat },
                nome: str_prop(props, "nome"),
                tipo: str_prop(props, "tipo"),
                endereco: str_prop(props, "endereco"),
                cnes: str_prop(props, "cnes"),
                lat: pt.y(),
                lon: pt.x(),
            });
        }
    }
    Ok(pts)
}

pub fn ler_linhas_recortadas(
    caminho: &Path,
    limite: &MultiPolygon<f64>,
    zona_utm: ZonaUtm,
) -> Result<Vec<FeicaoLinear>> {
    if !caminho.exists() {
        return Ok(Vec::new());
    }
    let fc: Value = serde_json::from_str(&fs::read_to_string(caminho)?)?;
    let mut saida = Vec::new();
    if let Some(arr) = fc.get("features").and_then(Value::as_array) {
        for feat in arr {
            let Some(mls) = feat.get("geometry").and_then(json_para_multilinestring) else {
                continue;
            };
            let recortada = recortar_mls_no_limite(&mls, limite);
            if recortada.0.is_empty() {
                continue;
            }
            let utm = projetar_mls_utm(&recortada, zona_utm);
            let comp_km = comprimento_km_mls_utm(&utm);
            let props = feat.get("properties").unwrap_or(&Value::Null);
            let opt_str = |k: &str| {
                let s = str_prop(props, k);
                if s.is_empty() { None } else { Some(s) }
            };
            let oneway = match props.get("oneway") {
                Some(Value::Number(n)) => n.as_i64().map(|v| v.clamp(-1, 1) as i8),
                Some(Value::String(s)) => match s.trim().to_lowercase().as_str() {
                    "yes" | "true" | "1" => Some(1),
                    "-1" | "reverse" => Some(-1),
                    _ => Some(0),
                },
                _ => Some(0),
            };
            saida.push(FeicaoLinear {
                nome: opt_str("nome"),
                referencia: opt_str("ref"),
                tipo: opt_str("tipo"),
                oneway,
                comprimento_km: comp_km,
                geometria: recortada,
            });
        }
    }
    Ok(saida)
}

// ---------------------------------------------------------------------------
// Atualizacao remota via HTTP (CNES, Overpass OSM e IBGE)
// ---------------------------------------------------------------------------

fn cliente_http() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(120))
        .build()?)
}

pub fn atualizar_populacao_web(arq: &ArquivosMunicipio, codigo_ibge: &str) -> Result<()> {
    let cliente = cliente_http()?;
    let resp = cliente.get(URL_IBGE_SETORES).send()?.error_for_status()?;
    let bytes = resp.bytes()?;
    let cursor = std::io::Cursor::new(bytes);
    let mut zip = zip::ZipArchive::new(cursor)?;
    let mut csv_file = zip.by_index(0)?;
    let mut raw = Vec::new();
    csv_file.read_to_end(&mut raw)?;

    // Latin-1 -> UTF-8 lossless (cada byte 0..=255 mapeia p/ char Unicode equivalente)
    let texto_utf8: String = raw.into_iter().map(|b| b as char).collect();
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(b';')
        .from_reader(texto_utf8.as_bytes());
    let hdr = rdr.headers()?.clone();
    let i_setor = hdr.iter().position(|h| h == "CD_SETOR").context("Sem CD_SETOR")?;
    let i_mun = hdr.iter().position(|h| h == "CD_MUN").context("Sem CD_MUN")?;
    let i_v1 = hdr.iter().position(|h| h == "v0001").context("Sem v0001")?;
    let i_v2 = hdr.iter().position(|h| h == "v0002").context("Sem v0002")?;

    let mut linhas: Vec<(String, i64, i64)> = Vec::new();
    for rec in rdr.records() {
        let r = rec?;
        if r.get(i_mun).unwrap_or("").trim() == codigo_ibge {
            let setor = r.get(i_setor).unwrap_or("").trim().to_string();
            let pop = r.get(i_v1).unwrap_or("0").trim().parse::<i64>().unwrap_or(0);
            let dom = r.get(i_v2).unwrap_or("0").trim().parse::<i64>().unwrap_or(0);
            linhas.push((setor, pop, dom));
        }
    }
    linhas.sort_by(|a, b| a.0.cmp(&b.0));

    let mut saida = String::from("CD_SETOR;populacao;domicilios\n");
    for (s, p, d) in &linhas {
        saida.push_str(&format!("{s};{p};{d}\n"));
    }
    fs::create_dir_all(&arq.pasta)?;
    fs::write(&arq.populacao, saida)?;
    println!("Populacao salva: {} setores", linhas.len());
    Ok(())
}

pub fn atualizar_saude_web(arq: &ArquivosMunicipio, lim: &LimiteMunicipal) -> Result<()> {
    let cliente = cliente_http()?;
    let texto = cliente
        .get(URL_CNES_GOIAS)
        .send()?
        .error_for_status()?
        .text()?;
    let texto_sem_bom = texto.trim_start_matches('\u{feff}');

    let cod6 = &lim.codigo_ibge[..lim.codigo_ibge.len().min(6)];
    let nome_alvo = remover_acentos(&lim.nome).to_uppercase();

    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(b';')
        .flexible(true)
        .from_reader(texto_sem_bom.as_bytes());
    let hdr = rdr.headers()?.clone();
    let col = |n: &str| hdr.iter().position(|h| h == n);

    let i_cod = col("codigo_ibge");
    let i_mun = col("municipio");
    let i_lat = col("latitude").context("CNES sem latitude")?;
    let i_lon = col("longitude").context("CNES sem longitude")?;
    let i_nome = col("nome_fantasia");
    let i_tipo = col("tipo_estabelecimento");
    let i_log = col("logradouro");
    let i_num = col("numero");
    let i_bai = col("bairro");
    let i_cnes = col("cnes");

    let mut features = Vec::new();
    for rec in rdr.records() {
        let Ok(r) = rec else { continue };
        let ok_cod = i_cod.and_then(|i| r.get(i)).map(|v| v.trim() == cod6).unwrap_or(false);
        let ok_mun = i_mun
            .and_then(|i| r.get(i))
            .map(|v| remover_acentos(v).trim().to_uppercase() == nome_alvo)
            .unwrap_or(false);
        if !ok_cod && !ok_mun {
            continue;
        }
        let Ok(lat) = r.get(i_lat).unwrap_or("").replace(',', ".").parse::<f64>() else { continue };
        let Ok(lon) = r.get(i_lon).unwrap_or("").replace(',', ".").parse::<f64>() else { continue };
        if !lim.geometria.contains(&Point::new(lon, lat)) {
            continue;
        }
        let campo = |idx: Option<usize>| idx.and_then(|i| r.get(i)).unwrap_or("").trim().to_string();
        let partes_end: Vec<String> = [campo(i_log), campo(i_num), campo(i_bai)]
            .into_iter()
            .filter(|s| !s.is_empty() && s != "-")
            .collect();
        features.push(json!({
            "type": "Feature",
            "properties": {
                "nome": campo(i_nome),
                "tipo": campo(i_tipo),
                "endereco": partes_end.join(" "),
                "cnes": campo(i_cnes),
            },
            "geometry": { "type": "Point", "coordinates": [lon, lat] }
        }));
    }

    let fc = json!({ "type": "FeatureCollection", "features": features });
    fs::write(&arq.saude, serde_json::to_string(&fc)?)?;
    println!("Saude salva: {} estabelecimentos", fc["features"].as_array().unwrap().len());
    Ok(())
}

pub fn atualizar_osm_web(arq: &ArquivosMunicipio, lim: &LimiteMunicipal) -> Result<()> {
    let bbox = lim.geometria.bounding_rect().context("Sem bbox")?;
    let consulta = format!(
        "[out:json][timeout:120];(nwr[\"amenity\"~\"school|kindergarten|college|university\"]({0},{1},{2},{3});nwr[\"amenity\"~\"police|fire_station|townhall|community_centre\"]({0},{1},{2},{3});nwr[\"highway\"~\"motorway|trunk|primary|secondary|tertiary\"]({0},{1},{2},{3});nwr[\"waterway\"~\"river|stream|canal|drain\"]({0},{1},{2},{3});nwr[\"natural\"=\"spring\"]({0},{1},{2},{3});nwr[\"leisure\"~\"park|nature_reserve\"]({0},{1},{2},{3});nwr[\"boundary\"=\"protected_area\"]({0},{1},{2},{3}););out center geom tags;",
        bbox.min().y, bbox.min().x, bbox.max().y, bbox.max().x
    );

    let cliente = cliente_http()?;
    let mut payload: Option<Value> = None;
    for &url in OVERPASS_ENDPOINTS {
        if let Ok(resp) = cliente.post(url).form(&[("data", consulta.as_str())]).send() {
            if let Ok(val) = resp.json::<Value>() {
                if val.get("elements").is_some() {
                    payload = Some(val);
                    break;
                }
            }
        }
    }
    let val = payload.context("Todos os endpoints Overpass falharam")?;
    let elementos = val["elements"].as_array().context("OSM sem elements")?;

    let mut eq_feats = Vec::new();
    let mut hidro_feats = Vec::new();
    let mut vias_feats = Vec::new();

    for item in elementos {
        let tags = item.get("tags").unwrap_or(&Value::Null);
        let amenity = tags.get("amenity").and_then(Value::as_str).unwrap_or("");
        let natural = tags.get("natural").and_then(Value::as_str).unwrap_or("");
        let leisure = tags.get("leisure").and_then(Value::as_str).unwrap_or("");
        let boundary = tags.get("boundary").and_then(Value::as_str).unwrap_or("");

        let cat_tipo = if matches!(amenity, "school" | "kindergarten" | "college" | "university") {
            Some(("educacao", amenity))
        } else if matches!(amenity, "police" | "fire_station" | "townhall" | "community_centre") {
            Some(("publicos", amenity))
        } else if natural == "spring" {
            Some(("nascentes", "spring"))
        } else if matches!(leisure, "park" | "nature_reserve") || boundary == "protected_area" {
            Some(("parques", if !leisure.is_empty() { leisure } else { "protected_area" }))
        } else {
            None
        };

        if let Some((cat, tipo_raw)) = cat_tipo {
            let pt_opt = item
                .get("lat")
                .and_then(Value::as_f64)
                .zip(item.get("lon").and_then(Value::as_f64))
                .or_else(|| {
                    let c = item.get("center")?;
                    c.get("lat")?.as_f64().zip(c.get("lon")?.as_f64())
                });
            if let Some((lat, lon)) = pt_opt {
                if lim.geometria.contains(&Point::new(lon, lat)) {
                    let tipo_pt = traduzir_tipo_osm(tipo_raw);
                    let nome = tags
                        .get("name")
                        .or_else(|| tags.get("operator"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("{tipo_pt} sem nome"));
                    eq_feats.push(json!({
                        "type": "Feature",
                        "properties": { "cat": cat, "nome": nome, "tipo": tipo_pt, "endereco": "", "cnes": "" },
                        "geometry": { "type": "Point", "coordinates": [lon, lat] }
                    }));
                }
            }
        }

        for (chave, destino) in [("waterway", &mut hidro_feats), ("highway", &mut vias_feats)] {
            if let Some(tipo_l) = tags.get(chave).and_then(Value::as_str) {
                if let Some(geom_arr) = item.get("geometry").and_then(Value::as_array) {
                    let coords: Vec<Coord<f64>> = geom_arr
                        .iter()
                        .filter_map(|p| Some(Coord { x: p.get("lon")?.as_f64()?, y: p.get("lat")?.as_f64()? }))
                        .collect();
                    if coords.len() >= 2 {
                        let rec = recortar_mls_no_limite(&MultiLineString(vec![LineString(coords)]), &lim.geometria);
                        if !rec.0.is_empty() {
                            destino.push(json!({
                                "type": "Feature",
                                "properties": {
                                    "nome": tags.get("name").and_then(Value::as_str),
                                    "ref": tags.get("ref").and_then(Value::as_str),
                                    "tipo": tipo_l,
                                },
                                "geometry": crate::geo_ops::multilinestring_para_json(&rec, 6),
                            }));
                        }
                    }
                }
            }
        }
    }

    fs::write(&arq.equipamentos, serde_json::to_string(&json!({"type":"FeatureCollection","features":eq_feats}))?)?;
    fs::write(&arq.hidrografia, serde_json::to_string(&json!({"type":"FeatureCollection","features":hidro_feats}))?)?;
    fs::write(&arq.vias, serde_json::to_string(&json!({"type":"FeatureCollection","features":vias_feats}))?)?;
    println!("OSM salvo: {} equipamentos", eq_feats.len());
    Ok(())
}

fn traduzir_tipo_osm(t: &str) -> &'static str {
    match t {
        "school" => "Escola",
        "kindergarten" => "Educação infantil",
        "college" => "Faculdade / ensino técnico",
        "university" => "Universidade",
        "police" => "Polícia",
        "fire_station" => "Corpo de Bombeiros",
        "townhall" => "Paço municipal",
        "community_centre" => "Centro comunitário",
        "park" => "Parque",
        "nature_reserve" => "Reserva natural",
        "protected_area" => "Área protegida",
        "spring" => "Nascente",
        _ => "Local",
    }
}
