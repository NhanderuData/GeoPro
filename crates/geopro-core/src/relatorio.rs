//! Gerador nativo em Rust do Laudo / Relatorio Executivo Municipal (HTML A4/PDF + Markdown)
//! e exportador tabular/vetorial (CSV UTF-8 BOM `;` para Excel e GeoJSON RFC 7946 para QGIS/ArcGIS).

use crate::config::CaminhosProjeto;
use crate::painel::montar_dados_painel;
use anyhow::Result;
use chrono::Local;
use serde_json::{json, Value};
use std::fs;

fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn fmt_int(n: i64) -> String {
    let neg = n < 0;
    let s = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    let rev: String = out.chars().rev().collect();
    if neg { format!("-{rev}") } else { rev }
}

fn fmt_pct(frac: f64) -> String {
    format!("{:.1}%", (frac * 100.0).clamp(0.0, 100.0)).replace('.', ",")
}

fn fmt_dec(v: f64, casas: usize) -> String {
    format!("{:.prec$}", v, prec = casas).replace('.', ",")
}

fn celula_csv(val: Option<&Value>) -> String {
    let Some(v) = val else { return String::new() };
    let bruto = match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(f) = n.as_f64() {
                format!("{f}").replace('.', ",")
            } else {
                n.to_string()
            }
        }
        Value::Bool(b) => b.to_string(),
        _ => v.to_string(),
    };
    if bruto.contains(';') || bruto.contains('"') || bruto.contains('\n') {
        format!("\"{}\"", bruto.replace('"', "\"\""))
    } else {
        bruto
    }
}

/// Gera a planilha CSV completa dos setores censitarios (com BOM UTF-8 e separador `;` nativo do Excel PT-BR).
pub fn gerar_csv_setores(dados_painel: &Value) -> String {
    let colunas = [
        ("id", "CD_SETOR"),
        ("situacao", "SITUACAO"),
        ("distrito", "DISTRITO"),
        ("area_km2", "AREA_KM2"),
        ("populacao", "POPULACAO_2022"),
        ("domicilios", "DOMICILIOS_2022"),
        ("densidade", "DENSIDADE_HAB_KM2"),
        ("hab_dom", "MORADORES_POR_DOM"),
        ("criancas_0_14", "CRIANCAS_0_14"),
        ("jovens_15_29", "JOVENS_15_29"),
        ("adultos_30_59", "ADULTOS_30_59"),
        ("idosos_60_mais", "IDOSOS_60_MAIS"),
        ("pct_criancas", "PROP_CRIANCAS"),
        ("pct_idosos", "PROP_IDOSOS"),
        ("indice_envelhecimento", "INDICE_ENVELHECIMENTO"),
        ("pct_agua_rede", "PROP_AGUA_REDE"),
        ("pct_esgoto_rede", "PROP_ESGOTO_ADEQUADO"),
        ("pct_coleta_lixo", "PROP_COLETA_LIXO"),
        ("pct_banheiro", "PROP_BANHEIRO_EXCLUSIVO"),
        ("indice_saneamento", "INDICE_SANEAMENTO"),
        ("cob_saude_caminhada", "COB_SAUDE_15MIN_PE"),
        ("tempo_saude_pe_min", "TEMPO_SAUDE_PE_MIN"),
        ("cob_saude_ambulancia", "COB_SAUDE_10MIN_AMB"),
        ("cob_saude", "COB_SAUDE_RAIO_1500M"),
        ("classe_saude_caminhada", "CLASSE_SAUDE_15MIN"),
        ("cob_educacao_caminhada", "COB_EDUCACAO_15MIN_PE"),
        ("tempo_edu_pe_min", "TEMPO_EDUCACAO_PE_MIN"),
        ("cob_educacao", "COB_EDUCACAO_RAIO_1500M"),
        ("classe_educacao_caminhada", "CLASSE_EDUCACAO_15MIN"),
        ("pct_vegetacao", "PROP_VEGETACAO_NATIVA_10M"),
        ("pct_agro", "PROP_AGROPECUARIA_10M"),
        ("pct_urbano_sat", "PROP_MANCHA_URBANA_10M"),
        ("uso_dominante", "USO_SOLO_PREDOMINANTE"),
        ("alt_media", "ALTITUDE_MEDIA_M"),
        ("decl_media", "DECLIVIDADE_MEDIA_PCT"),
    ];

    let mut out = String::from("\u{feff}");
    out.push_str(
        &colunas
            .iter()
            .map(|(_, titulo)| *titulo)
            .collect::<Vec<_>>()
            .join(";"),
    );
    out.push_str("\r\n");

    if let Some(feats) = dados_painel.pointer("/setores/features").and_then(Value::as_array) {
        for f in feats {
            let props = f.get("properties").unwrap_or(&Value::Null);
            let linha: Vec<String> = colunas
                .iter()
                .map(|(chave, _)| celula_csv(props.get(*chave)))
                .collect();
            out.push_str(&linha.join(";"));
            out.push_str("\r\n");
        }
    }
    out
}

