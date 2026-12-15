"""Painel de graficos e estatisticas territoriais com Plotly."""

from __future__ import annotations

from html import escape
from pathlib import Path

import geopandas as gpd
import numpy as np
import pandas as pd
import plotly.graph_objects as go
import plotly.io as pio

from geopro.config import ParametrosAnalise


def construir_graficos_estatisticos(
    meta: dict,
    setores: gpd.GeoDataFrame,
    decliv_info: dict,
    resumo: dict,
    params: ParametrosAnalise,
) -> dict[str, go.Figure]:
    """Cria os 5 graficos analiticos individuais (usados tanto no HTML quanto no Streamlit)."""
    figuras: dict[str, go.Figure] = {}

    # 1. Top 10 setores censitarios mais populosos
    top = setores.sort_values("populacao", ascending=False).head(10).iloc[::-1]
    rotulos_top = [
        f"{str(r['code_tract_clean'])[-6:]} ({str(r['bairro'])[:18]})"
        if r["bairro"] != "Sem bairro definido"
        else f"Setor ...{str(r['code_tract_clean'])[-6:]}"
        for _, r in top.iterrows()
    ]
    fig_top = go.Figure(
        go.Bar(
            x=top["populacao"],
            y=rotulos_top,
            orientation="h",
            marker_color="#0f766e",
            text=top["populacao"].apply(lambda v: f"{int(v):,}".replace(",", ".")),
            textposition="outside",
            customdata=np.column_stack(
                [
                    top["code_tract_clean"].astype(str),
                    top["situacao_padrao"].astype(str),
                    top["densidade"].round(1),
                    top["dist_saude_km"].fillna(-1),
                ]
            ),
            hovertemplate=(
                "<b>Setor %{customdata[0]}</b><br>"
                "Populacao: %{x:,}<br>"
                "Situacao: %{customdata[1]}<br>"
                "Densidade: %{customdata[2]:.1f} hab/km²<extra></extra>"
            ),
        )
    )
    fig_top.update_layout(
        title="Top 10 Setores Censitarios Mais Populosos (IBGE 2022)",
        xaxis_title="Habitantes",
        yaxis_title="",
        template="plotly_white",
        height=380,
        margin={"l": 10, "r": 50, "t": 50, "b": 40},
    )
    figuras["top_setores"] = fig_top

    # 2. Distribuicao Urbano vs. Rural
    sit_df = pd.DataFrame(resumo["demografia"]["distribuicao_situacao"])
    fig_sit = go.Figure()
    if not sit_df.empty:
        fig_sit.add_trace(
            go.Bar(
                name="Populacao",
                x=sit_df["situacao"],
                y=sit_df["populacao"],
                marker_color="#2563eb",
                text=sit_df["percentual_pop"].apply(lambda p: f"{p:.1f}%"),
                textposition="outside",
            )
        )
        fig_sit.add_trace(
            go.Bar(
                name="Domicilios",
                x=sit_df["situacao"],
                y=sit_df["domicilios"],
                marker_color="#93c5fd",
            )
        )
    fig_sit.update_layout(
        title="Distribuicao Urbano vs. Rural (Populacao e Domicilios)",
        barmode="group",
        yaxis_title="Quantidade",
        template="plotly_white",
        height=380,
        margin={"l": 20, "r": 20, "t": 50, "b": 40},
        legend={"orientation": "h", "y": -0.18},
    )
    figuras["urbano_rural"] = fig_sit

    # 3. Perfil de Altitude (Distribuicao Hipsometrica)
    alt = decliv_info["alt_validos"]
    fig_alt = go.Figure(
        go.Histogram(
            x=alt,
            nbinsx=35,
            marker_color="#527d78",
            opacity=0.88,
            hovertemplate="Altitude: %{x:.0f} m<br>Pixels: %{y}<extra></extra>",
        )
    )
    fig_alt.add_vline(
        x=float(np.nanmean(alt)),
        line_dash="dash",
        line_color="#dc2626",
        annotation_text=f"Media: {np.nanmean(alt):.0f} m",
        annotation_position="top right",
    )
    fig_alt.update_layout(
        title="Perfil de Altitude do Municipio (Copernicus GLO-30)",
        xaxis_title="Altitude (m)",
        yaxis_title="Frequencia de area (amostras)",
        template="plotly_white",
        height=360,
        margin={"l": 20, "r": 20, "t": 50, "b": 40},
    )
    figuras["perfil_altitude"] = fig_alt

    # 4. Classes de Declividade EMBRAPA
    classes = decliv_info["stats"]["classes_declividade"]
    fig_decliv = go.Figure(
        go.Bar(
            x=[c["percentual"] for c in classes],
            y=[c["classe"] for c in classes],
            orientation="h",
            marker_color=[c["cor"] for c in classes],
            text=[f"{c['percentual']:.1f}%" for c in classes],
            textposition="outside",
        )
    )
    fig_decliv.update_layout(
        title="Distribuicao de Declividade do Terreno (Classes EMBRAPA)",
        xaxis_title="% da area municipal",
        yaxis={"autorange": "reversed"},
        template="plotly_white",
        height=360,
        margin={"l": 10, "r": 55, "t": 50, "b": 40},
    )
    figuras["declividade"] = fig_decliv

    # 5. Cobertura de Saude e Educacao (Populacao dentro vs fora do raio)
    total_pop = max(int(resumo["demografia"]["populacao_total"]), 1)
    cob = resumo["cobertura"]
    categorias = [f"Saude (<= {params.raio_saude_km:.1f} km)", f"Educacao (<= {params.raio_educacao_km:.1f} km)"]
    pop_dentro = [
        int(cob["populacao_coberta_saude"] or 0),
        int(cob["populacao_coberta_educacao"] or 0),
    ]
    pop_fora = [
        max(0, total_pop - pop_dentro[0]) if cob["pct_populacao_coberta_saude"] is not None else 0,
        max(0, total_pop - pop_dentro[1]) if cob["pct_populacao_coberta_educacao"] is not None else 0,
    ]
    fig_cob = go.Figure()
    fig_cob.add_trace(
        go.Bar(
            name="Dentro do raio",
            x=categorias,
            y=pop_dentro,
            marker_color="#16a34a",
            text=[f"{v/total_pop*100:.1f}%" if v > 0 else "—" for v in pop_dentro],
            textposition="inside",
        )
    )
    fig_cob.add_trace(
        go.Bar(
            name="Fora do raio",
            x=categorias,
            y=pop_fora,
            marker_color="#f97316",
            text=[f"{v/total_pop*100:.1f}%" if v > 0 else "" for v in pop_fora],
            textposition="inside",
        )
    )
    fig_cob.update_layout(
        title="Cobertura Populacional de Saude e Educacao",
        barmode="stack",
        yaxis_title="Habitantes",
        template="plotly_white",
        height=360,
        margin={"l": 20, "r": 20, "t": 50, "b": 40},
        legend={"orientation": "h", "y": -0.18},
    )
    figuras["cobertura"] = fig_cob

    return figuras


