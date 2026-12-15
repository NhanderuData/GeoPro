"""Coleta, cache e padronizacao de dados geograficos para qualquer municipio brasileiro."""

from __future__ import annotations

import json
import math
from pathlib import Path
import zipfile

import geobr
import geopandas as gpd
import numpy as np
import pandas as pd
import requests
from scipy.ndimage import gaussian_filter
from shapely import contains_xy
from shapely.geometry import Point
import tifffile

from geopro.config import (
    OVERPASS_ENDPOINTS,
    PASTA_CACHE,
    PASTA_CACHE_DEM,
    PASTA_DADOS,
    PREFEITURAS_CONHECIDAS,
    URL_CNES_GOIAS,
    URL_COPERNICUS_BASE,
    URL_IBGE_CENSO_2022,
    epsg_utm_brasil,
    normalizar_texto,
    slugify,
)


HEADERS_PADRAO = {"User-Agent": "GeoPro/2.0 (plataforma de inteligencia territorial)"}


def baixar_arquivo(url: str, destino: Path, timeout: int = 180) -> Path:
    """Baixa um arquivo com streaming e cache em disco."""
    if destino.exists() and destino.stat().st_size > 0:
        return destino
    destino.parent.mkdir(parents=True, exist_ok=True)
    temporario = destino.with_suffix(destino.suffix + ".part")
    with requests.get(url, stream=True, timeout=timeout, headers=HEADERS_PADRAO) as resposta:
        resposta.raise_for_status()
        with temporario.open("wb") as arquivo:
            for bloco in resposta.iter_content(chunk_size=1024 * 1024):
                if bloco:
                    arquivo.write(bloco)
    temporario.replace(destino)
    return destino


def normalizar_codigo_int(serie: pd.Series) -> pd.Series:
    """Converte codigos numericos/float/string (ex.: 5.214507e+14) em string limpa de inteiros."""
    def _conv(valor) -> str:
        if pd.isna(valor):
            return ""
        if isinstance(valor, (int, np.integer)):
            return str(int(valor))
        texto = str(valor).strip()
        try:
            return str(int(round(float(texto))))
        except ValueError:
            return texto.replace(".0", "")

    return serie.apply(_conv)


def listar_municipios_uf(uf: str) -> gpd.GeoDataFrame:
    """Carrega (com cache local) todos os municipios de uma UF via geobr."""
    uf_limpa = uf.strip().upper()
    PASTA_CACHE.mkdir(parents=True, exist_ok=True)
    cache_path = PASTA_CACHE / f"municipios_{uf_limpa.lower()}_2022.geojson"
    if cache_path.exists() and cache_path.stat().st_size > 0:
        gdf = gpd.read_file(cache_path)
    else:
        gdf = geobr.read_municipality(code_muni=uf_limpa, year=2022)
        gdf.to_file(cache_path, driver="GeoJSON")
    gdf["code_muni_int"] = normalizar_codigo_int(gdf["code_muni"]).astype(int)
    return gdf.sort_values("name_muni").reset_index(drop=True)


def resolver_municipio(
    codigo_ibge: int | None = None,
    nome_municipio: str | None = None,
    uf: str = "GO",
) -> tuple[int, str, str, gpd.GeoDataFrame]:
    """Resolve codigo IBGE, nome oficial, UF e GeoDataFrame do limite municipal."""
    uf_limpa = uf.strip().upper()
    municipios = listar_municipios_uf(uf_limpa)

    if codigo_ibge is not None:
        selecao = municipios[municipios["code_muni_int"] == int(codigo_ibge)].copy()
    elif nome_municipio:
        alvo = normalizar_texto(nome_municipio)
        selecao = municipios[municipios["name_muni"].apply(normalizar_texto) == alvo].copy()
        if selecao.empty:
            selecao = municipios[municipios["name_muni"].apply(normalizar_texto).str.contains(alvo, na=False)].copy()
    else:
        raise ValueError("Informe codigo_ibge ou nome_municipio.")

    if selecao.empty:
        raise ValueError(f"Municipio nao encontrado em {uf_limpa}: {codigo_ibge or nome_municipio}")

    linha = selecao.iloc[0]
    codigo = int(linha["code_muni_int"])
    nome = str(linha["name_muni"])
    uf_oficial = str(linha.get("abbrev_state", uf_limpa)).upper()
    return codigo, nome, uf_oficial, selecao.drop(columns=["code_muni_int"]).to_crs(4326)


