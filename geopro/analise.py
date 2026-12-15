"""Inteligencia territorial: declividade, cobertura de servicos, faixa hidrica e KPIs."""

from __future__ import annotations

import numpy as np
import pandas as pd
import geopandas as gpd
from shapely.geometry import LineString, Point, mapping

from geopro.config import ParametrosAnalise, epsg_utm_brasil
from geopro.dados import normalizar_codigo_int, ponto_elemento_osm


CLASSES_EMBRAPA = (
    ("Plano (0–3%)", 0.0, 3.0, "#16a34a"),
    ("Suave ondulado (3–8%)", 3.0, 8.0, "#84cc16"),
    ("Ondulado (8–20%)", 8.0, 20.0, "#eab308"),
    ("Forte ondulado (20–45%)", 20.0, 45.0, "#f97316"),
    ("Montanhoso (>45%)", 45.0, 1e9, "#dc2626"),
)


def _geojson_linhas(elementos: list[dict], seletor, limite) -> dict:
    feicoes = []
    for item in elementos:
        tags = item.get("tags", {})
        if not seletor(tags) or len(item.get("geometry", [])) < 2:
            continue
        coords = [(p["lon"], p["lat"]) for p in item["geometry"] if "lon" in p and "lat" in p]
        if len(coords) < 2:
            continue
        try:
            recorte = LineString(coords).intersection(limite)
        except Exception:
            continue
        if recorte.is_empty:
            continue
        feicoes.append(
            {
                "type": "Feature",
                "properties": {"nome": tags.get("name", "Sem nome"), **tags},
                "geometry": mapping(recorte),
            }
        )
    return {"type": "FeatureCollection", "features": feicoes}


def extrair_camadas_osm(elementos: list[dict], limite) -> dict:
    """Filtra todos os pontos e linhas OSM estritamente dentro do limite municipal."""
    educacao: list[dict] = []
    publicos: list[dict] = []
    nascentes: list[dict] = []
    parques: list[dict] = []

    vistos: set[tuple[str, str, float, float]] = set()

    for item in elementos:
        tags = item.get("tags", {})
        pt = ponto_elemento_osm(item)
        if not pt:
            continue
        lat, lon = pt
        if not Point(lon, lat).within(limite):
            continue
        nome = tags.get("name") or tags.get("operator") or "Sem nome cadastrado"

        categoria = None
        subtipo = ""
        if tags.get("amenity") in {"school", "kindergarten", "college", "university"}:
            categoria = "educacao"
            subtipo = tags.get("amenity", "school")
        elif tags.get("amenity") in {"police", "fire_station", "townhall", "community_centre"}:
            categoria = "publicos"
            subtipo = tags.get("amenity", "")
        elif tags.get("natural") == "spring":
            categoria = "nascentes"
            subtipo = "nascente"
        elif tags.get("leisure") in {"park", "nature_reserve"} or tags.get("boundary") == "protected_area":
            categoria = "parques"
            subtipo = tags.get("leisure") or tags.get("boundary") or "area_verde"

        if not categoria:
            continue

        chave = (categoria, nome.lower(), round(lat, 5), round(lon, 5))
        if chave in vistos:
            continue
        vistos.add(chave)

        registro = {"lat": lat, "lon": lon, "nome": nome, "tipo": subtipo, "tags": tags}
        if categoria == "educacao":
            educacao.append(registro)
        elif categoria == "publicos":
            publicos.append(registro)
        elif categoria == "nascentes":
            nascentes.append(registro)
        elif categoria == "parques":
            parques.append(registro)

    hidrografia = _geojson_linhas(elementos, lambda t: "waterway" in t, limite)
    vias = _geojson_linhas(elementos, lambda t: "highway" in t, limite)

    return {
        "educacao": educacao,
        "publicos": publicos,
        "nascentes": nascentes,
        "parques": parques,
        "hidrografia": hidrografia,
        "vias": vias,
    }


