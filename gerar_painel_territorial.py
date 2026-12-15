"""Gera um painel territorial 2D, limpo e interativo, de Neropolis."""

from html import escape
from io import BytesIO
from pathlib import Path
import json
import zipfile

import folium
from folium.plugins import MarkerCluster
import geopandas as gpd
import numpy as np
import pandas as pd
import requests
from branca.colormap import linear
from shapely.geometry import LineString, Point, mapping


RAIZ = Path(__file__).parent
PASTA = RAIZ / "dados" / "neropolis"
SETORES = PASTA / "setores_censitarios_neropolis_2022.geojson"
LIMITE = PASTA / "limite_neropolis.geojson"
IBGE_ZIP = PASTA / "ibge_setores_basico.zip"
CNES_CSV = PASTA / "cnes_goias.csv"
SAIDA = PASTA / "painel_territorial_neropolis.html"

URL_IBGE = (
    "https://ftp.ibge.gov.br/Censos/Censo_Demografico_2022/"
    "Agregados_por_Setores_Censitarios/Agregados_por_Setor_csv/"
    "Agregados_por_setores_basico_BR_20260520.zip"
)
URL_CNES = (
    "https://dadosabertos.go.gov.br/dataset/29fae0d4-170e-4f59-927e-a5070e917fe3/"
    "resource/7559175a-98ac-4719-bf30-5e6455ba57c5/download/"
    "cnes-estabelecimentos-de-saude-goias.csv"
)
URL_OVERPASS = "https://ovp.dresel.systems/api-sa/interpreter"


def baixar(url: str, destino: Path) -> None:
    if destino.exists():
        return
    destino.parent.mkdir(parents=True, exist_ok=True)
    with requests.get(url, stream=True, timeout=180) as resposta:
        resposta.raise_for_status()
        with destino.open("wb") as arquivo:
            for bloco in resposta.iter_content(1024 * 1024):
                arquivo.write(bloco)


def ler_populacao() -> pd.DataFrame:
    baixar(URL_IBGE, IBGE_ZIP)
    with zipfile.ZipFile(IBGE_ZIP) as arquivo:
        nome = arquivo.namelist()[0]
        dados = pd.read_csv(
            arquivo.open(nome),
            sep=";",
            encoding="latin1",
            usecols=["CD_SETOR", "CD_MUN", "SITUACAO", "AREA_KM2", "v0001", "v0002"],
            dtype={"CD_SETOR": str, "CD_MUN": str},
        )
    dados = dados[dados["CD_MUN"] == "5214507"].copy()
    dados["AREA_KM2"] = pd.to_numeric(dados.AREA_KM2.astype(str).str.replace(",", "."), errors="coerce")
    dados["populacao"] = pd.to_numeric(dados.v0001, errors="coerce").fillna(0).astype(int)
    dados["domicilios"] = pd.to_numeric(dados.v0002, errors="coerce").fillna(0).astype(int)
    return dados[["CD_SETOR", "SITUACAO", "AREA_KM2", "populacao", "domicilios"]]


def ler_saude(limite) -> gpd.GeoDataFrame:
    baixar(URL_CNES, CNES_CSV)
    dados = pd.read_csv(CNES_CSV, sep=";", encoding="utf-8-sig", dtype=str)
    dados = dados[(dados.codigo_ibge == "521450") | dados.municipio.str.upper().eq("NEROPOLIS")].copy()
    dados["latitude"] = pd.to_numeric(dados.latitude, errors="coerce")
    dados["longitude"] = pd.to_numeric(dados.longitude, errors="coerce")
    dados = dados.dropna(subset=["latitude", "longitude"])
    pontos = gpd.GeoDataFrame(
        dados,
        geometry=gpd.points_from_xy(dados.longitude, dados.latitude),
        crs=4326,
    )
    return pontos[pontos.geometry.within(limite.buffer(0.001))].copy()


def consultar_osm(bounds) -> list[dict]:
    min_lon, min_lat, max_lon, max_lat = bounds
    bbox = f"{min_lat},{min_lon},{max_lat},{max_lon}"
    consulta = f"""
    [out:json][timeout:120];
    (
      nwr["amenity"~"school|kindergarten|college|university"]({bbox});
      nwr["amenity"~"police|fire_station|townhall|community_centre"]({bbox});
      nwr["highway"~"motorway|trunk|primary|secondary|tertiary"]({bbox});
      nwr["waterway"~"river|stream|canal|drain"]({bbox});
      nwr["natural"="spring"]({bbox});
      nwr["leisure"~"park|nature_reserve"]({bbox});
      nwr["boundary"="protected_area"]({bbox});
    );
    out center geom tags;
    """
    resposta = requests.post(
        URL_OVERPASS,
        data={"data": consulta},
        headers={"User-Agent": "PainelTerritorialNeropolis/1.0 (projeto educacional)"},
        timeout=180,
    )
    resposta.raise_for_status()
    conteudo = resposta.json()
    if conteudo.get("error"):
        raise requests.RequestException(conteudo["error"])
    return conteudo.get("elements", [])