def carregar_limite_e_setores(
    codigo_ibge: int,
    uf: str = "GO",
    nome_municipio: str | None = None,
    forcar_download: bool = False,
) -> tuple[gpd.GeoDataFrame, gpd.GeoDataFrame, dict]:
    """Carrega (ou baixa) limite municipal e setores censitarios 2022."""
    # Reaproveita arquivos existentes de Neropolis quando disponiveis e sem forcar download.
    if codigo_ibge == 5214507 and not forcar_download:
        pasta_nero = PASTA_DADOS / "neropolis"
        arq_lim = pasta_nero / "limite_neropolis.geojson"
        arq_set = pasta_nero / "setores_censitarios_neropolis_2022.geojson"
        if arq_lim.exists() and arq_set.exists():
            limite_gdf = gpd.read_file(arq_lim).to_crs(4326)
            setores_gdf = gpd.read_file(arq_set).to_crs(4326)
            nome = str(limite_gdf.iloc[0].get("name_muni", "Nerópolis"))
            meta = {
                "codigo_ibge": 5214507,
                "nome": nome,
                "uf": "GO",
                "slug": "neropolis",
                "pasta": pasta_nero,
            }
            return limite_gdf, setores_gdf, meta

    codigo, nome, uf_oficial, limite_gdf = resolver_municipio(
        codigo_ibge=codigo_ibge,
        nome_municipio=nome_municipio,
        uf=uf,
    )
    slug = slugify(nome)
    pasta = PASTA_DADOS / slug
    pasta.mkdir(parents=True, exist_ok=True)

    arq_lim = pasta / f"limite_{slug}.geojson"
    arq_set = pasta / f"setores_censitarios_{slug}_2022.geojson"

    if forcar_download or not arq_lim.exists():
        limite_gdf.to_file(arq_lim, driver="GeoJSON")
    else:
        limite_gdf = gpd.read_file(arq_lim).to_crs(4326)

    if forcar_download or not arq_set.exists():
        setores_gdf = geobr.read_census_tract(code_tract=codigo, year=2022).to_crs(4326)
        setores_gdf.to_file(arq_set, driver="GeoJSON")
    else:
        setores_gdf = gpd.read_file(arq_set).to_crs(4326)

    meta = {
        "codigo_ibge": codigo,
        "nome": nome,
        "uf": uf_oficial,
        "slug": slug,
        "pasta": pasta,
    }
    return limite_gdf, setores_gdf, meta


def _buscar_populacao_api_ibge_municipio(codigo_ibge: int) -> int | None:
    """Consulta a populacao oficial do Censo 2022 na API v3 do IBGE (Agregado 4714)."""
    url = (
        "https://servicodados.ibge.gov.br/api/v3/agregados/4714/periodos/2022/"
        f"variaveis/93?localidades=N6[{int(codigo_ibge)}]"
    )
    try:
        r = requests.get(url, timeout=15, headers=HEADERS_PADRAO)
        r.raise_for_status()
        payload = r.json()
        valor = payload[0]["resultados"][0]["series"][0]["serie"]["2022"]
        return int(float(valor))
    except Exception:
        return None