def calcular_declividade(dem_info: dict) -> dict:
    """Calcula declividade (% e graus) sobre o DEM suavizado e agrega classes EMBRAPA."""
    z_suave = dem_info["z_suave"]
    dentro = dem_info["dentro"]
    dy_m = float(dem_info["dy_m"])
    dx_m = float(dem_info["dx_m"])

    # Lats decrescem com o indice da linha, mas magnitude do gradiente e invariante ao sinal.
    dz_dy, dz_dx = np.gradient(z_suave, dy_m, dx_m)
    gradiente = np.hypot(dz_dx, dz_dy)
    slope_pct_full = gradiente * 100.0
    slope_deg_full = np.degrees(np.arctan(gradiente))

    slope_pct = slope_pct_full.copy()
    slope_deg = slope_deg_full.copy()
    slope_pct[~dentro] = np.nan
    slope_deg[~dentro] = np.nan

    alt_validos = dem_info["z_mascarado"][np.isfinite(dem_info["z_mascarado"])]
    slope_validos = slope_pct[np.isfinite(slope_pct)]
    total_px = max(len(slope_validos), 1)

    classes = []
    for rotulo, lo, hi, cor in CLASSES_EMBRAPA:
        if lo == 0.0:
            mascara = (slope_validos >= lo) & (slope_validos < hi)
        else:
            mascara = (slope_validos >= lo) & (slope_validos < hi)
        pct_area = float(np.sum(mascara) / total_px * 100.0)
        classes.append({"classe": rotulo, "percentual": round(pct_area, 2), "cor": cor})

    stats = {
        "altitude_min_m": round(float(np.nanmin(alt_validos)), 1),
        "altitude_max_m": round(float(np.nanmax(alt_validos)), 1),
        "altitude_media_m": round(float(np.nanmean(alt_validos)), 1),
        "altitude_mediana_m": round(float(np.nanmedian(alt_validos)), 1),
        "amplitude_altimetrica_m": round(float(np.nanmax(alt_validos) - np.nanmin(alt_validos)), 1),
        "declividade_media_pct": round(float(np.nanmean(slope_validos)), 2),
        "declividade_p95_pct": round(float(np.nanpercentile(slope_validos, 95)), 2),
        "declividade_max_pct": round(float(np.nanmax(slope_validos)), 2),
        "pct_area_forte_ondulado_ou_mais": round(float(np.sum(slope_validos >= 20.0) / total_px * 100.0), 2),
        "classes_declividade": classes,
    }

    return {
        "slope_pct_full": slope_pct_full,
        "slope_pct": slope_pct,
        "slope_deg": slope_deg,
        "alt_validos": alt_validos,
        "slope_validos": slope_validos,
        "stats": stats,
    }


def _distancia_minima_km(pontos_origem: gpd.GeoSeries, pontos_destino: gpd.GeoSeries) -> np.ndarray:
    """Calcula distancia euclidiana minima (em km) de cada ponto origem ao ponto destino mais proximo."""
    if len(pontos_destino) == 0:
        return np.full(len(pontos_origem), np.nan, dtype=float)
    coords_orig = np.column_stack([pontos_origem.x.to_numpy(), pontos_origem.y.to_numpy()])
    coords_dest = np.column_stack([pontos_destino.x.to_numpy(), pontos_destino.y.to_numpy()])
    diffs = coords_orig[:, None, :] - coords_dest[None, :, :]
    dists_m = np.sqrt(np.sum(diffs * diffs, axis=2)).min(axis=1)
    return dists_m / 1000.0


