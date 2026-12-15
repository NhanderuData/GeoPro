"""Baixa e salva dados geograficos de Neropolis (GO) usando o nucleo GeoPro."""

from geopro.config import CODIGO_NEROPOLIS, UF_NEROPOLIS
from geopro.dados import carregar_limite_e_setores


def main() -> None:
    limite, setores, meta = carregar_limite_e_setores(
        codigo_ibge=CODIGO_NEROPOLIS,
        uf=UF_NEROPOLIS,
        forcar_download=True,
    )
    print(f"Municipio: {meta['nome']} ({meta['uf']}) — IBGE {meta['codigo_ibge']}")
    print(f"Setores censitarios carregados: {len(setores)}")
    print(f"Arquivos salvos em: {meta['pasta'].resolve()}")


if __name__ == "__main__":
    main()
