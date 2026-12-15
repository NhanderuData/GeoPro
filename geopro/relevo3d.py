"""Geracao do mapa 3D interativo (Relevo + Declividade + Hidrografia) com Plotly."""

from __future__ import annotations

from pathlib import Path

import numpy as np
import plotly.graph_objects as go
from scipy.interpolate import RegularGridInterpolator
from shapely.geometry import shape

from geopro.config import ParametrosAnalise


ESCALA_ALTITUDE = [
    [0.00, "#6f4e2f"],
    [0.22, "#a98252"],
    [0.45, "#d7c79a"],
    [0.68, "#8fa58b"],
    [0.86, "#527d78"],
    [1.00, "#e8f1ef"],
]

ESCALA_DECLIVIDADE = [
    [0.00, "#15803d"],  # 0% Plano
    [0.15, "#84cc16"],  # ~5% Suave ondulado
    [0.40, "#facc15"],  # ~12% Ondulado
    [0.70, "#f97316"],  # ~25% Forte ondulado
    [1.00, "#b91c1c"],  # >=35% Escarpado / encosta
]


def _criar_interpolador(lats: np.ndarray, lons: np.ndarray, matriz: np.ndarray) -> RegularGridInterpolator:
    """Cria interpolador bilinear exato garantindo eixo de latitudes crescente."""
    lats_asc = lats[::-1]
    matriz_asc = matriz[::-1, :]
    return RegularGridInterpolator(
        (lats_asc, lons),
        matriz_asc,
        method="linear",
        bounds_error=False,
        fill_value=None,
    )


def _amostrar_coords(interp: RegularGridInterpolator, lats_pts: np.ndarray, lons_pts: np.ndarray) -> np.ndarray:
    pontos = np.column_stack([lats_pts, lons_pts])
    return interp(pontos)


