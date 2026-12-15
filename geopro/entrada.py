"""Tela de entrada do portal (login.html, na raiz do repositorio).

O fundo e o proprio relevo de Neropolis (sombreado e recortado pelo limite),
gerado do DEM; ao lado fica o componente de login. Depois de entrar, o
navegador vai para o portal index.html.
"""

from datetime import date

import numpy as np
from shapely import contains_xy

from . import fontes, geo, terreno
from .config import Arquivos
from .fontes import dem
from .interface import montar_pagina

LARGURA_ARTE = 520  # pixels no maior eixo da imagem do relevo


def _arte(limite) -> dict:
    """Relevo sombreado (PNG com transparencia fora do municipio) e o contorno em SVG."""
    recorte = dem.recortar(limite.bounds, celulas_max=LARGURA_ARTE, suavizacao=1.2)
    lon, lat = np.meshgrid(recorte.lons, recorte.lats)
    dentro = contains_xy(limite, lon, lat)
    dx_m = recorte.passo_lon * terreno.KM_POR_GRAU_LAT * 1000 * np.cos(np.radians(lat.mean()))
    dy_m = recorte.passo_lat * terreno.KM_POR_GRAU_LAT * 1000
    z = recorte.z
    cmin, cmax = np.percentile(z[dentro], [2, 98])
    luz = terreno._sombreamento(z, dx_m, dy_m, exagero=4)
    rgb = terreno._rampa((z - cmin) / (cmax - cmin)) * (0.4 + 0.6 * luz[..., None])
    rgba = np.dstack([np.clip(rgb, 0, 255), np.where(dentro, 255, 0)]).astype(np.uint8)

    # Contorno no mesmo sistema de pixels da imagem (x para leste, y para sul).
    altura, largura = z.shape
    oeste = recorte.lons[0] - recorte.passo_lon / 2
    norte = recorte.lats[0] + recorte.passo_lat / 2
    aneis = []
    for poligono in getattr(limite, "geoms", [limite]):
        xy = np.asarray(poligono.exterior.coords)
        px = (xy[:, 0] - oeste) / recorte.passo_lon
        py = (norte - xy[:, 1]) / recorte.passo_lat
        aneis.append("M" + " L".join(f"{x:.1f} {y:.1f}" for x, y in zip(px, py)) + " Z")
    return {"imagem": terreno._png(rgba), "largura": largura, "altura": altura, "contorno": " ".join(aneis)}


def montar_dados() -> dict:
    limite_gdf = fontes.ler_limite()
    limite = geo.uniao(limite_gdf)
    setores = fontes.ler_setores()
    recorte = dem.recortar(limite.bounds, celulas_max=400)
    lon, lat = np.meshgrid(recorte.lons, recorte.lats)
    z = recorte.z[contains_xy(limite, lon, lat)]
    return {
        "gerado_em": date.today().isoformat(),
        "municipio": {"nome": str(limite_gdf.name_muni.iloc[0]), "uf": str(limite_gdf.abbrev_state.iloc[0])},
        "numeros": {
            "populacao": int(setores.populacao.sum()),
            "setores": int(len(setores)),
            "area_km2": round(float(geo.area_km2(limite_gdf).sum()), 1),
            "alt_min": round(float(z.min())),
            "alt_max": round(float(z.max())),
        },
        "arte": _arte(limite),
    }


def gerar() -> None:
    montar_pagina("entrada", montar_dados(), Arquivos.entrada_html)
    print(f"Entrada criada em: {Arquivos.entrada_html}")
