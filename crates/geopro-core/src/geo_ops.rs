//! Operacoes geometricas vetoriais puras em Rust (projecao metrica, buffers, cobertura, recorte e GeoJSON).

use crate::config::{LIMIAR_ATENDIDO, LIMIAR_INTERMEDIARIO};
use crate::proj::{lon_lat_para_utm, utm_para_lon_lat, ZonaUtm};
use geo::{
    Area, BooleanOps, BoundingRect, Contains, Coord, EuclideanLength, LineString, MultiLineString,
    MultiPolygon, Point, Polygon, Simplify,
};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::f64::consts::PI;

pub fn arredondar(v: f64, casas: i32) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    let fator = 10f64.powi(casas);
    (v * fator).round() / fator
}

pub fn classificar_cobertura(fracao: f64) -> &'static str {
    if fracao >= LIMIAR_ATENDIDO {
        "atendido"
    } else if fracao >= LIMIAR_INTERMEDIARIO {
        "intermediario"
    } else {
        "critico"
    }
}

// ---------------------------------------------------------------------------
// Conversao GeoJSON <-> geo::Types
// ---------------------------------------------------------------------------

pub fn json_para_multipolygon(geom: &Value) -> Option<MultiPolygon<f64>> {
    let tipo = geom.get("type")?.as_str()?;
    let coords = geom.get("coordinates")?;
    match tipo {
        "Polygon" => Some(MultiPolygon(vec![coords_para_polygon(coords)?])),
        "MultiPolygon" => {
            let mut polys = Vec::new();
            for p in coords.as_array()? {
                if let Some(poly) = coords_para_polygon(p) {
                    polys.push(poly);
                }
            }
            if polys.is_empty() {
                None
            } else {
                Some(MultiPolygon(polys))
            }
        }
        _ => None,
    }
}

fn coords_para_polygon(aneis_val: &Value) -> Option<Polygon<f64>> {
    let aneis = aneis_val.as_array()?;
    if aneis.is_empty() {
        return None;
    }
    let exterior = coords_para_linestring(&aneis[0])?;
    let mut interiores = Vec::new();
    for anel in aneis.iter().skip(1) {
        if let Some(ls) = coords_para_linestring(anel) {
            interiores.push(ls);
        }
    }
    Some(Polygon::new(exterior, interiores))
}

fn coords_para_linestring(pts_val: &Value) -> Option<LineString<f64>> {
    let pts = pts_val.as_array()?;
    let mut coords = Vec::with_capacity(pts.len());
    for pt in pts {
        let arr = pt.as_array()?;
        if arr.len() >= 2 {
            coords.push(Coord {
                x: arr[0].as_f64()?,
                y: arr[1].as_f64()?,
            });
        }
    }
    if coords.len() < 2 {
        None
    } else {
        Some(LineString(coords))
    }
}

pub fn json_para_multilinestring(geom: &Value) -> Option<MultiLineString<f64>> {
    let tipo = geom.get("type")?.as_str()?;
    let coords = geom.get("coordinates")?;
    match tipo {
        "LineString" => Some(MultiLineString(vec![coords_para_linestring(coords)?])),
        "MultiLineString" => {
            let mut lines = Vec::new();
            for l in coords.as_array()? {
                if let Some(ls) = coords_para_linestring(l) {
                    lines.push(ls);
                }
            }
            if lines.is_empty() {
                None
            } else {
                Some(MultiLineString(lines))
            }
        }
        _ => None,
    }
}

pub fn json_para_point(geom: &Value) -> Option<Point<f64>> {
    if geom.get("type")?.as_str()? != "Point" {
        return None;
    }
    let arr = geom.get("coordinates")?.as_array()?;
    if arr.len() < 2 {
        return None;
    }
    Some(Point::new(arr[0].as_f64()?, arr[1].as_f64()?))
}

pub fn multipolygon_para_json(mp: &MultiPolygon<f64>, casas: i32) -> Value {
    if mp.0.len() == 1 {
        let p = &mp.0[0];
        json!({
            "type": "Polygon",
            "coordinates": polygon_coords_json(p, casas),
        })
    } else {
        let todos: Vec<Value> = mp.0.iter().map(|p| polygon_coords_json(p, casas)).collect();
        json!({
            "type": "MultiPolygon",
            "coordinates": todos,
        })
    }
}

