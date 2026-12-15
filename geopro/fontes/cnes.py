"""CNES/SES-GO: estabelecimentos de saude de Neropolis."""

import tempfile
from pathlib import Path

import geopandas as gpd
import pandas as pd

from .. import geo
from ..config import Arquivos, CRS_GEOGRAFICO, Urls
from .rede import baixar


def ler_saude() -> gpd.GeoDataFrame:
    return geo.ler(Arquivos.saude)


def atualizar_saude(limite) -> None:
    """Baixa o cadastro estadual e guarda apenas os estabelecimentos dentro de Neropolis."""
    with tempfile.TemporaryDirectory() as pasta:
        csv = baixar(Urls.cnes_goias, Path(pasta) / "cnes.csv")
        dados = pd.read_csv(csv, sep=";", encoding="utf-8-sig", dtype=str)
    dados = dados[(dados.codigo_ibge == "521450") | dados.municipio.str.upper().eq("NEROPOLIS")].copy()
    dados["latitude"] = pd.to_numeric(dados.latitude, errors="coerce")
    dados["longitude"] = pd.to_numeric(dados.longitude, errors="coerce")
    dados = dados.dropna(subset=["latitude", "longitude"])

    def juntar(*partes):
        return " ".join(str(p) for p in partes if isinstance(p, str) and p.strip() and p != "-")

    pontos = gpd.GeoDataFrame(
        {
            "nome": dados.nome_fantasia.fillna("").str.strip(),
            "tipo": dados.tipo_estabelecimento.fillna("").str.strip(),
            "endereco": [juntar(l, n, b) for l, n, b in zip(dados.logradouro, dados.numero, dados.bairro)],
            "cnes": dados.cnes.fillna(""),
        },
        geometry=gpd.points_from_xy(dados.longitude, dados.latitude),
        crs=CRS_GEOGRAFICO,
    )
    pontos = pontos[pontos.geometry.within(limite.buffer(0.001))]
    pontos.to_file(Arquivos.saude, driver="GeoJSON")
    print(f"Saude salva: {len(pontos)} estabelecimentos")
