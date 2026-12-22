//! Motor de Isocronas Reais pela Malha Viaria (OpenStreetMap + Declividade do Terreno Copernicus DEM).
//!
//! Modela dois perfis de deslocamento real:
//! - **Caminhada a pe (15 min / "Cidade de 15 minutos"):** usa a funcao de caminhada de Tobler
//!   (`v = 6 * exp(-3.5 * |dz/dx + 0.05|) km/h`) sobre a rede de ruas, calcadas e caminhos,
//!   penalizando subidas ingremes e respeitando barreiras fisicas (rios sem ponte, rodovias expressas).
//! - **Resposta de ambulancia / veiculo de emergencia (10 min):** velocidades operacionais por
//!   hierarquia viaria OSM (`motorway`/`trunk` -> `residential`/`track`) com respeito a mao unica (`oneway`)
//!   e leve atenuacao em rampas acentuadas.

use crate::dem::RecorteDem;
use crate::fontes::FeicaoLinear;
use crate::geo_ops::{
    arredondar, mascara_para_multipolygon_utm, ponto_representativo, projetar_mls_utm,
    projetar_multipolygon_wgs84,
};
use crate::proj::{utm_para_lon_lat, ZonaUtm};
use geo::{BoundingRect, Contains, MultiPolygon, Point, Simplify};
use rayon::prelude::*;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

/// Tempo limite padrao para "Cidade de 15 minutos" a pe (900 s).
pub const TEMPO_CAMINHADA_SEG: f64 = 15.0 * 60.0;
/// Tempo limite padrao para resposta de ambulancia / emergencia (600 s = 10 min).
pub const TEMPO_AMBULANCIA_SEG: f64 = 10.0 * 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoTransporte {
    Caminhada15Min,
    Ambulancia10Min,
}

impl ModoTransporte {
    pub fn limite_segundos(self) -> f64 {
        match self {
            Self::Caminhada15Min => TEMPO_CAMINHADA_SEG,
            Self::Ambulancia10Min => TEMPO_AMBULANCIA_SEG,
        }
    }

    /// Velocidade fora da via pavimentada (acesso final do portao ate a rua mais proxima) em m/s,
    /// e distancia maxima de caminhada fora da malha viaria mapeada (evita atravessar rios sem ponte!).
    fn parametros_acesso(self) -> (f64, f64) {
        match self {
            // ~3.6 km/h (1.0 m/s) em calcada interna/lote, ate 180 m da via mais proxima
            Self::Caminhada15Min => (1.0, 180.0),
            // ~3.6 km/h no desembarque/acesso local ate 220 m da via veicular
            Self::Ambulancia10Min => (1.1, 220.0),
        }
    }
}

#[derive(Debug, Clone)]
struct Aresta {
    destino: usize,
    custo_caminhada_s: Option<f64>,
    custo_ambulancia_s: Option<f64>,
}

#[derive(Debug, Clone)]
struct NoViario {
    x: f64,
    y: f64,
    alt_m: f64,
}

/// Grafo viario metrico (UTM) pre-indexado em grade espacial para consultas multi-origem instantaneas.
pub struct RedeViaria {
    nos: Vec<NoViario>,
    adj: Vec<Vec<Aresta>>,
    // Indice espacial de nos por celula de 200 m para snapping O(1)
    celulas_nos: HashMap<(i32, i32), Vec<usize>>,
    passo_indice_m: f64,
    pub km_mapeados: f64,
    pub total_nos: usize,
    pub total_segmentos: usize,
}

#[derive(Copy, Clone, PartialEq)]
struct EstadoDijkstra {
    custo: f64,
    no: usize,
}

impl Eq for EstadoDijkstra {}

impl Ord for EstadoDijkstra {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap invertendo a ordem natural
        other.custo.total_cmp(&self.custo)
    }
}