fn polygon_coords_json(p: &Polygon<f64>, casas: i32) -> Value {
    let mut aneis = Vec::with_capacity(1 + p.interiors().len());
    aneis.push(linestring_coords_json(p.exterior(), casas));
    for int in p.interiors() {
        aneis.push(linestring_coords_json(int, casas));
    }
    Value::Array(aneis)
}

fn linestring_coords_json(ls: &LineString<f64>, casas: i32) -> Value {
    Value::Array(
        ls.0.iter()
            .map(|c| json!([arredondar(c.x, casas), arredondar(c.y, casas)]))
            .collect(),
    )
}

pub fn multilinestring_para_json(mls: &MultiLineString<f64>, casas: i32) -> Value {
    if mls.0.len() == 1 {
        json!({
            "type": "LineString",
            "coordinates": linestring_coords_json(&mls.0[0], casas),
        })
    } else {
        json!({
            "type": "MultiLineString",
            "coordinates": mls.0.iter().map(|ls| linestring_coords_json(ls, casas)).collect::<Vec<_>>(),
        })
    }
}

// ---------------------------------------------------------------------------
// Projecao de geometrias inteiras (WGS84 <-> UTM em metros)
// ---------------------------------------------------------------------------

pub fn projetar_multipolygon_utm(mp: &MultiPolygon<f64>, zona: ZonaUtm) -> MultiPolygon<f64> {
    MultiPolygon(
        mp.0.iter()
            .map(|poly| {
                let ext = projetar_ls_utm(poly.exterior(), zona);
                let ints = poly.interiors().iter().map(|i| projetar_ls_utm(i, zona)).collect();
                Polygon::new(ext, ints)
            })
            .collect(),
    )
}

pub fn projetar_multipolygon_wgs84(mp: &MultiPolygon<f64>, zona: ZonaUtm) -> MultiPolygon<f64> {
    MultiPolygon(
        mp.0.iter()
            .map(|poly| {
                let ext = projetar_ls_wgs84(poly.exterior(), zona);
                let ints = poly.interiors().iter().map(|i| projetar_ls_wgs84(i, zona)).collect();
                Polygon::new(ext, ints)
            })
            .collect(),
    )
}

fn projetar_ls_utm(ls: &LineString<f64>, zona: ZonaUtm) -> LineString<f64> {
    LineString(
        ls.0.iter()
            .map(|c| {
                let (x, y) = lon_lat_para_utm(c.x, c.y, zona);
                Coord { x, y }
            })
            .collect(),
    )
}

fn projetar_ls_wgs84(ls: &LineString<f64>, zona: ZonaUtm) -> LineString<f64> {
    LineString(
        ls.0.iter()
            .map(|c| {
                let (lon, lat) = utm_para_lon_lat(c.x, c.y, zona);
                Coord { x: lon, y: lat }
            })
            .collect(),
    )
}

pub fn projetar_mls_utm(mls: &MultiLineString<f64>, zona: ZonaUtm) -> MultiLineString<f64> {
    MultiLineString(mls.0.iter().map(|ls| projetar_ls_utm(ls, zona)).collect())
}

pub fn area_km2_utm(mp_utm: &MultiPolygon<f64>) -> f64 {
    mp_utm.unsigned_area() / 1_000_000.0
}

pub fn perimetro_km_utm(mp_utm: &MultiPolygon<f64>) -> f64 {
    mp_utm
        .0
        .iter()
        .map(|p| p.exterior().euclidean_length())
        .sum::<f64>()
        / 1000.0
}

pub fn comprimento_km_mls_utm(mls_utm: &MultiLineString<f64>) -> f64 {
    mls_utm.0.iter().map(|ls| ls.euclidean_length()).sum::<f64>() / 1000.0
}

// ---------------------------------------------------------------------------
// Recorte de linhas contra MultiPolygon (clipping segmentado rapido e seguro)
// ---------------------------------------------------------------------------