def ler_populacao_ibge(
    codigo_ibge: int,
    pasta_municipio: Path | None = None,
    slug: str | None = None,
    setores_gdf: gpd.GeoDataFrame | None = None,
) -> pd.DataFrame:
    """Le populacao e domicilios por setor do IBGE 2022 (CSV local -> FTP IBGE -> API v3 fallback)."""
    # 1. CSV local ja extraido para o municipio (instantaneo e 100% offline)
    if pasta_municipio is not None and slug:
        csv_local = pasta_municipio / f"populacao_{slug}_2022.csv"
        if csv_local.exists() and csv_local.stat().st_size > 10:
            df_local = pd.read_csv(csv_local, dtype={"CD_SETOR": str})
            df_local["CD_SETOR"] = normalizar_codigo_int(df_local["CD_SETOR"])
            df_local["populacao"] = pd.to_numeric(df_local["populacao"], errors="coerce").fillna(0).astype(int)
            df_local["domicilios"] = pd.to_numeric(df_local["domicilios"], errors="coerce").fillna(0).astype(int)
            return df_local[["CD_SETOR", "situacao_ibge", "area_ibge_km2", "populacao", "domicilios"]]

    # 2. Arquivo ZIP oficial do IBGE por setor (cache global ou download)
    zip_legado = PASTA_DADOS / "neropolis" / "ibge_setores_basico.zip"
    zip_cache = PASTA_CACHE / "ibge_setores_basico_2022.zip"
    zip_alvo = zip_legado if zip_legado.exists() and not zip_cache.exists() else zip_cache

    try:
        if not zip_alvo.exists():
            baixar_arquivo(URL_IBGE_CENSO_2022, zip_alvo, timeout=20)
        codigo_str = str(int(codigo_ibge))
        with zipfile.ZipFile(zip_alvo) as arquivo:
            nome_csv = [n for n in arquivo.namelist() if n.lower().endswith(".csv")][0]
            dados = pd.read_csv(
                arquivo.open(nome_csv),
                sep=";",
                encoding="latin1",
                usecols=["CD_SETOR", "CD_MUN", "SITUACAO", "AREA_KM2", "v0001", "v0002"],
                dtype={"CD_SETOR": str, "CD_MUN": str},
            )
        dados = dados[dados["CD_MUN"].str.strip() == codigo_str].copy()
        dados["CD_SETOR"] = dados["CD_SETOR"].str.strip()
        dados["area_ibge_km2"] = pd.to_numeric(
            dados["AREA_KM2"].astype(str).str.replace(",", "."),
            errors="coerce",
        )
        dados["populacao"] = pd.to_numeric(dados["v0001"], errors="coerce").fillna(0).astype(int)
        dados["domicilios"] = pd.to_numeric(dados["v0002"], errors="coerce").fillna(0).astype(int)
        dados["situacao_ibge"] = dados["SITUACAO"].astype(str).str.strip()
        out = dados[["CD_SETOR", "situacao_ibge", "area_ibge_km2", "populacao", "domicilios"]]
        if pasta_municipio is not None and slug and not out.empty:
            pasta_municipio.mkdir(parents=True, exist_ok=True)
            out.to_csv(pasta_municipio / f"populacao_{slug}_2022.csv", index=False)
        return out
    except Exception as erro:
        print(f"Aviso: FTP do IBGE indisponivel ({erro}). Usando API v3 do IBGE como contingencia.")

    # 3. Contingencia: populacao municipal oficial via API v3 IBGE distribuida por situacao/setor
    if setores_gdf is not None and not setores_gdf.empty:
        pop_total = _buscar_populacao_api_ibge_municipio(codigo_ibge) or 0
        codigos = normalizar_codigo_int(setores_gdf["code_tract"])
        situacoes = (
            setores_gdf["situacao"].fillna("Urbana").astype(str)
            if "situacao" in setores_gdf.columns
            else pd.Series("Urbana", index=setores_gdf.index)
        )
        areas = pd.to_numeric(setores_gdf.get("area_km2", pd.Series(1.0, index=setores_gdf.index)), errors="coerce").fillna(1.0)
        pesos = np.where(situacoes.str.upper().str.contains("URB"), 4.0, 1.0)
        pesos = pesos / pesos.sum()
        pops = np.round(pesos * pop_total).astype(int)
        if pop_total > 0 and len(pops) > 0:
            pops[0] += pop_total - int(pops.sum())
        doms = np.round(pops / 2.8).astype(int)
        return pd.DataFrame(
            {
                "CD_SETOR": codigos.values,
                "situacao_ibge": situacoes.values,
                "area_ibge_km2": areas.values,
                "populacao": pops,
                "domicilios": doms,
            }
        )

    return pd.DataFrame(columns=["CD_SETOR", "situacao_ibge", "area_ibge_km2", "populacao", "domicilios"])


