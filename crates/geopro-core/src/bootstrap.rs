//! Bootstrap 100% automatico para qualquer um dos 5.570 municipios brasileiros:
//! - Resolve nome/slug/codigo IBGE via API de Localidades do IBGE (com cache local)
//! - Baixa limite municipal via API de Malhas v3 do IBGE (GeoJSON)
//! - Extrai setores censitarios 2022 do GeoPackage estadual IPEA/geobr (decodificador GPB + WKB puro em Rust!)
//! - Extrai populacao e domicilios por setor do Censo 2022 (ZIP nacional cacheado + fallback API SIDRA 9923)
//! - Baixa saude (CNES-GO ou OpenStreetMap nacional), educacao, equipamentos, hidrografia, vias e Prefeitura!

use crate::config::{
    remover_acentos, slugify, ArquivosMunicipio, CaminhosProjeto, PrefeituraInfo,
    OVERPASS_ENDPOINTS, URL_CNES_GOIAS, URL_IBGE_SETORES, USER_AGENT,
};
use crate::geo_ops::{
    json_para_multipolygon, multilinestring_para_json, multipolygon_para_json,
    ponto_representativo, recortar_mls_no_limite,
};
use anyhow::{bail, Context, Result};
use geo::{BoundingRect, Contains, Coord, LineString, MultiLineString, MultiPolygon, Point, Polygon};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const URL_IBGE_MUNICIPIOS: &str = "https://servicodados.ibge.gov.br/api/v1/localidades/municipios";
const URL_IPEA_GPKG_BASE: &str = "https://www.ipea.gov.br/geobr/data_gpkg/census_tract/2022";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaMunicipio {
    pub codigo_ibge: u32,
    pub codigo_uf: u8,
    pub uf: String,
    pub estado: String,
    pub nome: String,
    pub slug: String,
}

fn cliente_http(timeout_seg: u64) -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(timeout_seg))
        .build()?)
}

fn baixar_com_cache(url: &str, destino: &Path, timeout_seg: u64) -> Result<PathBuf> {
    if destino.exists() && destino.metadata()?.len() > 256 {
        return Ok(destino.to_path_buf());
    }
    if let Some(pai) = destino.parent() {
        fs::create_dir_all(pai)?;
    }
    let cliente = cliente_http(timeout_seg)?;
    let mut resp = cliente.get(url).send()?.error_for_status()?;
    let temp = destino.with_extension("part");
    {
        let mut out = File::create(&temp)?;
        std::io::copy(&mut resp, &mut out)?;
        out.flush()?;
    }
    fs::rename(&temp, destino)?;
    Ok(destino.to_path_buf())
}

// ---------------------------------------------------------------------------
// 1. Catalogo nacional de 5.570 municipios do IBGE
// ---------------------------------------------------------------------------

pub fn carregar_catalogo_municipios(caminhos: &CaminhosProjeto) -> Result<Vec<MetaMunicipio>> {
    let cache_json = caminhos.pasta_cache.join("catalogo_municipios_ibge.json");
    if cache_json.exists() && cache_json.metadata()?.len() > 1024 {
        if let Ok(lista) = serde_json::from_str::<Vec<MetaMunicipio>>(&fs::read_to_string(&cache_json)?) {
            if !lista.is_empty() {
                return Ok(lista);
            }
        }
    }

    println!("Consultando catalogo nacional de municipios no IBGE...");
    let cliente = cliente_http(60)?;
    let bruto: Value = cliente
        .get(URL_IBGE_MUNICIPIOS)
        .send()?
        .error_for_status()?
        .json()?;
    let arr = bruto.as_array().context("Resposta inesperada da API de localidades do IBGE")?;

    let mut catalogo = Vec::with_capacity(arr.len());
    let mut contagem_slug: std::collections::HashMap<String, usize> = std::collections::HashMap::new();

    // Primeira passagem para detectar nomes homonimos entre estados diferentes
    let mut temp = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(cod) = item.get("id").and_then(Value::as_u64) else { continue };
        let nome = item.get("nome").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let uf_obj = item
            .pointer("/microrregiao/mesorregiao/UF")
            .or_else(|| item.pointer("/regiao-imediata/regiao-intermediaria/UF"));
        let uf = uf_obj
            .and_then(|u| u.get("sigla"))
            .and_then(Value::as_str)
            .unwrap_or("GO")
            .to_uppercase();
        let estado = uf_obj
            .and_then(|u| u.get("nome"))
            .and_then(Value::as_str)
            .unwrap_or(&uf)
            .to_string();
        let cod_uf = (cod / 100_000) as u8;
        let base_slug = slugify(&nome);
        *contagem_slug.entry(base_slug.clone()).or_insert(0) += 1;
        temp.push((cod as u32, cod_uf, uf, estado, nome, base_slug));
    }

    for (codigo_ibge, codigo_uf, uf, estado, nome, base_slug) in temp {
        let slug = if codigo_ibge == 5214507 {
            "neropolis".to_string()
        } else if contagem_slug.get(&base_slug).copied().unwrap_or(0) > 1 {
            format!("{}_{}", base_slug, uf.to_lowercase())
        } else {
            base_slug
        };
        catalogo.push(MetaMunicipio {
            codigo_ibge,
            codigo_uf,
            uf,
            estado,
            nome,
            slug,
        });
    }

    catalogo.sort_by(|a, b| a.nome.cmp(&b.nome));
    fs::create_dir_all(&caminhos.pasta_cache)?;
    fs::write(&cache_json, serde_json::to_string(&catalogo)?)?;
    Ok(catalogo)
}

/// Busca municipios pelo texto digitado (para autocompletar na API REST / UI).
pub fn buscar_municipios(
    caminhos: &CaminhosProjeto,
    termo: &str,
    uf_filtro: Option<&str>,
    limite_resultados: usize,
) -> Result<Vec<MetaMunicipio>> {
    let catalogo = carregar_catalogo_municipios(caminhos)?;
    let alvo = remover_acentos(termo).trim().to_uppercase();
    let uf_alvo = uf_filtro.map(|u| u.trim().to_uppercase());

    let mut exatos = Vec::new();
    let mut prefixos = Vec::new();
    let mut contidos = Vec::new();

    for m in catalogo {
        if let Some(ref u) = uf_alvo {
            if !u.is_empty() && &m.uf != u {
                continue;
            }
        }
        if alvo.is_empty() {
            contidos.push(m);
            continue;
        }
        let nome_norm = remover_acentos(&m.nome).to_uppercase();
        let slug_norm = m.slug.to_uppercase();
        let cod_str = m.codigo_ibge.to_string();

        if cod_str == alvo || nome_norm == alvo || slug_norm == alvo.replace('-', "_") {
            exatos.push(m);
        } else if nome_norm.starts_with(&alvo) {
            prefixos.push(m);
        } else if nome_norm.contains(&alvo) {
            contidos.push(m);
        }
    }

    exatos.extend(prefixos);
    exatos.extend(contidos);
    exatos.truncate(limite_resultados);
    Ok(exatos)
}

