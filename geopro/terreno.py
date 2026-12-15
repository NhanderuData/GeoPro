"""Camadas do terreno para o mapa 2D: relevo sombreado, declividade e leitura sob o cursor.

As imagens sao PNG (RGBA) embutidas como data URI e sobrepostas no Leaflet;
fora do municipio o pixel e transparente.
"""

import base64

import geopandas as gpd
import imagecodecs
import numpy as np
from scipy.ndimage import gaussian_filter
from shapely import contains_xy

from .config import CLASSES_DECLIVIDADE, RAMPA_HIPSOMETRICA
from .fontes import dem

KM_POR_GRAU_LAT = 111.32


def _png(rgba: np.ndarray) -> str:
    return "data:image/png;base64," + base64.b64encode(imagecodecs.png_encode(rgba, level=9)).decode("ascii")


def _hex(cor: str) -> np.ndarray:
    return np.array([int(cor[i : i + 2], 16) for i in (1, 3, 5)], dtype=float)


def _rampa(t: np.ndarray) -> np.ndarray:
    """Aplica a rampa hipsometrica (posicoes 0..1) -> RGB float."""
    posicoes = np.array([p for p, _ in RAMPA_HIPSOMETRICA])
    cores = np.array([_hex(c) for _, c in RAMPA_HIPSOMETRICA])
    t = np.clip(t, 0, 1)
    return np.stack([np.interp(t, posicoes, cores[:, k]) for k in range(3)], axis=-1)


def _sombreamento(z, dx_m, dy_m, azimute=315, altura=45, exagero=3.0) -> np.ndarray:
    """Sombreamento (0..1) com luz de noroeste; exagero realca o relevo suave."""
    g_lin, g_col = np.gradient(z * exagero, dy_m, dx_m)
    dzdx, dzdy = g_col, -g_lin  # linhas vao de norte para sul
    normal = np.stack([-dzdx, -dzdy, np.ones_like(z)], axis=-1)
    normal /= np.linalg.norm(normal, axis=-1, keepdims=True)
    az, alt = np.radians(azimute), np.radians(altura)
    luz = np.array([np.cos(alt) * np.sin(az), np.cos(alt) * np.cos(az), np.sin(alt)])
    return np.clip(normal @ luz, 0, 1)


def _classe_declividade(pct: np.ndarray) -> np.ndarray:
    limites = [c["ate"] for c in CLASSES_DECLIVIDADE[:-1]]
    return np.digitize(pct, limites)


def montar(limite, setores: gpd.GeoDataFrame) -> dict:
    recorte = dem.recortar(limite.bounds, celulas_max=100_000)  # resolucao nativa (~30 m)
    # O GLO-30 e um modelo de superficie (copas e telhados entram na altitude):
    # suaviza mais para declividade/estatisticas e menos para o sombreamento.
    z = gaussian_filter(recorte.z, sigma=2.5, mode="nearest")
    z_detalhe = gaussian_filter(recorte.z, sigma=1.2, mode="nearest")
    lon, lat = np.meshgrid(recorte.lons, recorte.lats)
    dentro = contains_xy(limite, lon, lat)

    lat_media = float(np.mean(recorte.lats))
    dx_m = recorte.passo_lon * KM_POR_GRAU_LAT * np.cos(np.radians(lat_media)) * 1000
    dy_m = recorte.passo_lat * KM_POR_GRAU_LAT * 1000
    g_lin, g_col = np.gradient(z, dy_m, dx_m)
    declividade = np.hypot(g_lin, g_col) * 100  # %

    valores = z[dentro]
    cmin, cmax = np.percentile(valores, [2, 98])

    # Relevo sombreado: cor hipsometrica modulada pela luz.
    luz = _sombreamento(z_detalhe, dx_m, dy_m)
    rgb = _rampa((z - cmin) / (cmax - cmin)) * (0.45 + 0.55 * luz[..., None])
    hipsometria = np.dstack([np.clip(rgb, 0, 255), np.where(dentro, 255, 0)]).astype(np.uint8)

    classes = _classe_declividade(declividade)
    paleta = np.array([_hex(c["cor"]) for c in CLASSES_DECLIVIDADE])
    decl_rgba = np.dstack([paleta[classes], np.where(dentro, 255, 0)]).astype(np.uint8)

    total = dentro.sum()
    distribuicao = [
        {**c, "fracao": round(float(((classes == i) & dentro).sum() / total), 4)} for i, c in enumerate(CLASSES_DECLIVIDADE)
    ]

    # Media por setor censitario (estatistica zonal).
    zonal = []
    for geometria in setores.geometry:
        m = contains_xy(geometria, lon, lat)
        zonal.append(
            (round(float(z[m].mean()), 1), round(float(declividade[m].mean()), 2)) if m.any() else (None, None)
        )

    # Grade reduzida para leitura do cursor (altitude e declividade).
    passo = max(1, int(np.ceil(max(z.shape) / 240)))
    zr = np.where(dentro, z, np.nan)[::passo, ::passo]
    dr = np.where(dentro, declividade, np.nan)[::passo, ::passo]

    meia_lon, meia_lat = recorte.passo_lon / 2, recorte.passo_lat / 2
    norte, oeste = float(recorte.lats[0] + meia_lat), float(recorte.lons[0] - meia_lon)
    sul, leste = float(recorte.lats[-1] - meia_lat), float(recorte.lons[-1] + meia_lon)

    def lista(a, casas):
        return [[None if not np.isfinite(v) else (int(round(v)) if casas == 0 else round(float(v), casas)) for v in linha] for linha in a]

    return {
        "limites": [[sul, oeste], [norte, leste]],
        "hipsometria": _png(hipsometria),
        "declividade": _png(decl_rgba),
        "grade": {
            "norte": norte,
            "oeste": oeste,
            "passo_lat": float(recorte.passo_lat * passo),
            "passo_lon": float(recorte.passo_lon * passo),
            "altitude": lista(zr, 0),
            "declividade": lista(dr, 1),
        },
        "estatisticas": {
            "alt_min": round(float(valores.min()), 1),
            "alt_max": round(float(valores.max()), 1),
            "alt_media": round(float(valores.mean()), 1),
            "decl_media": round(float(declividade[dentro].mean()), 2),
            "cmin": round(float(cmin), 1),
            "cmax": round(float(cmax), 1),
            "resolucao_m": round(float((dx_m + dy_m) / 2), 1),
        },
        "classes_declividade": distribuicao,
        "rampa": RAMPA_HIPSOMETRICA,
        "zonal": zonal,
    }