def consultar_osm(
    bounds: tuple[float, float, float, float],
    pasta_municipio: Path,
    usar_cache: bool = True,
) -> list[dict]:
    """Consulta camadas urbanas, ambientais e de servicos no Overpass OSM com cache local."""
    cache_osm = pasta_municipio / "osm_cache.json"
    if usar_cache and cache_osm.exists() and cache_osm.stat().st_size > 2:
        try:
            with cache_osm.open("r", encoding="utf-8") as f:
                dados_cache = json.load(f)
            if isinstance(dados_cache, list):
                return dados_cache
        except (OSError, json.JSONDecodeError):
            pass

    min_lon, min_lat, max_lon, max_lat = bounds
    bbox = f"{min_lat},{min_lon},{max_lat},{max_lon}"
    consulta = f"""
    [out:json][timeout:120];
    (
      nwr["amenity"~"school|kindergarten|college|university"]({bbox});
      nwr["amenity"~"hospital|clinic|doctors|health_post"]({bbox});
      nwr["healthcare"~"hospital|clinic|centre|doctor"]({bbox});
      nwr["amenity"~"police|fire_station|townhall|community_centre"]({bbox});
      nwr["highway"~"motorway|trunk|primary|secondary|tertiary"]({bbox});
      nwr["waterway"~"river|stream|canal|drain"]({bbox});
      nwr["natural"="spring"]({bbox});
      nwr["leisure"~"park|nature_reserve"]({bbox});
      nwr["boundary"="protected_area"]({bbox});
    );
    out center geom tags;
    """

    ultimo_erro: Exception | None = None
    for endpoint in OVERPASS_ENDPOINTS:
        try:
            resposta = requests.post(
                endpoint,
                data={"data": consulta},
                headers=HEADERS_PADRAO,
                timeout=120,
            )
            resposta.raise_for_status()
            conteudo = resposta.json()
            if conteudo.get("error"):
                raise requests.RequestException(str(conteudo["error"]))
            elementos = conteudo.get("elements", [])
            pasta_municipio.mkdir(parents=True, exist_ok=True)
            with cache_osm.open("w", encoding="utf-8") as f:
                json.dump(elementos, f, ensure_ascii=False)
            return elementos
        except (requests.RequestException, ValueError) as erro:
            ultimo_erro = erro
            continue

    print(f"Aviso: todos os servidores Overpass falharam ({ultimo_erro}). Prosseguindo sem OSM.")
    return []


def ponto_elemento_osm(item: dict) -> tuple[float, float] | None:
    """Extrai (lat, lon) de um node, way ou relation retornado pelo Overpass."""
    if "lat" in item and "lon" in item:
        return float(item["lat"]), float(item["lon"])
    centro = item.get("center")
    if centro and "lat" in centro and "lon" in centro:
        return float(centro["lat"]), float(centro["lon"])
    geometria = item.get("geometry", [])
    if geometria:
        lats = [p["lat"] for p in geometria if "lat" in p]
        lons = [p["lon"] for p in geometria if "lon" in p]
        if lats and lons:
            return float(np.mean(lats)), float(np.mean(lons))
    return None


