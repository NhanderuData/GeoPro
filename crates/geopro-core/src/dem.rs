//! Leitor Cloud-Optimized GeoTIFF (Copernicus GLO-30) puro em Rust com descompressao seletiva
//! de tiles em paralelo (Rayon + Zlib + Predictor 3 FloatingPoint), mosaico multi-tile,
//! remocao morfologica de dossel (copas/telhados) e suavizacao Gaussiana separavel.

use crate::config::{CaminhosProjeto, M_POR_GRAU, URL_COPERNICUS_BASE, USER_AGENT};
use anyhow::{bail, Context, Result};
use flate2::read::ZlibDecoder;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct RecorteDem {
    pub z: Vec<f64>, // matriz linhas x colunas (norte -> sul, oeste -> leste)
    pub linhas: usize,
    pub colunas: usize,
    pub lons: Vec<f64>,
    pub lats: Vec<f64>,
    pub passo_lon: f64,
    pub passo_lat: f64,
}

impl RecorteDem {
    #[inline]
    pub fn get(&self, lin: usize, col: usize) -> f64 {
        self.z[lin * self.colunas + col]
    }
}

// ---------------------------------------------------------------------------
// Leitor GeoTIFF puro em Rust (suporta Tiles/Strips, Zlib/Deflate e Predictor 3)
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct MetadadosGeoTiff {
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

fn ler_metadados_geotiff(caminho: &Path) -> Result<MetadadosGeoTiff> {
    let mut f = File::open(caminho)
        .with_context(|| format!("Nao foi possivel abrir GeoTIFF: {}", caminho.display()))?;
    let mut hdr = [0u8; 8];
    f.read_exact(&mut hdr)?;
    let le = match &hdr[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => bail!("Cabecalho TIFF invalido em {}", caminho.display()),
    };
    let magic = ler_u16(&hdr[2..4], le);
    if magic != 42 {
        bail!("Versao TIFF nao suportada ({magic}) em {}", caminho.display());
    }
    let ifd_offset = ler_u32(&hdr[4..8], le) as u64;
    f.seek(SeekFrom::Start(ifd_offset))?;

    let mut cnt_buf = [0u8; 2];
    f.read_exact(&mut cnt_buf)?;
    let num_entries = ler_u16(&cnt_buf, le) as usize;
    let mut entries_raw = vec![0u8; num_entries * 12];
    f.read_exact(&mut entries_raw)?;

    let mut largura = 0usize;
    let mut altura = 0usize;
    let mut compressao = 1u16;
    let mut predictor = 1u16;
    let mut tile_w = 0usize;
    let mut tile_h = 0usize;
    let mut rows_per_strip = 0usize;
    let mut offsets = Vec::new();
    let mut byte_counts = Vec::new();
    let mut escala_x = 0.0002777777777777778;
    let mut escala_y = 0.0002777777777777778;
    let mut origem_lon = 0.0;
    let mut origem_lat = 0.0;

    for i in 0..num_entries {
        let e = &entries_raw[i * 12..(i + 1) * 12];
        let tag = ler_u16(&e[0..2], le);
        let tipo = ler_u16(&e[2..4], le);
        let count = ler_u32(&e[4..8], le) as usize;
        let val_off = &e[8..12];

        let ler_int_unico = || -> u32 {
            match tipo {
                3 => ler_u16(&val_off[0..2], le) as u32,
                4 => ler_u32(val_off, le),
                _ => ler_u32(val_off, le),
            }
        };

        match tag {
            256 => largura = ler_int_unico() as usize,
            257 => altura = ler_int_unico() as usize,
            259 => compressao = ler_int_unico() as u16,
            278 => rows_per_strip = ler_int_unico() as usize,
            317 => predictor = ler_int_unico() as u16,
            322 => tile_w = ler_int_unico() as usize,
            323 => tile_h = ler_int_unico() as usize,
            273 | 324 => {
                offsets = ler_lista_u64(&mut f, tipo, count, val_off, le)?;
            }
            279 | 325 => {
                byte_counts = ler_lista_u64(&mut f, tipo, count, val_off, le)?;
            }
            33550 if count >= 2 => {
                let vals = ler_lista_f64(&mut f, count, ler_u32(val_off, le) as u64, le)?;
                escala_x = vals[0];
                escala_y = vals[1];
            }
            33922 if count >= 6 => {
                let vals = ler_lista_f64(&mut f, count, ler_u32(val_off, le) as u64, le)?;
                origem_lon = vals[3];
                origem_lat = vals[4];
            }
            _ => {}
        }
    }

    if tile_w == 0 || tile_h == 0 {
        tile_w = largura;
        tile_h = if rows_per_strip > 0 { rows_per_strip } else { altura };
    }

    Ok(MetadadosGeoTiff {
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
    })
}

fn ler_lista_u64(
    f: &mut File,
    tipo: u16,
    count: usize,
    val_off: &[u8],
    le: bool,
) -> Result<Vec<u64>> {
    let elem_size = match tipo {
        3 => 2usize,
        4 => 4usize,
        _ => 4usize,
    };
    let total_bytes = elem_size * count;
    let buf = if total_bytes <= 4 {
        val_off[..total_bytes].to_vec()
    } else {
        let off = ler_u32(val_off, le) as u64;
        f.seek(SeekFrom::Start(off))?;
        let mut b = vec![0u8; total_bytes];
        f.read_exact(&mut b)?;
        b
    };

    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let v = if elem_size == 2 {
            ler_u16(&buf[i * 2..i * 2 + 2], le) as u64
        } else {
            ler_u32(&buf[i * 4..i * 4 + 4], le) as u64
        };
        out.push(v);
    }
    Ok(out)
}

