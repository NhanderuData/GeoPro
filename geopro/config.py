"""Configuracoes centrais, constantes e utilitarios do GeoPro."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
import re
import unicodedata


RAIZ = Path(__file__).resolve().parent.parent
PASTA_DADOS = RAIZ / "dados"
PASTA_CACHE = PASTA_DADOS / "_cache"
PASTA_CACHE_DEM = PASTA_CACHE / "dem"

CODIGO_NEROPOLIS = 5214507
UF_NEROPOLIS = "GO"

URL_IBGE_CENSO_2022 = (
    "https://ftp.ibge.gov.br/Censos/Censo_Demografico_2022/"
    "Agregados_por_Setores_Censitarios/Agregados_por_Setor_csv/"
    "Agregados_por_setores_basico_BR_20260520.zip"
)

URL_CNES_GOIAS = (
    "https://dadosabertos.go.gov.br/dataset/29fae0d4-170e-4f59-927e-a5070e917fe3/"
    "resource/7559175a-98ac-4719-bf30-5e6455ba57c5/download/"
    "cnes-estabelecimentos-de-saude-goias.csv"
)

OVERPASS_ENDPOINTS = (
    "https://overpass-api.de/api/interpreter",
    "https://ovp.dresel.systems/api-sa/interpreter",
    "https://overpass.kumi.systems/api/interpreter",
)

URL_COPERNICUS_BASE = "https://copernicus-dem-30m.s3.amazonaws.com"

UFS_BRASIL = (
    "AC", "AL", "AM", "AP", "BA", "CE", "DF", "ES", "GO",
    "MA", "MG", "MS", "MT", "PA", "PB", "PE", "PI", "PR",
    "RJ", "RN", "RO", "RR", "RS", "SC", "SE", "SP", "TO",
)

# Sedes conhecidas com endereco detalhado (para outros municipios usa OSM/centroide).
PREFEITURAS_CONHECIDAS: dict[int, dict[str, object]] = {
    5214507: {
        "nome": "Prefeitura Municipal de Neropolis",
        "endereco": "Praca Antonio Dutra, 1 — Centro",
        "lat": -16.40698,
        "lon": -49.21944,
    }
}


@dataclass
class ParametrosAnalise:
    """Parametros configuraveis da analise territorial e do relevo 3D."""

    raio_saude_km: float = 1.5
    raio_educacao_km: float = 1.5
    faixa_hidrica_m: float = 100.0
    exagero_vertical: float = 0.10
    suavizacao_sigma: float = 2.0
    resolucao_3d: int = 220
    plotly_offline: bool = False


def slugify(texto: str) -> str:
    """Normaliza um nome para uso seguro em nomes de pastas e arquivos."""
    norm = unicodedata.normalize("NFKD", texto).encode("ascii", "ignore").decode("ascii")
    norm = re.sub(r"[^a-zA-Z0-9]+", "_", norm.strip().lower()).strip("_")
    return norm or "municipio"


def normalizar_texto(texto: str) -> str:
    """Remove acentos e converte para maiusculas para comparacao robusta."""
    return (
        unicodedata.normalize("NFKD", str(texto))
        .encode("ascii", "ignore")
        .decode("ascii")
        .strip()
        .upper()
    )


def epsg_utm_brasil(lon: float, lat: float) -> int:
    """Retorna o codigo EPSG SIRGAS 2000 UTM adequado a coordenada informada."""
    zona = int((lon + 180.0) // 6.0) + 1
    zona = max(18, min(25, zona))
    if lat >= 0:
        return 31954 + zona  # SIRGAS 2000 / UTM zone 18N..22N
    return 31960 + zona      # SIRGAS 2000 / UTM zone 18S..25S
