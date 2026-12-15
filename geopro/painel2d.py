"""Geracao do Painel Territorial 2D interativo (Folium) com basemaps, cobertura e declividade."""

from __future__ import annotations

import base64
from html import escape
from io import BytesIO
from pathlib import Path

from branca.colormap import linear
import folium
from folium.plugins import Fullscreen, MarkerCluster
import geopandas as gpd
import numpy as np
import pandas as pd
from PIL import Image

from geopro.config import ParametrosAnalise


def _marcador_estilo(lat: float, lon: float, rotulo: str, cor: str, titulo: str, detalhes: str, grupo) -> None:
    html = (
        f'<div style="background:{cor};color:#fff;font-weight:700;border:2px solid #fff;border-radius:50%;'
        f'width:26px;height:26px;display:grid;place-items:center;box-shadow:0 2px 7px rgba(0,0,0,.35);'
        f'font-size:13px;font-family:Inter,system-ui,sans-serif">{escape(rotulo)}</div>'
    )
    popup = f"<b>{escape(str(titulo))}</b><br>{detalhes}"
    folium.Marker(
        [float(lat), float(lon)],
        icon=folium.DivIcon(html=html, icon_size=(26, 26), icon_anchor=(13, 13)),
        tooltip=str(titulo),
        popup=folium.Popup(popup, max_width=340),
    ).add_to(grupo)


def _declividade_para_data_uri(dem_info: dict, decliv_info: dict) -> tuple[str, list[list[float]]]:
    """Converte a matriz de declividade (%) em imagem PNG RGBA (base64) com classes EMBRAPA."""
    slope = decliv_info["slope_pct"]
    h, w = slope.shape
    rgba = np.zeros((h, w, 4), dtype=np.uint8)

    valido = np.isfinite(slope)
    # Cores EMBRAPA: Plano, Suave, Ondulado, Forte Ondulado, Montanhoso
    faixas = [
        ((slope >= 0.0) & (slope < 3.0), (22, 163, 74, 155)),
        ((slope >= 3.0) & (slope < 8.0), (132, 204, 22, 165)),
        ((slope >= 8.0) & (slope < 20.0), (234, 179, 8, 175)),
        ((slope >= 20.0) & (slope < 45.0), (249, 115, 22, 195)),
        (slope >= 45.0, (220, 38, 38, 215)),
    ]
    for masc, cor in faixas:
        m = valido & masc
        rgba[m] = cor

    img = Image.fromarray(rgba, mode="RGBA")
    buf = BytesIO()
    img.save(buf, format="PNG", optimize=True)
    uri = "data:image/png;base64," + base64.b64encode(buf.getvalue()).decode("ascii")

    lons = dem_info["lons"]
    lats = dem_info["lats"]
    bounds = [
        [float(np.min(lats)), float(np.min(lons))],
        [float(np.max(lats)), float(np.max(lons))],
    ]
    return uri, bounds


def _cor_cobertura(dist, raio: float, cor_fora: str) -> str:
    if dist is None or pd.isna(dist):
        return "#cbd5e1"
    if float(dist) <= raio:
        return "#16a34a"
    if float(dist) <= raio * 2.0:
        return "#f59e0b"
    return cor_fora