def enriquecer_setores(
    setores_gdf: gpd.GeoDataFrame,
    populacao_df: pd.DataFrame,
    saude_gdf: gpd.GeoDataFrame,
    educacao_lista: list[dict],
    limite,
    params: ParametrosAnalise,
) -> gpd.GeoDataFrame:
    """Enriquece setores censitarios com populacao, densidade e cobertura de saude e educacao."""
    setores = setores_gdf.to_crs(4326).copy()
    setores["code_tract_clean"] = normalizar_codigo_int(setores["code_tract"])

    pop = populacao_df.copy()
    pop["CD_SETOR"] = normalizar_codigo_int(pop["CD_SETOR"])

    setores = setores.merge(pop, left_on="code_tract_clean", right_on="CD_SETOR", how="left")
    setores["populacao"] = pd.to_numeric(setores["populacao"], errors="coerce").fillna(0).astype(int)
    setores["domicilios"] = pd.to_numeric(setores["domicilios"], errors="coerce").fillna(0).astype(int)

    # Projecao metrica exata para area e distancias
    centro = limite.centroid
    epsg_metrico = epsg_utm_brasil(centro.x, centro.y)
    setores_m = setores.to_crs(epsg_metrico)
    area_geom_km2 = setores_m.geometry.area / 1_000_000.0

    if "area_km2" in setores.columns:
        area_col = pd.to_numeric(setores["area_km2"], errors="coerce")
        setores["area_km2"] = area_col.where(area_col > 0, area_geom_km2).round(4)
    else:
        setores["area_km2"] = area_geom_km2.round(4)

    # Padroniza situacao (Urbana / Rural)
    if "situacao" in setores.columns and setores["situacao"].notna().any():
        sit_base = setores["situacao"].fillna(setores.get("situacao_ibge", "Nao informada"))
    elif "situacao_ibge" in setores.columns:
        sit_base = setores["situacao_ibge"].fillna("Nao informada")
    else:
        sit_base = pd.Series("Nao informada", index=setores.index)
    setores["situacao_padrao"] = sit_base.astype(str).str.strip().replace({"nan": "Nao informada", "": "Nao informada"})

    if "name_neighborhood" in setores.columns:
        setores["bairro"] = setores["name_neighborhood"].fillna("Sem bairro definido").astype(str)
    else:
        setores["bairro"] = "Sem bairro definido"

    setores["densidade"] = (setores["populacao"] / setores["area_km2"].replace(0, np.nan)).fillna(0).round(1)

    # Distancia metrica do ponto representativo do setor ate saude e educacao
    origens_m = setores_m.geometry.representative_point()

    if saude_gdf is not None and len(saude_gdf) > 0:
        saude_m = saude_gdf.to_crs(epsg_metrico).geometry
        dist_saude = _distancia_minima_km(origens_m, saude_m)
    else:
        dist_saude = np.full(len(setores), np.nan)

    if educacao_lista:
        edu_gs = gpd.GeoSeries([Point(e["lon"], e["lat"]) for e in educacao_lista], crs=4326).to_crs(epsg_metrico)
        dist_edu = _distancia_minima_km(origens_m, edu_gs)
    else:
        dist_edu = np.full(len(setores), np.nan)

    setores["dist_saude_km"] = np.round(dist_saude, 2)
    setores["dist_educacao_km"] = np.round(dist_edu, 2)

    def _classificar_cobertura(dist_serie: pd.Series, raio: float) -> pd.Series:
        out = []
        for d in dist_serie:
            if pd.isna(d):
                out.append("Sem dados")
            elif d <= raio:
                out.append(f"Dentro do raio ({raio:.1f} km)")
            else:
                out.append(f"Fora do raio (>{raio:.1f} km)")
        return pd.Series(out, index=dist_serie.index)

    setores["status_saude"] = _classificar_cobertura(setores["dist_saude_km"], params.raio_saude_km)
    setores["status_educacao"] = _classificar_cobertura(setores["dist_educacao_km"], params.raio_educacao_km)

    # Indice simples de prioridade assistencial (populacao x distancia media disponivel)
    dist_media_serv = pd.concat([setores["dist_saude_km"], setores["dist_educacao_km"]], axis=1).mean(axis=1).fillna(0)
    setores["indice_prioridade"] = (setores["populacao"] * dist_media_serv).round(1)

    return setores


