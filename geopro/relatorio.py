"""Gerador de relatorios executivos (Markdown e HTML imprimivel) e resumo JSON."""

from __future__ import annotations

from datetime import datetime
from html import escape
import json
from pathlib import Path


def gerar_relatorio_markdown(resumo: dict) -> str:
    """Gera relatorio territorial estruturado em Markdown pronto para exportar."""
    mun = resumo["municipio"]
    dem = resumo["demografia"]
    infra = resumo["infraestrutura"]
    cob = resumo["cobertura"]
    rel = resumo["relevo"]
    faixa = resumo["faixa_hidrica"]
    par = resumo["parametros"]

    pct_s = f"{cob['pct_populacao_coberta_saude']:.1f}%" if cob["pct_populacao_coberta_saude"] is not None else "N/D"
    pct_e = f"{cob['pct_populacao_coberta_educacao']:.1f}%" if cob["pct_populacao_coberta_educacao"] is not None else "N/D"
    d_s = f"{cob['distancia_media_saude_km']:.2f} km" if cob["distancia_media_saude_km"] is not None else "N/D"
    d_e = f"{cob['distancia_media_educacao_km']:.2f} km" if cob["distancia_media_educacao_km"] is not None else "N/D"

    linhas = [
        f"# Relatorio Territorial — {mun['nome']} ({mun['uf']})",
        "",
        f"- **Codigo IBGE:** `{mun['codigo_ibge']}`",
        f"- **Gerado por:** GeoPro em {datetime.now().strftime('%d/%m/%Y %H:%M')}",
        f"- **Parametros:** Raio Saude = {par['raio_saude_km']} km | Raio Educacao = {par['raio_educacao_km']} km | Faixa Hidrica = {int(par['faixa_hidrica_m'])} m",
        "",
        "## 1. Demografia (IBGE Censo 2022)",
        f"- **Populacao total nos setores:** {dem['populacao_total']:,}".replace(",", "."),
        f"- **Domicilios:** {dem['domicilios_total']:,}".replace(",", "."),
        f"- **Setores censitarios:** {dem['setores_total']}",
        f"- **Area total:** {dem['area_total_km2']} km² | **Densidade media:** {dem['densidade_media_hab_km2']} hab/km²",
        "",
        "### Distribuicao Urbano vs. Rural",
        "| Situacao | Populacao | % Populacao | Domicilios |",
        "| :--- | ---: | ---: | ---: |",
    ]
    for s in dem["distribuicao_situacao"]:
        linhas.append(f"| {s['situacao']} | {s['populacao']:,} | {s['percentual_pop']}% | {s['domicilios']:,} |".replace(",", "."))

    linhas += [
        "",
        "## 2. Infraestrutura e Cobertura de Servicos",
        f"- **Unidades de Saude ({infra['fonte_saude']}):** {infra['unidades_saude']} | **Cobertura:** {pct_s} (distancia media {d_s})",
        f"- **Pontos de Educacao (OSM):** {infra['pontos_educacao']} | **Cobertura:** {pct_e} (distancia media {d_e})",
        f"- **Equipamentos publicos (OSM):** {infra['equipamentos_publicos']}",
        f"- **Hidrografia (OSM):** {infra['trechos_hidrograficos']} trechos | **Vias principais:** {infra['trechos_viarios']} trechos",
        f"- **Faixa de atencao hidrica ({int(par['faixa_hidrica_m'])} m, indicativa):** {faixa.get('area_faixa_km2', 0)} km² ({faixa.get('setores_intersectados', 0)} setores intersectados)",
        "",
        "## 3. Relevo e Declividade (Copernicus GLO-30)",
        f"- **Altitude:** {rel['altitude_min_m']} m a {rel['altitude_max_m']} m (media {rel['altitude_media_m']} m | amplitude {rel['amplitude_altimetrica_m']} m)",
        f"- **Declividade:** media {rel['declividade_media_pct']}% | P95 {rel['declividade_p95_pct']}% | maxima {rel['declividade_max_pct']}%",
        f"- **Area em relevo forte ondulado ou montanhoso (>=20%):** {rel['pct_area_forte_ondulado_ou_mais']}%",
        "",
        "| Classe EMBRAPA | % da Area Municipal |",
        "| :--- | ---: |",
    ]
    for c in rel["classes_declividade"]:
        linhas.append(f"| {c['classe']} | {c['percentual']}% |")

    linhas += [
        "",
        "## 4. Setores Prioritarios (Alta Populacao × Maior Distancia de Servicos)",
        "| Setor | Bairro | Situacao | Populacao | Dist. Saude | Dist. Educacao |",
        "| :--- | :--- | :--- | ---: | ---: | ---: |",
    ]
    for p in resumo["setores_prioritarios"]:
        ps = f"{p['dist_saude_km']:.2f} km" if p["dist_saude_km"] is not None else "N/D"
        pe = f"{p['dist_educacao_km']:.2f} km" if p["dist_educacao_km"] is not None else "N/D"
        linhas.append(
            f"| `{p['setor']}` | {p['bairro']} | {p['situacao']} | {p['populacao']:,} | {ps} | {pe} |".replace(",", ".")
        )

    linhas += [
        "",
        "> **Nota metodologica:** A faixa hidrica e apenas uma triagem indicativa por distancia euclidiana aos cursos d'agua mapeados no OSM, nao substituindo mapeamento oficial de risco geologico ou hidrologico.",
    ]
    return "\n".join(linhas)


