"""OpenStreetMap: equipamentos, hidrografia e vias de Neropolis."""

import geopandas as gpd
import numpy as np
from shapely.geometry import LineString, Point

from .. import geo
from ..config import Arquivos, CRS_GEOGRAFICO, Urls
from .rede import post_primeiro_disponivel

TIPOS = {
    "school": "Escola",
    "kindergarten": "Educação infantil",
    "college": "Faculdade / ensino técnico",
    "university": "Universidade",
    "police": "Polícia",
    "fire_station": "Corpo de Bombeiros",
    "townhall": "Paço municipal",
    "community_centre": "Centro comunitário",
    "park": "Parque",
    "nature_reserve": "Reserva natural",
    "protected_area": "Área protegida",
    "spring": "Nascente",
}


def ler_equipamentos() -> gpd.GeoDataFrame:
    return geo.ler(Arquivos.equipamentos)


def ler_hidrografia() -> gpd.GeoDataFrame:
    return geo.ler(Arquivos.hidrografia)


def ler_vias() -> gpd.GeoDataFrame:
    return geo.ler(Arquivos.vias)


# ------------------------------------------------------------------ atualizacao
def _consultar(bounds) -> list[dict]:
    min_lon, min_lat, max_lon, max_lat = bounds
    bbox = f"{min_lat},{min_lon},{max_lat},{max_lon}"
    consulta = f"""
    [out:json][timeout:120];
    (
      nwr["amenity"~"school|kindergarten|college|university"]({bbox});
      nwr["amenity"~"police|fire_station|townhall|community_centre"]({bbox});
      nwr["highway"~"motorway|trunk|primary|secondary|tertiary"]({bbox});
      nwr["waterway"~"river|stream|canal|drain"]({bbox});
      nwr["natural"="spring"]({bbox});
      nwr["leisure"~"park|nature_reserve"]({bbox});
      nwr["boundary"="protected_area"]({bbox});
    );
    out center geom tags;
    """
    return post_primeiro_disponivel(Urls.overpass, {"data": consulta}).get("elements", [])


def _ponto(item: dict):
    if "lat" in item:
        return item["lat"], item["lon"]
    if item.get("center"):
        return item["center"]["lat"], item["center"]["lon"]
    geometria = item.get("geometry", [])
    if geometria:
        return np.mean([p["lat"] for p in geometria]), np.mean([p["lon"] for p in geometria])
    return None


def _categoria(tags: dict):
    amenity = tags.get("amenity")
    if amenity in {"school", "kindergarten", "college", "university"}:
        return "educacao", amenity
    if amenity in {"police", "fire_station", "townhall", "community_centre"}:
        return "publicos", amenity
    if tags.get("natural") == "spring":
        return "nascentes", "spring"
    if tags.get("leisure") in {"park", "nature_reserve"} or tags.get("boundary") == "protected_area":
        return "parques", tags.get("leisure") or "protected_area"
    return None


def _linhas(elementos, chave, limite) -> gpd.GeoDataFrame:
    registros = []
    for item in elementos:
        tags = item.get("tags", {})
        if chave not in tags or len(item.get("geometry", [])) < 2:
            continue
        recorte = LineString([(p["lon"], p["lat"]) for p in item["geometry"]]).intersection(limite)
        if not recorte.is_empty:
            registros.append({"nome": tags.get("name"), "ref": tags.get("ref"), "tipo": tags[chave], "geometry": recorte})
    return gpd.GeoDataFrame(registros, columns=["nome", "ref", "tipo", "geometry"], geometry="geometry", crs=CRS_GEOGRAFICO)


def atualizar_osm(limite) -> None:
    elementos = _consultar(limite.bounds)
    pontos = []
    for item in elementos:
        tags = item.get("tags", {})
        categoria = _categoria(tags)
        ponto = _ponto(item)
        if not categoria or not ponto or not Point(ponto[1], ponto[0]).within(limite):
            continue
        cat, tipo = categoria
        pontos.append(
            {
                "cat": cat,
                "nome": tags.get("name") or tags.get("operator") or f"{TIPOS.get(tipo, 'Local')} sem nome",
                "tipo": TIPOS.get(tipo, tipo),
                "endereco": ", ".join(filter(None, [tags.get("addr:street"), tags.get("addr:housenumber")])),
                "cnes": "",
                "geometry": Point(ponto[1], ponto[0]),
            }
        )
    gpd.GeoDataFrame(pontos, geometry="geometry", crs=CRS_GEOGRAFICO).to_file(Arquivos.equipamentos, driver="GeoJSON")
    _linhas(elementos, "waterway", limite).to_file(Arquivos.hidrografia, driver="GeoJSON")
    _linhas(elementos, "highway", limite).to_file(Arquivos.vias, driver="GeoJSON")
    print(f"OSM salvo: {len(pontos)} equipamentos, hidrografia e vias")
