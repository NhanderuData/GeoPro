"""IBGE: limite municipal, setores censitarios e populacao do Censo 2022."""

import tempfile
import zipfile
from pathlib import Path

import geopandas as gpd
import pandas as pd

from .. import geo
from ..config import Arquivos, CODIGO_IBGE, UF, Urls
from .rede import baixar


def ler_limite() -> gpd.GeoDataFrame:
    return geo.ler(Arquivos.limite)


def ler_setores() -> gpd.GeoDataFrame:
    """Setores censitarios com populacao e domicilios (Censo 2022) e indicadores derivados."""
    setores = geo.ler(Arquivos.setores)
    setores["id"] = setores.code_tract.astype("int64").astype(str)
    setores = setores.merge(ler_populacao(), left_on="id", right_on="CD_SETOR", how="left")
    setores["populacao"] = setores.populacao.fillna(0).astype(int)
    setores["domicilios"] = setores.domicilios.fillna(0).astype(int)
    setores["area_km2"] = geo.area_km2(setores)
    setores["densidade"] = (setores.populacao / setores.area_km2.where(setores.area_km2 > 0)).fillna(0)
    setores["hab_dom"] = (setores.populacao / setores.domicilios.where(setores.domicilios > 0)).fillna(0)
    setores["distrito"] = setores.name_district.fillna("")
    return setores


def ler_populacao() -> pd.DataFrame:
    return pd.read_csv(Arquivos.populacao, sep=";", dtype={"CD_SETOR": str})


# ------------------------------------------------------------------ atualizacao
def atualizar_malhas() -> None:
    """Baixa limite e setores de Neropolis pelo geobr."""
    import geobr

    municipios = geobr.read_municipality(code_muni=UF, year=2022)
    municipio = municipios[municipios["code_muni"].astype(int) == CODIGO_IBGE].copy()
    setores = geobr.read_census_tract(code_tract=CODIGO_IBGE, year=2022)
    Arquivos.limite.parent.mkdir(parents=True, exist_ok=True)
    municipio.to_file(Arquivos.limite, driver="GeoJSON")
    setores.to_file(Arquivos.setores, driver="GeoJSON")
    print(f"Malhas salvas: {len(setores)} setores censitarios")


def atualizar_populacao() -> None:
    """Extrai do agregado nacional do IBGE apenas os setores de Neropolis."""
    with tempfile.TemporaryDirectory() as pasta:
        arquivo_zip = baixar(Urls.ibge_setores, Path(pasta) / "ibge.zip")
        with zipfile.ZipFile(arquivo_zip) as arquivo:
            dados = pd.read_csv(
                arquivo.open(arquivo.namelist()[0]),
                sep=";",
                encoding="latin1",
                usecols=["CD_SETOR", "CD_MUN", "v0001", "v0002"],
                dtype={"CD_SETOR": str, "CD_MUN": str},
            )
    dados = dados[dados.CD_MUN == str(CODIGO_IBGE)]
    saida = pd.DataFrame(
        {
            "CD_SETOR": dados.CD_SETOR,
            "populacao": pd.to_numeric(dados.v0001, errors="coerce").fillna(0).astype(int),
            "domicilios": pd.to_numeric(dados.v0002, errors="coerce").fillna(0).astype(int),
        }
    ).sort_values("CD_SETOR")
    saida.to_csv(Arquivos.populacao, sep=";", index=False)
    print(f"Populacao salva: {len(saida)} setores, {saida.populacao.sum()} habitantes")