def construir_mapa_territorial_2d(
    meta: dict,
    limite_gdf: gpd.GeoDataFrame,
    setores: gpd.GeoDataFrame,
    saude_gdf: gpd.GeoDataFrame,
    osm_camadas: dict,
    faixa_hidrica_gdf: gpd.GeoDataFrame | None,
    prefeitura: dict,
    resumo: dict,
    params: ParametrosAnalise,
    dem_info: dict | None = None,
    decliv_info: dict | None = None,
) -> folium.Map:
    """Constroi mapa Folium completo com mapas base, cobertura de servicos e declividade."""
    limite = limite_gdf.geometry.union_all()
    centro = limite.centroid

    mapa = folium.Map(
        location=[centro.y, centro.x],
        zoom_start=11,
        tiles=None,
        control_scale=True,
        prefer_canvas=True,
    )

    # Mapas base 100% gratuitos e sem chave de API (Claro, Cinza, Ruas, Satelite e Fundo Neutro)
    folium.TileLayer(
        tiles="https://server.arcgisonline.com/ArcGIS/rest/services/World_Topo_Map/MapServer/tile/{z}/{y}/{x}",
        attr="Tiles &copy; Esri &mdash; Esri, HERE, Garmin, OpenStreetMap contributors",
        name="Mapa Claro Topografico (Esri)",
        show=True,
    ).add_to(mapa)
    folium.TileLayer(
        tiles="https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Light_Gray_Base/MapServer/tile/{z}/{y}/{x}",
        attr="Tiles &copy; Esri &mdash; Esri, HERE, Garmin",
        name="Mapa Cinza Minimalista (Esri)",
        show=False,
    ).add_to(mapa)
    folium.TileLayer(
        tiles="OpenStreetMap",
        name="Mapa de Ruas (OpenStreetMap)",
        show=False,
    ).add_to(mapa)
    folium.TileLayer(
        tiles="https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
        attr="Tiles &copy; Esri &mdash; Source: Esri, Maxar, Earthstar Geographics",
        name="Satelite (Esri World Imagery)",
        show=False,
    ).add_to(mapa)
    folium.TileLayer(
        tiles="",
        attr="Fundo neutro analitico",
        name="Fundo neutro (sem mapa base)",
        show=False,
    ).add_to(mapa)

    Fullscreen(position="topleft", title="Tela cheia", title_cancel="Sair da tela cheia").add_to(mapa)

    # Prepara copia leve dos setores para GeoJSON
    colunas_geo = [
        "code_tract_clean",
        "bairro",
        "situacao_padrao",
        "populacao",
        "domicilios",
        "area_km2",
        "densidade",
        "dist_saude_km",
        "status_saude",
        "dist_educacao_km",
        "status_educacao",
        "geometry",
    ]
    setores_plot = setores[[c for c in colunas_geo if c in setores.columns]].copy()
    setores_plot["dist_saude_txt"] = setores_plot["dist_saude_km"].apply(
        lambda v: f"{v:.2f} km" if pd.notna(v) else "Sem dados"
    )
    setores_plot["dist_edu_txt"] = setores_plot["dist_educacao_km"].apply(
        lambda v: f"{v:.2f} km" if pd.notna(v) else "Sem dados"
    )

    # 1. Populacao por setor censitario
    max_pop = max(int(setores_plot["populacao"].max()), 1)
    escala = linear.YlOrRd_09.scale(0, max_pop)
    escala.caption = "Populacao residente por setor — IBGE Censo 2022"
    setores_fg = folium.FeatureGroup(name="Populacao por setor (IBGE 2022)", show=True)
    folium.GeoJson(
        setores_plot,
        style_function=lambda f: {
            "fillColor": escala(f["properties"].get("populacao", 0)),
            "color": "#ffffff",
            "weight": 0.9,
            "fillOpacity": 0.68,
        },
        highlight_function=lambda _: {"color": "#0f172a", "weight": 2.2, "fillOpacity": 0.85},
        tooltip=folium.GeoJsonTooltip(
            fields=[
                "code_tract_clean",
                "bairro",
                "situacao_padrao",
                "populacao",
                "domicilios",
                "densidade",
                "dist_saude_txt",
                "dist_edu_txt",
            ],
            aliases=[
                "Setor:",
                "Bairro:",
                "Situacao:",
                "Populacao:",
                "Domicilios:",
                "Densidade (hab/km²):",
                "Dist. Saude:",
                "Dist. Educacao:",
            ],
            localize=True,
            sticky=False,
        ),
    ).add_to(setores_fg)
    setores_fg.add_to(mapa)
    escala.add_to(mapa)

    # 2. Camada analitica: Cobertura de Saude
    cob_saude_fg = folium.FeatureGroup(
        name=f"Cobertura de Saude (raio {params.raio_saude_km:.1f} km)",
        show=False,
    )
    folium.GeoJson(
        setores_plot,
        style_function=lambda f: {
            "fillColor": _cor_cobertura(f["properties"].get("dist_saude_km"), params.raio_saude_km, "#dc2626"),
            "color": "#ffffff",
            "weight": 0.8,
            "fillOpacity": 0.65,
        },
        highlight_function=lambda _: {"color": "#111827", "weight": 2, "fillOpacity": 0.85},
        tooltip=folium.GeoJsonTooltip(
            fields=["code_tract_clean", "bairro", "populacao", "dist_saude_txt", "status_saude"],
            aliases=["Setor:", "Bairro:", "Populacao:", "Dist. Saude:", "Status Saude:"],
            localize=True,
            sticky=False,
        ),
    ).add_to(cob_saude_fg)
    cob_saude_fg.add_to(mapa)

    # 3. Camada analitica: Cobertura de Educacao
    cob_edu_fg = folium.FeatureGroup(
        name=f"Cobertura de Educacao (raio {params.raio_educacao_km:.1f} km)",
        show=False,
    )
    folium.GeoJson(
        setores_plot,
        style_function=lambda f: {
            "fillColor": _cor_cobertura(f["properties"].get("dist_educacao_km"), params.raio_educacao_km, "#7c3aed"),
            "color": "#ffffff",
            "weight": 0.8,
            "fillOpacity": 0.65,
        },
        highlight_function=lambda _: {"color": "#111827", "weight": 2, "fillOpacity": 0.85},
        tooltip=folium.GeoJsonTooltip(
            fields=["code_tract_clean", "bairro", "populacao", "dist_edu_txt", "status_educacao"],
            aliases=["Setor:", "Bairro:", "Populacao:", "Dist. Educacao:", "Status Educacao:"],
            localize=True,
            sticky=False,
        ),
    ).add_to(cob_edu_fg)
    cob_edu_fg.add_to(mapa)

    # 4. Camada raster de Declividade do Terreno (Copernicus DEM)
    if dem_info is not None and decliv_info is not None:
        decliv_fg = folium.FeatureGroup(name="Declividade do Terreno (EMBRAPA / DEM)", show=False)
        uri_png, bounds_img = _declividade_para_data_uri(dem_info, decliv_info)
        folium.raster_layers.ImageOverlay(
            image=uri_png,
            bounds=bounds_img,
            opacity=0.78,
            interactive=False,
            name="Declividade (DEM)",
        ).add_to(decliv_fg)
        decliv_fg.add_to(mapa)

    # 5. Limite municipal
    limite_fg = folium.FeatureGroup(name="Limite municipal", show=True)
    folium.GeoJson(
        limite_gdf,
        style_function=lambda _: {"color": "#dc2626", "weight": 3, "fillOpacity": 0},
        tooltip=f"Limite municipal de {meta['nome']} ({meta['uf']})",
    ).add_to(limite_fg)
    limite_fg.add_to(mapa)

    # 6. Unidades de Saude
    fonte_saude = resumo["infraestrutura"]["fonte_saude"]
    saude_fg = MarkerCluster(name=f"Saude ({fonte_saude})", show=True, disableClusteringAtZoom=14)
    for _, item in saude_gdf.iterrows():
        detalhes = (
            f"{escape(str(item.get('tipo_exibicao', '')))}<br>"
            f"{escape(str(item.get('endereco_exibicao', '')))}<br>"
            f"Ref.: {escape(str(item.get('codigo_exibicao', '')))}"
        )
        _marcador_estilo(
            item["latitude"],
            item["longitude"],
            "+",
            "#0ea5e9",
            item["nome_exibicao"],
            detalhes,
            saude_fg,
        )
    saude_fg.add_to(mapa)

    # 7. Educacao e equipamentos OSM (filtrados estritamente dentro do limite!)
    educacao_fg = MarkerCluster(name="Educacao (OSM)", show=True, disableClusteringAtZoom=14)
    for item in osm_camadas["educacao"]:
        _marcador_estilo(item["lat"], item["lon"], "E", "#7c3aed", item["nome"], f"Tipo: {escape(item['tipo'])}", educacao_fg)
    educacao_fg.add_to(mapa)

    publicos_fg = MarkerCluster(name="Equipamentos publicos (OSM)", show=False)
    for item in osm_camadas["publicos"]:
        _marcador_estilo(item["lat"], item["lon"], "P", "#475569", item["nome"], f"Tipo: {escape(item['tipo'])}", publicos_fg)
    publicos_fg.add_to(mapa)

    nascentes_fg = MarkerCluster(name="Nascentes (OSM)", show=False)
    for item in osm_camadas["nascentes"]:
        _marcador_estilo(item["lat"], item["lon"], "~", "#0284c7", item["nome"], "Nascente cadastrada no OSM", nascentes_fg)
    nascentes_fg.add_to(mapa)

    parques_fg = MarkerCluster(name="Parques e areas protegidas (OSM)", show=False)
    for item in osm_camadas["parques"]:
        _marcador_estilo(item["lat"], item["lon"], "A", "#16a34a", item["nome"], "Parque ou area protegida (OSM)", parques_fg)
    parques_fg.add_to(mapa)

    # 8. Hidrografia e Vias
    hidrografia = osm_camadas["hidrografia"]
    hidro_fg = folium.FeatureGroup(name="Rios e corregos (OSM)", show=True)
    if hidrografia["features"]:
        folium.GeoJson(
            hidrografia,
            style_function=lambda _: {"color": "#0284c7", "weight": 2.4, "opacity": 0.9},
            tooltip=folium.GeoJsonTooltip(fields=["nome"], aliases=["Curso d'agua:"]),
        ).add_to(hidro_fg)
    hidro_fg.add_to(mapa)

    vias = osm_camadas["vias"]
    vias_fg = folium.FeatureGroup(name="Vias principais (OSM)", show=False)
    if vias["features"]:
        folium.GeoJson(
            vias,
            style_function=lambda f: {
                "color": "#475569",
                "weight": 3 if f["properties"].get("highway") in {"motorway", "trunk", "primary"} else 1.8,
                "opacity": 0.78,
            },
            tooltip=folium.GeoJsonTooltip(fields=["nome", "highway"], aliases=["Via:", "Classe:"]),
        ).add_to(vias_fg)
    vias_fg.add_to(mapa)

    # 9. Faixa de atencao hidrica metrica
    atencao_fg = folium.FeatureGroup(
        name=f"Atencao hidrica ({int(params.faixa_hidrica_m)} m, indicativa)",
        show=False,
    )
    if faixa_hidrica_gdf is not None and not faixa_hidrica_gdf.empty:
        folium.GeoJson(
            faixa_hidrica_gdf,
            style_function=lambda _: {"color": "#f97316", "weight": 1.2, "fillColor": "#fb923c", "fillOpacity": 0.28},
            tooltip=f"Faixa indicativa de {int(params.faixa_hidrica_m)} m. Nao representa mapeamento oficial de risco.",
        ).add_to(atencao_fg)
    atencao_fg.add_to(mapa)

    # 10. Sede / Prefeitura
    sede_fg = folium.FeatureGroup(name="Sede / Prefeitura", show=True)
    _marcador_estilo(
        float(prefeitura["lat"]),
        float(prefeitura["lon"]),
        "★",
        "#dc2626",
        str(prefeitura["nome"]),
        escape(str(prefeitura["endereco"])),
        sede_fg,
    )
    sede_fg.add_to(mapa)

    minx, miny, maxx, maxy = limite.bounds
    mapa.fit_bounds([[miny, minx], [maxy, maxx]])
    folium.LayerControl(collapsed=False, position="topright").add_to(mapa)

    # Painel flutuante recolhivel com KPIs corrigidos e legenda de cobertura/declividade
    dem = resumo["demografia"]
    infra = resumo["infraestrutura"]
    cob = resumo["cobertura"]
    rel = resumo["relevo"]
    pct_s = f"{cob['pct_populacao_coberta_saude']:.0f}%" if cob["pct_populacao_coberta_saude"] is not None else "N/D"
    pct_e = f"{cob['pct_populacao_coberta_educacao']:.0f}%" if cob["pct_populacao_coberta_educacao"] is not None else "N/D"

    painel_html = f"""
    <div id="geopro-hud" class="painel-info">
      <div class="painel-top">
        <div>
          <div class="titulo">GeoPro — {escape(meta['nome'])} ({escape(meta['uf'])})</div>
          <div class="subtitulo">Alterne mapas base, cobertura e declividade no canto superior direito</div>
        </div>
        <button class="btn-min" onclick="document.getElementById('geopro-hud').classList.toggle('minimizado')">Recolher</button>
      </div>
      <div class="painel-corpo">
        <div class="cards">
          <div><b>{dem['populacao_total']:,}</b><span>habitantes</span></div>
          <div><b>{dem['setores_total']}</b><span>setores IBGE</span></div>
          <div><b>{infra['unidades_saude']}</b><span>saude ({escape(fonte_saude)})</span></div>
          <div><b>{infra['pontos_educacao']}</b><span>escolas (no limite)</span></div>
          <div><b>{pct_s}</b><span>cob. saude (&le;{params.raio_saude_km:.1f}km)</span></div>
          <div><b>{pct_e}</b><span>cob. educ. (&le;{params.raio_educacao_km:.1f}km)</span></div>
        </div>
        <div class="legendas-inline">
          <span><b>Cobertura:</b> <i style="background:#16a34a"></i>Atendido <i style="background:#f59e0b"></i>Intermediario <i style="background:#dc2626"></i>Critico</span>
          <span><b>Declividade media:</b> {rel['declividade_media_pct']}% (alt. {rel['altitude_min_m']:.0f}–{rel['altitude_max_m']:.0f} m)</span>
        </div>
        <div class="aviso">A faixa hidrica de {int(params.faixa_hidrica_m)} m e uma triagem indicativa, nao um mapa oficial de risco.</div>
        <div class="fontes">Fontes: IBGE Censo 2022 · {escape(fonte_saude)} · © OpenStreetMap contributors · Copernicus GLO-30.</div>
      </div>
    </div>
    """.replace(f"{dem['populacao_total']:,}", f"{dem['populacao_total']:,}".replace(",", "."))

    mapa.get_root().html.add_child(folium.Element(painel_html))
    mapa.get_root().header.add_child(
        folium.Element(
            """
            <style>
              html, body {font-family: Inter, system-ui, sans-serif; background:#f5f7f4;}
              .leaflet-container {background:linear-gradient(145deg,#f8faf7,#e8efe8);}
              .painel-info {position:fixed;z-index:9999;top:12px;left:54px;width:min(680px,calc(100vw - 360px));
                background:rgba(255,255,255,.94);backdrop-filter:blur(10px);border:1px solid #dbe5dc;
                border-radius:14px;padding:12px 15px;box-shadow:0 10px 28px rgba(15,23,42,.14);color:#0f172a;}
              .painel-top {display:flex;justify-content:space-between;align-items:flex-start;gap:10px;}
              .btn-min {border:1px solid #cbd5e1;background:#f8fafc;color:#334155;border-radius:8px;
                padding:4px 10px;font-size:11px;cursor:pointer;font-weight:600;white-space:nowrap;}
              .btn-min:hover {background:#e2e8f0;}
              .painel-info.minimizado .painel-corpo {display:none;}
              .titulo {font-size:18px;font-weight:750;}
              .subtitulo {font-size:11.5px;color:#64748b;margin-top:2px;}
              .cards {display:grid;grid-template-columns:repeat(6,1fr);gap:7px;margin-top:10px;}
              .cards div {background:#f1f5f9;border-radius:9px;padding:7px 8px;}
              .cards b {display:block;font-size:15px;color:#0f766e;}
              .cards span {display:block;font-size:9.5px;color:#475569;line-height:1.2;margin-top:2px;}
              .legendas-inline {display:flex;flex-wrap:wrap;gap:12px;font-size:10.5px;color:#334155;margin-top:8px;align-items:center;}
              .legendas-inline i {display:inline-block;width:9px;height:9px;border-radius:3px;margin:0 3px 0 6px;vertical-align:middle;}
              .aviso {font-size:10px;color:#9a3412;margin-top:6px;}
              .fontes {font-size:9.5px;color:#64748b;margin-top:3px;}
              .leaflet-control-layers {border:0!important;border-radius:12px!important;box-shadow:0 8px 24px rgba(0,0,0,.15)!important;
                max-height:calc(100vh - 28px);overflow:auto;font-size:12px;}
              .leaflet-popup-content {line-height:1.45;}
              .legend {border-radius:10px!important;box-shadow:0 5px 18px rgba(0,0,0,.12)!important;}
              @media(max-width:960px){
                .painel-info{left:10px;top:10px;width:calc(100vw - 20px);}
                .cards{grid-template-columns:repeat(3,1fr);}
                .leaflet-control-layers{margin-top:210px!important;}
              }
            </style>
            """
        )
    )
    return mapa


def salvar_mapa_2d_html(mapa: folium.Map, destino: Path) -> Path:
    destino.parent.mkdir(parents=True, exist_ok=True)
    mapa.save(str(destino))
    return destino