impl PartialOrd for EstadoDijkstra {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Amostra altitude bilinear no DEM (em metros) para uma coordenada WGS84 (lon, lat).
fn amostrar_altitude_dem(dem: Option<&RecorteDem>, lon: f64, lat: f64) -> f64 {
    let Some(rec) = dem else { return 0.0 };
    if rec.colunas == 0 || rec.linhas == 0 {
        return 0.0;
    }
    let w = rec.colunas;
    let h = rec.linhas;
    let fc = ((lon - rec.lons[0]) / rec.passo_lon).clamp(0.0, (w - 1) as f64);
    let fr = ((rec.lats[0] - lat) / rec.passo_lat).clamp(0.0, (h - 1) as f64);
    let c0 = fc.floor() as usize;
    let c1 = (c0 + 1).min(w - 1);
    let r0 = fr.floor() as usize;
    let r1 = (r0 + 1).min(h - 1);
    let tc = fc - c0 as f64;
    let tr = fr - r0 as f64;
    let z00 = rec.get(r0, c0);
    let z01 = rec.get(r0, c1);
    let z10 = rec.get(r1, c0);
    let z11 = rec.get(r1, c1);
    (z00 * (1.0 - tc) + z01 * tc) * (1.0 - tr) + (z10 * (1.0 - tc) + z11 * tc) * tr
}

/// Funcao de caminhada de Tobler (1993): velocidade em m/s dada a inclinacao `slope = dz / dist`.
/// No plano (`slope = 0`), ~5.04 km/h (1.40 m/s); ladeira acima reduz exponencialmente.
#[inline]
fn velocidade_tobler_ms(slope: f64, fator_via: f64) -> f64 {
    let s = slope.clamp(-0.45, 0.45);
    let v_kmh = 6.0 * (-3.5 * (s + 0.05).abs()).exp() * fator_via;
    (v_kmh / 3.6).clamp(0.25, 1.85)
}

/// Velocidade operacional de ambulancia em km/h segundo a classe viaria OSM + fator de rampa.
fn velocidade_ambulancia_ms(tipo_highway: &str, slope: f64) -> Option<f64> {
    let base_kmh = match tipo_highway {
        "motorway" => 85.0,
        "motorway_link" => 55.0,
        "trunk" => 72.0,
        "trunk_link" => 50.0,
        "primary" => 60.0,
        "primary_link" => 45.0,
        "secondary" => 50.0,
        "secondary_link" => 40.0,
        "tertiary" => 42.0,
        "tertiary_link" => 35.0,
        "unclassified" => 36.0,
        "residential" => 32.0,
        "living_street" => 20.0,
        "service" => 20.0,
        "track" => 22.0,
        // Calcadas exclusivas de pedestres nao permitem ambulancia
        "pedestrian" | "footway" | "path" | "steps" | "cycleway" => return None,
        _ => 30.0,
    };
    // Penalidade moderada em subidas fortes (>6%)
    let fator_rampa = if slope > 0.06 {
        (1.0 - (slope - 0.06) * 1.8).clamp(0.45, 1.0)
    } else if slope < -0.08 {
        // Descida muito ingreme exige frenagem
        (1.0 - (slope.abs() - 0.08) * 1.2).clamp(0.55, 1.0)
    } else {
        1.0
    };
    Some((base_kmh * fator_rampa / 3.6).max(2.0))
}

/// Fator de caminhabilidade a pe por tipo de via OSM (`None` se proibido a pedestres, ex.: motorway).
fn fator_caminhada_via(tipo_highway: &str) -> Option<f64> {
    match tipo_highway {
        "motorway" | "motorway_link" => None,
        "trunk" | "trunk_link" => Some(0.78), // acostamento / travessia mais lenta
        "track" | "path" => Some(0.85),
        "steps" => Some(0.65),
        "pedestrian" | "footway" | "living_street" | "residential" => Some(1.0),
        _ => Some(0.95),
    }
}

impl RedeViaria {
    /// Constroi o grafo topologico a partir das feicoes viarias OSM, fundindo vertices proximos
    /// (tolerancia de 2.5 m), subdividindo trechos longos a cada ~60 m (para capturar entradas ao longo
    /// de rodovias e avenidas) e integrando a altitude real do DEM Copernicus GLO-30.
    pub fn construir(vias: &[FeicaoLinear], zona: ZonaUtm, dem: Option<&RecorteDem>) -> Self {
        // Snap de vertices em grade de 2.5 m para soldar cruzamentos com micro-imprecisoes
        const SNAP_M: f64 = 2.5;
        const MAX_SEG_M: f64 = 65.0;

        let mut mapa_snap: HashMap<(i64, i64), usize> = HashMap::new();
        let mut nos: Vec<NoViario> = Vec::new();
        let mut adj: Vec<Vec<Aresta>> = Vec::new();
        let mut total_segmentos = 0usize;
        let mut metros_totais = 0.0f64;

        fn obter_ou_criar_no(
            x: f64,
            y: f64,
            zona: ZonaUtm,
            dem: Option<&RecorteDem>,
            mapa_snap: &mut HashMap<(i64, i64), usize>,
            nos: &mut Vec<NoViario>,
            adj: &mut Vec<Vec<Aresta>>,
        ) -> usize {
            let kx = (x / SNAP_M).round() as i64;
            let ky = (y / SNAP_M).round() as i64;
            if let Some(&id) = mapa_snap.get(&(kx, ky)) {
                return id;
            }
            let (lon, lat) = utm_para_lon_lat(x, y, zona);
            let alt_m = amostrar_altitude_dem(dem, lon, lat);
            let id = nos.len();
            nos.push(NoViario { x, y, alt_m });
            adj.push(Vec::new());
            mapa_snap.insert((kx, ky), id);
            id
        }

        for via in vias {
            let tipo = via.tipo.as_deref().unwrap_or("residential");
            let fator_pe = fator_caminhada_via(tipo);
            let mls_utm = projetar_mls_utm(&via.geometria, zona);
            // Mao unica afeta veiculos, mas nao pedestres na calcada
            let oneway = via.oneway.unwrap_or(0);

            for ls in &mls_utm.0 {
                for par in ls.0.windows(2) {
                    let ax = par[0].x;
                    let ay = par[0].y;
                    let bx = par[1].x;
                    let by = par[1].y;
                    let dist_total = (bx - ax).hypot(by - ay);
                    if dist_total < 0.5 {
                        continue;
                    }
                    metros_totais += dist_total;

                    // Subdivide segmentos longos em pedacos de ate ~65 m para acesso continuo
                    let partes = ((dist_total / MAX_SEG_M).ceil() as usize).max(1);
                    let dist_sub = dist_total / (partes as f64);
                    let mut u = obter_ou_criar_no(ax, ay, zona, dem, &mut mapa_snap, &mut nos, &mut adj);

                    for k in 1..=partes {
                        let t = (k as f64) / (partes as f64);
                        let px = ax + (bx - ax) * t;
                        let py = ay + (by - ay) * t;
                        let v = obter_ou_criar_no(px, py, zona, dem, &mut mapa_snap, &mut nos, &mut adj);
                        if u == v {
                            continue;
                        }

                        let dz_uv = nos[v].alt_m - nos[u].alt_m;
                        let slope_uv = dz_uv / dist_sub.max(1.0);
                        let slope_vu = -slope_uv;

                        let pe_uv = fator_pe.map(|f| dist_sub / velocidade_tobler_ms(slope_uv, f));
                        let pe_vu = fator_pe.map(|f| dist_sub / velocidade_tobler_ms(slope_vu, f));

                        let amb_uv = if oneway >= 0 {
                            velocidade_ambulancia_ms(tipo, slope_uv).map(|vel| dist_sub / vel)
                        } else {
                            None
                        };
                        let amb_vu = if oneway <= 0 {
                            velocidade_ambulancia_ms(tipo, slope_vu).map(|vel| dist_sub / vel)
                        } else {
                            None
                        };

                        if pe_uv.is_some() || amb_uv.is_some() {
                            adj[u].push(Aresta {
                                destino: v,
                                custo_caminhada_s: pe_uv,
                                custo_ambulancia_s: amb_uv,
                            });
                        }
                        if pe_vu.is_some() || amb_vu.is_some() {
                            adj[v].push(Aresta {
                                destino: u,
                                custo_caminhada_s: pe_vu,
                                custo_ambulancia_s: amb_vu,
                            });
                        }
                        total_segmentos += 1;
                        u = v;
                    }
                }
            }
        }

        // Constroi grade espacial de 200 m para busca rapida dos nos proximos a qualquer ponto
        let passo_indice_m = 200.0;
        let mut celulas_nos: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (idx, no) in nos.iter().enumerate() {
            let cx = (no.x / passo_indice_m).floor() as i32;
            let cy = (no.y / passo_indice_m).floor() as i32;
            celulas_nos.entry((cx, cy)).or_default().push(idx);
        }

        let total_nos = nos.len();
        Self {
            nos,
            adj,
            celulas_nos,
            passo_indice_m,
            km_mapeados: arredondar(metros_totais / 1000.0, 2),
            total_nos,
            total_segmentos,
        }
    }

