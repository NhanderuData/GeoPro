"""Orquestrador completo e interface de linha de comando (CLI) do GeoPro."""

from __future__ import annotations

import argparse
from pathlib import Path

from geopro.analise import (
    calcular_declividade,
    calcular_faixa_hidrica,
    compilar_resumo,
    enriquecer_setores,
    extrair_camadas_osm,
)
from geopro.config import CODIGO_NEROPOLIS, ParametrosAnalise, UF_NEROPOLIS
from geopro.dados import (
    carregar_dem_recortado,
    carregar_limite_e_setores,
    consultar_osm,
    ler_populacao_ibge,
    ler_saude,
    localizar_prefeitura,
    resolver_municipio,
)
from geopro.graficos import construir_graficos_estatisticos, salvar_painel_graficos_html
from geopro.painel2d import construir_mapa_territorial_2d, salvar_mapa_2d_html
from geopro.relatorio import salvar_resumo_e_relatorios
from geopro.relevo3d import construir_figura_relevo_3d, salvar_relevo_3d_html


def executar_pipeline_municipio(
    codigo_ibge: int | None = None,
    nome_municipio: str | None = None,
    uf: str = UF_NEROPOLIS,
    params: ParametrosAnalise | None = None,
    usar_cache_osm: bool = True,
    salvar_arquivos: bool = True,
) -> dict:
    """Executa toda a cadeia GeoPro (dados -> analise -> 2D -> 3D -> graficos -> relatorio)."""
    params = params or ParametrosAnalise()

    if codigo_ibge is None and nome_municipio is None:
        codigo_ibge = CODIGO_NEROPOLIS
        uf = UF_NEROPOLIS
    elif codigo_ibge is None:
        codigo_ibge, nome_municipio, uf, _ = resolver_municipio(nome_municipio=nome_municipio, uf=uf)

    limite_gdf, setores_gdf, meta = carregar_limite_e_setores(
        codigo_ibge=int(codigo_ibge),
        uf=uf,
        nome_municipio=nome_municipio,
    )
    limite = limite_gdf.geometry.union_all()
    pasta: Path = meta["pasta"]
    slug: str = meta["slug"]

    # Coleta de dados
    populacao_df = ler_populacao_ibge(
        meta["codigo_ibge"],
        pasta_municipio=pasta,
        slug=slug,
        setores_gdf=setores_gdf,
    )
    osm_bruto = consultar_osm(limite.bounds, pasta, usar_cache=usar_cache_osm)
    osm_camadas = extrair_camadas_osm(osm_bruto, limite)
    saude_gdf, fonte_saude = ler_saude(meta["codigo_ibge"], meta["uf"], meta["nome"], limite, osm_bruto)
    prefeitura = localizar_prefeitura(meta["codigo_ibge"], meta["nome"], limite, osm_bruto)

    # DEM & Declividade
    dem_info = carregar_dem_recortado(
        limite,
        resolucao_max=params.resolucao_3d,
        sigma=params.suavizacao_sigma,
    )
    decliv_info = calcular_declividade(dem_info)

    # Inteligencia territorial
    setores_enriq = enriquecer_setores(
        setores_gdf=setores_gdf,
        populacao_df=populacao_df,
        saude_gdf=saude_gdf,
        educacao_lista=osm_camadas["educacao"],
        limite=limite,
        params=params,
    )
    faixa_gdf, faixa_stats = calcular_faixa_hidrica(
        osm_camadas["hidrografia"],
        limite,
        params.faixa_hidrica_m,
        setores_enriq=setores_enriq,
    )
    resumo = compilar_resumo(
        meta=meta,
        setores=setores_enriq,
        saude_gdf=saude_gdf,
        fonte_saude=fonte_saude,
        osm_camadas=osm_camadas,
        dem_stats=decliv_info["stats"],
        faixa_stats=faixa_stats,
        params=params,
    )

    # Visualizacoes
    fig_3d = construir_figura_relevo_3d(
        meta=meta,
        geometria=limite,
        dem_info=dem_info,
        decliv_info=decliv_info,
        prefeitura=prefeitura,
        hidrografia_geojson=osm_camadas["hidrografia"],
        params=params,
    )
    mapa_2d = construir_mapa_territorial_2d(
        meta=meta,
        limite_gdf=limite_gdf,
        setores=setores_enriq,
        saude_gdf=saude_gdf,
        osm_camadas=osm_camadas,
        faixa_hidrica_gdf=faixa_gdf,
        prefeitura=prefeitura,
        resumo=resumo,
        params=params,
        dem_info=dem_info,
        decliv_info=decliv_info,
    )
    figuras_stats = construir_graficos_estatisticos(
        meta=meta,
        setores=setores_enriq,
        decliv_info=decliv_info,
        resumo=resumo,
        params=params,
    )

    arquivos: dict[str, Path] = {}
    if salvar_arquivos:
        # Mantem compatibilidade dos nomes de Neropolis para links existentes
        nome_3d = "mapa_3d_neropolis_sem_vegetacao.html" if slug == "neropolis" else f"mapa_3d_{slug}.html"
        arquivos["mapa_3d"] = salvar_relevo_3d_html(fig_3d, pasta / nome_3d, offline=params.plotly_offline)
        arquivos["painel_2d"] = salvar_mapa_2d_html(mapa_2d, pasta / f"painel_territorial_{slug}.html")
        arquivos["graficos"] = salvar_painel_graficos_html(
            meta,
            figuras_stats,
            resumo,
            pasta / f"analise_estatistica_{slug}.html",
            offline=params.plotly_offline,
        )
        rel_arqs = salvar_resumo_e_relatorios(resumo, pasta, slug)
        arquivos.update(rel_arqs)

    return {
        "meta": meta,
        "limite_gdf": limite_gdf,
        "setores": setores_enriq,
        "saude_gdf": saude_gdf,
        "osm_camadas": osm_camadas,
        "dem_info": dem_info,
        "decliv_info": decliv_info,
        "resumo": resumo,
        "fig_3d": fig_3d,
        "mapa_2d": mapa_2d,
        "figuras_stats": figuras_stats,
        "arquivos": arquivos,
    }


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(
        prog="geopro",
        description="GeoPro — Gera Painel Territorial 2D, Relevo/Declividade 3D e Analises para qualquer municipio do Brasil.",
    )
    parser.add_argument("--uf", default=UF_NEROPOLIS, help="Sigla da UF (ex.: GO, SP, MG). Padrao: GO")
    parser.add_argument("--municipio", default=None, help="Nome do municipio (ex.: 'Neropolis', 'Goiania').")
    parser.add_argument("--codigo-ibge", type=int, default=None, help="Codigo IBGE de 7 digitos (ex.: 5214507).")
    parser.add_argument("--raio-saude", type=float, default=1.5, help="Raio de cobertura de saude em km (padrao: 1.5).")
    parser.add_argument("--raio-educacao", type=float, default=1.5, help="Raio de cobertura de educacao em km (padrao: 1.5).")
    parser.add_argument("--faixa-hidrica", type=float, default=100.0, help="Largura da faixa indicativa hidrica em metros (padrao: 100).")
    parser.add_argument("--exagero-3d", type=float, default=0.10, help="Exagero vertical do relevo 3D (padrao: 0.10).")
    parser.add_argument("--suavizacao", type=float, default=2.0, help="Sigma do filtro gaussiano no DEM (padrao: 2.0).")
    parser.add_argument("--offline", action="store_true", help="Embute Plotly.js completo nos HTMLs (arquivos maiores, 100%% offline).")
    parser.add_argument("--sem-cache-osm", action="store_true", help="Forca nova consulta ao Overpass OSM ignorando cache local.")

    args = parser.parse_args(argv)
    params = ParametrosAnalise(
        raio_saude_km=args.raio_saude,
        raio_educacao_km=args.raio_educacao,
        faixa_hidrica_m=args.faixa_hidrica,
        exagero_vertical=args.exagero_3d,
        suavizacao_sigma=args.suavizacao,
        plotly_offline=args.offline,
    )

    resultado = executar_pipeline_municipio(
        codigo_ibge=args.codigo_ibge,
        nome_municipio=args.municipio,
        uf=args.uf,
        params=params,
        usar_cache_osm=not args.sem_cache_osm,
        salvar_arquivos=True,
    )

    res = resultado["resumo"]
    print(f"Municipio: {res['municipio']['nome']} ({res['municipio']['uf']}) — IBGE {res['municipio']['codigo_ibge']}")
    print(
        f"Populacao: {res['demografia']['populacao_total']} | Setores: {res['demografia']['setores_total']} | "
        f"Saude: {res['infraestrutura']['unidades_saude']} ({res['infraestrutura']['fonte_saude']}) | "
        f"Educacao (no limite): {res['infraestrutura']['pontos_educacao']}"
    )
    print(
        f"Altitude: {res['relevo']['altitude_min_m']}–{res['relevo']['altitude_max_m']} m | "
        f"Declividade media: {res['relevo']['declividade_media_pct']}%"
    )
    for nome_arq, caminho in resultado["arquivos"].items():
        print(f"  [{nome_arq}] -> {caminho.resolve()}")


if __name__ == "__main__":
    main()
