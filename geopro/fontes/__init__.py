"""Fontes de dados de Neropolis.

As funcoes `ler_*` usam apenas os arquivos locais em dados/neropolis.
As funcoes `atualizar_*` buscam os dados na web e regravam esses arquivos.
"""

from .cnes import atualizar_saude, ler_saude
from .ibge import atualizar_malhas, atualizar_populacao, ler_limite, ler_populacao, ler_setores
from .osm import atualizar_osm, ler_equipamentos, ler_hidrografia, ler_vias

__all__ = [
    "atualizar_malhas",
    "atualizar_osm",
    "atualizar_populacao",
    "atualizar_saude",
    "ler_equipamentos",
    "ler_hidrografia",
    "ler_limite",
    "ler_populacao",
    "ler_saude",
    "ler_setores",
    "ler_vias",
]