def ponto_elemento(item: dict):
    if "lat" in item:
        return item["lat"], item["lon"]
    centro = item.get("center")
    if centro:
        return centro["lat"], centro["lon"]
    geometria = item.get("geometry", [])
    if geometria:
        return np.mean([p["lat"] for p in geometria]), np.mean([p["lon"] for p in geometria])
    return None


def geojson_linhas(elementos: list[dict], seletor, limite) -> dict:
    feicoes = []
    for item in elementos:
        tags = item.get("tags", {})
        if not seletor(tags) or len(item.get("geometry", [])) < 2:
            continue
        coords = [(p["lon"], p["lat"]) for p in item["geometry"]]
        recorte = LineString(coords).intersection(limite)
        if recorte.is_empty:
            continue
        feicoes.append(
            {
                "type": "Feature",
                "properties": {"nome": tags.get("name", "Sem nome"), **tags},
                "geometry": mapping(recorte),
            }
        )
    return {"type": "FeatureCollection", "features": feicoes}


def marcador_emoji(lat, lon, emoji, cor, titulo, detalhes, grupo):
    html = (
        f'<div style="background:{cor};border:2px solid white;border-radius:50%;'
        f'width:28px;height:28px;display:grid;place-items:center;box-shadow:0 2px 7px #0005;'
        f'font-size:15px">{emoji}</div>'
    )
    popup = f"<b>{escape(titulo)}</b><br>{detalhes}"
    folium.Marker(
        [lat, lon],
        icon=folium.DivIcon(html=html, icon_size=(28, 28), icon_anchor=(14, 14)),
        tooltip=titulo,
        popup=folium.Popup(popup, max_width=360),
    ).add_to(grupo)


