//! Operacoes geometricas vetoriais puras em Rust (projecao metrica, buffers, cobertura, recorte e GeoJSON).

use crate::config::{LIMIAR_ATENDIDO, LIMIAR_INTERMEDIARIO};
use crate::proj::{lon_lat_para_utm, utm_para_lon_lat, ZonaUtm};
use geo::{
    Area, BoundingRect, Contains, Coord, EuclideanLength, LineString, MultiLineString,
    MultiPolygon, Point, Polygon, Simplify,
};
use rayon::prelude::*;
use serde_json::{json, Value};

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
// Buffers metricos e Cobertura 100% livres de panics (Campo de Distancia em Grade UTM
// + Rastreamento Topologico de Contornos Fechados, sem sweep-line BooleanOps!)
// ---------------------------------------------------------------------------

#[inline]
fn dist_ponto_segmento_sq(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let c1 = vx * wx + vy * wy;
    if c1 <= 0.0 {
        return wx * wx + wy * wy;
    }
    let c2 = vx * vx + vy * vy;
    if c2 <= c1 {
        let dx = px - bx;
        let dy = py - by;
        return dx * dx + dy * dy;
    }
    let t = c1 / c2;
    let proj_x = ax + t * vx;
    let proj_y = ay + t * vy;
    let dx = px - proj_x;
    let dy = py - proj_y;
    dx * dx + dy * dy
}

/// Extrai aneis fechados validos (exteriores e furos) de uma mascara booleana h x w em coordenadas UTM.
pub(crate) fn mascara_para_multipolygon_utm(
    masc: &[bool],
    h: usize,
    w: usize,
    min_x: f64,
    max_y: f64,
    passo_m: f64,
) -> MultiPolygon<f64> {
    use std::collections::HashMap;

    // Arestas direcionadas no sentido horario ao redor das celulas ativas (y cresce p/ baixo na grade)
    let mut adj: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    for r in 0..h {
        for c in 0..w {
            if !masc[r * w + c] {
                continue;
            }
            let x = c as i32;
            let y = r as i32;
            // Topo: (x, y) -> (x+1, y)
            if r == 0 || !masc[(r - 1) * w + c] {
                adj.entry((x, y)).or_default().push((x + 1, y));
            }
            // Direita: (x+1, y) -> (x+1, y+1)
            if c + 1 == w || !masc[r * w + c + 1] {
                adj.entry((x + 1, y)).or_default().push((x + 1, y + 1));
            }
            // Base: (x+1, y+1) -> (x, y+1)
            if r + 1 == h || !masc[(r + 1) * w + c] {
                adj.entry((x + 1, y + 1)).or_default().push((x, y + 1));
            }
            // Esquerda: (x, y+1) -> (x, y)
            if c == 0 || !masc[r * w + c - 1] {
                adj.entry((x, y + 1)).or_default().push((x, y));
            }
        }
    }

    if adj.is_empty() {
        return MultiPolygon(vec![]);
    }

    let mut exteriores: Vec<Polygon<f64>> = Vec::new();
    let mut furos: Vec<LineString<f64>> = Vec::new();

    // Extrai todos os ciclos fechados preferindo curva a direita nos vertices de sela
    let chaves: Vec<(i32, i32)> = adj.keys().copied().collect();
    for inicio in chaves {
        loop {
            let Some(primeiro_destino) = adj.get_mut(&inicio).and_then(|v| v.pop()) else {
                break;
            };
            let mut anel_grade = vec![inicio, primeiro_destino];
            let mut ant = inicio;
            let mut atual = primeiro_destino;

            while atual != inicio {
                let Some(opcoes) = adj.get_mut(&atual) else {
                    break;
                };
                if opcoes.is_empty() {
                    break;
                }
                let idx_escolhido = if opcoes.len() == 1 {
                    0
                } else {
                    // Direcao de chegada: (dx, dy); curva a direita em grade y-down = (-dy, dx)
                    let dx = atual.0 - ant.0;
                    let dy = atual.1 - ant.1;
                    let direita = (atual.0 - dy, atual.1 + dx);
                    opcoes.iter().position(|&p| p == direita).unwrap_or(0)
                };
                let prox = opcoes.swap_remove(idx_escolhido);
                anel_grade.push(prox);
                ant = atual;
                atual = prox;
            }

            if anel_grade.len() < 4 || anel_grade.first() != anel_grade.last() {
                continue;
            }

            // Suavizacao leve Chaikin (1 passagem nos cantos de grade) + conversao p/ UTM
            let n_v = anel_grade.len() - 1;
            let mut coords_utm = Vec::with_capacity(n_v * 2 + 1);
            for i in 0..n_v {
                let p0 = anel_grade[i];
                let p1 = anel_grade[(i + 1) % n_v];
                let x0 = min_x + (p0.0 as f64) * passo_m;
                let y0 = max_y - (p0.1 as f64) * passo_m;
                let x1 = min_x + (p1.0 as f64) * passo_m;
                let y1 = max_y - (p1.1 as f64) * passo_m;
                coords_utm.push(Coord {
                    x: 0.75 * x0 + 0.25 * x1,
                    y: 0.75 * y0 + 0.25 * y1,
                });
                coords_utm.push(Coord {
                    x: 0.25 * x0 + 0.75 * x1,
                    y: 0.25 * y0 + 0.75 * y1,
                });
            }
            if let Some(&prim) = coords_utm.first() {
                coords_utm.push(prim);
            }

            // Area com sinal na grade (sentido horario em y-down tem soma positiva -> anel exterior)
            let mut area2_grade: i64 = 0;
            for i in 0..n_v {
                let p0 = anel_grade[i];
                let p1 = anel_grade[i + 1];
                area2_grade += (p0.0 as i64) * (p1.1 as i64) - (p1.0 as i64) * (p0.1 as i64);
            }

            let ls = LineString(coords_utm);
            if area2_grade > 0 {
                exteriores.push(Polygon::new(ls, vec![]));
            } else if area2_grade < 0 {
                furos.push(ls);
            }
        }
    }

    // Associa cada furo ao menor poligono exterior que contem seu primeiro ponto
    for furo in furos {
        if let Some(c0) = furo.0.first() {
            let pt = Point::new(c0.x, c0.y);
            let mut melhor_idx: Option<(usize, f64)> = None;
            for (idx, poly) in exteriores.iter().enumerate() {
                if poly.contains(&pt) {
                    let a = poly.unsigned_area();
                    if melhor_idx.map(|(_, ma)| a < ma).unwrap_or(true) {
                        melhor_idx = Some((idx, a));
                    }
                }
            }
            if let Some((idx, _)) = melhor_idx {
                let (ext, mut ints) = exteriores[idx].clone().into_inner();
                ints.push(furo);
                exteriores[idx] = Polygon::new(ext, ints);
            }
        }
    }

    MultiPolygon(exteriores)
}