fn ler_lista_f64(f: &mut File, count: usize, offset: u64, le: bool) -> Result<Vec<f64>> {
    f.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; count * 8];
    f.read_exact(&mut buf)?;
    Ok((0..count).map(|i| ler_f64(&buf[i * 8..(i + 1) * 8], le)).collect())
}

fn decodificar_bloco_f32(
    comprimido: &[u8],
    compressao: u16,
    predictor: u16,
    bloco_w: usize,
    bloco_h: usize,
    le: bool,
) -> Result<Vec<f32>> {
    let esperado = bloco_w * bloco_h * 4;
    let mut bruto = match compressao {
        1 => comprimido.to_vec(),
        8 | 32946 => {
            let mut dec = ZlibDecoder::new(comprimido);
            let mut out = Vec::with_capacity(esperado);
            dec.read_to_end(&mut out)?;
            out
        }
        c => bail!("Compressao GeoTIFF nao suportada: {c}"),
    };

    let linhas_reais = bruto.len() / (bloco_w * 4);
    let mut saida = vec![0.0f32; bloco_w * linhas_reais];

    if predictor == 3 {
        // Adobe Technical Note 3: Floating-Point Horizontal Differencing
        for r in 0..linhas_reais {
            let ini = r * bloco_w * 4;
            let linha = &mut bruto[ini..ini + bloco_w * 4];
            let mut acc = 0u8;
            for b in linha.iter_mut() {
                acc = acc.wrapping_add(*b);
                *b = acc;
            }
            for x in 0..bloco_w {
                let bytes = if le {
                    // Em little-endian TIFF, os 4 planos estao em ordem MSB -> LSB
                    [
                        linha[x],
                        linha[bloco_w + x],
                        linha[2 * bloco_w + x],
                        linha[3 * bloco_w + x],
                    ]
                } else {
                    [
                        linha[x],
                        linha[bloco_w + x],
                        linha[2 * bloco_w + x],
                        linha[3 * bloco_w + x],
                    ]
                };
                saida[r * bloco_w + x] = f32::from_be_bytes(bytes);
            }
        }
    } else {
        for r in 0..linhas_reais {
            for x in 0..bloco_w {
                let idx = (r * bloco_w + x) * 4;
                let arr = [bruto[idx], bruto[idx + 1], bruto[idx + 2], bruto[idx + 3]];
                saida[r * bloco_w + x] = if le {
                    f32::from_le_bytes(arr)
                } else {
                    f32::from_be_bytes(arr)
                };
            }
        }
    }

    Ok(saida)
}