pub fn recortar_mls_no_limite(mls: &MultiLineString<f64>, limite: &MultiPolygon<f64>) -> MultiLineString<f64> {
    let bbox = match limite.bounding_rect() {
        Some(b) => b,
        None => return MultiLineString(vec![]),
    };
    let mut saida = Vec::new();
    for ls in &mls.0 {
        let mut atual: Vec<Coord<f64>> = Vec::new();
        for par in ls.0.windows(2) {
            let a = par[0];
            let b = par[1];
            let a_in = bbox.contains(&a) && limite.contains(&Point::new(a.x, a.y));
            let b_in = bbox.contains(&b) && limite.contains(&Point::new(b.x, b.y));
            if a_in && b_in {
                if atual.is_empty() {
                    atual.push(a);
                }
                atual.push(b);
            } else if a_in != b_in {
                // Bisseccao rapida na fronteira para corte preciso
                let mid = ponto_fronteira(a, b, a_in, limite);
                if a_in {
                    if atual.is_empty() {
                        atual.push(a);
                    }
                    atual.push(mid);
                    if atual.len() >= 2 {
                        saida.push(LineString(std::mem::take(&mut atual)));
                    }
                    atual.clear();
                } else {
                    atual.clear();
                    atual.push(mid);
                    atual.push(b);
                }
            } else if atual.len() >= 2 {
                saida.push(LineString(std::mem::take(&mut atual)));
            } else {
                atual.clear();
            }
        }
        if atual.len() >= 2 {
            saida.push(LineString(atual));
        }
    }
    MultiLineString(saida)
}

fn ponto_fronteira(mut dentro: Coord<f64>, mut fora: Coord<f64>, a_dentro: bool, limite: &MultiPolygon<f64>) -> Coord<f64> {
    if !a_dentro {
        std::mem::swap(&mut dentro, &mut fora);
    }
    for _ in 0..10 {
        let meio = Coord {
            x: (dentro.x + fora.x) * 0.5,
            y: (dentro.y + fora.y) * 0.5,
        };
        if limite.contains(&Point::new(meio.x, meio.y)) {
            dentro = meio;
        } else {
            fora = meio;
        }
    }
    dentro
}

// ---------------------------------------------------------------------------
// Buffers metricos em UTM (circulos de pontos e capsulas de segmentos)
// ---------------------------------------------------------------------------

pub fn circulo_utm(cx: f64, cy: f64, raio_m: f64, lados: usize) -> Polygon<f64> {
    let n = lados.max(12);
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..n {
        let ang = 2.0 * PI * (i as f64) / (n as f64);
        pts.push(Coord {
            x: cx + raio_m * ang.cos(),
            y: cy + raio_m * ang.sin(),
        });
    }
    pts.push(pts[0]);
    Polygon::new(LineString(pts), vec![])
}

fn capsula_segmento_utm(a: Coord<f64>, b: Coord<f64>, r: f64) -> Polygon<f64> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let comp = dx.hypot(dy);
    if comp < 1e-6 {
        return circulo_utm(a.x, a.y, r, 12);
    }
    let ux = dx / comp;
    let uy = dy / comp;
    let nx = -uy;
    let ny = ux;

    // Capsula com 6 pontos em cada semicirculo para uniao booleana estavel e rapida
    let mut pts = Vec::with_capacity(16);
    let passos = 5;
    for i in 0..=passos {
        let t = -PI / 2.0 + PI * (i as f64 / passos as f64);
        let ct = t.cos();
        let st = t.sin();
        pts.push(Coord {
            x: b.x + r * (ux * ct + nx * st),
            y: b.y + r * (uy * ct + ny * st),
        });
    }
    for i in 0..=passos {
        let t = PI / 2.0 + PI * (i as f64 / passos as f64);
        let ct = t.cos();
        let st = t.sin();
        pts.push(Coord {
            x: a.x + r * (ux * ct + nx * st),
            y: a.y + r * (uy * ct + ny * st),
        });
    }
    pts.push(pts[0]);
    Polygon::new(LineString(pts), vec![])
}

/// Une uma lista de poligonos em arvore (divide-and-conquer) para estabilidade e velocidade O(N log N).
pub fn uniao_poligonos(poligonos: Vec<Polygon<f64>>) -> MultiPolygon<f64> {
    if poligonos.is_empty() {
        return MultiPolygon(vec![]);
    }
    let mut camada: Vec<MultiPolygon<f64>> = poligonos.into_iter().map(|p| MultiPolygon(vec![p])).collect();
    while camada.len() > 1 {
        let mut proxima = Vec::with_capacity((camada.len() + 1) / 2);
        let mut iter = camada.into_iter();
        while let Some(a) = iter.next() {
            if let Some(b) = iter.next() {
                proxima.push(a.union(&b));
            } else {
                proxima.push(a);
            }
        }
        camada = proxima;
    }
    camada.into_iter().next().unwrap_or_else(|| MultiPolygon(vec![]))
}