    /// Coordenada UTM `(x, y)` de um no do grafo.
    #[inline]
    pub fn coordenada_no(&self, idx: usize) -> (f64, f64) {
        let n = &self.nos[idx];
        (n.x, n.y)
    }

    /// Coordenada UTM `(x, y)` do no viario mais proximo dentro de `raio_max_m`.
    pub fn ponto_viario_mais_proximo(&self, px: f64, py: f64, raio_max_m: f64) -> Option<(f64, f64)> {
        let (idx, _) = self.no_mais_proximo(px, py, raio_max_m)?;
        Some(self.coordenada_no(idx))
    }

    /// Exporta o grafo viario compacto para o navegador simular novas unidades com Dijkstra instantaneo em JS!
    /// Formato leve: `{ "nos": [[lon, lat], ...], "arestas": [[u, v, seg_pe, seg_amb], ...] }`.
    pub fn exportar_grafo_compacto_wgs84(&self, zona: ZonaUtm) -> serde_json::Value {
        use serde_json::json;
        // Se o grafo for gigantesco (> 25.000 nos em metropoles), mantem completo ate 25k
        let limite_nos = self.nos.len().min(25_000);
        let nos_json: Vec<serde_json::Value> = self.nos[..limite_nos]
            .iter()
            .map(|n| {
                let (lon, lat) = utm_para_lon_lat(n.x, n.y, zona);
                json!([arredondar(lon, 5), arredondar(lat, 5)])
            })
            .collect();

        let mut arestas_json = Vec::new();
        for (u, lista) in self.adj[..limite_nos].iter().enumerate() {
            for a in lista {
                if a.destino < limite_nos && u < a.destino {
                    let pe = a.custo_caminhada_s.map(|v| v.round() as i64).unwrap_or(-1);
                    let amb = a.custo_ambulancia_s.map(|v| v.round() as i64).unwrap_or(-1);
                    arestas_json.push(json!([u, a.destino, pe, amb]));
                }
            }
        }

        json!({
            "nos": nos_json,
            "arestas": arestas_json,
        })
    }