/// Resolve um nome, slug ou codigo IBGE para um unico MetaMunicipio.
pub fn resolver_municipio(
    caminhos: &CaminhosProjeto,
    consulta: &str,
    uf_filtro: Option<&str>,
) -> Result<MetaMunicipio> {
    let limpo = consulta.trim();
    if limpo.is_empty() || limpo.eq_ignore_ascii_case("neropolis") {
        let arq_nero = caminhos.arquivos_municipio("neropolis");
        if arq_nero.limite.exists() && uf_filtro.map(|u| u.eq_ignore_ascii_case("GO")).unwrap_or(true) {
            return Ok(MetaMunicipio {
                codigo_ibge: 5214507,
                codigo_uf: 52,
                uf: "GO".to_string(),
                estado: "Goiás".to_string(),
                nome: "Nerópolis".to_string(),
                slug: "neropolis".to_string(),
            });
        }
    }

    // Se ja existir pasta local dados/<slug>/limite_<slug>.geojson e sem UF conflitante, usa direto!
    let slug_tentativa = slugify(limpo);
    let arq_local = caminhos.arquivos_municipio(&slug_tentativa);
    if arq_local.limite.exists() && uf_filtro.is_none() {
        if let Ok(lim) = crate::fontes::ler_limite(&arq_local) {
            let cod: u32 = lim.codigo_ibge.parse().unwrap_or(5214507);
            return Ok(MetaMunicipio {
                codigo_ibge: cod,
                codigo_uf: (cod / 100_000) as u8,
                uf: lim.uf,
                estado: lim.estado,
                nome: lim.nome,
                slug: slug_tentativa,
            });
        }
    }

    // Detecta sufixo "-go" ou "_go" caso o usuario passe "anapolis-go" sem --uf
    let mut termo_busca = limpo.to_string();
    let mut uf_inferida = uf_filtro.map(|s| s.trim().to_uppercase());
    if uf_inferida.is_none() && limpo.len() > 3 {
        let sep_idx = limpo.len() - 3;
        let sep = limpo.as_bytes()[sep_idx];
        if sep == b'-' || sep == b'_' {
            let possivel_uf = limpo[sep_idx + 1..].to_uppercase();
            if eh_sigla_uf(&possivel_uf) {
                termo_busca = limpo[..sep_idx].to_string();
                uf_inferida = Some(possivel_uf);
            }
        }
    }

    let candidatos = buscar_municipios(caminhos, &termo_busca, uf_inferida.as_deref(), 15)?;
    if candidatos.is_empty() {
        bail!(
            "Município '{}' não encontrado{}. Verifique a grafia ou informe --uf (ex.: --uf GO).",
            consulta,
            uf_inferida.as_ref().map(|u| format!(" na UF {u}")).unwrap_or_default()
        );
    }

    // Verifica se ha homonimos exatos em multiplas UFs quando o usuario nao especificou --uf
    let alvo_norm = remover_acentos(&termo_busca).trim().to_uppercase();
    let exatos: Vec<&MetaMunicipio> = candidatos
        .iter()
        .filter(|m| {
            remover_acentos(&m.nome).to_uppercase() == alvo_norm
                || m.codigo_ibge.to_string() == alvo_norm
                || m.slug.to_uppercase() == alvo_norm.replace('-', "_")
        })
        .collect();

    if exatos.len() > 1 && uf_inferida.is_none() {
        let opcoes: Vec<String> = exatos.iter().map(|m| format!("{} ({})", m.nome, m.uf)).collect();
        bail!(
            "Existem múltiplos municípios com o nome '{}': {}. Especifique a UF com --uf <SIGLA> (ou '{}-<uf>').",
            consulta,
            opcoes.join(", "),
            slugify(&termo_busca)
        );
    }

    Ok(exatos.first().copied().cloned().unwrap_or_else(|| candidatos[0].clone()))
}

fn eh_sigla_uf(s: &str) -> bool {
    matches!(
        s,
        "AC" | "AL" | "AM" | "AP" | "BA" | "CE" | "DF" | "ES" | "GO"
            | "MA" | "MG" | "MS" | "MT" | "PA" | "PB" | "PE" | "PI" | "PR"
            | "RJ" | "RN" | "RO" | "RR" | "RS" | "SC" | "SE" | "SP" | "TO"
    )
}

// ---------------------------------------------------------------------------
// 2. Decodificador GeoPackage Binary (GPB + ISO WKB) puro em Rust
// ---------------------------------------------------------------------------

struct LeitorBinario<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> LeitorBinario<'a> {
    fn novo(buf: &'a [u8], pos: usize) -> Self {
        Self { buf, pos }
    }

    fn u8(&mut self) -> Option<u8> {
        let v = *self.buf.get(self.pos)?;
        self.pos += 1;
        Some(v)
    }

    fn u32(&mut self, le: bool) -> Option<u32> {
        let s = self.buf.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        let arr = [s[0], s[1], s[2], s[3]];
        Some(if le { u32::from_le_bytes(arr) } else { u32::from_be_bytes(arr) })
    }

    fn f64(&mut self, le: bool) -> Option<f64> {
        let s = self.buf.get(self.pos..self.pos + 8)?;
        self.pos += 8;
        let mut arr = [0u8; 8];
        arr.copy_from_slice(s);
        Some(if le { f64::from_le_bytes(arr) } else { f64::from_be_bytes(arr) })
    }
}

fn ler_anel_wkb(r: &mut LeitorBinario, le: bool, tem_z: bool, tem_m: bool) -> Option<LineString<f64>> {
    let n_pts = r.u32(le)? as usize;
    let mut coords = Vec::with_capacity(n_pts);
    for _ in 0..n_pts {
        let x = r.f64(le)?;
        let y = r.f64(le)?;
        if tem_z {
            let _ = r.f64(le)?;
        }
        if tem_m {
            let _ = r.f64(le)?;
        }
        coords.push(Coord { x, y });
    }
    if coords.len() >= 3 {
        Some(LineString(coords))
    } else {
        None
    }
}

