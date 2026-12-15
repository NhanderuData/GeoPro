"""Baixa e salva dados geograficos de Neropolis (GO) usando o geobr."""

from pathlib import Path

import geobr


CODIGO_NEROPOLIS = 5214507
PASTA_DADOS = Path(__file__).parent / "dados" / "neropolis"


def main() -> None:
    PASTA_DADOS.mkdir(parents=True, exist_ok=True)

    # Todos os municipios de Goias para localizar Neropolis.
    municipios_go = geobr.read_municipality(code_muni="GO", year=2022)

    # Recorte municipal e setores censitarios de Neropolis.
    neropolis = municipios_go[
        municipios_go["code_muni"].astype(int) == CODIGO_NEROPOLIS
    ].copy()
    setores_neropolis = geobr.read_census_tract(
        code_tract=CODIGO_NEROPOLIS,
        year=2022,
    )

    neropolis.to_file(PASTA_DADOS / "limite_neropolis.geojson", driver="GeoJSON")
    setores_neropolis.to_file(
        PASTA_DADOS / "setores_censitarios_neropolis_2022.geojson",
        driver="GeoJSON",
    )
    print(neropolis.head())
    print(f"Municipios carregados em GO: {len(municipios_go)}")
    print(f"Setores censitarios de Neropolis: {len(setores_neropolis)}")
    print(f"Arquivos salvos em: {PASTA_DADOS.resolve()}")


if __name__ == "__main__":
    main()