    /// Encontra o no viario mais proximo dentro de `raio_max_m`, retornando `(id_no, dist_m)`.
    fn no_mais_proximo(&self, px: f64, py: f64, raio_max_m: f64) -> Option<(usize, f64)> {
        if self.nos.is_empty() {
            return None;
        }
        let r_cel = ((raio_max_m / self.passo_indice_m).ceil() as i32).max(1);
        let cx = (px / self.passo_indice_m).floor() as i32;
        let cy = (py / self.passo_indice_m).floor() as i32;
        let r2_max = raio_max_m * raio_max_m;

        let mut melhor: Option<(usize, f64)> = None;
        for dy in -r_cel..=r_cel {
            for dx in -r_cel..=r_cel {
                if let Some(lista) = self.celulas_nos.get(&(cx + dx, cy + dy)) {
                    for &idx in lista {
                        let no = &self.nos[idx];
                        let d2 = (px - no.x).powi(2) + (py - no.y).powi(2);
                        if d2 <= r2_max && melhor.map(|(_, m)| d2 < m).unwrap_or(true) {
                            melhor = Some((idx, d2));
                        }
                    }
                }
            }
        }
        melhor.map(|(idx, d2)| (idx, d2.sqrt()))
    }

    /// Executa Dijkstra multi-origem a partir de todas as unidades (ex.: todas as UBS ou todas as Escolas),
    /// devolvendo o menor tempo (em segundos) para atingir cada no da malha viaria municipal.
    pub fn tempos_nos_multi_origem(&self, origens_utm: &[(f64, f64)], modo: ModoTransporte) -> Vec<f64> {
        let mut dist = vec![f64::INFINITY; self.nos.len()];
        if self.nos.is_empty() || origens_utm.is_empty() {
            return dist;
        }

        let limite_s = modo.limite_segundos();
        let (vel_acesso, _) = modo.parametros_acesso();
        let mut heap = BinaryHeap::new();

        // Conecta cada unidade de saude/educacao ao no viario mais proximo (ate 600 m; se rural mais longe, ate 1500 m)
        for &(ox, oy) in origens_utm {
            let snap = self
                .no_mais_proximo(ox, oy, 600.0)
                .or_else(|| self.no_mais_proximo(ox, oy, 1500.0));
            if let Some((no_ini, d_acesso)) = snap {
                let custo_ini = d_acesso / vel_acesso;
                if custo_ini < dist[no_ini] && custo_ini <= limite_s {
                    dist[no_ini] = custo_ini;
                    heap.push(EstadoDijkstra {
                        custo: custo_ini,
                        no: no_ini,
                    });
                }
            }
        }

        while let Some(EstadoDijkstra { custo, no }) = heap.pop() {
            if custo > dist[no] || custo > limite_s {
                continue;
            }
            for aresta in &self.adj[no] {
                let passo_s = match modo {
                    ModoTransporte::Caminhada15Min => aresta.custo_caminhada_s,
                    ModoTransporte::Ambulancia10Min => aresta.custo_ambulancia_s,
                };
                let Some(dt) = passo_s else { continue };
                let novo = custo + dt;
                if novo <= limite_s && novo < dist[aresta.destino] {
                    dist[aresta.destino] = novo;
                    heap.push(EstadoDijkstra {
                        custo: novo,
                        no: aresta.destino,
                    });
                }
            }
        }

        dist
    }