def main() -> None:
    limite_gdf = gpd.read_file(LIMITE).to_crs(4326)
    limite = limite_gdf.geometry.union_all()
    setores = gpd.read_file(SETORES).to_crs(4326)
    setores["code_tract"] = setores.code_tract.astype(str).str.replace(".0", "", regex=False)
    populacao = ler_populacao()
    setores = setores.merge(populacao, left_on="code_tract", right_on="CD_SETOR", how="left")
    setores["populacao"] = setores.populacao.fillna(0).astype(int)
    setores["domicilios"] = setores.domicilios.fillna(0).astype(int)
    setores["densidade"] = (setores.populacao / setores.area_km2.replace(0, np.nan)).fillna(0)
    setores["faixa_pop"] = setores.populacao.apply(lambda x: "Sem moradores" if x == 0 else f"{x:,}".replace(",", "."))

    saude = ler_saude(limite)
    try:
        osm = consultar_osm(limite.bounds)
    except requests.RequestException as erro:
        print(f"Aviso: consulta OSM indisponivel ({erro}). O painel sera criado sem essas camadas.")
        osm = []

    centro = limite.centroid
    mapa = folium.Map(
        location=[centro.y, centro.x],
        zoom_start=11,
        tiles=None,
        control_scale=True,
        prefer_canvas=True,
    )

    fundo = folium.FeatureGroup(name="Fundo neutro", show=True)
    fundo.add_to(mapa)

    limite_fg = folium.FeatureGroup(name="Limite municipal", show=True)
    folium.GeoJson(
        limite_gdf,
        style_function=lambda _: {"color": "#dc2626", "weight": 3, "fillOpacity": 0},
        tooltip="Limite municipal de Neropolis",
    ).add_to(limite_fg)
    limite_fg.add_to(mapa)

    max_pop = max(int(setores.populacao.max()), 1)
    escala = linear.YlOrRd_09.scale(0, max_pop)
    escala.caption = "Populacao residente por setor — Censo 2022"
    setores_fg = folium.FeatureGroup(name="Populacao por setor (IBGE)", show=True)
    folium.GeoJson(
        setores,
        style_function=lambda f: {
            "fillColor": escala(f["properties"].get("populacao", 0)),
            "color": "#ffffff",
            "weight": 0.8,
            "fillOpacity": 0.72,
        },
        highlight_function=lambda _: {"color": "#111827", "weight": 2, "fillOpacity": 0.85},
        tooltip=folium.GeoJsonTooltip(
            fields=["code_tract", "populacao", "domicilios", "densidade", "situacao", "area_km2"],
            aliases=["Setor:", "Populacao:", "Domicilios:", "Habitantes/km2:", "Situacao:", "Area (km2):"],
            localize=True,
            sticky=False,
        ),
    ).add_to(setores_fg)
    setores_fg.add_to(mapa)
    escala.add_to(mapa)

    saude_fg = MarkerCluster(name="Saude — CNES", show=True, disableClusteringAtZoom=14)
    for _, item in saude.iterrows():
        endereco = " ".join(filter(None, [item.get("logradouro"), item.get("numero"), item.get("bairro")]))
        detalhes = (
            f"{escape(str(item.get('tipo_estabelecimento', '')))}<br>"
            f"{escape(endereco)}<br>CNES: {escape(str(item.get('cnes', '')))}"
        )
        marcador_emoji(item.latitude, item.longitude, "+", "#0ea5e9", item.nome_fantasia, detalhes, saude_fg)
    saude_fg.add_to(mapa)

    educacao_fg = MarkerCluster(name="Educacao — OSM", show=True, disableClusteringAtZoom=14)
    publicos_fg = MarkerCluster(name="Equipamentos publicos — OSM", show=False)
    nascentes_fg = MarkerCluster(name="Nascentes — OSM", show=False)
    parques_fg = MarkerCluster(name="Parques e areas protegidas — OSM", show=False)
    for item in osm:
        tags = item.get("tags", {})
        ponto = ponto_elemento(item)
        if not ponto:
            continue
        lat, lon = ponto
        if not Point(lon, lat).within(limite):
            continue
        nome = tags.get("name") or tags.get("operator") or "Sem nome cadastrado"
        if tags.get("amenity") in {"school", "kindergarten", "college", "university"}:
            marcador_emoji(lat, lon, "E", "#7c3aed", nome, f"Tipo: {escape(tags.get('amenity', ''))}", educacao_fg)
        elif tags.get("amenity") in {"police", "fire_station", "townhall", "community_centre"}:
            marcador_emoji(lat, lon, "P", "#475569", nome, f"Tipo: {escape(tags.get('amenity', ''))}", publicos_fg)
        elif tags.get("natural") == "spring":
            marcador_emoji(lat, lon, "~", "#0284c7", nome, "Nascente cadastrada no OpenStreetMap", nascentes_fg)
        elif tags.get("leisure") in {"park", "nature_reserve"} or tags.get("boundary") == "protected_area":
            marcador_emoji(lat, lon, "A", "#16a34a", nome, "Parque ou area protegida cadastrada no OSM", parques_fg)
    for grupo in [educacao_fg, publicos_fg, nascentes_fg, parques_fg]:
        grupo.add_to(mapa)

    hidrografia = geojson_linhas(osm, lambda t: "waterway" in t, limite)
    hidro_fg = folium.FeatureGroup(name="Rios e corregos — OSM", show=True)
    if hidrografia["features"]:
        folium.GeoJson(
            hidrografia,
            style_function=lambda _: {"color": "#0284c7", "weight": 2.5, "opacity": 0.9},
            tooltip=folium.GeoJsonTooltip(fields=["nome"], aliases=["Curso d'agua:"]),
        ).add_to(hidro_fg)
    hidro_fg.add_to(mapa)

    vias = geojson_linhas(osm, lambda t: "highway" in t, limite)
    vias_fg = folium.FeatureGroup(name="Vias principais — OSM", show=False)
    if vias["features"]:
        folium.GeoJson(
            vias,
            style_function=lambda f: {
                "color": "#64748b",
                "weight": 3 if f["properties"].get("highway") in {"trunk", "primary"} else 1.8,
                "opacity": 0.75,
            },
            tooltip=folium.GeoJsonTooltip(fields=["nome", "highway"], aliases=["Via:", "Classe:"]),
        ).add_to(vias_fg)
    vias_fg.add_to(mapa)

    # Faixa de triagem de 100 m, explicitamente nao classificada como risco oficial.
    atencao_fg = folium.FeatureGroup(name="Atencao hidrica (100 m, indicativa)", show=False)
    if hidrografia["features"]:
        linhas = gpd.GeoDataFrame.from_features(hidrografia["features"], crs=4326).to_crs(31982)
        faixa_geom = linhas.buffer(100).union_all().intersection(
            gpd.GeoSeries([limite], crs=4326).to_crs(31982).union_all()
        )
        faixa = gpd.GeoDataFrame(geometry=[faixa_geom], crs=31982).to_crs(4326)
        folium.GeoJson(
            faixa,
            style_function=lambda _: {"color": "#f97316", "weight": 1, "fillColor": "#fb923c", "fillOpacity": 0.22},
            tooltip="Faixa indicativa de 100 m. Nao representa mapeamento oficial de risco.",
        ).add_to(atencao_fg)
    atencao_fg.add_to(mapa)

    marcador_emoji(
        -16.40698,
        -49.21944,
        "P",
        "#ef0000",
        "Prefeitura Municipal de Neropolis",
        "Praca Antonio Dutra, 1 — Centro",
        mapa,
    )

    minx, miny, maxx, maxy = limite.bounds
    mapa.fit_bounds([[miny, minx], [maxy, maxx]])
    folium.LayerControl(collapsed=False, position="topright").add_to(mapa)

    total_pop = int(setores.populacao.sum())
    escolas = sum(1 for i in osm if i.get("tags", {}).get("amenity") in {"school", "kindergarten", "college", "university"})
    cursos = len(hidrografia["features"])
    painel = f"""
    <div class="painel-info">
      <div class="titulo">Painel territorial de Neropolis</div>
      <div class="subtitulo">Selecione as camadas no canto superior direito</div>
      <div class="cards">
        <div><b>{total_pop:,}</b><span>habitantes nos setores</span></div>
        <div><b>{len(setores)}</b><span>setores censitarios</span></div>
        <div><b>{len(saude)}</b><span>unidades de saude</span></div>
        <div><b>{escolas}</b><span>pontos de educacao OSM</span></div>
        <div><b>{cursos}</b><span>trechos hidrograficos OSM</span></div>
      </div>
      <div class="aviso">A faixa de atencao hidrica e apenas uma triagem de 100 m, nao um mapa oficial de risco.</div>
      <div class="fontes">Fontes: IBGE Censo 2022 · CNES/SES-GO · © OpenStreetMap contributors (ODbL).</div>
    </div>
    """.replace(f"{total_pop:,}", f"{total_pop:,}".replace(",", "."))
    mapa.get_root().html.add_child(folium.Element(painel))
    mapa.get_root().header.add_child(
        folium.Element(
            """
            <style>
              html, body {font-family: Inter, system-ui, sans-serif; background:#f5f7f4;}
              .leaflet-container {background:linear-gradient(145deg,#f8faf7,#e8efe8);}
              .painel-info {position:fixed;z-index:9999;top:14px;left:54px;width:min(630px,calc(100vw - 430px));
                background:rgba(255,255,255,.94);backdrop-filter:blur(8px);border:1px solid #dbe5dc;
                border-radius:14px;padding:14px 16px;box-shadow:0 10px 28px #1f29371f;color:#17211a;}
              .titulo {font-size:20px;font-weight:750}.subtitulo{font-size:12px;color:#64748b;margin-top:2px}
              .cards {display:grid;grid-template-columns:repeat(5,1fr);gap:8px;margin-top:12px}
              .cards div{background:#f1f5f1;border-radius:9px;padding:8px}.cards b{display:block;font-size:17px}
              .cards span{display:block;font-size:10px;color:#64748b;line-height:1.2;margin-top:2px}
              .aviso{font-size:10px;color:#9a3412;margin-top:8px}
              .fontes{font-size:9px;color:#64748b;margin-top:4px}
              .leaflet-control-layers{border:0!important;border-radius:12px!important;box-shadow:0 8px 24px #0002!important;
                max-height:calc(100vh - 30px);overflow:auto;font-size:12px}
              .leaflet-popup-content{line-height:1.5}.legend{border-radius:10px!important;box-shadow:0 5px 18px #0002!important}
              @media(max-width:900px){.painel-info{left:10px;top:10px;width:calc(100vw - 20px)}
                .cards{grid-template-columns:repeat(3,1fr)}.leaflet-control-layers{margin-top:190px!important}}
            </style>
            """
        )
    )
    mapa.save(SAIDA)
    print(f"Populacao representada: {total_pop}")
    print(f"Saude: {len(saude)} | Educacao OSM: {escolas} | Hidrografia: {cursos}")
    print(f"Painel criado em: {SAIDA.resolve()}")


if __name__ == "__main__":
    main()