def calcular_faixa_hidrica(
    hidrografia_geojson: dict,
    limite,
    largura_m: float,
    setores_enriq: gpd.GeoDataFrame | None = None,
) -> tuple[gpd.GeoDataFrame | None, dict]:
    """Calcula faixa de atencao hidrica metrica (em UTM) e quantifica setores intersectados."""
    if not hidrografia_geojson.get("features") or largura_m <= 0:
        return None, {"setores_intersectados": 0, "area_faixa_km2": 0.0}

    centro = limite.centroid
    epsg_metrico = epsg_utm_brasil(centro.x, centro.y)

    linhas = gpd.GeoDataFrame.from_features(hidrografia_geojson["features"], crs=4326).to_crs(epsg_metrico)
    limite_m = gpd.GeoSeries([limite], crs=4326).to_crs(epsg_metrico).union_all()
    faixa_geom = linhas.buffer(float(largura_m)).union_all().intersection(limite_m)

    if faixa_geom.is_empty:
        return None, {"setores_intersectados": 0, "area_faixa_km2": 0.0}

    area_faixa_km2 = round(float(faixa_geom.area / 1_000_000.0), 2)
    faixa_gdf = gpd.GeoDataFrame(geometry=[faixa_geom], crs=epsg_metrico).to_crs(4326)

    setores_inter = 0
    if setores_enriq is not None and len(setores_enriq) > 0:
        setores_m = setores_enriq.to_crs(epsg_metrico)
        setores_inter = int(setores_m.geometry.intersects(faixa_geom).sum())

    return faixa_gdf, {
        "largura_m": float(largura_m),
        "area_faixa_km2": area_faixa_km2,
        "setores_intersectados": setores_inter,
    }