    /// Calcula a mancha isocrona organica sobre a malha viaria + fracao real atendida por setor censitario.
    /// Retorna `(poligono_isocrona_wgs84, fracoes_por_setor, area_km2, tempo_medio_min_por_setor)`.
    pub fn calcular_isocrona(
        &self,
        setores_utm: &[MultiPolygon<f64>],
        origens_utm: &[(f64, f64)],
        limite_utm: &MultiPolygon<f64>,
        modo: ModoTransporte,
        zona: ZonaUtm,
    ) -> (MultiPolygon<f64>, Vec<f64>, f64, Vec<Option<f64>>) {
        if origens_utm.is_empty() || self.nos.is_empty() {
            return (
                MultiPolygon(vec![]),
                vec![0.0; setores_utm.len()],
                0.0,
                vec![None; setores_utm.len()],
            );
        }
        let Some(bbox) = limite_utm.bounding_rect() else {
            return (
                MultiPolygon(vec![]),
                vec![0.0; setores_utm.len()],
                0.0,
                vec![None; setores_utm.len()],
            );
        };

        let tempos_nos = self.tempos_nos_multi_origem(origens_utm, modo);
        let limite_s = modo.limite_segundos();
        let (vel_acesso, max_offroad_m) = modo.parametros_acesso();

        // Indexa apenas os nos alcancados dentro do tempo limite em celulas para consulta O(1) na grade
        let passo_busca = max_offroad_m.max(120.0);
        let mut grade_ativos: HashMap<(i32, i32), Vec<(f64, f64, f64)>> = HashMap::new();
        for (i, &t) in tempos_nos.iter().enumerate() {
            if t <= limite_s {
                let no = &self.nos[i];
                let gx = (no.x / passo_busca).floor() as i32;
                let gy = (no.y / passo_busca).floor() as i32;
                grade_ativos.entry((gx, gy)).or_default().push((no.x, no.y, t));
            }
        }

        // Tambem permite alcance imediato no entorno direto da unidade (ex.: patio/quadra da propria UBS/Escola, ate 140 m)
        let r_direto_m = 140.0;

        let tempo_em_ponto = |px: f64, py: f64| -> Option<f64> {
            let mut melhor_s = f64::INFINITY;

            // 1. Caminhada direta no quarteirao da propria unidade (sem atravessar longas distancias)
            for &(ox, oy) in origens_utm {
                let d = (px - ox).hypot(py - oy);
                if d <= r_direto_m {
                    let t = d / vel_acesso;
                    if t < melhor_s {
                        melhor_s = t;
                    }
                }
            }

            // 2. Via malha viaria + caminhada local ate o lote (max_offroad_m)
            let gx = (px / passo_busca).floor() as i32;
            let gy = (py / passo_busca).floor() as i32;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(lista) = grade_ativos.get(&(gx + dx, gy + dy)) {
                        for &(nx, ny, t_no) in lista {
                            let d_off = (px - nx).hypot(py - ny);
                            if d_off <= max_offroad_m {
                                let t_total = t_no + d_off / vel_acesso;
                                if t_total < melhor_s {
                                    melhor_s = t_total;
                                }
                            }
                        }
                    }
                }
            }