def construir_figura_relevo_3d(
    meta: dict,
    geometria,
    dem_info: dict,
    decliv_info: dict,
    prefeitura: dict,
    hidrografia_geojson: dict | None = None,
    params: ParametrosAnalise | None = None,
) -> go.Figure:
    """Constroi figura Plotly 3D com alternancia entre Altitude e Declividade."""
    params = params or ParametrosAnalise()

    lons = dem_info["lons"]
    lats = dem_info["lats"]
    x_km = dem_info["x_km"]
    y_km = dem_info["y_km"]
    z = dem_info["z_mascarado"]
    z_suave = dem_info["z_suave"]
    slope_pct = decliv_info["slope_pct"]
    slope_pct_full = decliv_info["slope_pct_full"]
    centro_lon = dem_info["centro_lon"]
    centro_lat = dem_info["centro_lat"]

    interp_z = _criar_interpolador(lats, lons, z_suave)
    interp_slope = _criar_interpolador(lats, lons, slope_pct_full)

    valores_alt = z[np.isfinite(z)]
    cor_alt_min, cor_alt_max = np.nanpercentile(valores_alt, [2, 98])
    valores_slope = slope_pct[np.isfinite(slope_pct)]
    slope_max_cor = max(25.0, float(np.nanpercentile(valores_slope, 98)))

    customdata = np.dstack((dem_info["lat_grade"], dem_info["lon_grade"], slope_pct))

    superficie = go.Surface(
        x=x_km,
        y=y_km,
        z=z,
        surfacecolor=z,
        customdata=customdata,
        colorscale=ESCALA_ALTITUDE,
        cmin=float(cor_alt_min),
        cmax=float(cor_alt_max),
        colorbar={"title": "Altitude (m)", "thickness": 16, "len": 0.72},
        hovertemplate=(
            "<b>Relevo</b><br>"
            "Altitude: %{z:.1f} m<br>"
            "Declividade: %{customdata[2]:.1f}%<br>"
            "Lat: %{customdata[0]:.5f} | Lon: %{customdata[1]:.5f}<extra></extra>"
        ),
        lighting={"ambient": 0.72, "diffuse": 0.65, "roughness": 0.90, "specular": 0.12},
        lightposition={"x": 100, "y": -150, "z": 250},
        contours={
            "z": {
                "show": True,
                "usecolormap": False,
                "color": "rgba(65,65,55,0.34)",
                "width": 1,
                "start": float(np.floor(valores_alt.min() / 25) * 25),
                "end": float(np.ceil(valores_alt.max() / 25) * 25),
                "size": 25,
            }
        },
        name="Superficie do Terreno",
    )

    traces: list[go.BaseTraceType] = [superficie]

    # Limite municipal projetado com interpolacao exata sobre o relevo
    poligonos = list(geometria.geoms) if geometria.geom_type == "MultiPolygon" else [geometria]
    for idx, poligono in enumerate(poligonos):
        coords = np.asarray(poligono.exterior.coords)
        bx = (coords[:, 0] - centro_lon) * 111.32 * np.cos(np.radians(centro_lat))
        by = (coords[:, 1] - centro_lat) * 111.32
        bz = _amostrar_coords(interp_z, coords[:, 1], coords[:, 0]) + 6.0
        traces.append(
            go.Scatter3d(
                x=bx,
                y=by,
                z=bz,
                mode="lines",
                line={"color": "#ef4444", "width": 6},
                name=f"Limite de {meta['nome']}",
                showlegend=(idx == 0),
                hoverinfo="name",
            )
        )

    # Hidrografia (rios e corregos) projetada sobre a superficie 3D
    if hidrografia_geojson and hidrografia_geojson.get("features"):
        rx: list[float | None] = []
        ry: list[float | None] = []
        rz: list[float | None] = []
        for feat in hidrografia_geojson["features"]:
            geom = shape(feat["geometry"])
            linhas = list(geom.geoms) if geom.geom_type == "MultiLineString" else ([geom] if geom.geom_type == "LineString" else [])
            for linha in linhas:
                coords = np.asarray(linha.coords)
                if len(coords) < 2:
                    continue
                lx = (coords[:, 0] - centro_lon) * 111.32 * np.cos(np.radians(centro_lat))
                ly = (coords[:, 1] - centro_lat) * 111.32
                lz = _amostrar_coords(interp_z, coords[:, 1], coords[:, 0]) + 4.0
                rx.extend(lx.tolist() + [None])
                ry.extend(ly.tolist() + [None])
                rz.extend(lz.tolist() + [None])

        if rx:
            traces.append(
                go.Scatter3d(
                    x=rx,
                    y=ry,
                    z=rz,
                    mode="lines",
                    line={"color": "#0284c7", "width": 4},
                    name="Rios e Corregos (OSM)",
                    hoverinfo="name",
                )
            )

    # Marcador da Prefeitura / Sede
    pref_lat = float(prefeitura["lat"])
    pref_lon = float(prefeitura["lon"])
    pref_x = (pref_lon - centro_lon) * 111.32 * np.cos(np.radians(centro_lat))
    pref_y = (pref_lat - centro_lat) * 111.32
    pref_z = float(_amostrar_coords(interp_z, np.array([pref_lat]), np.array([pref_lon]))[0])
    pref_slope = float(_amostrar_coords(interp_slope, np.array([pref_lat]), np.array([pref_lon]))[0])

    traces.append(
        go.Scatter3d(
            x=[pref_x, pref_x],
            y=[pref_y, pref_y],
            z=[pref_z, pref_z + max(25.0, (valores_alt.max() - valores_alt.min()) * 0.14)],
            mode="lines+markers+text",
            line={"color": "#dc2626", "width": 6},
            marker={"color": "#ef0000", "size": [2, 8], "symbol": "circle"},
            text=["", "Sede / Prefeitura"],
            textposition="top center",
            name=str(prefeitura["nome"]),
            hovertemplate=(
                f"<b>{prefeitura['nome']}</b><br>"
                f"{prefeitura['endereco']}<br>"
                f"Lat: {pref_lat:.5f} | Lon: {pref_lon:.5f}<br>"
                f"Altitude: {pref_z:.1f} m | Declividade: {pref_slope:.1f}%<extra></extra>"
            ),
        )
    )

    # Proporcao horizontal realista baseada na extensao km do municipio
    ext_x = max(float(np.nanmax(x_km) - np.nanmin(x_km)), 1.0)
    ext_y = max(float(np.nanmax(y_km) - np.nanmin(y_km)), 1.0)
    max_ext = max(ext_x, ext_y)

    figura = go.Figure(data=traces)
    figura.update_layout(
        title={
            "text": (
                f"Relevo e Declividade 3D — {meta['nome']} ({meta['uf']})"
                f"<br><sup>Copernicus GLO-30 | altitude {valores_alt.min():.0f}–{valores_alt.max():.0f} m "
                f"| declividade media {float(np.nanmean(valores_slope)):.1f}%</sup>"
            ),
            "x": 0.5,
        },
        template="plotly_white",
        updatemenus=[
            {
                "type": "buttons",
                "direction": "right",
                "x": 0.5,
                "xanchor": "center",
                "y": 0.99,
                "yanchor": "top",
                "bgcolor": "#ffffff",
                "bordercolor": "#cbd5e1",
                "font": {"size": 12},
                "buttons": [
                    {
                        "label": "Modo: Altitude (m)",
                        "method": "restyle",
                        "args": [
                            {
                                "surfacecolor": [z],
                                "colorscale": [ESCALA_ALTITUDE],
                                "cmin": [float(cor_alt_min)],
                                "cmax": [float(cor_alt_max)],
                                "colorbar.title": "Altitude (m)",
                            },
                            [0],
                        ],
                    },
                    {
                        "label": "Modo: Declividade (%)",
                        "method": "restyle",
                        "args": [
                            {
                                "surfacecolor": [slope_pct],
                                "colorscale": [ESCALA_DECLIVIDADE],
                                "cmin": [0.0],
                                "cmax": [slope_max_cor],
                                "colorbar.title": "Declividade (%)",
                            },
                            [0],
                        ],
                    },
                ],
            }
        ],
        scene={
            "xaxis_title": "Oeste–Leste (km)",
            "yaxis_title": "Sul–Norte (km)",
            "zaxis_title": "Altitude (m)",
            "aspectmode": "manual",
            "aspectratio": {
                "x": round(ext_x / max_ext, 3),
                "y": round(ext_y / max_ext, 3),
                "z": float(params.exagero_vertical),
            },
            "camera": {"eye": {"x": 1.45, "y": -1.65, "z": 1.15}},
        },
        margin={"l": 0, "r": 0, "b": 0, "t": 115},
        legend={"x": 0.01, "y": 0.95, "bgcolor": "rgba(255,255,255,0.85)"},
    )
    return figura


def salvar_relevo_3d_html(
    figura: go.Figure,
    destino: Path,
    offline: bool = False,
) -> Path:
    """Salva o mapa 3D em HTML (leve via CDN por padrao, ou 100% offline se solicitado)."""
    destino.parent.mkdir(parents=True, exist_ok=True)
    figura.write_html(
        destino,
        include_plotlyjs=True if offline else "cdn",
        full_html=True,
        config={"responsive": True, "displaylogo": False},
    )
    return destino