def salvar_painel_graficos_html(
    meta: dict,
    figuras: dict[str, go.Figure],
    resumo: dict,
    destino: Path,
    offline: bool = False,
) -> Path:
    """Salva pagina HTML interativa com todos os graficos e tabela de setores prioritarios."""
    destino.parent.mkdir(parents=True, exist_ok=True)

    # Inclui plotly.js uma unica vez na pagina
    plotly_head = (
        f"<script>{pio.to_html(go.Figure(), include_plotlyjs=True, full_html=False)}</script>"
        if offline
        else '<script src="https://cdn.plot.ly/plotly-2.35.2.min.js"></script>'
    )
    # Em modo offline usamos include_plotlyjs apenas no primeiro grafico
    divs = {}
    primeiro = True
    for chave, fig in figuras.items():
        inc = True if (offline and primeiro) else False
        divs[chave] = pio.to_html(
            fig,
            include_plotlyjs=inc,
            full_html=False,
            config={"responsive": True, "displaylogo": False},
        )
        primeiro = False

    linhas_tabela = []
    for item in resumo["setores_prioritarios"]:
        d_saude = f"{item['dist_saude_km']:.2f} km" if item["dist_saude_km"] is not None else "N/D"
        d_edu = f"{item['dist_educacao_km']:.2f} km" if item["dist_educacao_km"] is not None else "N/D"
        linhas_tabela.append(
            f"<tr>"
            f"<td><code>{escape(item['setor'])}</code></td>"
            f"<td>{escape(item['bairro'])}</td>"
            f"<td>{escape(item['situacao'])}</td>"
            f"<td class='num'>{item['populacao']:,}</td>"
            f"<td class='num'>{d_saude}</td>"
            f"<td class='num'>{d_edu}</td>"
            f"</tr>".replace(",", ".")
        )

    dem = resumo["demografia"]
    cob = resumo["cobertura"]
    rel = resumo["relevo"]
    pct_s = f"{cob['pct_populacao_coberta_saude']:.1f}%" if cob["pct_populacao_coberta_saude"] is not None else "N/D"
    pct_e = f"{cob['pct_populacao_coberta_educacao']:.1f}%" if cob["pct_populacao_coberta_educacao"] is not None else "N/D"

    html = f"""<!DOCTYPE html>
<html lang="pt-BR">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Indicadores e Graficos — {escape(meta['nome'])} ({escape(meta['uf'])}) | GeoPro</title>
  {'' if offline else plotly_head}
  <style>
    :root {{ --bg:#f8fafc; --card:#ffffff; --text:#0f172a; --muted:#64748b; --border:#e2e8f0; --accent:#0f766e; }}
    * {{ box-sizing: border-box; }}
    body {{ margin:0; font-family: Inter, system-ui, -apple-system, sans-serif; background:var(--bg); color:var(--text); }}
    .wrap {{ max-width: 1320px; margin: 0 auto; padding: 20px; }}
    .header {{ display:flex; flex-wrap:wrap; justify-content:space-between; align-items:flex-end; gap:12px; margin-bottom:18px; }}
    .header h1 {{ margin:0; font-size:24px; }}
    .header p {{ margin:4px 0 0; color:var(--muted); font-size:13px; }}
    .kpis {{ display:grid; grid-template-columns: repeat(auto-fit, minmax(170px, 1fr)); gap:12px; margin-bottom:18px; }}
    .kpi {{ background:var(--card); border:1px solid var(--border); border-radius:12px; padding:14px 16px; }}
    .kpi b {{ display:block; font-size:22px; color:var(--accent); }}
    .kpi span {{ display:block; font-size:12px; color:var(--muted); margin-top:4px; }}
    .grid {{ display:grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap:16px; }}
    .card {{ background:var(--card); border:1px solid var(--border); border-radius:14px; padding:12px; box-shadow:0 2px 10px rgba(15,23,42,.04); }}
    .card.full {{ grid-column: 1 / -1; }}
    .card h2 {{ margin:4px 8px 10px; font-size:16px; }}
    table {{ width:100%; border-collapse:collapse; font-size:13px; }}
    th, td {{ padding:10px 12px; border-bottom:1px solid var(--border); text-align:left; }}
    th {{ background:#f1f5f9; font-weight:600; color:#334155; }}
    td.num, th.num {{ text-align:right; }}
    code {{ background:#f1f5f9; padding:2px 6px; border-radius:6px; font-size:12px; }}
    @media (max-width: 900px) {{ .grid {{ grid-template-columns: 1fr; }} }}
  </style>
</head>
<body>
  <div class="wrap">
    <div class="header">
      <div>
        <h1>Analise Estatistica e Inteligencia Territorial — {escape(meta['nome'])} ({escape(meta['uf'])})</h1>
        <p>Codigo IBGE: {meta['codigo_ibge']} · Fontes: IBGE Censo 2022, {escape(resumo['infraestrutura']['fonte_saude'])}, OpenStreetMap e Copernicus GLO-30</p>
      </div>
    </div>

    <div class="kpis">
      <div class="kpi"><b>{dem['populacao_total']:,}</b><span>Habitantes (Censo 2022)</span></div>
      <div class="kpi"><b>{dem['densidade_media_hab_km2']} hab/km²</b><span>Densidade media ({dem['area_total_km2']} km²)</span></div>
      <div class="kpi"><b>{pct_s}</b><span>Cobertura Saude (&le; {resumo['parametros']['raio_saude_km']} km)</span></div>
      <div class="kpi"><b>{pct_e}</b><span>Cobertura Educacao (&le; {resumo['parametros']['raio_educacao_km']} km)</span></div>
      <div class="kpi"><b>{rel['altitude_min_m']:.0f}–{rel['altitude_max_m']:.0f} m</b><span>Altitude (media {rel['altitude_media_m']:.0f} m)</span></div>
      <div class="kpi"><b>{rel['declividade_media_pct']}%</b><span>Declividade media (max {rel['declividade_max_pct']}%)</span></div>
    </div>

    <div class="grid">
      <div class="card">{divs['top_setores']}</div>
      <div class="card">{divs['urbano_rural']}</div>
      <div class="card">{divs['perfil_altitude']}</div>
      <div class="card">{divs['declividade']}</div>
      <div class="card full">{divs['cobertura']}</div>
      <div class="card full">
        <h2>Setores Prioritarios (Maior Populacao × Maior Distancia de Saude/Educacao)</h2>
        <div style="overflow-x:auto">
          <table>
            <thead>
              <tr>
                <th>Codigo do Setor</th>
                <th>Bairro</th>
                <th>Situacao</th>
                <th class="num">Populacao</th>
                <th class="num">Dist. Saude</th>
                <th class="num">Dist. Educacao</th>
              </tr>
            </thead>
            <tbody>
              {''.join(linhas_tabela)}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  </div>
</body>
</html>
""".replace(f"{dem['populacao_total']:,}", f"{dem['populacao_total']:,}".replace(",", "."))

    destino.write_text(html, encoding="utf-8")
    return destino