/// Calcula cobertura por raio 100% livre de panics: devolve (alcance em WGS84, fracao por setor, area_km2).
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
    let Some(bbox) = limite_utm.bounding_rect() else {
        return (MultiPolygon(vec![]), vec![0.0; setores_utm.len()], 0.0);
    };

    let larg_m = (bbox.max().x - bbox.min().x).max(100.0);
    let alt_m = (bbox.max().y - bbox.min().y).max(100.0);
    let passo_m = (larg_m.max(alt_m) / 340.0).clamp(25.0, 180.0);
    let w = ((larg_m / passo_m).ceil() as usize).max(4);
    let h = ((alt_m / passo_m).ceil() as usize).max(4);
    let min_x = bbox.min().x;
    let max_y = bbox.max().y;
    let r2 = raio_m * raio_m;

    let mut masc = vec![false; h * w];
    masc.par_chunks_mut(w).enumerate().for_each(|(r, linha)| {
        let py = max_y - (r as f64 + 0.5) * passo_m;
        for c in 0..w {
            let px = min_x + (c as f64 + 0.5) * passo_m;
            let coberto = pontos_utm.iter().any(|&(qx, qy)| {
                let dx = px - qx;
                let dy = py - qy;
                dx * dx + dy * dy <= r2
            });
            if coberto && limite_utm.contains(&Point::new(px, py)) {
                linha[c] = true;
            }
        }
    });

    let ativos = masc.iter().filter(|&&b| b).count();
    let area_alcance_km2 = (ativos as f64) * (passo_m * passo_m) / 1_000_000.0;
    let alcance_utm = mascara_para_multipolygon_utm(&masc, h, w, min_x, max_y, passo_m);
    let alcance_wgs = projetar_multipolygon_wgs84(&alcance_utm, zona).simplify(&0.00003);

    // Fracao coberta por setor censitario via amostragem adaptativa paralela (imune a geometrias invalidas!)
    let fracoes: Vec<f64> = setores_utm
        .par_iter()
        .map(|setor| {
            let Some(sb) = setor.bounding_rect() else { return 0.0 };
            let n_amostras = 14usize;
            let dx = (sb.max().x - sb.min().x) / (n_amostras as f64);
            let dy = (sb.max().y - sb.min().y) / (n_amostras as f64);
            let mut total_in = 0usize;
            let mut cob_in = 0usize;

            for iy in 0..n_amostras {
                let py = sb.min().y + (iy as f64 + 0.5) * dy;
                for ix in 0..n_amostras {
                    let px = sb.min().x + (ix as f64 + 0.5) * dx;
                    if setor.contains(&Point::new(px, py)) {
                        total_in += 1;
                        let ok = pontos_utm.iter().any(|&(qx, qy)| {
                            let ux = px - qx;
                            let uy = py - qy;
                            ux * ux + uy * uy <= r2
                        });
                        if ok {
                            cob_in += 1;
                        }
                    }
                }
            }

            if total_in == 0 {
                let (rx, ry) = ponto_representativo(setor);
                let ok = pontos_utm.iter().any(|&(qx, qy)| {
                    let ux = rx - qx;
                    let uy = ry - qy;
                    ux * ux + uy * uy <= r2
                });
                if ok { 1.0 } else { 0.0 }
            } else {
                (cob_in as f64 / total_in as f64).clamp(0.0, 1.0)
            }
        })
        .collect();

    (alcance_wgs, fracoes, area_alcance_km2)
}

