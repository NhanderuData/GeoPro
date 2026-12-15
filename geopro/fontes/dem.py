"""Copernicus GLO-30: modelo digital de superficie recortado para Neropolis.

O GLO-30 e um DSM: copas de arvores e construcoes entram na altitude e viram
"bolhas" no relevo. `recortar` aproxima o terreno nu (abertura morfologica) e
reduz a resolucao por media de blocos, sem o serrilhado de pular pixels.
"""

from dataclasses import dataclass

import numpy as np
import tifffile
from scipy.ndimage import binary_dilation, gaussian_filter, grey_opening, label, maximum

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


M_POR_GRAU = 111_320


def _disco(raio: int) -> np.ndarray:
    eixo = np.arange(-raio, raio + 1)
    return np.hypot(*np.meshgrid(eixo, eixo)) <= raio


def remover_dossel(z: np.ndarray, celula_m: float, larguras_m=(150, 300), limiar_m: float = 3.0, plato: float = 0.3, altura_max_m: float = 16.0
) -> np.ndarray:
    """Aproxima o terreno nu removendo copas e construcoes do DSM.

    Para cada largura, a abertura morfologica destaca o que fica acima do
    terreno (objetos mais estreitos que a largura). Copas e telhados formam
    um *plato* sobre o chao (altura parecida no objeto inteiro); morros
    formam um *pico* (altura cresce para o centro). So os objetos com pelo
    menos `plato` da area acima de metade da altura maxima sao removidos,
    com transicao suave na borda. Morros e encostas ficam intactos.
    """
    for largura in larguras_m:
        raio = max(1, int(round(largura / 2 / celula_m)))
        aberto = grey_opening(z, footprint=_disco(raio))
        d = z - aberto
        rotulos, n = label(d > limiar_m)
        if not n:
            continue
        indices = np.arange(1, n + 1)
        altura = np.concatenate([[0.0], maximum(d, rotulos, indices)])
        area = np.bincount(rotulos.ravel(), minlength=n + 1)
        alto = np.bincount(rotulos.ravel(), weights=(d > 0.5 * altura[rotulos]).ravel(), minlength=n + 1)
        # Objetos pequenos (< ~1 ha) nao tem forma confiavel: decide pela altura.
        pequeno = area < 12
        # Copas no GLO-30 ficam tipicamente entre 5 e 15 m; acima de `altura_max_m` e relevo.
        e_dossel = np.where(pequeno, altura <= 8, alto / np.maximum(area, 1) >= plato) & (altura <= altura_max_m)
        e_dossel |= altura <= 4
        e_dossel[0] = False
        objeto = binary_dilation(e_dossel[rotulos], iterations=1)
        peso = np.clip(gaussian_filter(objeto.astype(float), sigma=1.0) * 1.5, 0, 1)
        z = z * (1 - peso) + aberto * peso
    return z


def _media_blocos(z: np.ndarray, fator: int) -> np.ndarray:
    if fator == 1:
        return z
    lin, col = (z.shape[0] // fator) * fator, (z.shape[1] // fator) * fator
    return z[:lin, :col].reshape(lin // fator, fator, col // fator, fator).mean(axis=(1, 3))


def recortar(bounds, celulas_max: int = 220, terreno_nu: bool = True, suavizacao: float = 1.0) -> Recorte:
    """Recorta o DEM pela caixa envolvente e reduz para ~`celulas_max` celulas no maior eixo.

    terreno_nu: remove copas/construcoes antes de reduzir (ver `remover_dossel`).
    suavizacao: sigma (em celulas nativas de ~30 m) do filtro gaussiano final.
    """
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

    z = dem[lin_ini:lin_fim, col_ini:col_fim].astype(float)
    if terreno_nu:
        celula_m = escala_y * M_POR_GRAU
        z = remover_dossel(z, celula_m)
    if suavizacao:
        z = gaussian_filter(z, sigma=suavizacao, mode="nearest")

    fator = max(1, int(np.ceil(max(z.shape) / celulas_max)))
    z = _media_blocos(z, fator)
    # Centro de cada bloco de `fator` x `fator` pixels.
    lons = origem_lon + (col_ini + (np.arange(z.shape[1]) + 0.5) * fator) * escala_x
    lats = origem_lat - (lin_ini + (np.arange(z.shape[0]) + 0.5) * fator) * escala_y
    return Recorte(z=z, lons=lons, lats=lats, passo_lon=escala_x * fator, passo_lat=escala_y * fator)
