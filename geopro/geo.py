"""Utilitarios de geoprocessamento e conversao para GeoJSON compacto."""

import geopandas as gpd
import numpy as np
import pandas as pd
from shapely.geometry import mapping

from .config import CRS_GEOGRAFICO, CRS_METRICO


def ler(caminho) -> gpd.GeoDataFrame:
    return gpd.read_file(caminho).to_crs(CRS_GEOGRAFICO)


def uniao(gdf: gpd.GeoDataFrame):
    return gdf.geometry.union_all()


def em_metros(gdf: gpd.GeoDataFrame) -> gpd.GeoDataFrame:
    return gdf.to_crs(CRS_METRICO)


def comprimento_km(gdf: gpd.GeoDataFrame) -> pd.Series:
    if gdf.empty:
        return pd.Series(dtype=float)
    return em_metros(gdf).length / 1000


def area_km2(gdf: gpd.GeoDataFrame) -> pd.Series:
    return em_metros(gdf).area / 1e6


def recortar(gdf: gpd.GeoDataFrame, limite) -> gpd.GeoDataFrame:
    """Recorta as geometrias pelo limite e descarta o que ficar vazio."""
    recorte = gdf.copy()
    recorte["geometry"] = recorte.geometry.intersection(limite)
    return recorte[~recorte.geometry.is_empty].copy()


def faixa_ao_redor(linhas: gpd.GeoDataFrame, distancia_m: float, limite) -> tuple[gpd.GeoDataFrame, float]:
    """Faixa de `distancia_m` ao redor das linhas, recortada pelo limite. Retorna (faixa, area km2)."""
    if linhas.empty:
        return gpd.GeoDataFrame(geometry=[], crs=CRS_GEOGRAFICO), 0.0
    limite_m = gpd.GeoSeries([limite], crs=CRS_GEOGRAFICO).to_crs(CRS_METRICO).union_all()
    faixa_m = em_metros(linhas).buffer(distancia_m).union_all().intersection(limite_m)
    faixa = gpd.GeoDataFrame(geometry=[faixa_m], crs=CRS_METRICO).to_crs(CRS_GEOGRAFICO)
    faixa["geometry"] = faixa.geometry.simplify(0.00003)
    return faixa, faixa_m.area / 1e6


def arredondar_coords(valor, casas: int = 6):
    if isinstance(valor, (list, tuple)):
        return [arredondar_coords(v, casas) for v in valor]
    if isinstance(valor, float):
        return round(valor, casas)
    return valor


def _valor_json(valor):
    if isinstance(valor, np.integer):
        return int(valor)
    if isinstance(valor, (np.floating, float)):
        return round(float(valor), 4) if np.isfinite(valor) else None
    if valor is None or (not isinstance(valor, (list, dict, str)) and pd.isna(valor)):
        return None
    return valor


def para_geojson(gdf: gpd.GeoDataFrame, colunas: list[str], casas: int = 6) -> dict:
    """FeatureCollection compacta, so com as colunas pedidas e coordenadas arredondadas."""
    feicoes = []
    for _, linha in gdf.iterrows():
        geometria = mapping(linha.geometry)
        feicoes.append(
            {
                "type": "Feature",
                "properties": {c: _valor_json(linha[c]) for c in colunas},
                "geometry": {"type": geometria["type"], "coordinates": arredondar_coords(geometria["coordinates"], casas)},
            }
        )
    return {"type": "FeatureCollection", "features": feicoes}