/// Calcula cobertura por raio: devolve (alcance em WGS84 simplificado, fracao por setor, area_km2).
pub fn calcular_cobertura_raio(
    setores_utm: &[MultiPolygon<f64>],
    pontos_utm: &[(f64, f64)],
    limite_utm: &MultiPolygon<f64>,
    raio_m: f64,
    zona: ZonaUtm,
) -> (MultiPolygon<f64>, Vec<f64>, f64) {
    if pontos_utm.is_empty() {
        return (MultiPolygon(vec![]), vec![0.0; setores_utm.len()], 0.0);
    }

    let circulos: Vec<Polygon<f64>> = pontos_utm
        .iter()
        .map(|&(x, y)| circulo_utm(x, y, raio_m, 32))
        .collect();

    let alcance_bruto = uniao_poligonos(circulos);
    let alcance_utm = alcance_bruto.intersection(limite_utm);
    let area_alcance_km2 = area_km2_utm(&alcance_utm);

    let fracoes: Vec<f64> = setores_utm
        .par_iter()
        .map(|setor| {
            let area_total = setor.unsigned_area();
            if area_total <= 0.0 {
                return 0.0;
            }
            let inter = setor.intersection(&alcance_utm).unsigned_area();
            (inter / area_total).clamp(0.0, 1.0)
        })
        .collect();

    let alcance_wgs = projetar_multipolygon_wgs84(&alcance_utm, zona).simplify(&0.00002);
    (alcance_wgs, fracoes, area_alcance_km2)
}

/// Gera a faixa indicativa ao redor das linhas hidrograficas (ex.: 100 m) em UTM usando grade morfologica rapida + contorno ou uniao vetorial.
pub fn calcular_faixa_ao_redor_linhas(
    linhas_utm: &[MultiLineString<f64>],
    distancia_m: f64,
    limite_utm: &MultiPolygon<f64>,
    zona: ZonaUtm,
) -> (MultiPolygon<f64>, f64) {
    if linhas_utm.is_empty() || distancia_m <= 0.0 {
        return (MultiPolygon(vec![]), 0.0);
    }

    // Simplifica cada linha para passos de ~25m antes de gerar capsulas -> rapido e limpo!
    let mut capsulas = Vec::new();
    for mls in linhas_utm {
        for ls in &mls.0 {
            let simp = ls.simplify(&15.0);
            for seg in simp.0.windows(2) {
                capsulas.push(capsula_segmento_utm(seg[0], seg[1], distancia_m));
            }
        }
    }
    if capsulas.is_empty() {
        return (MultiPolygon(vec![]), 0.0);
    }

    // Une em blocos paralelos com Rayon
    let blocos: Vec<MultiPolygon<f64>> = capsulas
        .par_chunks(32)
        .map(|chunk| uniao_poligonos(chunk.to_vec()))
        .collect();

    let mut uniao = MultiPolygon(vec![]);
    for b in blocos {
        uniao = if uniao.0.is_empty() { b } else { uniao.union(&b) };
    }

    let faixa_utm = uniao.intersection(limite_utm);
    let area_km2 = area_km2_utm(&faixa_utm);
    let faixa_wgs = projetar_multipolygon_wgs84(&faixa_utm, zona).simplify(&0.00003);
    (faixa_wgs, area_km2)
}

pub fn ponto_representativo(mp: &MultiPolygon<f64>) -> (f64, f64) {
    if let Some(bbox) = mp.bounding_rect() {
        let cx = (bbox.min().x + bbox.max().x) * 0.5;
        let cy = (bbox.min().y + bbox.max().y) * 0.5;
        if mp.contains(&Point::new(cx, cy)) {
            return (cx, cy);
        }
        // Fallback: media dos vertices do maior poligono
        if let Some(maior) = mp.0.iter().max_by(|a, b| a.unsigned_area().total_cmp(&b.unsigned_area())) {
            let n = maior.exterior().0.len().max(1) as f64;
            let sx: f64 = maior.exterior().0.iter().map(|c| c.x).sum();
            let sy: f64 = maior.exterior().0.iter().map(|c| c.y).sum();
            return (sx / n, sy / n);
        }
    }
    (0.0, 0.0)
}