            if melhor_s.is_finite() {
                Some(melhor_s)
            } else {
                None
            }
        };

        // Grade fina sobre o municipio para extrair a mancha organica seguindo as ruas reais
        let larg_m = (bbox.max().x - bbox.min().x).max(100.0);
        let alt_m = (bbox.max().y - bbox.min().y).max(100.0);
        let passo_m = (larg_m.max(alt_m) / 380.0).clamp(22.0, 140.0);
        let w = ((larg_m / passo_m).ceil() as usize).max(4);
        let h = ((alt_m / passo_m).ceil() as usize).max(4);
        let min_x = bbox.min().x;
        let max_y = bbox.max().y;

        let mut masc = vec![false; h * w];
        masc.par_chunks_mut(w).enumerate().for_each(|(r, linha)| {
            let py = max_y - (r as f64 + 0.5) * passo_m;
            for c in 0..w {
                let px = min_x + (c as f64 + 0.5) * passo_m;
                if let Some(t_s) = tempo_em_ponto(px, py) {
                    if t_s <= limite_s && limite_utm.contains(&Point::new(px, py)) {
                        linha[c] = true;
                    }
                }
            }
        });

        let ativos = masc.iter().filter(|&&b| b).count();
        let area_km2 = (ativos as f64) * (passo_m * passo_m) / 1_000_000.0;
        let poligono_utm = mascara_para_multipolygon_utm(&masc, h, w, min_x, max_y, passo_m);
        let poligono_wgs = projetar_multipolygon_wgs84(&poligono_utm, zona).simplify(&0.000025);

