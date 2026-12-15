"""Relevo 3D de Neropolis (interface/paginas/relevo).

O Python prepara a grade de altitudes e as estatisticas; a cena Plotly e
montada no navegador por interface/paginas/relevo/cena.js.
"""

from datetime import date

import numpy as np
from scipy.ndimage import gaussian_filter
from shapely import contains_xy

from . import fontes, geo
from .config import Arquivos, PREFEITURA, RAMPA_HIPSOMETRICA
from .fontes import dem
from .interface import montar_pagina

KM_POR_GRAU_LAT = 111.32
EQUIDISTANCIA_CURVAS_M = 25
CELULAS_3D = 400  # celulas no maior eixo da malha 3D

RAMPA = RAMPA_HIPSOMETRICA


def _lista(matriz: np.ndarray, casas: int = 1):
    """Matriz numpy -> listas JSON, com NaN virando null."""
    arredondada = np.round(matriz.astype(float), casas)
    return [[None if not np.isfinite(v) else float(v) for v in linha] for linha in arredondada]


def montar_dados() -> dict:
    limite_gdf = fontes.ler_limite()
    limite = geo.uniao(limite_gdf)
    limite_m = geo.uniao(geo.em_metros(limite_gdf))
    # Malha de ~60 m: o DEM nativo (~30 m) sem copas e construcoes, suavizado
    # de leve e reduzido por media de blocos (sem serrilhado).
    recorte = dem.recortar(limite.bounds, celulas_max=CELULAS_3D, suavizacao=1.5)
    z_suave = gaussian_filter(recorte.z, sigma=0.7, mode="nearest")
    lon_grade, lat_grade = np.meshgrid(recorte.lons, recorte.lats)
    dentro = contains_xy(limite, lon_grade, lat_grade)
    z = np.where(dentro, z_suave, np.nan)

    min_lon, min_lat, max_lon, max_lat = limite.bounds
    centro_lon, centro_lat = (min_lon + max_lon) / 2, (min_lat + max_lat) / 2
    km_por_grau_lon = KM_POR_GRAU_LAT * np.cos(np.radians(centro_lat))
    x_km = (recorte.lons - centro_lon) * km_por_grau_lon
    y_km = (recorte.lats - centro_lat) * KM_POR_GRAU_LAT

    def para_xy(lon, lat):
        return (np.asarray(lon) - centro_lon) * km_por_grau_lon, (np.asarray(lat) - centro_lat) * KM_POR_GRAU_LAT

    def altitude(lon, lat):
        col = np.clip(np.searchsorted(recorte.lons, lon), 0, len(recorte.lons) - 1)
        lin = np.clip(np.searchsorted(-recorte.lats, -np.asarray(lat)), 0, len(recorte.lats) - 1)
        return z_suave[lin, col]

    # Declividade (graus) a partir do gradiente em metros.
    dx_m = recorte.passo_lon * km_por_grau_lon * 1000
    dy_m = recorte.passo_lat * KM_POR_GRAU_LAT * 1000
    gy, gx = np.gradient(z_suave, dy_m, dx_m)
    declividade = np.degrees(np.arctan(np.hypot(gx, gy)))

    valores = z[np.isfinite(z)]
    decl = declividade[dentro]
    i_max = np.nanargmax(z)
    i_min = np.nanargmin(z)
    cmin, cmax = np.nanpercentile(valores, [2, 98])
    contagem, bordas = np.histogram(valores, bins=24)

    # Limite municipal sobre o terreno.
    contornos = []
    geometrias = list(limite.geoms) if limite.geom_type == "MultiPolygon" else [limite]
    for poligono in geometrias:
        coords = np.asarray(poligono.exterior.coords)
        bx, by = para_xy(coords[:, 0], coords[:, 1])
        contornos.append(
            {
                "x": np.round(bx, 4).tolist(),
                "y": np.round(by, 4).tolist(),
                "z": np.round(altitude(coords[:, 0], coords[:, 1]) + 7, 1).tolist(),
            }
        )

    px, py = para_xy(PREFEITURA["lon"], PREFEITURA["lat"])
    pz = float(altitude(PREFEITURA["lon"], PREFEITURA["lat"]))
    extensao_x = float(x_km.max() - x_km.min())
    extensao_y = float(y_km.max() - y_km.min())
    amplitude = float(valores.max() - valores.min())

    def ponto(i):
        lin, col = np.unravel_index(i, z.shape)
        return {"lat": round(float(recorte.lats[lin]), 5), "lon": round(float(recorte.lons[col]), 5), "z": round(float(z[lin, col]), 1)}

    return {
        "gerado_em": date.today().isoformat(),
        "municipio": {
            "nome": str(limite_gdf.name_muni.iloc[0]),
            "uf": str(limite_gdf.abbrev_state.iloc[0]),
            "estado": str(limite_gdf.name_state.iloc[0]),
            "area_km2": round(limite_m.area / 1e6, 2),
            "perimetro_km": round(limite_m.length / 1000, 2),
        },
        "grade": {
            "x": np.round(x_km, 4).tolist(),
            "y": np.round(y_km, 4).tolist(),
            "lon": np.round(recorte.lons, 6).tolist(),
            "lat": np.round(recorte.lats, 6).tolist(),
            "z": _lista(z),
            "declividade": _lista(np.where(dentro, declividade, np.nan)),
            "resolucao_m": round(float((dx_m + dy_m) / 2), 1),
        },
        "estatisticas": {
            "min": round(float(valores.min()), 1),
            "max": round(float(valores.max()), 1),
            "media": round(float(valores.mean()), 1),
            "mediana": round(float(np.median(valores)), 1),
            "desvio": round(float(valores.std()), 1),
            "amplitude": round(amplitude, 1),
            "declividade_media": round(float(decl.mean()), 2),
            "declividade_p90": round(float(np.percentile(decl, 90)), 2),
            "ponto_mais_alto": ponto(i_max),
            "ponto_mais_baixo": ponto(i_min),
        },
        "histograma": {"contagem": contagem.tolist(), "bordas": np.round(bordas, 1).tolist()},
        "cores": {"rampa": RAMPA, "cmin": round(float(cmin), 1), "cmax": round(float(cmax), 1)},
        "curvas": {
            "inicio": float(np.floor(valores.min() / EQUIDISTANCIA_CURVAS_M) * EQUIDISTANCIA_CURVAS_M),
            "fim": float(np.ceil(valores.max() / EQUIDISTANCIA_CURVAS_M) * EQUIDISTANCIA_CURVAS_M),
            "passo": EQUIDISTANCIA_CURVAS_M,
        },
        "limite": contornos,
        "prefeitura": {**PREFEITURA, "x": round(float(px), 4), "y": round(float(py), 4), "z": round(pz, 1)},
        "proporcao": {
            "x": round(extensao_x / extensao_y, 4),
            "y": 1.0,
            # Altura da cena que corresponde a escala vertical real (1x).
            "z_real": round((amplitude / 1000) / extensao_y, 5),
        },
        "fontes": ["Copernicus GLO-30 © DLR/Airbus", "IBGE (limite municipal)"],
    }


def gerar() -> None:
    dados = montar_dados()
    montar_pagina("relevo", dados, Arquivos.relevo_html)
    e = dados["estatisticas"]
    print(f"Altitude: {e['min']} a {e['max']} m | declividade media {e['declividade_media']} graus")
    print(f"Relevo criado em: {Arquivos.relevo_html}")
