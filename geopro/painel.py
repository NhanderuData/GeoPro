"""Painel territorial 2D de Neropolis (interface/paginas/painel)."""

from datetime import date

import geopandas as gpd
import pandas as pd

from . import cobertura, fontes, geo, terreno
from .config import Arquivos, COBERTURA, CODIGO_IBGE, PREFEITURA
from .interface import montar_pagina
from .texto import nome_proprio, texto as _texto

FONTES = ["IBGE Censo 2022", "CNES/SES-GO", "© OpenStreetMap (ODbL)", "Copernicus GLO-30"]


def _nome_ou_tipo(nome, tipo) -> str:
    nome = _texto(nome)
    if not nome or nome.lower().startswith("sem nome"):
        return f"{_texto(tipo) or 'Local'} (sem nome no OSM)"
    return nome


def _pontos(setores: gpd.GeoDataFrame) -> list[dict]:
    saude = fontes.ler_saude().assign(cat="saude")
    for coluna in ("nome", "tipo", "endereco"):
        saude[coluna] = saude[coluna].map(nome_proprio)
    osm = fontes.ler_equipamentos()
    prefeitura = gpd.GeoDataFrame(
        [{"cat": "prefeitura", "nome": PREFEITURA["nome"], "tipo": "Sede do Poder Executivo",
          "endereco": PREFEITURA["endereco"], "cnes": ""}],
        geometry=gpd.points_from_xy([PREFEITURA["lon"]], [PREFEITURA["lat"]]),
        crs=saude.crs,
    )
    todos = pd.concat([saude, osm, prefeitura], ignore_index=True)
    todos = gpd.GeoDataFrame(todos, geometry="geometry", crs=saude.crs)

    junta = gpd.sjoin(todos, setores[["id", "geometry"]], how="left", predicate="within")
    junta = junta[~junta.index.duplicated()]

    pontos = []
    contagem: dict[str, int] = {}
    for _, linha in junta.iterrows():
        p = linha.to_dict()  # acesso por chave: "cat" colide com o acessor .cat do pandas
        cat = p["cat"]
        n = contagem.get(cat, 0)
        contagem[cat] = n + 1
        pontos.append(
            {
                "id": "pm" if cat == "prefeitura" else f"{cat[:3]}{n}",
                "cat": cat,
                "nome": _nome_ou_tipo(p["nome"], p["tipo"]),
                "tipo": _texto(p["tipo"]),
                "endereco": _texto(p["endereco"]),
                "cnes": _texto(p["cnes"]),
                "lat": round(p["geometry"].y, 6),
                "lon": round(p["geometry"].x, 6),
                "setor": p["id"] if isinstance(p["id"], str) else None,
            }
        )
    return pontos


def montar_dados() -> dict:
    limite_gdf = fontes.ler_limite()
    limite = geo.uniao(limite_gdf)
    limite_m = geo.uniao(geo.em_metros(limite_gdf))
    setores = fontes.ler_setores()

    hidrografia = geo.recortar(fontes.ler_hidrografia(), limite)
    hidrografia["comprimento_km"] = geo.comprimento_km(hidrografia)
    vias = geo.recortar(fontes.ler_vias(), limite)
    vias["comprimento_km"] = geo.comprimento_km(vias)
    # Faixa de triagem de 100 m, explicitamente nao classificada como risco oficial.
    faixa, faixa_km2 = geo.faixa_ao_redor(hidrografia, 100, limite)

    # Cobertura por raio (saude e educacao).
    pontos = _pontos(setores)
    gdf_pontos = gpd.GeoDataFrame(
        pontos, geometry=gpd.points_from_xy([p["lon"] for p in pontos], [p["lat"] for p in pontos]), crs=4326
    )
    alcance = {}
    for cat in ("saude", "educacao"):
        area, fracao, area_km2 = cobertura.calcular(setores, gdf_pontos[gdf_pontos["cat"] == cat], limite)
        setores[f"cob_{cat}"] = fracao.round(4)
        setores[f"classe_{cat}"] = fracao.map(cobertura.classificar)
        alcance[cat] = {
            "area": geo.para_geojson(area, []),
            "area_km2": round(area_km2, 3),
            "populacao": round(float((setores.populacao * fracao).sum() / max(1, setores.populacao.sum())), 4),
            "classes": setores[f"classe_{cat}"].value_counts().to_dict(),
        }

    # Terreno (opcional: exige o DEM, baixado automaticamente).
    try:
        camadas_terreno = terreno.montar(limite, setores)
        setores["alt_media"] = [a for a, _ in camadas_terreno["zonal"]]
        setores["decl_media"] = [d for _, d in camadas_terreno["zonal"]]
        del camadas_terreno["zonal"]
    except Exception as erro:  # sem DEM o painel continua funcionando
        print(f"Aviso: camadas de terreno indisponiveis ({erro}).")
        camadas_terreno = None
        setores["alt_media"] = None
        setores["decl_media"] = None

    urbanos = setores[setores.situacao == "Urbana"]
    centro = limite.representative_point()
    return {
        "gerado_em": date.today().isoformat(),
        "municipio": {
            "nome": _texto(limite_gdf.name_muni.iloc[0]),
            "uf": _texto(limite_gdf.abbrev_state.iloc[0]),
            "estado": _texto(limite_gdf.name_state.iloc[0]),
            "codigo": str(CODIGO_IBGE),
            "area_km2": round(limite_m.area / 1e6, 3),
            "perimetro_km": round(limite_m.length / 1000, 3),
            "centro": [round(centro.y, 6), round(centro.x, 6)],
        },
        "resumo": {
            "populacao": int(setores.populacao.sum()),
            "domicilios": int(setores.domicilios.sum()),
            "setores": int(len(setores)),
            "urbanos": int(len(urbanos)),
            "rurais": int(len(setores) - len(urbanos)),
            "pop_urbana": int(urbanos.populacao.sum()),
            "hidro_km": round(float(hidrografia.comprimento_km.sum()), 3),
            "vias_km": round(float(vias.comprimento_km.sum()), 3),
            "faixa_km2": round(faixa_km2, 3),
        },
        "limite": geo.para_geojson(limite_gdf, []),
        "setores": geo.para_geojson(
            setores,
            ["id", "situacao", "area_km2", "populacao", "domicilios", "densidade", "hab_dom", "distrito",
             "cob_saude", "cob_educacao", "classe_saude", "classe_educacao", "alt_media", "decl_media"],
        ),
        "pontos": pontos,
        "cobertura": {**alcance, "raio_m": COBERTURA["raio_m"], "limiares": {k: COBERTURA[k] for k in ("atendido", "intermediario")}},
        "terreno": camadas_terreno,
        "hidrografia": geo.para_geojson(hidrografia, ["nome", "tipo", "comprimento_km"]),
        "vias": geo.para_geojson(vias, ["nome", "ref", "tipo", "comprimento_km"]),
        "faixa_hidrica": geo.para_geojson(faixa, []),
        "fontes": FONTES,
    }


def gerar() -> None:
    dados = montar_dados()
    montar_pagina("painel", dados, Arquivos.painel_html)
    contagem = pd.Series([p["cat"] for p in dados["pontos"]]).value_counts().to_dict()
    print(f"Populacao: {dados['resumo']['populacao']} | Setores: {dados['resumo']['setores']}")
    print(f"Pontos por categoria: {contagem}")
    print(f"Painel criado em: {Arquivos.painel_html}")