        // Avalia cada setor censitario: fracao da area alcancavel no tempo limite + tempo medio em minutos
        let avaliacao_setores: Vec<(f64, Option<f64>)> = setores_utm
            .par_iter()
            .map(|setor| {
                let Some(sb) = setor.bounding_rect() else {
                    return (0.0, None);
                };
                let n_amostras = 12usize;
                let dx = (sb.max().x - sb.min().x) / (n_amostras as f64);
                let dy = (sb.max().y - sb.min().y) / (n_amostras as f64);
                let mut total_in = 0usize;
                let mut cob_in = 0usize;
                let mut soma_min = 0.0;
                let mut cnt_tempo = 0usize;

                for iy in 0..n_amostras {
                    let py = sb.min().y + (iy as f64 + 0.5) * dy;
                    for ix in 0..n_amostras {
                        let px = sb.min().x + (ix as f64 + 0.5) * dx;
                        if setor.contains(&Point::new(px, py)) {
                            total_in += 1;
                            if let Some(t_s) = tempo_em_ponto(px, py) {
                                if t_s <= limite_s {
                                    cob_in += 1;
                                }
                                soma_min += t_s / 60.0;
                                cnt_tempo += 1;
                            } else if let Some((no_prox, d_prox)) = self.no_mais_proximo(px, py, 2500.0) {
                                let t_no = tempos_nos[no_prox];
                                if t_no.is_finite() {
                                    soma_min += (t_no + d_prox / vel_acesso) / 60.0;
                                    cnt_tempo += 1;
                                }
                            }
                        }
                    }
                }

                if total_in == 0 {
                    let (rx, ry) = ponto_representativo(setor);
                    if let Some(t_s) = tempo_em_ponto(rx, ry) {
                        let f = if t_s <= limite_s { 1.0 } else { 0.0 };
                        return (f, Some(arredondar(t_s / 60.0, 1)));
                    }
                    return (0.0, None);
                }

                let fracao = (cob_in as f64 / total_in as f64).clamp(0.0, 1.0);
                let tempo_med = if cnt_tempo > 0 {
                    Some(arredondar(soma_min / (cnt_tempo as f64), 1))
                } else {
                    None
                };
                (fracao, tempo_med)
            })
            .collect();

        let fracoes = avaliacao_setores.iter().map(|(f, _)| *f).collect();
        let tempos_min = avaliacao_setores.into_iter().map(|(_, t)| t).collect();

        (poligono_wgs, fracoes, area_km2, tempos_min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{Coord, LineString, MultiLineString, Polygon};

    #[test]
    fn tobler_penaliza_subida_ingreme() {
        let plano = velocidade_tobler_ms(0.0, 1.0);
        let subida_20pct = velocidade_tobler_ms(0.20, 1.0);
        assert!(plano > 1.3 && plano < 1.5);
        assert!(subida_20pct < plano * 0.6);
    }

    #[test]
    fn dijkstra_respeita_malha_e_tempo() {
        let zona = ZonaUtm::detectar(-49.22, -16.40);
        let via = FeicaoLinear {
            nome: Some("Rua Teste".into()),
            referencia: None,
            tipo: Some("residential".into()),
            oneway: Some(0),
            comprimento_km: 2.0,
            geometria: MultiLineString(vec![LineString(vec![
                Coord { x: -49.220, y: -16.400 },
                Coord { x: -49.200, y: -16.400 },
            ])]),
        };
        let rede = RedeViaria::construir(&[via], zona, None);
        assert!(rede.total_nos >= 20);

        let (ox, oy) = crate::proj::lon_lat_para_utm(-49.220, -16.400, zona);
        let tempos = rede.tempos_nos_multi_origem(&[(ox, oy)], ModoTransporte::Caminhada15Min);
        let alcancados = tempos.iter().filter(|&&t| t <= TEMPO_CAMINHADA_SEG).count();
        assert!(alcancados > 5 && alcancados < rede.total_nos);

        let poly = Polygon::new(
            LineString(vec![
                Coord { x: -49.225, y: -16.405 },
                Coord { x: -49.195, y: -16.405 },
                Coord { x: -49.195, y: -16.395 },
                Coord { x: -49.225, y: -16.395 },
                Coord { x: -49.225, y: -16.405 },
            ]),
            vec![],
        );
        let lim_utm = crate::geo_ops::projetar_multipolygon_utm(&MultiPolygon(vec![poly]), zona);
        let (iso, fracs, area, _) = rede.calcular_isocrona(
            &[lim_utm.clone()],
            &[(ox, oy)],
            &lim_utm,
            ModoTransporte::Caminhada15Min,
            zona,
        );
        assert!(!iso.0.is_empty());
        assert!(area > 0.05);
        assert!(fracs[0] > 0.05 && fracs[0] < 0.95);
    }
}