/// Le apenas a janela [lin_ini..lin_fim, col_ini..col_fim] descompactando somente os tiles necessarios em paralelo!
fn ler_janela_geotiff(
    caminho: &Path,
    meta: &MetadadosGeoTiff,
    lin_ini: usize,
    lin_fim: usize,
    col_ini: usize,
    col_fim: usize,
) -> Result<Vec<f64>> {
    let jan_h = lin_fim - lin_ini;
    let jan_w = col_fim - col_ini;
    let tiles_x = (meta.largura + meta.tile_w - 1) / meta.tile_w;

    let tx_ini = col_ini / meta.tile_w;
    let tx_fim = (col_fim - 1) / meta.tile_w;
    let ty_ini = lin_ini / meta.tile_h;
    let ty_fim = (lin_fim - 1) / meta.tile_h;

    let mut tarefas = Vec::new();
    let mut f = File::open(caminho)?;
    for ty in ty_ini..=ty_fim {
        for tx in tx_ini..=tx_fim {
            let idx = ty * tiles_x + tx;
            if idx < meta.offsets.len() && idx < meta.byte_counts.len() {
                let off = meta.offsets[idx];
                let cnt = meta.byte_counts[idx] as usize;
                let mut comp = vec![0u8; cnt];
                f.seek(SeekFrom::Start(off))?;
                f.read_exact(&mut comp)?;
                tarefas.push((tx, ty, comp));
            }
        }
    }

    let blocos_dec: Result<Vec<(usize, usize, Vec<f32>)>> = tarefas
        .into_par_iter()
        .map(|(tx, ty, comp)| {
            let vals = decodificar_bloco_f32(
                &comp,
                meta.compressao,
                meta.predictor,
                meta.tile_w,
                meta.tile_h,
                meta.le,
            )?;
            Ok((tx, ty, vals))
        })
        .collect();

    let mut janela = vec![0.0f64; jan_h * jan_w];
    for (tx, ty, vals) in blocos_dec? {
        let base_col = tx * meta.tile_w;
        let base_lin = ty * meta.tile_h;
        let linhas_bloco = vals.len() / meta.tile_w;

        let r0 = lin_ini.max(base_lin);
        let r1 = lin_fim.min(base_lin + linhas_bloco);
        let c0 = col_ini.max(base_col);
        let c1 = col_fim.min(base_col + meta.tile_w);

        for r in r0..r1 {
            let dst_r = r - lin_ini;
            let src_r = r - base_lin;
            for c in c0..c1 {
                let dst_c = c - col_ini;
                let src_c = c - base_col;
                janela[dst_r * jan_w + dst_c] = vals[src_r * meta.tile_w + src_c] as f64;
            }
        }
    }

    Ok(janela)
}

// ---------------------------------------------------------------------------
// Download / Cache automatico dos tiles Copernicus GLO-30
// ---------------------------------------------------------------------------

pub fn nome_tile_copernicus(lat_floor: i32, lon_floor: i32) -> String {
    let lat_h = if lat_floor >= 0 { "N" } else { "S" };
    let lon_h = if lon_floor >= 0 { "E" } else { "W" };
    format!(
        "Copernicus_DSM_COG_10_{}{:02}_00_{}{:03}_00_DEM",
        lat_h,
        lat_floor.abs(),
        lon_h,
        lon_floor.abs()
    )
}

pub fn garantir_tile_copernicus(
    caminhos: &CaminhosProjeto,
    lat_floor: i32,
    lon_floor: i32,
) -> Result<PathBuf> {
    let nome = nome_tile_copernicus(lat_floor, lon_floor);
    let arquivo = format!("{nome}.tif");

    // Reaproveita arquivo existente em dados/neropolis ou dados/_cache/dem
    let em_neropolis = caminhos.pasta_dados.join("neropolis").join(&arquivo);
    if em_neropolis.exists() && em_neropolis.metadata()?.len() > 1024 {
        return Ok(em_neropolis);
    }
    let em_cache = caminhos.pasta_cache.join("dem").join(&arquivo);
    if em_cache.exists() && em_cache.metadata()?.len() > 1024 {
        return Ok(em_cache);
    }

    if let Some(pai) = em_cache.parent() {
        fs::create_dir_all(pai)?;
    }
    let url = format!("{URL_COPERNICUS_BASE}/{nome}/{arquivo}");
    tracing::info!("Baixando tile DEM Copernicus GLO-30: {nome}...");

    let cliente = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(240))
        .build()?;
    let mut resp = cliente.get(&url).send()?.error_for_status()?;
    let temp = em_cache.with_extension("tif.part");
    {
        let mut out = File::create(&temp)?;
        std::io::copy(&mut resp, &mut out)?;
        out.flush()?;
    }
    fs::rename(&temp, &em_cache)?;
    Ok(em_cache)
}