def gerar_relatorio_html(resumo: dict) -> str:
    """Gera relatorio HTML limpo e pronto para impressao/PDF."""
    mun = resumo["municipio"]
    dem = resumo["demografia"]
    infra = resumo["infraestrutura"]
    cob = resumo["cobertura"]
    rel = resumo["relevo"]
    faixa = resumo["faixa_hidrica"]
    par = resumo["parametros"]

    pct_s = f"{cob['pct_populacao_coberta_saude']:.1f}%" if cob["pct_populacao_coberta_saude"] is not None else "N/D"
    pct_e = f"{cob['pct_populacao_coberta_educacao']:.1f}%" if cob["pct_populacao_coberta_educacao"] is not None else "N/D"

    sit_rows = "".join(
        f"<tr><td>{escape(s['situacao'])}</td><td class='n'>{s['populacao']:,}</td>"
        f"<td class='n'>{s['percentual_pop']}%</td><td class='n'>{s['domicilios']:,}</td></tr>".replace(",", ".")
        for s in dem["distribuicao_situacao"]
    )
    decliv_rows = "".join(
        f"<tr><td><span class='dot' style='background:{c['cor']}'></span>{escape(c['classe'])}</td>"
        f"<td class='n'>{c['percentual']}%</td></tr>"
        for c in rel["classes_declividade"]
    )
    def _fmt_km(val) -> str:
        return f"{val:.2f} km" if val is not None else "N/D"

    prio_rows = "".join(
        f"<tr><td><code>{escape(p['setor'])}</code></td><td>{escape(p['bairro'])}</td>"
        f"<td>{escape(p['situacao'])}</td><td class='n'>{p['populacao']:,}</td>"
        f"<td class='n'>{_fmt_km(p['dist_saude_km'])}</td>"
        f"<td class='n'>{_fmt_km(p['dist_educacao_km'])}</td></tr>".replace(",", ".")
        for p in resumo["setores_prioritarios"]
    )

    return f"""<!DOCTYPE html>
<html lang="pt-BR">
<head>
  <meta charset="utf-8" />
  <title>Relatorio Territorial — {escape(mun['nome'])} ({escape(mun['uf'])}) | GeoPro</title>
  <style>
    body {{ font-family: Inter, system-ui, sans-serif; color:#0f172a; max-width:960px; margin:28px auto; padding:0 20px; line-height:1.5; }}
    .top {{ display:flex; justify-content:space-between; align-items:center; border-bottom:2px solid #0f766e; padding-bottom:12px; margin-bottom:20px; }}
    .btn {{ background:#0f766e; color:#fff; border:0; border-radius:8px; padding:8px 14px; font-weight:600; cursor:pointer; }}
    .kpis {{ display:grid; grid-template-columns:repeat(4,1fr); gap:10px; margin-bottom:20px; }}
    .kpi {{ border:1px solid #e2e8f0; border-radius:10px; padding:12px; background:#f8fafc; }}
    .kpi b {{ display:block; font-size:20px; color:#0f766e; }}
    .kpi span {{ font-size:12px; color:#64748b; }}
    h2 {{ font-size:17px; margin-top:24px; color:#0f172a; border-left:4px solid #0f766e; padding-left:10px; }}
    table {{ width:100%; border-collapse:collapse; font-size:13px; margin-top:8px; }}
    th, td {{ padding:8px 10px; border-bottom:1px solid #e2e8f0; text-align:left; }}
    th {{ background:#f1f5f9; }}
    .n {{ text-align:right; }}
    .dot {{ display:inline-block; width:10px; height:10px; border-radius:3px; margin-right:6px; }}
    .nota {{ margin-top:24px; padding:12px; background:#fff7ed; border:1px solid #fed7aa; border-radius:10px; font-size:12px; color:#9a3412; }}
    @media print {{ .btn {{ display:none; }} body {{ margin:0; }} }}
  </style>
</head>
<body>
  <div class="top">
    <div>
      <h1 style="margin:0;font-size:24px">GeoPro — Relatorio Territorial: {escape(mun['nome'])} ({escape(mun['uf'])})</h1>
      <div style="font-size:12px;color:#64748b">Codigo IBGE: {mun['codigo_ibge']} · Gerado em {datetime.now().strftime('%d/%m/%Y %H:%M')}</div>
    </div>
    <button class="btn" onclick="window.print()">Imprimir / Salvar PDF</button>
  </div>

  <div class="kpis">
    <div class="kpi"><b>{dem['populacao_total']:,}</b><span>Habitantes (Censo 2022)</span></div>
    <div class="kpi"><b>{pct_s}</b><span>Cobertura Saude (&le; {par['raio_saude_km']} km)</span></div>
    <div class="kpi"><b>{pct_e}</b><span>Cobertura Educacao (&le; {par['raio_educacao_km']} km)</span></div>
    <div class="kpi"><b>{rel['declividade_media_pct']}%</b><span>Declividade media ({rel['altitude_min_m']:.0f}–{rel['altitude_max_m']:.0f} m)</span></div>
  </div>

  <h2>1. Demografia (Urbano vs. Rural)</h2>
  <table>
    <thead><tr><th>Situacao</th><th class="n">Populacao</th><th class="n">%</th><th class="n">Domicilios</th></tr></thead>
    <tbody>{sit_rows}</tbody>
  </table>

  <h2>2. Relevo e Classes de Declividade (EMBRAPA)</h2>
  <p style="font-size:13px;color:#475569">Altitude de {rel['altitude_min_m']} m a {rel['altitude_max_m']} m (amplitude {rel['amplitude_altimetrica_m']} m). Faixa de atencao hidrica ({int(par['faixa_hidrica_m'])} m): {faixa.get('area_faixa_km2', 0)} km² abrangendo {faixa.get('setores_intersectados', 0)} setores.</p>
  <table>
    <thead><tr><th>Classe de Declividade</th><th class="n">% da Area Municipal</th></tr></thead>
    <tbody>{decliv_rows}</tbody>
  </table>

  <h2>3. Setores Prioritarios para Atendimento</h2>
  <table>
    <thead><tr><th>Setor</th><th>Bairro</th><th>Situacao</th><th class="n">Populacao</th><th class="n">Dist. Saude</th><th class="n">Dist. Educacao</th></tr></thead>
    <tbody>{prio_rows}</tbody>
  </table>

  <div class="nota">
    <b>Nota metodologica:</b> Fontes oficiais IBGE Censo 2022, {escape(infra['fonte_saude'])}, OpenStreetMap e Copernicus GLO-30. A faixa de atencao hidrica e apenas uma triagem indicativa e nao substitui mapeamentos oficiais de risco.
  </div>
</body>
</html>
""".replace(f"{dem['populacao_total']:,}", f"{dem['populacao_total']:,}".replace(",", "."))


def salvar_resumo_e_relatorios(resumo: dict, pasta: Path, slug: str) -> dict[str, Path]:
    """Salva resumo JSON + relatorios Markdown e HTML na pasta do municipio."""
    pasta.mkdir(parents=True, exist_ok=True)
    arq_json = pasta / f"resumo_{slug}.json"
    arq_md = pasta / f"relatorio_{slug}.md"
    arq_html = pasta / f"relatorio_{slug}.html"

    arq_json.write_text(json.dumps(resumo, ensure_ascii=False, indent=2), encoding="utf-8")
    arq_md.write_text(gerar_relatorio_markdown(resumo), encoding="utf-8")
    arq_html.write_text(gerar_relatorio_html(resumo), encoding="utf-8")
    return {"json": arq_json, "md": arq_md, "html": arq_html}