/// Gera o GeoJSON enriquecido dos setores censitarios (RFC 7946 CRS84) pronto para abrir no QGIS / ArcGIS.
pub fn gerar_geojson_setores_qgis(dados_painel: &Value, slug: &str) -> Value {
    let feats = dados_painel
        .pointer("/setores/features")
        .cloned()
        .unwrap_or_else(|| json!([]));
    json!({
        "type": "FeatureCollection",
        "name": format!("setores_{slug}_geopro_2022"),
        "crs": {
            "type": "name",
            "properties": { "name": "urn:ogc:def:crs:OGC:1.3:CRS84" }
        },
        "features": feats,
    })
}

/// Monta o HTML completo do Laudo / Relatorio Executivo Municipal diagramado em A4 para Impressao / PDF.
pub fn gerar_html_relatorio_executivo(d: &Value) -> String {
    let nome = d.pointer("/municipio/nome").and_then(Value::as_str).unwrap_or("Município");
    let uf = d.pointer("/municipio/uf").and_then(Value::as_str).unwrap_or("BR");
    let estado = d.pointer("/municipio/estado").and_then(Value::as_str).unwrap_or(uf);
    let cod = d.pointer("/municipio/codigo").and_then(Value::as_str).unwrap_or("");
    let area_km2 = d.pointer("/municipio/area_km2").and_then(Value::as_f64).unwrap_or(0.0);

    let pop = d.pointer("/resumo/populacao").and_then(Value::as_i64).unwrap_or(0);
    let dom = d.pointer("/resumo/domicilios").and_then(Value::as_i64).unwrap_or(0);
    let n_setores = d.pointer("/resumo/setores").and_then(Value::as_i64).unwrap_or(0);
    let n_urb = d.pointer("/resumo/urbanos").and_then(Value::as_i64).unwrap_or(0);
    let n_rur = d.pointer("/resumo/rurais").and_then(Value::as_i64).unwrap_or(0);
    let pop_urb = d.pointer("/resumo/pop_urbana").and_then(Value::as_i64).unwrap_or(0);
    let malha_km = d
        .pointer("/resumo/malha_viaria_km")
        .or_else(|| d.pointer("/resumo/vias_km"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let hidro_km = d.pointer("/resumo/hidro_km").and_then(Value::as_f64).unwrap_or(0.0);

    let cob_pe_s = d
        .pointer("/cobertura/modos/caminhada/saude/populacao")
        .or_else(|| d.pointer("/cobertura/saude/populacao"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let cob_pe_e = d
        .pointer("/cobertura/modos/caminhada/educacao/populacao")
        .or_else(|| d.pointer("/cobertura/educacao/populacao"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let cob_amb_s = d
        .pointer("/cobertura/modos/ambulancia/saude/populacao")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let cob_raio_s = d.pointer("/cobertura/saude/populacao").and_then(Value::as_f64).unwrap_or(0.0);
    let cob_raio_e = d.pointer("/cobertura/educacao/populacao").and_then(Value::as_f64).unwrap_or(0.0);

    let n_ubs = d
        .get("pontos")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter(|p| p.get("cat").and_then(Value::as_str) == Some("saude")).count())
        .unwrap_or(0);
    let n_edu = d
        .get("pontos")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter(|p| p.get("cat").and_then(Value::as_str) == Some("educacao")).count())
        .unwrap_or(0);

    // Piramide Etaria
    let mut bloco_piramide = String::new();
    if d.pointer("/censo/tem_demografia").and_then(Value::as_bool).unwrap_or(false) {
        let faixas = d.pointer("/censo/faixas_piramide").and_then(Value::as_array);
        let pm = d.pointer("/censo/piramide_masc").and_then(Value::as_array);
        let pf = d.pointer("/censo/piramide_fem").and_then(Value::as_array);
        if let (Some(fx), Some(m), Some(f)) = (faixas, pm, pf) {
            let max_v = m
                .iter()
                .chain(f.iter())
                .filter_map(Value::as_i64)
                .max()
                .unwrap_or(1)
                .max(1) as f64;
            let mut rows = String::new();
            for i in (0..fx.len()).rev() {
                let vm = m.get(i).and_then(Value::as_i64).unwrap_or(0);
                let vf = f.get(i).and_then(Value::as_i64).unwrap_or(0);
                let wm = (vm as f64 / max_v) * 100.0;
                let wf = (vf as f64 / max_v) * 100.0;
                let rot = fx.get(i).and_then(Value::as_str).unwrap_or("");
                rows.push_str(&format!(
                    "<div class=\"pir-row\"><span class=\"pir-num\">{}</span><div class=\"pir-left\"><i style=\"width:{:.1}%\"></i></div><span class=\"pir-age\">{}</span><div class=\"pir-right\"><i style=\"width:{:.1}%\"></i></div><span class=\"pir-num is-r\">{}</span></div>",
                    fmt_int(vm), wm, esc_html(rot), wf, fmt_int(vf)
                ));
            }
            let ind_env = d.pointer("/censo/indice_envelhecimento").and_then(Value::as_f64).unwrap_or(0.0);
            bloco_piramide = format!(
                "<div class=\"box\"><h3>Pirâmide Etária Municipal (Censo 2022)</h3><div class=\"pir-wrap\">{rows}</div><div class=\"pir-foot\"><span style=\"color:#0284c7\"><b>■ Homens</b></span><span>Índice envelhec.: <b>{}</b></span><span style=\"color:#db2777\"><b>■ Mulheres</b></span></div></div>",
                fmt_dec(ind_env, 1)
            );
        }
    }

    let criancas = d.pointer("/censo/criancas_0_14").and_then(Value::as_i64).unwrap_or(0);
    let idosos = d.pointer("/censo/idosos_60_mais").and_then(Value::as_i64).unwrap_or(0);
    let pct_cri = d.pointer("/censo/pct_criancas").and_then(Value::as_f64).unwrap_or(0.0);
    let pct_ido = d.pointer("/censo/pct_idosos").and_then(Value::as_f64).unwrap_or(0.0);

    // Saneamento
    let mut bloco_saneamento = String::new();
    if d.pointer("/censo/tem_saneamento").and_then(Value::as_bool).unwrap_or(false) {
        let p_agua = d.pointer("/censo/saneamento/pct_agua_rede").and_then(Value::as_f64).unwrap_or(0.0);
        let p_esg = d.pointer("/censo/saneamento/pct_esgoto_rede").and_then(Value::as_f64).unwrap_or(0.0);
        let p_lixo = d.pointer("/censo/saneamento/pct_coleta_lixo").and_then(Value::as_f64).unwrap_or(0.0);
        let p_ind = d.pointer("/censo/saneamento/indice_saneamento").and_then(Value::as_f64).unwrap_or(0.0);
        bloco_saneamento = format!(
            "<h2>3. Diagnóstico de Saneamento Básico (IBGE Censo 2022)</h2>\
            <div class=\"kpis\">\
              <div class=\"kpi\"><b>{}</b><span>Água via Rede Geral</span></div>\
              <div class=\"kpi\"><b>{}</b><span>Esgotamento Adequado</span></div>\
              <div class=\"kpi\"><b>{}</b><span>Coleta Regular de Lixo</span></div>\
              <div class=\"kpi\"><b>{}</b><span>Índice Sintético Geral</span></div>\
            </div>",
            fmt_pct(p_agua), fmt_pct(p_esg), fmt_pct(p_lixo), fmt_pct(p_ind)
        );
    }

    // Ambiental + APP
    let mut bloco_ambiental = String::new();
    if let Some(ur) = d.pointer("/uso_solo/resumo") {
        let p_veg = ur.get("pct_vegetacao").and_then(Value::as_f64).unwrap_or(0.0);
        let p_agro = ur.get("pct_agro").and_then(Value::as_f64).unwrap_or(0.0);
        let p_urb = ur.get("pct_urbano").and_then(Value::as_f64).unwrap_or(0.0);
        let app_pres = ur.pointer("/app_100m/pct_preservada").and_then(Value::as_f64).unwrap_or(0.0);
        let app_ant = ur.pointer("/app_100m/pct_antropizada").and_then(Value::as_f64).unwrap_or(0.0);
        let app_area = ur.pointer("/app_100m/area_km2").and_then(Value::as_f64).unwrap_or(0.0);

        let mut linhas_cls = String::new();
        if let Some(arr) = d.pointer("/uso_solo/classes").and_then(Value::as_array) {
            for c in arr {
                let cn = c.get("nome").and_then(Value::as_str).unwrap_or("");
                let cc = c.get("cor").and_then(Value::as_str).unwrap_or("#15803d");
                let ca = c.get("area_km2").and_then(Value::as_f64).unwrap_or(0.0);
                let cf = c.get("fracao").and_then(Value::as_f64).unwrap_or(0.0);
                linhas_cls.push_str(&format!(
                    "<tr><td><span class=\"dot\" style=\"background:{}\"></span>{}</td><td class=\"n\">{} km²</td><td class=\"n\">{}</td></tr>",
                    esc_html(cc), esc_html(cn), fmt_dec(ca, 2), fmt_pct(cf)
                ));
            }
        }

        bloco_ambiental = format!(
            "<h2>4. Uso e Cobertura do Solo (Satélite 10 m) e Preservação de APP Hídrica</h2>\
            <div class=\"kpis\">\
              <div class=\"kpi\"><b>{}</b><span>Vegetação Nativa</span></div>\
              <div class=\"kpi\"><b>{}</b><span>Agropecuária / Lavoura</span></div>\
              <div class=\"kpi\"><b>{}</b><span>Mancha Construída</span></div>\
              <div class=\"kpi\"><b>{}</b><span>APP 100 m Preservada ({} km²)</span></div>\
            </div>\
            <table><thead><tr><th>Classe Sentinel-1/2 (ESA WorldCover 10 m)</th><th class=\"n\">Área</th><th class=\"n\">%</th></tr></thead><tbody>{linhas_cls}</tbody></table>\
            <p style=\"font-size:11.5px;color:#475569;margin-top:6px\">Na faixa hídrica de 100 m, <b>{}</b> encontram-se preservados com vegetação nativa/água e <b>{}</b> apresentam ocupação antrópica.</p>",
            fmt_pct(p_veg), fmt_pct(p_agro), fmt_pct(p_urb), fmt_pct(app_pres), fmt_dec(app_area, 1),
            fmt_pct(app_pres), fmt_pct(app_ant)
        );
    }

    // Plano de Expansao IA (MCLP)
    let mut bloco_mclp = String::new();
    let montar_tab_sug = |titulo: &str, caminho: &str, alvo_lbl: &str| -> String {
        let Some(arr) = d.pointer(caminho).and_then(Value::as_array) else {
            return String::new();
        };
        if arr.is_empty() {
            return String::new();
        }
        let mut trs = String::new();
        for s in arr {
            let ord = s.get("ordem").and_then(Value::as_i64).unwrap_or(1);
            let rot = s.get("rotulo").and_then(Value::as_str).unwrap_or("");
            let set = s.get("setor_id").and_then(Value::as_str).unwrap_or("");
            let lat = s.get("lat").and_then(Value::as_f64).unwrap_or(0.0);
            let lon = s.get("lon").and_then(Value::as_f64).unwrap_or(0.0);
            let gpop = s.get("ganho_populacao").and_then(Value::as_i64).unwrap_or(0);
            let galvo = s.get("ganho_publico_alvo").and_then(Value::as_i64).unwrap_or(0);
            let cacum = s.get("cobertura_acumulada_pct").and_then(Value::as_f64).unwrap_or(0.0);
            trs.push_str(&format!(
                "<tr><td><b>#{ord}</b></td><td>{}</td><td><code>{}</code></td><td><code>{lat:.5}, {lon:.5}</code></td><td class=\"n\"><b>+{} hab</b></td><td class=\"n\">+{}</td><td class=\"n\">{}</td></tr>",
                esc_html(rot), esc_html(set), fmt_int(gpop), fmt_int(galvo), fmt_pct(cacum)
            ));
        }
        format!(
            "<h3 style=\"font-size:13px;margin:12px 0 5px\">{}</h3><table><thead><tr><th>#</th><th>Unidade Proposta</th><th>Setor</th><th>Coordenadas</th><th class=\"n\">Impacto Pop.</th><th class=\"n\">{}</th><th class=\"n\">Cob. Acum.</th></tr></thead><tbody>{trs}</tbody></table>",
            esc_html(titulo), esc_html(alvo_lbl)
        )
    };
    let tab_ubs = montar_tab_sug("Novas Unidades Básicas de Saúde (UBS) Recomendadas", "/simulador/sugestoes/saude", "Idosos 60+");
    let tab_edu = montar_tab_sug("Novas Escolas / Creches Recomendadas", "/simulador/sugestoes/educacao", "Crianças 0–14");
    if !tab_ubs.is_empty() || !tab_edu.is_empty() {
        bloco_mclp = format!(
            "<h2>5. Plano Diretor de Expansão Sugerido por IA (Alocação Ótima MCLP + Isócrona 15 min)</h2>{tab_ubs}{tab_edu}"
        );
    }

    let emitido_em = Local::now().format("%d/%m/%Y às %H:%M").to_string();
    let dens = if area_km2 > 0.0 { pop as f64 / area_km2 } else { 0.0 };
    let pct_urb = if pop > 0 { pop_urb as f64 / pop as f64 } else { 0.0 };

    format!(
        r#"<!DOCTYPE html>
<html lang="pt-BR">
<head>
  <meta charset="utf-8">
  <title>Laudo Executivo Territorial — {nome} ({uf}) | GeoPro</title>
  <style>
    @page {{ size: A4 portrait; margin: 14mm; }}
    * {{ box-sizing: border-box; }}
    body {{ font-family: Inter, system-ui, sans-serif; color: #0f172a; background: #e2e8f0; margin: 0; padding: 24px 12px; line-height: 1.45; -webkit-print-color-adjust: exact; print-color-adjust: exact; }}
    .barra {{ max-width: 210mm; margin: 0 auto 14px; display: flex; justify-content: space-between; align-items: center; }}
    .folha {{ max-width: 210mm; margin: 0 auto; background: #fff; padding: 26px 32px 34px; border-radius: 12px; box-shadow: 0 12px 36px rgba(15,23,42,.14); }}
    .btn {{ background: #0f766e; color: #fff; border: 0; border-radius: 8px; padding: 9px 16px; font-weight: 600; cursor: pointer; }}
    .top {{ display: flex; justify-content: space-between; align-items: flex-start; border-bottom: 3px solid #0f766e; padding-bottom: 14px; margin-bottom: 18px; }}
    h1 {{ margin: 0; font-size: 22px; }}
    h2 {{ font-size: 15px; margin: 22px 0 10px; border-left: 4px solid #0f766e; padding-left: 9px; page-break-after: avoid; }}
    .kpis {{ display: grid; grid-template-columns: repeat(4, 1fr); gap: 9px; margin: 10px 0 14px; }}
    .kpi {{ border: 1px solid #e2e8f0; border-radius: 9px; padding: 10px 11px; background: #f8fafc; page-break-inside: avoid; }}
    .kpi b {{ display: block; font-size: 18px; color: #0f766e; }}
    .kpi span {{ font-size: 11px; color: #64748b; }}
    .duas {{ display: grid; grid-template-columns: 1.05fr 1fr; gap: 14px; align-items: start; }}
    .box {{ border: 1px solid #e2e8f0; border-radius: 9px; padding: 11px 12px; background: #fcfcfd; page-break-inside: avoid; }}
    .box h3 {{ margin: 0 0 8px; font-size: 12.5px; }}
    table {{ width: 100%; border-collapse: collapse; font-size: 11.5px; margin-top: 6px; }}
    th, td {{ padding: 6px 8px; border-bottom: 1px solid #e2e8f0; text-align: left; }}
    th {{ background: #f1f5f9; }}
    .n {{ text-align: right; font-variant-numeric: tabular-nums; }}
    code {{ font-family: Consolas, monospace; font-size: 11px; background: #f1f5f9; padding: 1px 4px; border-radius: 4px; }}
    .dot {{ display: inline-block; width: 9px; height: 9px; border-radius: 2px; margin-right: 6px; }}
    .pir-wrap {{ display: flex; flex-direction: column; gap: 3px; }}
    .pir-row {{ display: grid; grid-template-columns: 36px 1fr 40px 1fr 36px; align-items: center; gap: 5px; font-size: 10px; }}
    .pir-age {{ text-align: center; font-weight: 600; color: #475569; }}
    .pir-num {{ text-align: right; color: #64748b; }}
    .pir-num.is-r {{ text-align: left; }}
    .pir-left, .pir-right {{ height: 8px; background: #f1f5f9; border-radius: 2px; display: flex; }}
    .pir-left {{ justify-content: flex-end; }}
    .pir-left i {{ display: block; height: 100%; background: #0284c7; border-radius: 2px; }}
    .pir-right i {{ display: block; height: 100%; background: #db2777; border-radius: 2px; }}
    .pir-foot {{ display: flex; justify-content: space-between; font-size: 10px; color: #475569; margin-top: 7px; padding-top: 6px; border-top: 1px solid #e2e8f0; }}
    .nota {{ margin-top: 22px; padding: 10px 12px; border-radius: 8px; background: #f8fafc; border: 1px solid #cbd5e1; font-size: 10.5px; color: #475569; }}
    @media print {{ body {{ background: #fff; padding: 0; }} .folha {{ box-shadow: none; padding: 0; max-width: none; }} .barra {{ display: none; }} }}
  </style>
</head>
<body>
  <div class="barra">
    <b style="font-size:13px;color:#334155">📄 GeoPro — Laudo Executivo Municipal (A4 / PDF)</b>
    <button class="btn" onclick="window.print()">🖨️ Imprimir / Salvar PDF</button>
  </div>
  <article class="folha">
    <header class="top">
      <div>
        <div style="font-size:10.5px;font-weight:700;text-transform:uppercase;letter-spacing:.08em;color:#0f766e">GeoPro · Laudo Técnico de Inteligência Territorial</div>
        <h1>{nome} — {estado} ({uf})</h1>
        <div style="font-size:12px;color:#475569">Código IBGE: {cod} · Emitido em {emitido_em}</div>
      </div>
    </header>

    <div class="kpis">
      <div class="kpi"><b>{pop_s}</b><span>População Residente (Censo 2022)</span></div>
      <div class="kpi"><b>{dom_s}</b><span>Domicílios Particulares</span></div>
      <div class="kpi"><b>{dens_s}</b><span>Densidade (hab/km²) · {urb_pct} urb.</span></div>
      <div class="kpi"><b>{malha_s} km</b><span>Malha Viária · {hidro_s} km rios</span></div>
    </div>

    <h2>1. Síntese Demográfica e Estrutura Etária</h2>
    <div class="{classe_duas}">
      <div class="box">
        <h3>Indicadores Populacionais</h3>
        <table>
          <thead><tr><th>Grupo</th><th class="n">População</th><th class="n">%</th></tr></thead>
          <tbody>
            <tr><td>Urbana ({n_urb} setores)</td><td class="n">{pop_urb_s}</td><td class="n">{urb_pct}</td></tr>
            <tr><td>Rural ({n_rur} setores)</td><td class="n">{pop_rur_s}</td><td class="n">{rur_pct}</td></tr>
            <tr><td><b>Crianças e Adolescentes (0–14 anos)</b></td><td class="n">{cri_s}</td><td class="n"><b>{cri_pct}</b></td></tr>
            <tr><td><b>Idosos (60+ anos)</b></td><td class="n">{ido_s}</td><td class="n"><b>{ido_pct}</b></td></tr>
          </tbody>
        </table>
      </div>
      {bloco_piramide}
    </div>

    <h2>2. Acessibilidade Viária Real (Isócronas) vs. Raio Linear</h2>
    <table>
      <thead><tr><th>Serviço</th><th class="n">Unidades</th><th class="n">Isócrona 15 min a pé (Tobler)</th><th class="n">10 min Veículo/Amb.</th><th class="n">Raio 1,5 km</th></tr></thead>
      <tbody>
        <tr><td><b>Saúde (UBS / CNES)</b></td><td class="n">{n_ubs}</td><td class="n"><b>{pe_s}</b></td><td class="n">{amb_s}</td><td class="n">{raio_s}</td></tr>
        <tr><td><b>Educação (Escolas)</b></td><td class="n">{n_edu}</td><td class="n"><b>{pe_e}</b></td><td class="n">—</td><td class="n">{raio_e}</td></tr>
      </tbody>
    </table>

    {bloco_saneamento}
    {bloco_ambiental}
    {bloco_mclp}

    <footer class="nota">
      <b>Nota Metodológica:</b> Dados oficiais IBGE Censo Demográfico 2022 ({n_setores} setores censitários), OpenStreetMap (ODbL), Copernicus GLO-30 e ESA WorldCover 10 m (Sentinel-1/2). Triagem espacial estratégica sujeita a validação cadastral in loco.
    </footer>
  </article>
</body>
</html>"#,
        nome = esc_html(nome),
        estado = esc_html(estado),
        uf = esc_html(uf),
        cod = esc_html(cod),
        emitido_em = esc_html(&emitido_em),
        pop_s = fmt_int(pop),
        dom_s = fmt_int(dom),
        dens_s = fmt_dec(dens, 1),
        urb_pct = fmt_pct(pct_urb),
        malha_s = fmt_dec(malha_km, 1),
        hidro_s = fmt_dec(hidro_km, 1),
        classe_duas = if bloco_piramide.is_empty() { "" } else { "duas" },
        n_urb = n_urb,
        n_rur = n_rur,
        pop_urb_s = fmt_int(pop_urb),
        pop_rur_s = fmt_int((pop - pop_urb).max(0)),
        rur_pct = fmt_pct((1.0 - pct_urb).max(0.0)),
        cri_s = fmt_int(criancas),
        cri_pct = fmt_pct(pct_cri),
        ido_s = fmt_int(idosos),
        ido_pct = fmt_pct(pct_ido),
        bloco_piramide = bloco_piramide,
        n_ubs = n_ubs,
        n_edu = n_edu,
        pe_s = fmt_pct(cob_pe_s),
        amb_s = fmt_pct(cob_amb_s),
        raio_s = fmt_pct(cob_raio_s),
        pe_e = fmt_pct(cob_pe_e),
        raio_e = fmt_pct(cob_raio_e),
        bloco_saneamento = bloco_saneamento,
        bloco_ambiental = bloco_ambiental,
        bloco_mclp = bloco_mclp,
        n_setores = n_setores,
    )
}

/// Salva em disco `relatorio_<slug>.html`, `setores_censo2022_<slug>.csv` e `setores_<slug>_qgis.geojson`.
pub fn gerar_arquivos_relatorio_e_exportacao(caminhos: &CaminhosProjeto, slug: &str) -> Result<()> {
    let arq = caminhos.arquivos_municipio(slug);
    let dados = montar_dados_painel(caminhos, slug)?;
    fs::create_dir_all(&arq.pasta)?;

    let html = gerar_html_relatorio_executivo(&dados);
    let caminho_rel = arq.pasta.join(format!("relatorio_{slug}.html"));
    fs::write(&caminho_rel, html)?;

    let csv = gerar_csv_setores(&dados);
    let caminho_csv = arq.pasta.join(format!("setores_censo2022_{slug}.csv"));
    fs::write(&caminho_csv, csv)?;

    let geojson = gerar_geojson_setores_qgis(&dados, slug);
    let caminho_geo = arq.pasta.join(format!("setores_{slug}_qgis.geojson"));
    fs::write(&caminho_geo, serde_json::to_string_pretty(&geojson)?)?;

    println!("Laudo Executivo A4 criado em: {}", caminho_rel.display());
    println!("Planilha Excel CSV criada em: {}", caminho_csv.display());
    println!("Camada QGIS GeoJSON criada em: {}", caminho_geo.display());
    Ok(())
}