// ---------------------------------------------------------------------------
// Filtro Gaussiano separavel O(N) paralelo + Morfologia para remocao de dossel
// ---------------------------------------------------------------------------

pub fn filtro_gaussiano(z: &[f64], h: usize, w: usize, sigma: f64) -> Vec<f64> {
    if sigma <= 0.05 || h == 0 || w == 0 {
        return z.to_vec();
    }
    let raio = ((sigma * 3.5).ceil() as usize).max(1);
    let mut kernel = Vec::with_capacity(2 * raio + 1);
    let mut soma = 0.0;
    for i in 0..=(2 * raio) {
        let d = (i as isize - raio as isize) as f64;
        let peso = (-0.5 * (d / sigma).powi(2)).exp();
        kernel.push(peso);
        soma += peso;
    }
    for p in &mut kernel {
        *p /= soma;
    }

    // Passagem horizontal paralela (mode = nearest)
    let mut temp = vec![0.0f64; h * w];
    temp.par_chunks_mut(w).enumerate().for_each(|(r, linha_out)| {
        let linha_in = &z[r * w..(r + 1) * w];
        for c in 0..w {
            let mut acc = 0.0;
            for (k_idx, &peso) in kernel.iter().enumerate() {
                let cc = (c as isize + k_idx as isize - raio as isize).clamp(0, w as isize - 1) as usize;
                acc += linha_in[cc] * peso;
            }
            linha_out[c] = acc;
        }
    });

    // Passagem vertical paralela (mode = nearest)
    let mut out = vec![0.0f64; h * w];
    out.par_chunks_mut(w).enumerate().for_each(|(r, linha_out)| {
        for c in 0..w {
            let mut acc = 0.0;
            for (k_idx, &peso) in kernel.iter().enumerate() {
                let rr = (r as isize + k_idx as isize - raio as isize).clamp(0, h as isize - 1) as usize;
                acc += temp[rr * w + c] * peso;
            }
            linha_out[c] = acc;
        }
    });
    out
}

fn offsets_disco(raio: isize) -> Vec<(isize, isize)> {
    let mut offs = Vec::new();
    let r2 = raio * raio;
    for dy in -raio..=raio {
        for dx in -raio..=raio {
            if dx * dx + dy * dy <= r2 {
                offs.push((dy, dx));
            }
        }
    }
    offs
}

fn erosao_disco(z: &[f64], h: usize, w: usize, offs: &[(isize, isize)]) -> Vec<f64> {
    let mut out = vec![0.0f64; h * w];
    out.par_chunks_mut(w).enumerate().for_each(|(r, linha_out)| {
        for c in 0..w {
            let mut m = f64::INFINITY;
            for &(dy, dx) in offs {
                let rr = (r as isize + dy).clamp(0, h as isize - 1) as usize;
                let cc = (c as isize + dx).clamp(0, w as isize - 1) as usize;
                let v = z[rr * w + cc];
                if v < m {
                    m = v;
                }
            }
            linha_out[c] = m;
        }
    });
    out
}

fn dilatacao_disco(z: &[f64], h: usize, w: usize, offs: &[(isize, isize)]) -> Vec<f64> {
    let mut out = vec![0.0f64; h * w];
    out.par_chunks_mut(w).enumerate().for_each(|(r, linha_out)| {
        for c in 0..w {
            let mut m = f64::NEG_INFINITY;
            for &(dy, dx) in offs {
                let rr = (r as isize + dy).clamp(0, h as isize - 1) as usize;
                let cc = (c as isize + dx).clamp(0, w as isize - 1) as usize;
                let v = z[rr * w + cc];
                if v > m {
                    m = v;
                }
            }
            linha_out[c] = m;
        }
    });
    out
}

