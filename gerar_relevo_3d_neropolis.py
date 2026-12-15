"""Gera uma visualizacao 3D offline do relevo de Neropolis."""

from pathlib import Path

import geopandas as gpd
import numpy as np
import plotly.graph_objects as go
import requests
import tifffile
from scipy.ndimage import gaussian_filter
from shapely import contains_xy


PASTA_DADOS = Path(__file__).parent / "dados" / "neropolis"
ARQUIVO_DEM = PASTA_DADOS / "Copernicus_DSM_COG_10_S17_00_W050_00_DEM.tif"
URL_DEM = (
    "https://copernicus-dem-30m.s3.amazonaws.com/"
    "Copernicus_DSM_COG_10_S17_00_W050_00_DEM/"
    "Copernicus_DSM_COG_10_S17_00_W050_00_DEM.tif"
)
ARQUIVO_LIMITE = PASTA_DADOS / "limite_neropolis.geojson"
ARQUIVO_HTML = PASTA_DADOS / "mapa_3d_neropolis_sem_vegetacao.html"
PREFEITURA_LAT = -16.40698
PREFEITURA_LON = -49.21944


def main() -> None:
    if not ARQUIVO_DEM.exists():
        print("Baixando o modelo de elevacao Copernicus GLO-30...")
        ARQUIVO_DEM.parent.mkdir(parents=True, exist_ok=True)
        with requests.get(URL_DEM, stream=True, timeout=120) as resposta:
            resposta.raise_for_status()
            with ARQUIVO_DEM.open("wb") as arquivo:
                for bloco in resposta.iter_content(chunk_size=1024 * 1024):
                    arquivo.write(bloco)

    limite = gpd.read_file(ARQUIVO_LIMITE).to_crs(4326)
    geometria = limite.geometry.union_all()
    min_lon, min_lat, max_lon, max_lat = geometria.bounds

    with tifffile.TiffFile(ARQUIVO_DEM) as tif:
        pagina = tif.pages[0]
        escala_x, escala_y, _ = pagina.tags["ModelPixelScaleTag"].value
        _, _, _, origem_lon, origem_lat, _ = pagina.tags["ModelTiepointTag"].value
        dem = pagina.asarray()

    # Recorta primeiro pela caixa envolvente do municipio.
    col_ini = max(0, int(np.floor((min_lon - origem_lon) / escala_x)))
    col_fim = min(dem.shape[1], int(np.ceil((max_lon - origem_lon) / escala_x)))
    lin_ini = max(0, int(np.floor((origem_lat - max_lat) / escala_y)))
    lin_fim = min(dem.shape[0], int(np.ceil((origem_lat - min_lat) / escala_y)))

    # Reducao leve mantem o HTML rapido sem perder a forma geral do relevo.
    passo = max(1, int(max(lin_fim - lin_ini, col_fim - col_ini) / 220))
    z_bruto = dem[lin_ini:lin_fim:passo, col_ini:col_fim:passo].astype(float)
    # Suavizacao espacial reduz ruido pontual do DSM sem alterar a tendencia do relevo.
    z_suave = gaussian_filter(z_bruto, sigma=2.2, mode="nearest")
    z = z_suave.copy()
    lons = origem_lon + (np.arange(col_ini, col_fim, passo) + 0.5) * escala_x
    lats = origem_lat - (np.arange(lin_ini, lin_fim, passo) + 0.5) * escala_y
    lon_grade, lat_grade = np.meshgrid(lons, lats)

    dentro = contains_xy(geometria, lon_grade, lat_grade)
    z[~dentro] = np.nan

    centro_lon = (min_lon + max_lon) / 2
    centro_lat = (min_lat + max_lat) / 2
    x_km = (lon_grade - centro_lon) * 111.32 * np.cos(np.radians(centro_lat))
    y_km = (lat_grade - centro_lat) * 111.32

    valores = z[np.isfinite(z)]
    cor_min, cor_max = np.nanpercentile(valores, [2, 98])
    superficie = go.Surface(
        x=x_km,
        y=y_km,
        z=z,
        customdata=np.dstack((lat_grade, lon_grade)),
        colorscale=[
            [0.00, "#6f4e2f"],
            [0.22, "#a98252"],
            [0.45, "#d7c79a"],
            [0.68, "#8fa58b"],
            [0.86, "#527d78"],
            [1.00, "#e8f1ef"],
        ],
        cmin=cor_min,
        cmax=cor_max,
        colorbar={"title": "Altitude (m)", "thickness": 18},
        hovertemplate=(
            "Altitude: %{z:.1f} m<br>Latitude: %{customdata[0]:.5f}"
            "<br>Longitude: %{customdata[1]:.5f}<extra></extra>"
        ),
        lighting={"ambient": 0.72, "diffuse": 0.65, "roughness": 0.92, "specular": 0.12},
        lightposition={"x": 100, "y": -150, "z": 250},
        contours={
            "z": {
                "show": True,
                "usecolormap": False,
                "color": "rgba(70,70,60,0.38)",
                "width": 1,
                "start": float(np.floor(valores.min() / 25) * 25),
                "end": float(np.ceil(valores.max() / 25) * 25),
                "size": 25,
            }
        },
    )

    traces = [superficie]
    geometrias = list(geometria.geoms) if geometria.geom_type == "MultiPolygon" else [geometria]
    for poligono in geometrias:
        coords = np.asarray(poligono.exterior.coords)
        bx = (coords[:, 0] - centro_lon) * 111.32 * np.cos(np.radians(centro_lat))
        by = (coords[:, 1] - centro_lat) * 111.32
        cols = np.clip(np.searchsorted(lons, coords[:, 0]), 0, len(lons) - 1)
        # As latitudes estao em ordem decrescente.
        lins = np.clip(np.searchsorted(-lats, -coords[:, 1]), 0, len(lats) - 1)
        bz = z_suave[lins, cols] + 7
        traces.append(
            go.Scatter3d(
                x=bx,
                y=by,
                z=bz,
                mode="lines",
                line={"color": "#ef4444", "width": 7},
                name="Limite de Neropolis",
                hoverinfo="name",
            )
        )

    # Prefeitura Municipal: Praca Antonio Dutra, n. 1, Centro.
    prefeitura_x = (PREFEITURA_LON - centro_lon) * 111.32 * np.cos(np.radians(centro_lat))
    prefeitura_y = (PREFEITURA_LAT - centro_lat) * 111.32
    prefeitura_col = int(np.clip(np.searchsorted(lons, PREFEITURA_LON), 0, len(lons) - 1))
    prefeitura_lin = int(np.clip(np.searchsorted(-lats, -PREFEITURA_LAT), 0, len(lats) - 1))
    prefeitura_z = float(z_suave[prefeitura_lin, prefeitura_col])
    traces.append(
        go.Scatter3d(
            x=[prefeitura_x, prefeitura_x],
            y=[prefeitura_y, prefeitura_y],
            z=[prefeitura_z, prefeitura_z + 35],
            mode="lines+markers+text",
            line={"color": "#dc2626", "width": 6},
            marker={"color": "#ef0000", "size": [2, 9], "symbol": "circle"},
            text=["", "Prefeitura"],
            textposition="top center",
            name="Prefeitura Municipal",
            hovertemplate=(
                "<b>Prefeitura Municipal de Neropolis</b><br>"
                "Praca Antonio Dutra, 1 - Centro<br>"
                f"Latitude: {PREFEITURA_LAT:.5f}<br>"
                f"Longitude: {PREFEITURA_LON:.5f}<br>"
                f"Altitude do terreno: {prefeitura_z:.1f} m<extra></extra>"
            ),
        )
    )

    figura = go.Figure(data=traces)
    figura.update_layout(
        title={
            "text": (
                "Relevo 3D harmonizado de Neropolis (GO)"
                f"<br><sup>Copernicus GLO-30 | superficie suavizada | altitude {valores.min():.0f}–{valores.max():.0f} m</sup>"
            ),
            "x": 0.5,
        },
        template="plotly_white",
        scene={
            "xaxis_title": "Oeste–Leste (km)",
            "yaxis_title": "Sul–Norte (km)",
            "zaxis_title": "Altitude (m)",
            "aspectmode": "manual",
            # Exagero vertical reduzido para uma aparencia mais proxima da realidade.
            "aspectratio": {"x": 0.8, "y": 1, "z": 0.08},
            "camera": {"eye": {"x": 1.5, "y": -1.7, "z": 1.25}},
        },
        margin={"l": 0, "r": 0, "b": 0, "t": 80},
        legend={"x": 0.01, "y": 0.99},
    )
    figura.write_html(
        ARQUIVO_HTML,
        include_plotlyjs=True,
        full_html=True,
        config={"responsive": True, "displaylogo": False},
    )

    print(f"Altitude minima: {valores.min():.1f} m")
    print(f"Altitude maxima: {valores.max():.1f} m")
    print(f"Visualizacao criada em: {ARQUIVO_HTML.resolve()}")


if __name__ == "__main__":
    main()