def ler_saude(
    codigo_ibge: int,
    uf: str,
    nome_municipio: str,
    limite,
    osm_elementos: list[dict],
) -> tuple[gpd.GeoDataFrame, str]:
    """Carrega estabelecimentos de saude (CNES/SES-GO para Goias; OSM para demais UFs)."""
    centro = limite.centroid
    epsg_metrico = epsg_utm_brasil(centro.x, centro.y)
    limite_buf = (
        gpd.GeoSeries([limite], crs=4326)
        .to_crs(epsg_metrico)
        .buffer(150.0)  # 150 metros reais em vez de graus!
        .to_crs(4326)
        .iloc[0]
    )

    if uf.strip().upper() == "GO":
        try:
            csv_legado = PASTA_DADOS / "neropolis" / "cnes_goias.csv"
            csv_cache = PASTA_CACHE / "cnes_goias.csv"
            csv_alvo = csv_legado if csv_legado.exists() and not csv_cache.exists() else csv_cache
            baixar_arquivo(URL_CNES_GOIAS, csv_alvo, timeout=120)

            dados = pd.read_csv(csv_alvo, sep=";", encoding="utf-8-sig", dtype=str)
            cod6 = str(int(codigo_ibge))[:6]
            nome_norm = normalizar_texto(nome_municipio)
            filtro = (
                dados["codigo_ibge"].astype(str).str.strip().eq(cod6)
                | dados["municipio"].fillna("").apply(normalizar_texto).eq(nome_norm)
            )
            dados = dados[filtro].copy()
            dados["latitude"] = pd.to_numeric(dados["latitude"].str.replace(",", "."), errors="coerce")
            dados["longitude"] = pd.to_numeric(dados["longitude"].str.replace(",", "."), errors="coerce")
            dados = dados.dropna(subset=["latitude", "longitude"])

            if not dados.empty:
                pontos = gpd.GeoDataFrame(
                    dados,
                    geometry=gpd.points_from_xy(dados["longitude"], dados["latitude"]),
                    crs=4326,
                )
                pontos = pontos[pontos.geometry.within(limite_buf)].copy()
                if not pontos.empty:
                    pontos["nome_exibicao"] = pontos["nome_fantasia"].fillna("Estabelecimento CNES")
                    pontos["tipo_exibicao"] = pontos.get("tipo_estabelecimento", pd.Series("", index=pontos.index)).fillna("")
                    pontos["codigo_exibicao"] = pontos.get("cnes", pd.Series("", index=pontos.index)).fillna("")
                    pontos["endereco_exibicao"] = pontos.apply(
                        lambda r: " ".join(
                            str(x).strip()
                            for x in [r.get("logradouro"), r.get("numero"), r.get("bairro")]
                            if pd.notna(x) and str(x).strip()
                        ),
                        axis=1,
                    )
                    return pontos.reset_index(drop=True), "CNES/SES-GO"
        except Exception as erro:
            print(f"Aviso: falha ao carregar CNES-GO ({erro}). Usando OSM como alternativa.")

    # Fallback / demais estados do Brasil: estabelecimentos de saude do OSM
    registros = []
    vistos: set[tuple[str, float, float]] = set()
    for item in osm_elementos:
        tags = item.get("tags", {})
        eh_saude = (
            tags.get("amenity") in {"hospital", "clinic", "doctors", "health_post"}
            or tags.get("healthcare") in {"hospital", "clinic", "centre", "doctor"}
        )
        if not eh_saude:
            continue
        pt = ponto_elemento_osm(item)
        if not pt:
            continue
        lat, lon = pt
        geom = Point(lon, lat)
        if not geom.within(limite_buf):
            continue
        nome = tags.get("name") or tags.get("operator") or "Unidade de Saude (OSM)"
        chave = (nome.lower(), round(lat, 5), round(lon, 5))
        if chave in vistos:
            continue
        vistos.add(chave)
        registros.append(
            {
                "nome_exibicao": nome,
                "tipo_exibicao": tags.get("healthcare") or tags.get("amenity") or "saude",
                "codigo_exibicao": f"OSM #{item.get('id', '')}",
                "endereco_exibicao": " ".join(
                    filter(None, [tags.get("addr:street"), tags.get("addr:housenumber"), tags.get("addr:suburb")])
                ),
                "latitude": lat,
                "longitude": lon,
                "geometry": geom,
            }
        )

    if registros:
        return gpd.GeoDataFrame(registros, crs=4326), "OpenStreetMap"

    return gpd.GeoDataFrame(
        columns=["nome_exibicao", "tipo_exibicao", "codigo_exibicao", "endereco_exibicao", "latitude", "longitude", "geometry"],
        geometry="geometry",
        crs=4326,
    ), "Sem registros"


