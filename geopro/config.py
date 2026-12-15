"""Configuracao central do GeoPro: caminhos, municipio, fontes e constantes."""

from __future__ import annotations

import re
import unicodedata
from dataclasses import dataclass
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
PASTA_DADOS = RAIZ / "dados"
PASTA_MUNICIPIO = PASTA_DADOS / "neropolis"
PASTA_INTERFACE = RAIZ / "interface"

# Municipio de estudo
CODIGO_IBGE = 5214507
UF = "GO"

# SIRGAS 2000 / UTM 22S: medidas de area e comprimento em metros.
CRS_GEOGRAFICO = 4326
CRS_METRICO = 31982

# Cobertura por raio (triagem de acesso, nao substitui estudo de rede viaria).
COBERTURA = {
    "raio_m": 1500,
    "atendido": 0.8,       # >= 80% da area do setor dentro do raio
    "intermediario": 0.3,  # >= 30%
}

# Classes de declividade (%) da EMBRAPA (1979).
CLASSES_DECLIVIDADE = [
    {"ate": 3, "nome": "Plano", "cor": "#1a9850"},
    {"ate": 8, "nome": "Suave ondulado", "cor": "#91cf60"},
    {"ate": 20, "nome": "Ondulado", "cor": "#fee08b"},
    {"ate": 45, "nome": "Forte ondulado", "cor": "#fc8d59"},
    {"ate": 75, "nome": "Montanhoso", "cor": "#d73027"},
    {"ate": None, "nome": "Escarpado", "cor": "#7f0000"},
]

# Rampa hipsometrica (marrom -> areia -> verde-acinzentado -> claro), no formato Plotly.
RAMPA_HIPSOMETRICA = [
    [0.00, "#6f4e2f"],
    [0.22, "#a98252"],
    [0.45, "#d7c79a"],
    [0.68, "#8fa58b"],
    [0.86, "#527d78"],
    [1.00, "#e8f1ef"],
]

PREFEITURA = {
    "nome": "Prefeitura Municipal de Nerópolis",
    "endereco": "Praça Antônio Dutra, 1 — Centro",
    "lat": -16.40698,
    "lon": -49.21944,
}


class Arquivos:
    """Arquivos locais de Neropolis (todos versionados, exceto o DEM)."""

    limite = PASTA_MUNICIPIO / "limite_neropolis.geojson"
    setores = PASTA_MUNICIPIO / "setores_censitarios_neropolis_2022.geojson"
    populacao = PASTA_MUNICIPIO / "populacao_setores_neropolis_2022.csv"
    saude = PASTA_MUNICIPIO / "saude_cnes_neropolis.geojson"
    equipamentos = PASTA_MUNICIPIO / "equipamentos_osm_neropolis.geojson"
    hidrografia = PASTA_MUNICIPIO / "hidrografia_osm_neropolis.geojson"
    vias = PASTA_MUNICIPIO / "vias_osm_neropolis.geojson"
    dem = PASTA_MUNICIPIO / "Copernicus_DSM_COG_10_S17_00_W050_00_DEM.tif"

    painel_html = PASTA_MUNICIPIO / "painel_territorial_neropolis.html"
    relevo_html = PASTA_MUNICIPIO / "mapa_3d_neropolis_sem_vegetacao.html"
    entrada_html = RAIZ / "login.html"  # tela de entrada do portal (GitHub Pages)


class Urls:
    """Fontes remotas usadas apenas para atualizar os arquivos locais."""

    ibge_setores = (
        "https://ftp.ibge.gov.br/Censos/Censo_Demografico_2022/"
        "Agregados_por_Setores_Censitarios/Agregados_por_Setor_csv/"
        "Agregados_por_setores_basico_BR_20260520.zip"
    )
    cnes_goias = (
        "https://dadosabertos.go.gov.br/dataset/29fae0d4-170e-4f59-927e-a5070e917fe3/"
        "resource/7559175a-98ac-4719-bf30-5e6455ba57c5/download/"
        "cnes-estabelecimentos-de-saude-goias.csv"
    )
    overpass = [
        "https://ovp.dresel.systems/api-sa/interpreter",
        "https://overpass-api.de/api/interpreter",
    ]
    dem = (
        "https://copernicus-dem-30m.s3.amazonaws.com/"
        "Copernicus_DSM_COG_10_S17_00_W050_00_DEM/"
        "Copernicus_DSM_COG_10_S17_00_W050_00_DEM.tif"
    )


USER_AGENT = "GeoPro-Neropolis/2.0 (projeto educacional)"


# ---------------------------------------------------------------------------
# Pipeline multimunicipal (app.py / python -m geopro.cli)
# ---------------------------------------------------------------------------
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