fn rotular_componentes_4(masc: &[bool], h: usize, w: usize) -> (Vec<u32>, u32) {
    let mut rotulos = vec![0u32; h * w];
    let mut atual = 0u32;
    let mut fila = Vec::with_capacity(256);

    for i in 0..(h * w) {
        if masc[i] && rotulos[i] == 0 {
            atual += 1;
            rotulos[i] = atual;
            fila.clear();
            fila.push(i);
            while let Some(idx) = fila.pop() {
                let r = idx / w;
                let c = idx % w;
                if r > 0 {
                    let n = idx - w;
                    if masc[n] && rotulos[n] == 0 {
                        rotulos[n] = atual;
                        fila.push(n);
                    }
                }
                if r + 1 < h {
                    let n = idx + w;
                    if masc[n] && rotulos[n] == 0 {
                        rotulos[n] = atual;
                        fila.push(n);
                    }
                }
                if c > 0 {
                    let n = idx - 1;
                    if masc[n] && rotulos[n] == 0 {
                        rotulos[n] = atual;
                        fila.push(n);
                    }
                }
                if c + 1 < w {
                    let n = idx + 1;
                    if masc[n] && rotulos[n] == 0 {
                        rotulos[n] = atual;
                        fila.push(n);
                    }
                }
            }
        }
    }
    (rotulos, atual)
}

/// Remove copas de arvores e construcoes (platos estreitos) preservando morros e encostas.
pub fn remover_dossel(mut z: Vec<f64>, h: usize, w: usize, celula_m: f64) -> Vec<f64> {
    let larguras_m = [150.0, 300.0];
    let limiar_m = 3.0;
    let plato = 0.30;
    let altura_max_m = 16.0;

    for largura in larguras_m {
        let raio = ((largura * 0.5 / celula_m).round() as isize).max(1);
        let offs = offsets_disco(raio);
        let erodido = erosao_disco(&z, h, w, &offs);
        let aberto = dilatacao_disco(&erodido, h, w, &offs);

        let mut d = vec![0.0f64; h * w];
        let mut masc = vec![false; h * w];
        for i in 0..(h * w) {
            d[i] = z[i] - aberto[i];
            masc[i] = d[i] > limiar_m;
        }

        let (rotulos, n_comp) = rotular_componentes_4(&masc, h, w);
        if n_comp == 0 {
            continue;
        }

        let n = n_comp as usize;
        let mut altura = vec![0.0f64; n + 1];
        let mut area = vec![0usize; n + 1];
        for i in 0..(h * w) {
            let lbl = rotulos[i] as usize;
            if lbl > 0 {
                area[lbl] += 1;
                if d[i] > altura[lbl] {
                    altura[lbl] = d[i];
                }
            }
        }

        let mut alto = vec![0usize; n + 1];
        for i in 0..(h * w) {
            let lbl = rotulos[i] as usize;
            if lbl > 0 && d[i] > 0.5 * altura[lbl] {
                alto[lbl] += 1;
            }
        }

        let mut eh_dossel = vec![false; n + 1];
        for lbl in 1..=n {
            let pequeno = area[lbl] < 12;
            let cond = if pequeno {
                altura[lbl] <= 8.0
            } else {
                (alto[lbl] as f64) / (area[lbl].max(1) as f64) >= plato
            };
            eh_dossel[lbl] = (cond && altura[lbl] <= altura_max_m) || altura[lbl] <= 4.0;
        }

        // Dilatacao binaria 4-vizinhos (1 iteracao) + transicao suave
        let mut obj = vec![0.0f64; h * w];
        for r in 0..h {
            for c in 0..w {
                let i = r * w + c;
                let mut ativo = eh_dossel[rotulos[i] as usize];
                if !ativo && r > 0 {
                    ativo |= eh_dossel[rotulos[i - w] as usize];
                }
                if !ativo && r + 1 < h {
                    ativo |= eh_dossel[rotulos[i + w] as usize];
                }
                if !ativo && c > 0 {
                    ativo |= eh_dossel[rotulos[i - 1] as usize];
                }
                if !ativo && c + 1 < w {
                    ativo |= eh_dossel[rotulos[i + 1] as usize];
                }
                if ativo {
                    obj[i] = 1.0;
                }
            }
        }

        let suavizado = filtro_gaussiano(&obj, h, w, 1.0);
        for i in 0..(h * w) {
            let peso = (suavizado[i] * 1.5).clamp(0.0, 1.0);
            z[i] = z[i] * (1.0 - peso) + aberto[i] * peso;
        }
    }

    z
}