def compilar_resumo(
    meta: dict,
    setores: gpd.GeoDataFrame,
    saude_gdf: gpd.GeoDataFrame,
    fonte_saude: str,
    osm_camadas: dict,
    dem_stats: dict,
    faixa_stats: dict,
    params: ParametrosAnalise,
) -> dict:
    """Compila dicionario JSON com todos os indicadores territoriais do municipio."""
    total_pop = int(setores["populacao"].sum())
    total_dom = int(setores["domicilios"].sum())
    area_total = round(float(setores["area_km2"].sum()), 2)
    densidade_media = round(total_pop / area_total, 1) if area_total > 0 else 0.0

    # Urbano vs Rural
    por_situacao = (
        setores.groupby("situacao_padrao", as_index=False)[["populacao", "domicilios"]]
        .sum()
        .sort_values("populacao", ascending=False)
    )
    distribuicao_situacao = [
        {
            "situacao": str(r["situacao_padrao"]),
            "populacao": int(r["populacao"]),
            "domicilios": int(r["domicilios"]),
            "percentual_pop": round(int(r["populacao"]) / total_pop * 100.0, 1) if total_pop > 0 else 0.0,
        }
        for _, r in por_situacao.iterrows()
    ]

    # Cobertura de saude
    tem_saude = setores["dist_saude_km"].notna().any()
    if tem_saude and total_pop > 0:
        pop_cob_saude = int(setores.loc[setores["dist_saude_km"] <= params.raio_saude_km, "populacao"].sum())
        pct_cob_saude = round(pop_cob_saude / total_pop * 100.0, 1)
        dist_med_saude = round(float(setores.loc[setores["populacao"] > 0, "dist_saude_km"].mean()), 2)
    else:
        pop_cob_saude, pct_cob_saude, dist_med_saude = 0, None, None

    # Cobertura de educacao
    tem_edu = setores["dist_educacao_km"].notna().any()
    if tem_edu and total_pop > 0:
        pop_cob_edu = int(setores.loc[setores["dist_educacao_km"] <= params.raio_educacao_km, "populacao"].sum())
        pct_cob_edu = round(pop_cob_edu / total_pop * 100.0, 1)
        dist_med_edu = round(float(setores.loc[setores["populacao"] > 0, "dist_educacao_km"].mean()), 2)
    else:
        pop_cob_edu, pct_cob_edu, dist_med_edu = 0, None, None

    # Top 10 setores mais populosos
    top_pop = setores.sort_values("populacao", ascending=False).head(10)
    top_setores = [
        {
            "setor": str(r["code_tract_clean"]),
            "bairro": str(r["bairro"]),
            "situacao": str(r["situacao_padrao"]),
            "populacao": int(r["populacao"]),
            "domicilios": int(r["domicilios"]),
            "densidade": float(r["densidade"]),
            "dist_saude_km": None if pd.isna(r["dist_saude_km"]) else float(r["dist_saude_km"]),
            "dist_educacao_km": None if pd.isna(r["dist_educacao_km"]) else float(r["dist_educacao_km"]),
        }
        for _, r in top_pop.iterrows()
    ]

    # Top 10 setores prioritarios (alta populacao + maior distancia dos servicos)
    criticos = setores[setores["populacao"] > 0].sort_values("indice_prioridade", ascending=False).head(10)
    setores_prioritarios = [
        {
            "setor": str(r["code_tract_clean"]),
            "bairro": str(r["bairro"]),
            "situacao": str(r["situacao_padrao"]),
            "populacao": int(r["populacao"]),
            "dist_saude_km": None if pd.isna(r["dist_saude_km"]) else float(r["dist_saude_km"]),
            "dist_educacao_km": None if pd.isna(r["dist_educacao_km"]) else float(r["dist_educacao_km"]),
            "indice_prioridade": float(r["indice_prioridade"]),
        }
        for _, r in criticos.iterrows()
    ]

    return {
        "municipio": {
            "nome": meta["nome"],
            "uf": meta["uf"],
            "codigo_ibge": int(meta["codigo_ibge"]),
            "slug": meta["slug"],
        },
        "parametros": {
            "raio_saude_km": params.raio_saude_km,
            "raio_educacao_km": params.raio_educacao_km,
            "faixa_hidrica_m": params.faixa_hidrica_m,
            "exagero_vertical": params.exagero_vertical,
            "suavizacao_sigma": params.suavizacao_sigma,
        },
        "demografia": {
            "populacao_total": total_pop,
            "domicilios_total": total_dom,
            "setores_total": int(len(setores)),
            "area_total_km2": area_total,
            "densidade_media_hab_km2": densidade_media,
            "distribuicao_situacao": distribuicao_situacao,
        },
        "infraestrutura": {
            "unidades_saude": int(len(saude_gdf)),
            "fonte_saude": fonte_saude,
            "pontos_educacao": int(len(osm_camadas["educacao"])),
            "equipamentos_publicos": int(len(osm_camadas["publicos"])),
            "trechos_hidrograficos": int(len(osm_camadas["hidrografia"]["features"])),
            "trechos_viarios": int(len(osm_camadas["vias"]["features"])),
            "nascentes": int(len(osm_camadas["nascentes"])),
            "parques_areas_protegidas": int(len(osm_camadas["parques"])),
        },
        "cobertura": {
            "populacao_coberta_saude": pop_cob_saude,
            "pct_populacao_coberta_saude": pct_cob_saude,
            "distancia_media_saude_km": dist_med_saude,
            "populacao_coberta_educacao": pop_cob_edu,
            "pct_populacao_coberta_educacao": pct_cob_edu,
            "distancia_media_educacao_km": dist_med_edu,
        },
        "relevo": dem_stats,
        "faixa_hidrica": faixa_stats,
        "top_setores_populosos": top_setores,
        "setores_prioritarios": setores_prioritarios,
    }
