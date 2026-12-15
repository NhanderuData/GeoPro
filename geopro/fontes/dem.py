"""Copernicus GLO-30: modelo digital de superficie recortado para Neropolis."""

from dataclasses import dataclass

import numpy as np
import tifffile

from ..config import Arquivos, Urls
from .rede import baixar


@dataclass
class Recorte:
    z: np.ndarray       # altitudes (m), linhas de norte para sul
    lons: np.ndarray    # longitude do centro de cada coluna
    lats: np.ndarray    # latitude do centro de cada linha (decrescente)
    passo_lon: float    # graus por celula
    passo_lat: float


def garantir_dem() -> None:
    if not Arquivos.dem.exists():
        print("Baixando o modelo de elevacao Copernicus GLO-30...")
        baixar(Urls.dem, Arquivos.dem)


def recortar(bounds, celulas_max: int = 220) -> Recorte:
    """Recorta o DEM pela caixa envolvente, reduzindo para ~`celulas_max` celulas no maior eixo."""
    garantir_dem()
    min_lon, min_lat, max_lon, max_lat = bounds
    with tifffile.TiffFile(Arquivos.dem) as tif:
        pagina = tif.pages[0]
        escala_x, escala_y, _ = pagina.tags["ModelPixelScaleTag"].value
        _, _, _, origem_lon, origem_lat, _ = pagina.tags["ModelTiepointTag"].value
        dem = pagina.asarray()

    col_ini = max(0, int(np.floor((min_lon - origem_lon) / escala_x)))
    col_fim = min(dem.shape[1], int(np.ceil((max_lon - origem_lon) / escala_x)))
    lin_ini = max(0, int(np.floor((origem_lat - max_lat) / escala_y)))
    lin_fim = min(dem.shape[0], int(np.ceil((origem_lat - min_lat) / escala_y)))

    passo = max(1, int(max(lin_fim - lin_ini, col_fim - col_ini) / celulas_max))
    return Recorte(
        z=dem[lin_ini:lin_fim:passo, col_ini:col_fim:passo].astype(float),
        lons=origem_lon + (np.arange(col_ini, col_fim, passo) + 0.5) * escala_x,
        lats=origem_lat - (np.arange(lin_ini, lin_fim, passo) + 0.5) * escala_y,
        passo_lon=escala_x * passo,
        passo_lat=escala_y * passo,
    )