fn media_blocos(z: &[f64], h: usize, w: usize, fator: usize) -> (Vec<f64>, usize, usize) {
    if fator <= 1 {
        return (z.to_vec(), h, w);
    }
    let nh = h / fator;
    let nw = w / fator;
    let inv = 1.0 / ((fator * fator) as f64);
    let mut out = vec![0.0f64; nh * nw];
    out.par_chunks_mut(nw).enumerate().for_each(|(br, linha_out)| {
        for bc in 0..nw {
            let mut soma = 0.0;
            for dr in 0..fator {
                let r = br * fator + dr;
                let base = r * w + bc * fator;
                for dc in 0..fator {
                    soma += z[base + dc];
                }
            }
            linha_out[bc] = soma * inv;
        }
    });
    (out, nh, nw)
}

/// Recorta o DEM pela bounding box (fazendo mosaico automatico caso cruze multiplos tiles de 1x1 grau).
pub fn recortar_dem(
    caminhos: &CaminhosProjeto,
    bounds: (f64, f64, f64, f64), // (min_lon, min_lat, max_lon, max_lat)
    celulas_max: usize,
    terreno_nu: bool,
    suavizacao: f64,
) -> Result<RecorteDem> {
    let (min_lon, min_lat, max_lon, max_lat) = bounds;
    let lat_ini = min_lat.floor() as i32;
    let lat_fim = max_lat.floor() as i32;
    let lon_ini = min_lon.floor() as i32;
    let lon_fim = max_lon.floor() as i32;

    // Caso 99% dos municipios: cabe em um unico tile 1x1 grau -> le apenas a janela dos tiles internos!
    if lat_ini == lat_fim && lon_ini == lon_fim {
        let arq = garantir_tile_copernicus(caminhos, lat_ini, lon_ini)?;
        let meta = ler_metadados_geotiff(&arq)?;

        let col_ini = (((min_lon - meta.origem_lon) / meta.escala_x).floor() as isize)
            .clamp(0, meta.largura as isize - 1) as usize;
        let col_fim = (((max_lon - meta.origem_lon) / meta.escala_x).ceil() as isize)
            .clamp((col_ini + 1) as isize, meta.largura as isize) as usize;
        let lin_ini = (((meta.origem_lat - max_lat) / meta.escala_y).floor() as isize)
            .clamp(0, meta.altura as isize - 1) as usize;
        let lin_fim = (((meta.origem_lat - min_lat) / meta.escala_y).ceil() as isize)
            .clamp((lin_ini + 1) as isize, meta.altura as isize) as usize;

        let mut z = ler_janela_geotiff(&arq, &meta, lin_ini, lin_fim, col_ini, col_fim)?;
        let h_bruto = lin_fim - lin_ini;
        let w_bruto = col_fim - col_ini;

        if terreno_nu {
            z = remover_dossel(z, h_bruto, w_bruto, meta.escala_y * M_POR_GRAU);
        }
        if suavizacao > 0.0 {
            z = filtro_gaussiano(&z, h_bruto, w_bruto, suavizacao);
        }

        let maior = h_bruto.max(w_bruto);
        let fator = ((maior as f64 / celulas_max.max(16) as f64).ceil() as usize).max(1);
        let (z_red, nh, nw) = media_blocos(&z, h_bruto, w_bruto, fator);

        let lons: Vec<f64> = (0..nw)
            .map(|c| meta.origem_lon + (col_ini as f64 + (c as f64 + 0.5) * fator as f64) * meta.escala_x)
            .collect();
        let lats: Vec<f64> = (0..nh)
            .map(|r| meta.origem_lat - (lin_ini as f64 + (r as f64 + 0.5) * fator as f64) * meta.escala_y)
            .collect();

        return Ok(RecorteDem {
            z: z_red,
            linhas: nh,
            colunas: nw,
            lons,
            lats,
            passo_lon: meta.escala_x * fator as f64,
            passo_lat: meta.escala_y * fator as f64,
        });
    }

    // Mosaico multi-tile para municipios que cruzam fronteira de grau inteiro
    let mut tiles_map: HashMap<(i32, i32), (PathBuf, MetadadosGeoTiff)> = HashMap::new();
    for lf in lat_ini..=lat_fim {
        for lof in lon_ini..=lon_fim {
            let p = garantir_tile_copernicus(caminhos, lf, lof)?;
            let m = ler_metadados_geotiff(&p)?;
            tiles_map.insert((lf, lof), (p, m));
        }
    }

    let (_, ref_meta) = &tiles_map[&(lat_fim, lon_ini)];
    let escala_x = ref_meta.escala_x;
    let escala_y = ref_meta.escala_y;
    let origem_lon_oeste = ref_meta.origem_lon;
    let origem_lat_norte = ref_meta.origem_lat;
    let tile_h_px = ref_meta.altura;
    let tile_w_px = ref_meta.largura;

    let n_lat_tiles = (lat_fim - lat_ini + 1) as usize;
    let n_lon_tiles = (lon_fim - lon_ini + 1) as usize;
    let total_h = n_lat_tiles * tile_h_px;
    let total_w = n_lon_tiles * tile_w_px;

    let col_ini = (((min_lon - origem_lon_oeste) / escala_x).floor() as isize)
        .clamp(0, total_w as isize - 1) as usize;
    let col_fim = (((max_lon - origem_lon_oeste) / escala_x).ceil() as isize)
        .clamp((col_ini + 1) as isize, total_w as isize) as usize;
    let lin_ini = (((origem_lat_norte - max_lat) / escala_y).floor() as isize)
        .clamp(0, total_h as isize - 1) as usize;
    let lin_fim = (((origem_lat_norte - min_lat) / escala_y).ceil() as isize)
        .clamp((lin_ini + 1) as isize, total_h as isize) as usize;

    let jan_h = lin_fim - lin_ini;
    let jan_w = col_fim - col_ini;
    let mut z = vec![0.0f64; jan_h * jan_w];

    for (idx_lat, lf) in (lat_ini..=lat_fim).rev().enumerate() {
        for (idx_lon, lof) in (lon_ini..=lon_fim).enumerate() {
            let g_r0 = idx_lat * tile_h_px;
            let g_r1 = g_r0 + tile_h_px;
            let g_c0 = idx_lon * tile_w_px;
            let g_c1 = g_c0 + tile_w_px;

            let ir0 = lin_ini.max(g_r0);
            let ir1 = lin_fim.min(g_r1);
            let ic0 = col_ini.max(g_c0);
            let ic1 = col_fim.min(g_c1);
            if ir0 >= ir1 || ic0 >= ic1 {
                continue;
            }

            let (arq, meta) = &tiles_map[&(lf, lof)];
            let sub = ler_janela_geotiff(arq, meta, ir0 - g_r0, ir1 - g_r0, ic0 - g_c0, ic1 - g_c0)?;
            let sub_w = ic1 - ic0;
            for r in ir0..ir1 {
                for c in ic0..ic1 {
                    z[(r - lin_ini) * jan_w + (c - col_ini)] = sub[(r - ir0) * sub_w + (c - ic0)];
                }
            }
        }
    }

    if terreno_nu {
        z = remover_dossel(z, jan_h, jan_w, escala_y * M_POR_GRAU);
    }
    if suavizacao > 0.0 {
        z = filtro_gaussiano(&z, jan_h, jan_w, suavizacao);
    }

    let maior = jan_h.max(jan_w);
    let fator = ((maior as f64 / celulas_max.max(16) as f64).ceil() as usize).max(1);
    let (z_red, nh, nw) = media_blocos(&z, jan_h, jan_w, fator);

    let lons: Vec<f64> = (0..nw)
        .map(|c| origem_lon_oeste + (col_ini as f64 + (c as f64 + 0.5) * fator as f64) * escala_x)
        .collect();
    let lats: Vec<f64> = (0..nh)
        .map(|r| origem_lat_norte - (lin_ini as f64 + (r as f64 + 0.5) * fator as f64) * escala_y)
        .collect();

    Ok(RecorteDem {
        z: z_red,
        linhas: nh,
        colunas: nw,
        lons,
        lats,
        passo_lon: escala_x * fator as f64,
        passo_lat: escala_y * fator as f64,
    })
}
