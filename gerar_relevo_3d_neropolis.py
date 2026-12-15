"""Gera o mapa 3D interativo (Relevo + Declividade + Hidrografia) de Neropolis usando o GeoPro."""

from geopro.analise import calcular_declividade, extrair_camadas_osm
from geopro.config import CODIGO_NEROPOLIS, ParametrosAnalise, UF_NEROPOLIS
from geopro.dados import (
    carregar_dem_recortado,
    carregar_limite_e_setores,
    consultar_osm,
    localizar_prefeitura,
)
from geopro.relevo3d import construir_figura_relevo_3d, salvar_relevo_3d_html


def main() -> None:
    params = ParametrosAnalise()
    limite_gdf, _, meta = carregar_limite_e_setores(CODIGO_NEROPOLIS, UF_NEROPOLIS)
    limite = limite_gdf.geometry.union_all()
    osm_bruto = consultar_osm(limite.bounds, meta["pasta"], usar_cache=True)
    osm_camadas = extrair_camadas_osm(osm_bruto, limite)
    prefeitura = localizar_prefeitura(meta["codigo_ibge"], meta["nome"], limite, osm_bruto)

    dem_info = carregar_dem_recortado(limite, resolucao_max=params.resolucao_3d, sigma=params.suavizacao_sigma)
    decliv_info = calcular_declividade(dem_info)

    figura = construir_figura_relevo_3d(
        meta=meta,
        geometria=limite,
        dem_info=dem_info,
        decliv_info=decliv_info,
        prefeitura=prefeitura,
        hidrografia_geojson=osm_camadas["hidrografia"],
        params=params,
    )
    saida = salvar_relevo_3d_html(
        figura,
        meta["pasta"] / "mapa_3d_neropolis_sem_vegetacao.html",
        offline=params.plotly_offline,
    )
    stats = decliv_info["stats"]
    print(f"Altitude: {stats['altitude_min_m']}–{stats['altitude_max_m']} m | Declividade media: {stats['declividade_media_pct']}%")
    print(f"Visualizacao 3D criada em: {saida.resolve()}")


if __name__ == "__main__":
    main()