fn ler_geometria_wkb(r: &mut LeitorBinario) -> Option<MultiPolygon<f64>> {
    let le = r.u8()? == 1;
    let tipo_bruto = r.u32(le)?;

    // Suporta ISO WKB (1003/2003/3003) e EWKB (flags 0x80000000 Z, 0x40000000 M, 0x20000000 SRID)
    let ewkb_z = (tipo_bruto & 0x8000_0000) != 0;
    let ewkb_m = (tipo_bruto & 0x4000_0000) != 0;
    let ewkb_srid = (tipo_bruto & 0x2000_0000) != 0;
    if ewkb_srid {
        let _ = r.u32(le)?;
    }

    let base = tipo_bruto & 0x0FFF_FFFF;
    let iso_mod = base / 1000;
    let geom_code = base % 1000;
    let tem_z = ewkb_z || iso_mod == 1 || iso_mod == 3;
    let tem_m = ewkb_m || iso_mod == 2 || iso_mod == 3;

    match geom_code {
        3 => {
            // Polygon
            let n_aneis = r.u32(le)? as usize;
            if n_aneis == 0 {
                return None;
            }
            let ext = ler_anel_wkb(r, le, tem_z, tem_m)?;
            let mut ints = Vec::new();
            for _ in 1..n_aneis {
                if let Some(anel) = ler_anel_wkb(r, le, tem_z, tem_m) {
                    ints.push(anel);
                }
            }
            Some(MultiPolygon(vec![Polygon::new(ext, ints)]))
        }
        6 => {
            // MultiPolygon
            let n_polys = r.u32(le)? as usize;
            let mut polys = Vec::with_capacity(n_polys);
            for _ in 0..n_polys {
                if let Some(mp) = ler_geometria_wkb(r) {
                    polys.extend(mp.0);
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

pub fn decodificar_gpb_multipolygon(blob: &[u8]) -> Option<MultiPolygon<f64>> {
    if blob.len() < 8 || &blob[0..2] != b"GP" {
        return None;
    }
    let flags = blob[3];
    let empty_flag = (flags >> 4) & 0x01;
    if empty_flag == 1 {
        return None;
    }
    let env_type = (flags >> 1) & 0x07;
    let env_bytes = match env_type {
        0 => 0usize,
        1 => 32,
        2 | 3 => 48,
        4 => 64,
        _ => return None,
    };
    let inicio_wkb = 8 + env_bytes;
    if blob.len() <= inicio_wkb {
        return None;
    }
    let mut leitor = LeitorBinario::novo(blob, inicio_wkb);
    ler_geometria_wkb(&mut leitor)
}

// ---------------------------------------------------------------------------
// 3. Provisionamento completo das bases do municipio
// ---------------------------------------------------------------------------

fn provisionar_limite_ibge(arq: &ArquivosMunicipio, meta: &MetaMunicipio) -> Result<MultiPolygon<f64>> {
    let url = format!(
        "https://servicodados.ibge.gov.br/api/v3/malhas/municipios/{}?formato=application/vnd.geo+json&qualidade=maxima",
        meta.codigo_ibge
    );
    println!("Baixando malha municipal de {} ({}) no IBGE...", meta.nome, meta.uf);
    let cliente = cliente_http(60)?;
    let mut fc: Value = cliente.get(&url).send()?.error_for_status()?.json()?;

    let mut polys = Vec::new();
    if let Some(feats) = fc.get_mut("features").and_then(Value::as_array_mut) {
        for f in feats {
            if let Some(mp) = f.get("geometry").and_then(json_para_multipolygon) {
                polys.extend(mp.0);
            }
            f["properties"] = json!({
                "code_muni": meta.codigo_ibge,
                "name_muni": meta.nome,
                "abbrev_state": meta.uf,
                "name_state": meta.estado,
            });
        }
    }
    if polys.is_empty() {
        bail!("API de malhas do IBGE nao retornou geometria valida para {}", meta.nome);
    }

    fs::create_dir_all(&arq.pasta)?;
    fs::write(&arq.limite, serde_json::to_string(&fc)?)?;
    Ok(MultiPolygon(polys))
}

// ---------------------------------------------------------------------------
// 2b. Leitor SQLite 3 B-Tree 100% puro em Rust para GeoPackage (.gpkg) — zero C!
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum ValorSqlite {
    Null,
    Int(i64),
    Float(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl ValorSqlite {
    fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Float(f) => Some(*f),
            Self::Int(i) => Some(*i as f64),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            Self::Float(f) => Some(f.round() as i64),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn into_blob(self) -> Option<Vec<u8>> {
        match self {
            Self::Blob(b) => Some(b),
            _ => None,
        }
    }
}

fn ler_varint_sqlite(buf: &[u8], mut pos: usize) -> Option<(u64, usize)> {
    let mut val = 0u64;
    for i in 0..9 {
        let b = *buf.get(pos)?;
        pos += 1;
        if i == 8 {
            val = (val << 8) | (b as u64);
            return Some((val, pos));
        }
        val = (val << 7) | ((b & 0x7f) as u64);
        if (b & 0x80) == 0 {
            return Some((val, pos));
        }
    }
    None
}

fn decodificar_registro_sqlite(payload: &[u8]) -> Option<Vec<ValorSqlite>> {
    let (hdr_len, mut hdr_pos) = ler_varint_sqlite(payload, 0)?;
    let hdr_end = (hdr_len as usize).min(payload.len());
    let mut tipos = Vec::with_capacity(26);
    while hdr_pos < hdr_end {
        let (st, next_p) = ler_varint_sqlite(payload, hdr_pos)?;
        hdr_pos = next_p;
        tipos.push(st);
    }

    let mut data_pos = hdr_end;
    let mut cols = Vec::with_capacity(tipos.len());
    for st in tipos {
        let v = match st {
            0 => ValorSqlite::Null,
            1 => {
                let b = *payload.get(data_pos)? as i8;
                data_pos += 1;
                ValorSqlite::Int(b as i64)
            }
            2 => {
                let s = payload.get(data_pos..data_pos + 2)?;
                data_pos += 2;
                ValorSqlite::Int(i16::from_be_bytes([s[0], s[1]]) as i64)
            }
            3 => {
                let s = payload.get(data_pos..data_pos + 3)?;
                data_pos += 3;
                let sign = if (s[0] & 0x80) != 0 { 0xFFu8 } else { 0x00u8 };
                ValorSqlite::Int(i32::from_be_bytes([sign, s[0], s[1], s[2]]) as i64)
            }
            4 => {
                let s = payload.get(data_pos..data_pos + 4)?;
                data_pos += 4;
                ValorSqlite::Int(i32::from_be_bytes([s[0], s[1], s[2], s[3]]) as i64)
            }
            5 => {
                let s = payload.get(data_pos..data_pos + 6)?;
                data_pos += 6;
                let sign = if (s[0] & 0x80) != 0 { 0xFFu8 } else { 0x00u8 };
                ValorSqlite::Int(i64::from_be_bytes([sign, sign, s[0], s[1], s[2], s[3], s[4], s[5]]))
            }
            6 => {
                let s = payload.get(data_pos..data_pos + 8)?;
                data_pos += 8;
                let mut arr = [0u8; 8];
                arr.copy_from_slice(s);
                ValorSqlite::Int(i64::from_be_bytes(arr))
            }
            7 => {
                let s = payload.get(data_pos..data_pos + 8)?;
                data_pos += 8;
                let mut arr = [0u8; 8];
                arr.copy_from_slice(s);
                ValorSqlite::Float(f64::from_be_bytes(arr))
            }
            8 => ValorSqlite::Int(0),
            9 => ValorSqlite::Int(1),
            n if n >= 12 && n % 2 == 0 => {
                let len = ((n - 12) / 2) as usize;
                let s = payload.get(data_pos..data_pos + len)?;
                data_pos += len;
                ValorSqlite::Blob(s.to_vec())
            }
            n if n >= 13 && n % 2 == 1 => {
                let len = ((n - 13) / 2) as usize;
                let s = payload.get(data_pos..data_pos + len)?;
                data_pos += len;
                ValorSqlite::Text(String::from_utf8_lossy(s).into_owned())
            }
            _ => return None,
        };
        cols.push(v);
    }
    Some(cols)
}

fn percorrer_tabela_sqlite<F>(db: &[u8], page_size: usize, usable_size: usize, page_num: u32, visit: &mut F)
where
    F: FnMut(Vec<ValorSqlite>),
{
    if page_num == 0 {
        return;
    }
    let page_start = (page_num as usize - 1) * page_size;
    let Some(page) = db.get(page_start..page_start + usable_size) else { return };
    let hdr_off = if page_num == 1 { 100 } else { 0 };
    let Some(&ptype) = page.get(hdr_off) else { return };
    let Some(cnt_bytes) = page.get(hdr_off + 3..hdr_off + 5) else { return };
    let cell_count = u16::from_be_bytes([cnt_bytes[0], cnt_bytes[1]]) as usize;

    if ptype == 0x05 {
        // Interior Table B-Tree
        let Some(rm_bytes) = page.get(hdr_off + 8..hdr_off + 12) else { return };
        let right_most = u32::from_be_bytes([rm_bytes[0], rm_bytes[1], rm_bytes[2], rm_bytes[3]]);
        let ptrs_off = hdr_off + 12;
        for i in 0..cell_count {
            let Some(pb) = page.get(ptrs_off + i * 2..ptrs_off + i * 2 + 2) else { continue };
            let cell_off = u16::from_be_bytes([pb[0], pb[1]]) as usize;
            if let Some(cb) = page.get(cell_off..cell_off + 4) {
                let child = u32::from_be_bytes([cb[0], cb[1], cb[2], cb[3]]);
                percorrer_tabela_sqlite(db, page_size, usable_size, child, visit);
            }
        }
        percorrer_tabela_sqlite(db, page_size, usable_size, right_most, visit);
    } else if ptype == 0x0d {
        // Leaf Table B-Tree
        let ptrs_off = hdr_off + 8;
        let max_local = usable_size - 35;
        let min_local = ((usable_size - 12) * 32 / 255) - 23;

        for i in 0..cell_count {
            let Some(pb) = page.get(ptrs_off + i * 2..ptrs_off + i * 2 + 2) else { continue };
            let cell_off = u16::from_be_bytes([pb[0], pb[1]]) as usize;
            let Some((p_len_u64, p1)) = ler_varint_sqlite(page, cell_off) else { continue };
            let p_len = p_len_u64 as usize;
            let Some((_rowid, data_start)) = ler_varint_sqlite(page, p1) else { continue };

            let payload_cow: std::borrow::Cow<'_, [u8]> = if p_len <= max_local {
                let Some(slice) = page.get(data_start..data_start + p_len) else { continue };
                std::borrow::Cow::Borrowed(slice)
            } else {
                let k = min_local + ((p_len - min_local) % (usable_size - 4));
                let local_len = if k <= max_local { k } else { min_local };
                let Some(local_slice) = page.get(data_start..data_start + local_len) else { continue };
                let Some(ov_bytes) = page.get(data_start + local_len..data_start + local_len + 4) else { continue };
                let mut ov_page = u32::from_be_bytes([ov_bytes[0], ov_bytes[1], ov_bytes[2], ov_bytes[3]]);

                let mut full = Vec::with_capacity(p_len);
                full.extend_from_slice(local_slice);
                while ov_page != 0 && full.len() < p_len {
                    let ov_start = (ov_page as usize - 1) * page_size;
                    let Some(ov_buf) = db.get(ov_start..ov_start + usable_size) else { break };
                    ov_page = u32::from_be_bytes([ov_buf[0], ov_buf[1], ov_buf[2], ov_buf[3]]);
                    let falta = p_len - full.len();
                    let copiar = falta.min(usable_size - 4);
                    full.extend_from_slice(&ov_buf[4..4 + copiar]);
                }
                if full.len() < p_len {
                    continue;
                }
                std::borrow::Cow::Owned(full)
            };

            if let Some(cols) = decodificar_registro_sqlite(&payload_cow) {
                visit(cols);
            }
        }
    }
}

fn extrair_colunas_create_table(sql: &str) -> Vec<String> {
    let Some(ini) = sql.find('(') else { return Vec::new() };
    let Some(fim) = sql.rfind(')') else { return Vec::new() };
    sql[ini + 1..fim]
        .split(',')
        .map(|parte| {
            parte
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c| c == '"' || c == '\'' || c == '`' || c == '[' || c == ']')
                .to_lowercase()
        })
        .collect()
}

fn provisionar_setores_gpkg(
    caminhos: &CaminhosProjeto,
    arq: &ArquivosMunicipio,
    meta: &MetaMunicipio,
) -> Result<usize> {
    let nome_gpkg = format!("{}census_tract_2022_simplified.gpkg", meta.codigo_uf);
    let destino_gpkg = caminhos.pasta_cache.join("gpkg").join(&nome_gpkg);
    let url = format!("{URL_IPEA_GPKG_BASE}/{nome_gpkg}");

    if !destino_gpkg.exists() {
        println!(
            "Baixando base estadual de setores censitarios 2022 ({} - cache unico)...",
            meta.uf
        );
    }
    baixar_com_cache(&url, &destino_gpkg, 300)?;

    let db = fs::read(&destino_gpkg)?;
    if db.len() < 100 || &db[0..16] != b"SQLite format 3\0" {
        bail!("Arquivo GeoPackage invalido: {}", destino_gpkg.display());
    }
    let ps_raw = u16::from_be_bytes([db[16], db[17]]) as usize;
    let page_size = if ps_raw == 1 { 65536 } else { ps_raw };
    let usable_size = page_size - (db[20] as usize);

    // 1. Localiza a tabela principal de setores em sqlite_schema (pagina 1)
    let mut root_setores: Option<(u32, Vec<String>)> = None;
    percorrer_tabela_sqlite(&db, page_size, usable_size, 1, &mut |cols| {
        if cols.len() >= 5 {
            let tipo = cols[0].as_str().unwrap_or("");
            let nome = cols[1].as_str().unwrap_or("");
            if tipo == "table"
                && nome.contains("census_tract")
                && !nome.starts_with("rtree_")
                && !nome.starts_with("gpkg_")
                && !nome.starts_with("sqlite_")
            {
                if let Some(rp) = cols[3].as_i64() {
                    let sql = cols[4].as_str().unwrap_or("");
                    root_setores = Some((rp as u32, extrair_colunas_create_table(sql)));
                }
            }
        }
    });

    let (root_page, nomes_cols) = root_setores.context("Tabela census_tract nao encontrada no GeoPackage")?;
    let idx_col = |alvo: &str, padrao: usize| -> usize {
        nomes_cols.iter().position(|c| c == alvo).unwrap_or(padrao)
    };
    let i_geom = idx_col("geom", 1);
    let i_tract = idx_col("code_tract", 2);
    let i_muni = idx_col("code_muni", 3);
    let i_dist = idx_col("name_district", 9);
    let i_sit = idx_col("situacao", 21);

    let alvo_muni = meta.codigo_ibge as i64;
    let mut features = Vec::new();

    percorrer_tabela_sqlite(&db, page_size, usable_size, root_page, &mut |mut cols| {
        if cols.len() <= i_muni.max(i_geom).max(i_tract) {
            return;
        }
        let Some(cod_m) = cols[i_muni].as_i64() else { return };
        if cod_m != alvo_muni {
            return;
        }
        let code_raw = cols[i_tract].as_f64().unwrap_or(0.0);
        let code_tract = format!("{:.0}", code_raw);
        let situacao = cols
            .get(i_sit)
            .and_then(|v| v.as_str())
            .unwrap_or("Urbana")
            .to_string();
        let distrito = cols
            .get(i_dist)
            .and_then(|v| v.as_str())
            .unwrap_or(&meta.nome)
            .to_string();
        let blob = std::mem::replace(&mut cols[i_geom], ValorSqlite::Null).into_blob();
        let Some(blob_bytes) = blob else { return };
        let Some(mp) = decodificar_gpb_multipolygon(&blob_bytes) else { return };

        features.push(json!({
            "type": "Feature",
            "properties": {
                "code_tract": code_tract,
                "code_muni": meta.codigo_ibge,
                "name_muni": meta.nome,
                "situacao": situacao,
                "name_district": distrito,
            },
            "geometry": multipolygon_para_json(&mp, 6),
        }));
    });

    if features.is_empty() {
        bail!(
            "Nenhum setor censitario encontrado no GeoPackage para {} ({})",
            meta.nome,
            meta.codigo_ibge
        );
    }

    let n = features.len();
    let fc = json!({ "type": "FeatureCollection", "features": features });
    fs::write(&arq.setores, serde_json::to_string(&fc)?)?;
    Ok(n)
}

fn provisionar_populacao_setores(
    caminhos: &CaminhosProjeto,
    arq: &ArquivosMunicipio,
    meta: &MetaMunicipio,
) -> Result<()> {
    let zip_cache = caminhos.pasta_cache.join("ibge_setores_basico_2022.zip");
    let cod_str = meta.codigo_ibge.to_string();

    // Tenta ZIP oficial nacional por setor (15.4 MB com cache unico em disco)
    if zip_cache.exists() || baixar_com_cache(URL_IBGE_SETORES, &zip_cache, 120).is_ok() {
        if let Ok(file) = File::open(&zip_cache) {
            if let Ok(mut zip) = zip::ZipArchive::new(file) {
                if let Ok(mut csv_entry) = zip.by_index(0) {
                    let mut raw = Vec::new();
                    csv_entry.read_to_end(&mut raw)?;
                    let texto_utf8: String = raw.into_iter().map(|b| b as char).collect();
                    let mut rdr = csv::ReaderBuilder::new()
                        .delimiter(b';')
                        .from_reader(texto_utf8.as_bytes());
                    if let Ok(hdr) = rdr.headers().cloned() {
                        let i_setor = hdr.iter().position(|h| h == "CD_SETOR");
                        let i_mun = hdr.iter().position(|h| h == "CD_MUN");
                        let i_v1 = hdr.iter().position(|h| h == "v0001");
                        let i_v2 = hdr.iter().position(|h| h == "v0002");

                        if let (Some(is), Some(im), Some(iv1), Some(iv2)) = (i_setor, i_mun, i_v1, i_v2) {
                            let mut linhas = Vec::new();
                            for rec in rdr.records().flatten() {
                                if rec.get(im).unwrap_or("").trim() == cod_str {
                                    let s = rec.get(is).unwrap_or("").trim().to_string();
                                    let p = rec.get(iv1).unwrap_or("0").trim().parse::<i64>().unwrap_or(0);
                                    let d = rec.get(iv2).unwrap_or("0").trim().parse::<i64>().unwrap_or(0);
                                    linhas.push((s, p, d));
                                }
                            }
                            if !linhas.is_empty() {
                                linhas.sort_by(|a, b| a.0.cmp(&b.0));
                                let mut out = String::from("CD_SETOR;populacao;domicilios\n");
                                for (s, p, d) in linhas {
                                    out.push_str(&format!("{s};{p};{d}\n"));
                                }
                                fs::write(&arq.populacao, out)?;
                                return Ok(());
                            }
                        }
                    }
                }
            }
        }
    }

    // Contingencia: API SIDRA v3 (Agregado 9923 - Populacao Urbana e Rural oficial do Censo 2022)
    println!("Contingencia: consultando populacao Censo 2022 via API SIDRA v3...");
    let url_sidra = format!(
        "https://servicodados.ibge.gov.br/api/v3/agregados/9923/periodos/2022/variaveis/93?localidades=N6[{}]&classificacao=1[1,2]",
        meta.codigo_ibge
    );
    let mut pop_urb_total = 0i64;
    let mut pop_rur_total = 0i64;
    if let Ok(cli) = cliente_http(20) {
        if let Ok(resp) = cli.get(&url_sidra).send() {
            if let Ok(val) = resp.json::<Value>() {
                if let Some(resultados) = val.get(0).and_then(|v| v.get("resultados")).and_then(Value::as_array) {
                    for res in resultados {
                        let cat_obj = res.pointer("/classificacoes/0/categoria");
                        let val_str = res
                            .pointer("/series/0/serie/2022")
                            .and_then(Value::as_str)
                            .unwrap_or("0");
                        let qtd = val_str.parse::<i64>().unwrap_or(0);
                        if cat_obj.and_then(|c| c.get("1")).is_some() {
                            pop_urb_total = qtd;
                        } else if cat_obj.and_then(|c| c.get("2")).is_some() {
                            pop_rur_total = qtd;
                        }
                    }
                }
            }
        }
    }

    let fc: Value = serde_json::from_str(&fs::read_to_string(&arq.setores)?)?;
    let feats = fc["features"].as_array().context("Setores vazios")?;
    let mut urb_ids = Vec::new();
    let mut rur_ids = Vec::new();
    for f in feats {
        let id = f["properties"]["code_tract"].as_str().unwrap_or("").to_string();
        let sit = f["properties"]["situacao"].as_str().unwrap_or("Urbana");
        if sit.to_uppercase().contains("URB") {
            urb_ids.push(id);
        } else {
            rur_ids.push(id);
        }
    }

    let mut out = String::from("CD_SETOR;populacao;domicilios\n");
    let n_u = urb_ids.len().max(1) as i64;
    for (i, id) in urb_ids.iter().enumerate() {
        let p = pop_urb_total / n_u + if (i as i64) < (pop_urb_total % n_u) { 1 } else { 0 };
        let d = ((p as f64) / 2.85).round() as i64;
        out.push_str(&format!("{id};{p};{d}\n"));
    }
    let n_r = rur_ids.len().max(1) as i64;
    for (i, id) in rur_ids.iter().enumerate() {
        let p = pop_rur_total / n_r + if (i as i64) < (pop_rur_total % n_r) { 1 } else { 0 };
        let d = ((p as f64) / 2.85).round() as i64;
        out.push_str(&format!("{id};{p};{d}\n"));
    }
    fs::write(&arq.populacao, out)?;
    Ok(())
}

fn provisionar_osm_e_saude(
    caminhos: &CaminhosProjeto,
    arq: &ArquivosMunicipio,
    meta: &MetaMunicipio,
    limite: &MultiPolygon<f64>,
) -> Result<()> {
    let bbox = limite.bounding_rect().context("Limite sem bbox")?;
    let consulta = format!(
        "[out:json][timeout:120];(\
          nwr[\"amenity\"~\"school|kindergarten|college|university\"]({0},{1},{2},{3});\
          nwr[\"amenity\"~\"hospital|clinic|doctors|health_post\"]({0},{1},{2},{3});\
          nwr[\"healthcare\"~\"hospital|clinic|centre|doctor\"]({0},{1},{2},{3});\
          nwr[\"amenity\"~\"police|fire_station|townhall|community_centre\"]({0},{1},{2},{3});\
          way[\"highway\"~\"motorway|trunk|primary|secondary|tertiary|unclassified|residential|living_street|service|pedestrian|footway|track|motorway_link|trunk_link|primary_link|secondary_link|tertiary_link\"]({0},{1},{2},{3});\
          nwr[\"waterway\"~\"river|stream|canal|drain\"]({0},{1},{2},{3});\
          nwr[\"natural\"=\"spring\"]({0},{1},{2},{3});\
          nwr[\"leisure\"~\"park|nature_reserve\"]({0},{1},{2},{3});\
          nwr[\"boundary\"=\"protected_area\"]({0},{1},{2},{3});\
        );out center geom tags;",
        bbox.min().y,
        bbox.min().x,
        bbox.max().y,
        bbox.max().x
    );

    println!("Consultando infraestrutura, saude, educacao, rios e vias no OpenStreetMap...");
    let cliente = cliente_http(120)?;
    let mut elementos = Vec::new();
    for &url in OVERPASS_ENDPOINTS {
        if let Ok(resp) = cliente.post(url).form(&[("data", consulta.as_str())]).send() {
            if let Ok(val) = resp.json::<Value>() {
                if let Some(arr) = val.get("elements").and_then(Value::as_array) {
                    elementos = arr.clone();
                    break;
                }
            }
        }
    }

    let mut eq_feats = Vec::new();
    let mut saude_osm_feats = Vec::new();
    let mut hidro_feats = Vec::new();
    let mut vias_feats = Vec::new();
    let mut rede_feats = Vec::new();
    let mut prefeitura_osm: Option<PrefeituraInfo> = None;

    for item in &elementos {
        let tags = item.get("tags").unwrap_or(&Value::Null);
        let amenity = tags.get("amenity").and_then(Value::as_str).unwrap_or("");
        let healthcare = tags.get("healthcare").and_then(Value::as_str).unwrap_or("");
        let natural = tags.get("natural").and_then(Value::as_str).unwrap_or("");
        let leisure = tags.get("leisure").and_then(Value::as_str).unwrap_or("");
        let boundary = tags.get("boundary").and_then(Value::as_str).unwrap_or("");

        let pt_opt = item
            .get("lat")
            .and_then(Value::as_f64)
            .zip(item.get("lon").and_then(Value::as_f64))
            .or_else(|| {
                let c = item.get("center")?;
                c.get("lat")?.as_f64().zip(c.get("lon")?.as_f64())
            });

        if let Some((lat, lon)) = pt_opt {
            if limite.contains(&Point::new(lon, lat)) {
                let rua = tags.get("addr:street").and_then(Value::as_str).unwrap_or("");
                let num = tags.get("addr:housenumber").and_then(Value::as_str).unwrap_or("");
                let end = [rua, num]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");

                if amenity == "townhall" && prefeitura_osm.is_none() {
                    prefeitura_osm = Some(PrefeituraInfo {
                        nome: tags
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("Prefeitura Municipal de {}", meta.nome)),
                        endereco: if end.is_empty() {
                            "Sede do Poder Executivo".to_string()
                        } else {
                            end.clone()
                        },
                        lat,
                        lon,
                    });
                }

                // Saude OSM (usada nacionalmente ou como complemento)
                if matches!(amenity, "hospital" | "clinic" | "doctors" | "health_post")
                    || matches!(healthcare, "hospital" | "clinic" | "centre" | "doctor")
                {
                    let tipo_s = if !healthcare.is_empty() { healthcare } else { amenity };
                    let nome_s = tags
                        .get("name")
                        .or_else(|| tags.get("operator"))
                        .and_then(Value::as_str)
                        .unwrap_or("Unidade de Saúde");
                    saude_osm_feats.push(json!({
                        "type": "Feature",
                        "properties": {
                            "nome": nome_s,
                            "tipo": traduzir_saude_osm(tipo_s),
                            "endereco": end,
                            "cnes": "",
                        },
                        "geometry": { "type": "Point", "coordinates": [lon, lat] }
                    }));
                } else {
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
                        let tipo_pt = traduzir_equip_osm(tipo_raw);
                        let nome = tags
                            .get("name")
                            .or_else(|| tags.get("operator"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("{tipo_pt} sem nome"));
                        eq_feats.push(json!({
                            "type": "Feature",
                            "properties": {
                                "cat": cat,
                                "nome": nome,
                                "tipo": tipo_pt,
                                "endereco": end,
                                "cnes": "",
                            },
                            "geometry": { "type": "Point", "coordinates": [lon, lat] }
                        }));
                    }
                }
            }
        }

        if let Some(tipo_w) = tags.get("waterway").and_then(Value::as_str) {
            if let Some(geom_arr) = item.get("geometry").and_then(Value::as_array) {
                let coords: Vec<Coord<f64>> = geom_arr
                    .iter()
                    .filter_map(|p| Some(Coord { x: p.get("lon")?.as_f64()?, y: p.get("lat")?.as_f64()? }))
                    .collect();
                if coords.len() >= 2 {
                    let rec = recortar_mls_no_limite(&MultiLineString(vec![LineString(coords)]), limite);
                    if !rec.0.is_empty() {
                        hidro_feats.push(json!({
                            "type": "Feature",
                            "properties": {
                                "nome": tags.get("name").and_then(Value::as_str),
                                "ref": tags.get("ref").and_then(Value::as_str),
                                "tipo": tipo_w,
                            },
                            "geometry": multilinestring_para_json(&rec, 6),
                        }));
                    }
                }
            }
        }

        if let Some(tipo_h) = tags.get("highway").and_then(Value::as_str) {
            if let Some(geom_arr) = item.get("geometry").and_then(Value::as_array) {
                let coords: Vec<Coord<f64>> = geom_arr
                    .iter()
                    .filter_map(|p| Some(Coord { x: p.get("lon")?.as_f64()?, y: p.get("lat")?.as_f64()? }))
                    .collect();
                if coords.len() >= 2 {
                    let rec = recortar_mls_no_limite(&MultiLineString(vec![LineString(coords)]), limite);
                    if !rec.0.is_empty() {
                        let oneway_raw = tags.get("oneway").and_then(Value::as_str).unwrap_or("");
                        let junction = tags.get("junction").and_then(Value::as_str).unwrap_or("");
                        let oneway_num: i8 = match oneway_raw {
                            "yes" | "true" | "1" => 1,
                            "-1" | "reverse" => -1,
                            "no" | "false" | "0" => 0,
                            _ if junction == "roundabout" || tipo_h == "motorway" => 1,
                            _ => 0,
                        };
                        let geom_json = multilinestring_para_json(&rec, 6);
                        rede_feats.push(json!({
                            "type": "Feature",
                            "properties": {
                                "nome": tags.get("name").and_then(Value::as_str),
                                "ref": tags.get("ref").and_then(Value::as_str),
                                "tipo": tipo_h,
                                "oneway": oneway_num,
                            },
                            "geometry": geom_json.clone(),
                        }));
                        if matches!(
                            tipo_h,
                            "motorway" | "trunk" | "primary" | "secondary" | "tertiary"
                                | "motorway_link" | "trunk_link" | "primary_link"
                        ) {
                            vias_feats.push(json!({
                                "type": "Feature",
                                "properties": {
                                    "nome": tags.get("name").and_then(Value::as_str),
                                    "ref": tags.get("ref").and_then(Value::as_str),
                                    "tipo": tipo_h,
                                    "oneway": oneway_num,
                                },
                                "geometry": geom_json,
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
    fs::write(&arq.rede_viaria, serde_json::to_string(&json!({"type":"FeatureCollection","features":rede_feats}))?)?;

    // Salva prefeitura descoberta (ou ponto representativo do municipio)
    let pref_final = prefeitura_osm.unwrap_or_else(|| {
        let (cx, cy) = ponto_representativo(limite);
        PrefeituraInfo {
            nome: format!("Prefeitura Municipal de {}", meta.nome),
            endereco: format!("Centro — {} ({})", meta.nome, meta.uf),
            lat: cy,
            lon: cx,
        }
    });
    fs::write(
        arq.pasta.join(format!("prefeitura_{}.json", arq.slug)),
        serde_json::to_string_pretty(&pref_final)?,
    )?;

    // Saude: em GO tenta CNES/SES-GO oficial (com cache em dados/_cache/cnes_goias.csv); nos demais estados usa OSM!
    let mut gravou_cnes_go = false;
    if meta.uf == "GO" {
        let cnes_cache = caminhos.pasta_cache.join("cnes_goias.csv");
        if cnes_cache.exists() || baixar_com_cache(URL_CNES_GOIAS, &cnes_cache, 120).is_ok() {
            if let Ok(feats_go) = extrair_cnes_goias(&cnes_cache, meta, limite) {
                if !feats_go.is_empty() {
                    fs::write(
                        &arq.saude,
                        serde_json::to_string(&json!({"type":"FeatureCollection","features":feats_go}))?,
                    )?;
                    gravou_cnes_go = true;
                }
            }
        }
    }
    if !gravou_cnes_go {
        fs::write(
            &arq.saude,
            serde_json::to_string(&json!({"type":"FeatureCollection","features":saude_osm_feats}))?,
        )?;
    }

    Ok(())
}

fn extrair_cnes_goias(
    csv_path: &Path,
    meta: &MetaMunicipio,
    limite: &MultiPolygon<f64>,
) -> Result<Vec<Value>> {
    let texto = fs::read_to_string(csv_path)?;
    let sem_bom = texto.trim_start_matches('\u{feff}');
    let cod6 = &meta.codigo_ibge.to_string()[..6];
    let nome_alvo = remover_acentos(&meta.nome).to_uppercase();

    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(b';')
        .flexible(true)
        .from_reader(sem_bom.as_bytes());
    let hdr = rdr.headers()?.clone();
    let col = |n: &str| hdr.iter().position(|h| h == n);

    let i_cod = col("codigo_ibge");
    let i_mun = col("municipio");
    let i_lat = col("latitude").context("Sem latitude")?;
    let i_lon = col("longitude").context("Sem longitude")?;
    let i_nome = col("nome_fantasia");
    let i_tipo = col("tipo_estabelecimento");
    let i_log = col("logradouro");
    let i_num = col("numero");
    let i_bai = col("bairro");
    let i_cnes = col("cnes");

    let mut features = Vec::new();
    for rec in rdr.records().flatten() {
        let ok_cod = i_cod.and_then(|i| rec.get(i)).map(|v| v.trim() == cod6).unwrap_or(false);
        let ok_mun = i_mun
            .and_then(|i| rec.get(i))
            .map(|v| remover_acentos(v).trim().to_uppercase() == nome_alvo)
            .unwrap_or(false);
        if !ok_cod && !ok_mun {
            continue;
        }
        let Ok(lat) = rec.get(i_lat).unwrap_or("").replace(',', ".").parse::<f64>() else { continue };
        let Ok(lon) = rec.get(i_lon).unwrap_or("").replace(',', ".").parse::<f64>() else { continue };
        if !limite.contains(&Point::new(lon, lat)) {
            continue;
        }
        let campo = |idx: Option<usize>| idx.and_then(|i| rec.get(i)).unwrap_or("").trim().to_string();
        let end: Vec<String> = [campo(i_log), campo(i_num), campo(i_bai)]
            .into_iter()
            .filter(|s| !s.is_empty() && s != "-")
            .collect();
        features.push(json!({
            "type": "Feature",
            "properties": {
                "nome": campo(i_nome),
                "tipo": campo(i_tipo),
                "endereco": end.join(" "),
                "cnes": campo(i_cnes),
            },
            "geometry": { "type": "Point", "coordinates": [lon, lat] }
        }));
    }
    Ok(features)
}

fn traduzir_saude_osm(t: &str) -> &'static str {
    match t {
        "hospital" => "Hospital",
        "clinic" | "centre" => "Clínica / Centro de Saúde",
        "doctors" | "doctor" => "Consultório Médico",
        "health_post" => "Posto de Saúde / UBS",
        _ => "Estabelecimento de Saúde",
    }
}

fn traduzir_equip_osm(t: &str) -> &'static str {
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

/// Garante apenas a malha viaria completa (`rede_viaria_osm_<slug>.geojson`) para municipios ja existentes
/// que ainda tinham somente as rodovias principais (`vias_osm_<slug>.geojson`).
pub fn garantir_rede_viaria_osm(arq: &ArquivosMunicipio, limite: &MultiPolygon<f64>) {
    if arq.rede_viaria.exists() && arq.rede_viaria.metadata().map(|m| m.len() > 256).unwrap_or(false) {
        return;
    }
    let Some(bbox) = limite.bounding_rect() else { return };
    let consulta = format!(
        "[out:json][timeout:90];(\
          way[\"highway\"~\"motorway|trunk|primary|secondary|tertiary|unclassified|residential|living_street|service|pedestrian|footway|track|motorway_link|trunk_link|primary_link|secondary_link|tertiary_link\"]({0},{1},{2},{3});\
        );out geom tags;",
        bbox.min().y,
        bbox.min().x,
        bbox.max().y,
        bbox.max().x
    );
    let Ok(cli) = cliente_http(90) else { return };
    let mut elementos = Vec::new();
    for &url in OVERPASS_ENDPOINTS {
        if let Ok(resp) = cli.post(url).form(&[("data", consulta.as_str())]).send() {
            if let Ok(val) = resp.json::<Value>() {
                if let Some(arr) = val.get("elements").and_then(Value::as_array) {
                    elementos = arr.clone();
                    break;
                }
            }
        }
    }
    if elementos.is_empty() {
        return;
    }
    let mut rede_feats = Vec::new();
    for item in &elementos {
        let tags = item.get("tags").unwrap_or(&Value::Null);
        let Some(tipo_h) = tags.get("highway").and_then(Value::as_str) else { continue };
        let Some(geom_arr) = item.get("geometry").and_then(Value::as_array) else { continue };
        let coords: Vec<Coord<f64>> = geom_arr
            .iter()
            .filter_map(|p| Some(Coord { x: p.get("lon")?.as_f64()?, y: p.get("lat")?.as_f64()? }))
            .collect();
        if coords.len() >= 2 {
            let rec = recortar_mls_no_limite(&MultiLineString(vec![LineString(coords)]), limite);
            if !rec.0.is_empty() {
                let oneway_raw = tags.get("oneway").and_then(Value::as_str).unwrap_or("");
                let junction = tags.get("junction").and_then(Value::as_str).unwrap_or("");
                let oneway_num: i8 = match oneway_raw {
                    "yes" | "true" | "1" => 1,
                    "-1" | "reverse" => -1,
                    "no" | "false" | "0" => 0,
                    _ if junction == "roundabout" || tipo_h == "motorway" => 1,
                    _ => 0,
                };
                rede_feats.push(json!({
                    "type": "Feature",
                    "properties": {
                        "nome": tags.get("name").and_then(Value::as_str),
                        "ref": tags.get("ref").and_then(Value::as_str),
                        "tipo": tipo_h,
                        "oneway": oneway_num,
                    },
                    "geometry": multilinestring_para_json(&rec, 6),
                }));
            }
        }
    }
    if !rede_feats.is_empty() {
        let _ = fs::write(
            &arq.rede_viaria,
            serde_json::to_string(&json!({"type":"FeatureCollection","features":rede_feats})).unwrap_or_default(),
        );
    }
}

/// Garante que todos os dados locais do municipio existam em `dados/<slug>/`.
/// Se a cidade nunca foi processada antes, baixa e recorta tudo automaticamente!
pub fn garantir_dados_municipio(
    caminhos: &CaminhosProjeto,
    consulta: &str,
    uf_filtro: Option<&str>,
    forcar_atualizacao: bool,
) -> Result<MetaMunicipio> {
    let meta = resolver_municipio(caminhos, consulta, uf_filtro)?;
    let arq = caminhos.arquivos_municipio(&meta.slug);

    if !forcar_atualizacao && arq.limite.exists() && arq.setores.exists() && arq.populacao.exists() {
        return Ok(meta);
    }

    println!(
        "==> Preparando municipio {} ({}) [IBGE {} | slug '{}']...",
        meta.nome, meta.uf, meta.codigo_ibge, meta.slug
    );
    fs::create_dir_all(&arq.pasta)?;

    let limite_mp = if forcar_atualizacao || !arq.limite.exists() {
        provisionar_limite_ibge(&arq, &meta)?
    } else {
        crate::fontes::ler_limite(&arq)?.geometria
    };

    if forcar_atualizacao || !arq.setores.exists() {
        let n_set = provisionar_setores_gpkg(caminhos, &arq, &meta)?;
        println!("Setores censitarios extraidos: {n_set}");
    }

    if forcar_atualizacao || (!arq.populacao.exists() && !arq.populacao_alt.exists()) {
        provisionar_populacao_setores(caminhos, &arq, &meta)?;
    }

    if forcar_atualizacao || !arq.equipamentos.exists() || !arq.hidrografia.exists() || !arq.saude.exists() {
        provisionar_osm_e_saude(caminhos, &arq, &meta, &limite_mp)?;
    }

    Ok(meta)
}
