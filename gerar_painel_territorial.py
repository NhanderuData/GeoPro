"""Gera o Painel Territorial 2D, Relevo 3D, Graficos e Relatorio de Neropolis usando o GeoPro."""

from geopro.cli import executar_pipeline_municipio
from geopro.config import CODIGO_NEROPOLIS, UF_NEROPOLIS


def main() -> None:
    resultado = executar_pipeline_municipio(
        codigo_ibge=CODIGO_NEROPOLIS,
        uf=UF_NEROPOLIS,
        salvar_arquivos=True,
    )
    res = resultado["resumo"]
    print(f"Populacao representada: {res['demografia']['populacao_total']}")
    print(
        f"Saude: {res['infraestrutura']['unidades_saude']} ({res['infraestrutura']['fonte_saude']}) | "
        f"Educacao (no limite): {res['infraestrutura']['pontos_educacao']} | "
        f"Hidrografia: {res['infraestrutura']['trechos_hidrograficos']}"
    )
    for chave, caminho in resultado["arquivos"].items():
        print(f"  {chave}: {caminho.resolve()}")


if __name__ == "__main__":
    main()
