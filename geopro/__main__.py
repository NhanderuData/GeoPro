"""Linha de comando do GeoPro.

  python -m geopro                 gera painel e relevo com os dados locais
  python -m geopro painel          gera so o painel territorial
  python -m geopro relevo          gera so o relevo 3D
  python -m geopro atualizar       baixa novamente os dados de Neropolis (web)
"""

import argparse


def main() -> None:
    parser = argparse.ArgumentParser(prog="geopro", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("comando", nargs="?", default="tudo", choices=["tudo", "painel", "relevo", "atualizar"])
    args = parser.parse_args()

    if args.comando == "atualizar":
        from . import fontes, geo

        fontes.atualizar_malhas()
        limite = geo.uniao(fontes.ler_limite())
        for etapa in (fontes.atualizar_populacao, lambda: fontes.atualizar_saude(limite), lambda: fontes.atualizar_osm(limite)):
            try:
                etapa()
            except Exception as erro:  # mantem os arquivos locais anteriores
                print(f"Aviso: atualizacao falhou ({erro}); arquivo local mantido.")
        return

    if args.comando in ("tudo", "painel"):
        from . import painel

        painel.gerar()
    if args.comando in ("tudo", "relevo"):
        from . import relevo

        relevo.gerar()


if __name__ == "__main__":
    main()