/// Gera a faixa indicativa ao redor das linhas hidrograficas (ex.: 100 m) em grade UTM paralela, 100% sem panics!
pub fn calcular_faixa_ao_redor_linhas(
    linhas_utm: &[MultiLineString<f64>],
    distancia_m: f64,
    limite_utm: &MultiPolygon<f64>,
    zona: ZonaUtm,
) -> (MultiPolygon<f64>, f64) {
    if linhas_utm.is_empty() || distancia_m <= 0.0 {
        return (MultiPolygon(vec![]), 0.0);
    }
    let Some(bbox) = limite_utm.bounding_rect() else {
        return (MultiPolygon(vec![]), 0.0);
    };

    let larg_m = (bbox.max().x - bbox.min().x).max(100.0);
    let alt_m = (bbox.max().y - bbox.min().y).max(100.0);
    // Resolucao fina (~25-45m) para representar faixa de 100m com fidelidade e velocidade
    let passo_m = (larg_m.max(alt_m) / 480.0).clamp(20.0, 80.0);
    let w = ((larg_m / passo_m).ceil() as usize).max(4);
    let h = ((alt_m / passo_m).ceil() as usize).max(4);
    let min_x = bbox.min().x;
    let max_y = bbox.max().y;
    let r2 = (distancia_m + passo_m * 0.35).powi(2);

    // Carimba cada segmento apenas na sua janela local de celulas -> O(comprimento_rios / passo_m)!
    let mut masc_rios = vec![false; h * w];
    for mls in linhas_utm {
        for ls in &mls.0 {
            let simp = ls.simplify(&8.0);
            for seg in simp.0.windows(2) {
                let a = seg[0];
                let b = seg[1];
                let sx0 = a.x.min(b.x) - distancia_m - passo_m;
                let sx1 = a.x.max(b.x) + distancia_m + passo_m;
                let sy0 = a.y.min(b.y) - distancia_m - passo_m;
                let sy1 = a.y.max(b.y) + distancia_m + passo_m;

                let c0 = (((sx0 - min_x) / passo_m).floor() as isize).clamp(0, w as isize - 1) as usize;
                let c1 = (((sx1 - min_x) / passo_m).ceil() as isize).clamp(0, w as isize - 1) as usize;
                let r0 = (((max_y - sy1) / passo_m).floor() as isize).clamp(0, h as isize - 1) as usize;
                let r1 = (((max_y - sy0) / passo_m).ceil() as isize).clamp(0, h as isize - 1) as usize;

                for r in r0..=r1 {
                    let py = max_y - (r as f64 + 0.5) * passo_m;
                    for c in c0..=c1 {
                        if !masc_rios[r * w + c] {
                            let px = min_x + (c as f64 + 0.5) * passo_m;
                            if dist_ponto_segmento_sq(px, py, a.x, a.y, b.x, b.y) <= r2 {
                                masc_rios[r * w + c] = true;
                            }
                        }
                    }
                }
            }
        }
    }

    // Filtra em paralelo apenas celulas dentro do limite municipal
    masc_rios.par_chunks_mut(w).enumerate().for_each(|(r, linha)| {
        let py = max_y - (r as f64 + 0.5) * passo_m;
        for c in 0..w {
            if linha[c] {
                let px = min_x + (c as f64 + 0.5) * passo_m;
                if !limite_utm.contains(&Point::new(px, py)) {
                    linha[c] = false;
                }
            }
        }
    });

    let ativos = masc_rios.iter().filter(|&&b| b).count();
    if ativos == 0 {
        return (MultiPolygon(vec![]), 0.0);
    }

    // Area real calibrada sem vies do meio-pixel de borda
    let r2_exato = distancia_m * distancia_m;
    let area_km2 = (ativos as f64) * (passo_m * passo_m) * (r2_exato / r2) / 1_000_000.0;
    let faixa_utm = mascara_para_multipolygon_utm(&masc_rios, h, w, min_x, max_y, passo_m);
    let faixa_wgs = projetar_multipolygon_wgs84(&faixa_utm, zona).simplify(&0.00004);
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
