"""Cobertura por raio: area de alcance de equipamentos e quanto de cada setor ela cobre."""

import geopandas as gpd
import pandas as pd

from . import geo
from .config import COBERTURA, CRS_GEOGRAFICO, CRS_METRICO


def classificar(fracao: float) -> str:
    if fracao >= COBERTURA["atendido"]:
        return "atendido"
    if fracao >= COBERTURA["intermediario"]:
        return "intermediario"
    return "critico"


def calcular(setores: gpd.GeoDataFrame, pontos: gpd.GeoDataFrame, limite, raio_m: float = None):
    """Devolve (area de alcance em 4326, fracao de area coberta por setor, area em km2).

    A area de alcance e a uniao de circulos de `raio_m` ao redor dos pontos,
    recortada pelo limite municipal.
    """
    raio_m = raio_m or COBERTURA["raio_m"]
    if pontos.empty:
        return gpd.GeoDataFrame(geometry=[], crs=CRS_GEOGRAFICO), pd.Series(0.0, index=setores.index), 0.0

    limite_m = gpd.GeoSeries([limite], crs=CRS_GEOGRAFICO).to_crs(CRS_METRICO).union_all()
    alcance_m = pontos.to_crs(CRS_METRICO).buffer(raio_m, resolution=24).union_all().intersection(limite_m)

    setores_m = geo.em_metros(setores)
    fracao = setores_m.intersection(alcance_m).area / setores_m.area
    alcance = gpd.GeoDataFrame(geometry=[alcance_m], crs=CRS_METRICO).to_crs(CRS_GEOGRAFICO)
    alcance["geometry"] = alcance.geometry.simplify(0.00002)
    return alcance, fracao.clip(0, 1).fillna(0), alcance_m.area / 1e6