def localizar_prefeitura(
    codigo_ibge: int,
    nome_municipio: str,
    limite,
    osm_elementos: list[dict],
) -> dict[str, object]:
    """Retorna coordenadas e rotulo da Prefeitura/Sede Municipal."""
    if int(codigo_ibge) in PREFEITURAS_CONHECIDAS:
        return dict(PREFEITURAS_CONHECIDAS[int(codigo_ibge)])

    for item in osm_elementos:
        tags = item.get("tags", {})
        if tags.get("amenity") == "townhall":
            pt = ponto_elemento_osm(item)
            if pt and Point(pt[1], pt[0]).within(limite):
                return {
                    "nome": tags.get("name") or f"Prefeitura de {nome_municipio}",
                    "endereco": tags.get("addr:street") or "Sede cadastrada no OpenStreetMap",
                    "lat": pt[0],
                    "lon": pt[1],
                }

    centro = limite.representative_point()
    return {
        "nome": f"Sede / Centro de {nome_municipio}",
        "endereco": "Ponto representativo do municipio",
        "lat": float(centro.y),
        "lon": float(centro.x),
    }


def _nome_tile_copernicus(lat_floor: int, lon_floor: int) -> str:
    lat_hem = "N" if lat_floor >= 0 else "S"
    lon_hem = "E" if lon_floor >= 0 else "W"
    return f"Copernicus_DSM_COG_10_{lat_hem}{abs(lat_floor):02d}_00_{lon_hem}{abs(lon_floor):03d}_00_DEM"


def _carregar_tile_copernicus(lat_floor: int, lon_floor: int) -> tuple[np.ndarray, float, float, float, float]:
    """Baixa (ou le do cache) um tile Copernicus GLO-30 1x1 grau e retorna matriz + georref."""
    nome_tile = _nome_tile_copernicus(lat_floor, lon_floor)
    nome_arquivo = f"{nome_tile}.tif"

    legado = PASTA_DADOS / "neropolis" / nome_arquivo
    destino = PASTA_CACHE_DEM / nome_arquivo
    alvo = legado if legado.exists() and not destino.exists() else destino

    url = f"{URL_COPERNICUS_BASE}/{nome_tile}/{nome_arquivo}"
    baixar_arquivo(url, alvo, timeout=180)

    with tifffile.TiffFile(alvo) as tif:
        pagina = tif.pages[0]
        escala_x, escala_y, _ = pagina.tags["ModelPixelScaleTag"].value
        _, _, _, origem_lon, origem_lat, _ = pagina.tags["ModelTiepointTag"].value
        dem = pagina.asarray().astype(np.float32)

    return dem, float(origem_lon), float(origem_lat), float(escala_x), float(escala_y)


def carregar_dem_recortado(
    geometria,
    resolucao_max: int = 220,
    sigma: float = 2.0,
) -> dict:
    """Baixa automaticamente o(s) tile(s) Copernicus GLO-30, faz mosaico se necessario e recorta o municipio."""
    min_lon, min_lat, max_lon, max_lat = geometria.bounds
    lat_floors = list(range(math.floor(min_lat), math.floor(max_lat) + 1))
    lon_floors = list(range(math.floor(min_lon), math.floor(max_lon) + 1))

    # Monta mosaico se o municipio cruzar multiplos tiles de 1x1 grau.
    tiles_info: dict[tuple[int, int], tuple[np.ndarray, float, float, float, float]] = {}
    for lf in lat_floors:
        for lof in lon_floors:
            tiles_info[(lf, lof)] = _carregar_tile_copernicus(lf, lof)

    # Usa escala e dimensao do primeiro tile como referencia.
    ref_dem, _, _, escala_x, escala_y = next(iter(tiles_info.values()))
    n_lin_tile, n_col_tile = ref_dem.shape

    # Linhas de norte para sul (lat_floor decrescente); colunas de oeste para leste (lon_floor crescente).
    lat_desc = sorted(lat_floors, reverse=True)
    lon_asc = sorted(lon_floors)

    blocos_linhas = []
    for lf in lat_desc:
        blocos_cols = []
        for lof in lon_asc:
            arr = tiles_info[(lf, lof)][0]
            if arr.shape != (n_lin_tile, n_col_tile):
                # Garante compatibilidade caso algum tile em latitude distinta tenha largura diferente.
                arr = np.resize(arr, (n_lin_tile, n_col_tile))
            blocos_cols.append(arr)
        blocos_linhas.append(np.hstack(blocos_cols))

    dem_mosaico = np.vstack(blocos_linhas)
    _, origem_lon_oeste, _, _, _ = tiles_info[(lat_desc[0], lon_asc[0])]
    _, _, origem_lat_norte, _, _ = tiles_info[(lat_desc[0], lon_asc[0])]

    col_ini = max(0, int(np.floor((min_lon - origem_lon_oeste) / escala_x)))
    col_fim = min(dem_mosaico.shape[1], int(np.ceil((max_lon - origem_lon_oeste) / escala_x)))
    lin_ini = max(0, int(np.floor((origem_lat_norte - max_lat) / escala_y)))
    lin_fim = min(dem_mosaico.shape[0], int(np.ceil((origem_lat_norte - min_lat) / escala_y)))

    passo = max(1, int(max(lin_fim - lin_ini, col_fim - col_ini) / max(60, resolucao_max)))
    z_bruto = dem_mosaico[lin_ini:lin_fim:passo, col_ini:col_fim:passo].astype(float)
    z_suave = gaussian_filter(z_bruto, sigma=max(0.1, float(sigma)), mode="nearest") if sigma > 0 else z_bruto.copy()

    lons = origem_lon_oeste + (np.arange(col_ini, col_fim, passo) + 0.5) * escala_x
    lats = origem_lat_norte - (np.arange(lin_ini, lin_fim, passo) + 0.5) * escala_y
    lon_grade, lat_grade = np.meshgrid(lons, lats)

    dentro = contains_xy(geometria, lon_grade, lat_grade)
    z_mascarado = z_suave.copy()
    z_mascarado[~dentro] = np.nan

    centro_lon = (min_lon + max_lon) / 2.0
    centro_lat = (min_lat + max_lat) / 2.0
    x_km = (lon_grade - centro_lon) * 111.32 * np.cos(np.radians(centro_lat))
    y_km = (lat_grade - centro_lat) * 111.32

    dx_m = abs(float(lons[1] - lons[0])) * 111_320.0 * np.cos(np.radians(centro_lat)) if len(lons) > 1 else 30.0
    dy_m = abs(float(lats[0] - lats[1])) * 111_320.0 if len(lats) > 1 else 30.0

    return {
        "lons": lons,
        "lats": lats,
        "lon_grade": lon_grade,
        "lat_grade": lat_grade,
        "x_km": x_km,
        "y_km": y_km,
        "z_bruto": z_bruto,
        "z_suave": z_suave,
        "z_mascarado": z_mascarado,
        "dentro": dentro,
        "dx_m": dx_m,
        "dy_m": dy_m,
        "centro_lon": centro_lon,
        "centro_lat": centro_lat,
        "bounds": (min_lon, min_lat, max_lon, max_lat),
        "tiles_utilizados": [_nome_tile_copernicus(lf, lof) for lf in lat_desc for lof in lon_asc],
    }
