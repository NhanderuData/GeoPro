"""GeoPro — Aplicacao Web Interativa (Streamlit) para Inteligencia Territorial do Brasil."""

from __future__ import annotations

import json
import tempfile
from pathlib import Path

import pandas as pd
import streamlit as st
import streamlit.components.v1 as components

from geopro.auth import (
    autenticar_usuario,
    cadastrar_usuario,
    inicializar_banco,
    listar_usuarios,
)
from geopro.cli import executar_pipeline_municipio
from geopro.config import CODIGO_NEROPOLIS, ParametrosAnalise, UFS_BRASIL, UF_NEROPOLIS
from geopro.dados import listar_municipios_uf
from geopro.graficos import salvar_painel_graficos_html
from geopro.relatorio import gerar_relatorio_html, gerar_relatorio_markdown


st.set_page_config(
    page_title="GeoPro — Inteligencia Territorial & Relevo 3D",
    page_icon="🌍",
    layout="wide",
    initial_sidebar_state="expanded",
)

st.markdown(
    """
    <style>
      .block-container { padding-top: 1.4rem; padding-bottom: 2rem; }
      div[data-testid="stMetric"] {
        background: #f8fafc;
        border: 1px solid #e2e8f0;
        border-radius: 12px;
        padding: 12px 14px;
      }
      div[data-testid="stMetricValue"] { color: #0f766e; font-size: 1.55rem; }
    </style>
    """,
    unsafe_allow_html=True,
)


@st.cache_data(show_spinner="Carregando lista de municipios da UF...")
def obter_lista_municipios(uf: str) -> list[tuple[str, int]]:
    gdf = listar_municipios_uf(uf)
    return [(str(r["name_muni"]), int(r["code_muni_int"])) for _, r in gdf.iterrows()]


@st.cache_resource(show_spinner="Processando dados geograficos, relevo 3D e indicadores...")
def rodar_analise_cache(
    codigo_ibge: int,
    uf: str,
    raio_saude_km: float,
    raio_educacao_km: float,
    faixa_hidrica_m: float,
    exagero_vertical: float,
    suavizacao_sigma: float,
    resolucao_3d: int,
    usar_cache_osm: bool,
) -> dict:
    params = ParametrosAnalise(
        raio_saude_km=raio_saude_km,
        raio_educacao_km=raio_educacao_km,
        faixa_hidrica_m=faixa_hidrica_m,
        exagero_vertical=exagero_vertical,
        suavizacao_sigma=suavizacao_sigma,
        resolucao_3d=resolucao_3d,
        plotly_offline=False,
    )
    resultado = executar_pipeline_municipio(
        codigo_ibge=codigo_ibge,
        uf=uf,
        params=params,
        usar_cache_osm=usar_cache_osm,
        salvar_arquivos=False,
    )
    # Renderiza HTMLs em memoria para exibicao e download
    html_2d = resultado["mapa_2d"].get_root().render()
    html_3d = resultado["fig_3d"].to_html(
        include_plotlyjs="cdn",
        full_html=True,
        config={"responsive": True, "displaylogo": False},
    )
    with tempfile.TemporaryDirectory() as tmpdir:
        arq_graf = Path(tmpdir) / "graficos.html"
        salvar_painel_graficos_html(
            resultado["meta"],
            resultado["figuras_stats"],
            resultado["resumo"],
            arq_graf,
            offline=False,
        )
        html_graficos = arq_graf.read_text(encoding="utf-8")

    resultado["html_2d"] = html_2d
    resultado["html_3d"] = html_3d
    resultado["html_graficos"] = html_graficos
    resultado["relatorio_md"] = gerar_relatorio_markdown(resultado["resumo"])
    resultado["relatorio_html"] = gerar_relatorio_html(resultado["resumo"])
    return resultado


def renderizar_tela_login() -> None:
    """Exibe a tela de autenticacao e cadastro de usuarios."""
    inicializar_banco()

    _, col_central, _ = st.columns([1.1, 1.5, 1.1])
    with col_central:
        st.markdown(
            """
            <div style="text-align:center; padding: 12px 0 18px;">
              <div style="display:inline-grid;place-items:center;width:52px;height:52px;border-radius:14px;
                          background:linear-gradient(135deg,#0284c7,#0f766e);color:#fff;font-weight:800;
                          font-size:20px;box-shadow:0 6px 18px rgba(15,118,110,.3);margin-bottom:10px;">GP</div>
              <h2 style="margin:0;">GeoPro — Acesso à Plataforma</h2>
              <p style="margin:6px 0 0;color:#64748b;font-size:14px;">
                Inteligência Territorial, Cobertura de Serviços e Relevo 3D
              </p>
            </div>
            """,
            unsafe_allow_html=True,
        )

        aba_login, aba_cadastro = st.tabs(["🔐 Entrar", "✨ Criar conta"])

        with aba_login:
            with st.form("form_login", clear_on_submit=False):
                email = st.text_input("E-mail", placeholder="seu.email@organizacao.gov.br")
                senha = st.text_input("Senha", type="password", placeholder="Digite sua senha")
                submeteu_login = st.form_submit_button("Entrar na plataforma", type="primary", width="stretch")

            if submeteu_login:
                ok, msg, usuario = autenticar_usuario(email, senha)
                if ok and usuario:
                    st.session_state["usuario_autenticado"] = usuario
                    st.rerun()
                else:
                    st.error(msg)

            if st.button("⚡ Entrar com conta de demonstração", width="stretch"):
                ok, msg, usuario = autenticar_usuario("admin@geopro.br", "geopro123")
                if ok and usuario:
                    st.session_state["usuario_autenticado"] = usuario
                    st.rerun()
                else:
                    st.error(msg)

            st.caption("Conta padrão inicial: `admin@geopro.br` · Senha: `geopro123`")

        with aba_cadastro:
            with st.form("form_cadastro", clear_on_submit=False):
                nome_cad = st.text_input("Nome completo", placeholder="Ex.: Rafael Drago")
                email_cad = st.text_input("E-mail", placeholder="voce@exemplo.com")
                org_cad = st.text_input("Organização / Secretaria (opcional)", placeholder="Ex.: Planejamento Urbano")
                senha_cad = st.text_input("Senha (mínimo 6 caracteres)", type="password")
                confirma_cad = st.text_input("Confirmar senha", type="password")
                submeteu_cad = st.form_submit_button("Criar conta e acessar", type="primary", width="stretch")

            if submeteu_cad:
                if senha_cad != confirma_cad:
                    st.error("A confirmação de senha não confere.")
                else:
                    ok, msg, usuario = cadastrar_usuario(
                        nome=nome_cad,
                        email=email_cad,
                        senha=senha_cad,
                        organizacao=org_cad,
                    )
                    if ok and usuario:
                        st.session_state["usuario_autenticado"] = usuario
                        st.rerun()
                    else:
                        st.error(msg)


def main() -> None:
    usuario = st.session_state.get("usuario_autenticado")
    if not usuario:
        renderizar_tela_login()
        return

    st.title("🌍 GeoPro — Inteligencia Territorial e Relevo 3D")
    st.caption(
        "Analise espacial automatizada para qualquer municipio brasileiro: "
        "IBGE Censo 2022 · CNES/OSM · OpenStreetMap · Copernicus GLO-30 (30m)"
    )

    with st.sidebar:
        org_txt = f" · {usuario['organizacao']}" if usuario.get("organizacao") else ""
        st.markdown(
            f"**👤 {usuario['nome']}**  \n"
            f"<span style='font-size:12px;color:#64748b'>{usuario['perfil']}{org_txt}<br>{usuario['email']}</span>",
            unsafe_allow_html=True,
        )
        if st.button("🚪 Sair da conta", width="stretch"):
            st.session_state.pop("usuario_autenticado", None)
            st.rerun()

        if usuario.get("perfil") == "Administrador":
            with st.expander("👥 Usuários cadastrados"):
                df_usr = pd.DataFrame(listar_usuarios())[["nome", "email", "perfil"]]
                st.dataframe(df_usr, width="stretch", hide_index=True)

        st.divider()
        st.header("📍 Municipio")
        uf_idx = UFS_BRASIL.index(UF_NEROPOLIS)
        uf_escolhida = st.selectbox("Estado (UF)", UFS_BRASIL, index=uf_idx)

        municipios = obter_lista_municipios(uf_escolhida)
        nomes = [m[0] for m in municipios]
        codigos = {m[0]: m[1] for m in municipios}

        idx_padrao = 0
        if uf_escolhida == UF_NEROPOLIS:
            for i, (_, cod) in enumerate(municipios):
                if cod == CODIGO_NEROPOLIS:
                    idx_padrao = i
                    break

        municipio_escolhido = st.selectbox("Municipio", nomes, index=idx_padrao)
        codigo_ibge = codigos[municipio_escolhido]

        st.divider()
        st.header("⚙️ Parametros de Analise")
        raio_saude = st.slider("Raio de cobertura — Saude (km)", 0.5, 10.0, 1.5, 0.25)
        raio_edu = st.slider("Raio de cobertura — Educacao (km)", 0.5, 10.0, 1.5, 0.25)
        faixa_hidrica = st.slider("Faixa de atencao hidrica (m)", 30, 500, 100, 10)

        st.divider()
        st.header("🏔️ Relevo 3D")
        exagero_3d = st.slider("Exagero vertical (eixo Z)", 0.04, 0.35, 0.10, 0.01)
        suavizacao = st.slider("Suavizacao gaussiana (sigma)", 0.0, 4.0, 2.0, 0.2)
        resolucao_3d = st.select_slider("Resolucao da malha 3D", options=[140, 180, 220, 280], value=220)
        usar_cache_osm = st.checkbox("Usar cache local do OSM", value=True)

        atualizar = st.button("🚀 Gerar / Atualizar Analise", type="primary", width="stretch")
        if atualizar:
            st.session_state["executar"] = True

    if "executar" not in st.session_state:
        st.session_state["executar"] = True

    try:
        resultado = rodar_analise_cache(
            codigo_ibge=codigo_ibge,
            uf=uf_escolhida,
            raio_saude_km=raio_saude,
            raio_educacao_km=raio_edu,
            faixa_hidrica_m=float(faixa_hidrica),
            exagero_vertical=exagero_3d,
            suavizacao_sigma=suavizacao,
            resolucao_3d=resolucao_3d,
            usar_cache_osm=usar_cache_osm,
        )
    except Exception as erro:
        st.error(f"Nao foi possivel processar {municipio_escolhido} ({uf_escolhida}): {erro}")
        st.info("Verifique a conexao com a internet para o primeiro download dos dados da cidade selecionada.")
        return

    res = resultado["resumo"]
    meta = resultado["meta"]
    dem = res["demografia"]
    cob = res["cobertura"]
    rel = res["relevo"]
    slug = meta["slug"]

    # Barra de KPIs principais
    c1, c2, c3, c4, c5, c6 = st.columns(6)
    c1.metric("Populacao (2022)", f"{dem['populacao_total']:,}".replace(",", "."))
    c2.metric("Setores Censitarios", f"{dem['setores_total']}")
    pct_s = f"{cob['pct_populacao_coberta_saude']:.1f}%" if cob["pct_populacao_coberta_saude"] is not None else "N/D"
    pct_e = f"{cob['pct_populacao_coberta_educacao']:.1f}%" if cob["pct_populacao_coberta_educacao"] is not None else "N/D"
    c3.metric(f"Cob. Saude (≤{raio_saude:.1f}km)", pct_s)
    c4.metric(f"Cob. Educ. (≤{raio_edu:.1f}km)", pct_e)
    c5.metric("Altitude", f"{rel['altitude_min_m']:.0f}–{rel['altitude_max_m']:.0f} m")
    c6.metric("Declividade Media", f"{rel['declividade_media_pct']}%")

    aba_2d, aba_3d, aba_stats, aba_exp = st.tabs(
        [
            "🗺️ Painel Territorial 2D",
            "🏔️ Relevo & Declividade 3D",
            "📊 Graficos & Estatisticas",
            "📄 Relatorio & Exportacao",
        ]
    )

    with aba_2d:
        st.caption(
            "Use o controle de camadas no canto superior direito do mapa para alternar entre "
            "Satelite, Ruas, Mapa Claro, Cobertura de Saude/Educacao e Declividade (DEM)."
        )
        if hasattr(st, "iframe"):
            st.iframe(resultado["html_2d"], height=700)
        else:
            components.html(resultado["html_2d"], height=700, scrolling=False)

    with aba_3d:
        st.caption("Clique nos botoes no topo do grafico para alternar entre Altitude (m) e Declividade (%).")
        st.plotly_chart(resultado["fig_3d"], width="stretch", config={"displaylogo": False})

    with aba_stats:
        figs = resultado["figuras_stats"]
        col_a, col_b = st.columns(2)
        col_a.plotly_chart(figs["top_setores"], width="stretch")
        col_b.plotly_chart(figs["urbano_rural"], width="stretch")

        col_c, col_d = st.columns(2)
        col_c.plotly_chart(figs["perfil_altitude"], width="stretch")
        col_d.plotly_chart(figs["declividade"], width="stretch")

        st.plotly_chart(figs["cobertura"], width="stretch")

        st.subheader("Tabela Completa de Setores Censitarios Enriquecidos")
        cols_exibir = [
            "code_tract_clean",
            "bairro",
            "situacao_padrao",
            "populacao",
            "domicilios",
            "area_km2",
            "densidade",
            "dist_saude_km",
            "status_saude",
            "dist_educacao_km",
            "status_educacao",
            "indice_prioridade",
        ]
        tabela = resultado["setores"][[c for c in cols_exibir if c in resultado["setores"].columns]].copy()
        tabela = tabela.sort_values("indice_prioridade", ascending=False)
        st.dataframe(tabela, width="stretch", hide_index=True)

    with aba_exp:
        st.subheader("📥 Exportar Mapas, Dados e Relatorio")
        b1, b2, b3 = st.columns(3)
        b1.download_button(
            "🗺️ Baixar Painel 2D (.html)",
            data=resultado["html_2d"],
            file_name=f"painel_territorial_{slug}.html",
            mime="text/html",
            width="stretch",
        )
        b2.download_button(
            "🏔️ Baixar Relevo 3D (.html)",
            data=resultado["html_3d"],
            file_name=f"mapa_3d_{slug}.html",
            mime="text/html",
            width="stretch",
        )
        b3.download_button(
            "📊 Baixar Painel Graficos (.html)",
            data=resultado["html_graficos"],
            file_name=f"analise_estatistica_{slug}.html",
            mime="text/html",
            width="stretch",
        )

        b4, b5, b6 = st.columns(3)
        b4.download_button(
            "🖨️ Relatorio Imprimivel/PDF (.html)",
            data=resultado["relatorio_html"],
            file_name=f"relatorio_{slug}.html",
            mime="text/html",
            width="stretch",
        )
        b5.download_button(
            "📝 Relatorio Markdown (.md)",
            data=resultado["relatorio_md"],
            file_name=f"relatorio_{slug}.md",
            mime="text/markdown",
            width="stretch",
        )
        csv_setores = resultado["setores"].drop(columns=["geometry"], errors="ignore").to_csv(index=False, sep=";")
        b6.download_button(
            "📑 Dados dos Setores (.csv)",
            data=csv_setores,
            file_name=f"setores_enriquecidos_{slug}.csv",
            mime="text/csv",
            width="stretch",
        )

        st.download_button(
            "📦 Resumo de Indicadores (.json)",
            data=json.dumps(res, ensure_ascii=False, indent=2),
            file_name=f"resumo_{slug}.json",
            mime="application/json",
        )

        st.divider()
        st.markdown(resultado["relatorio_md"])


if __name__ == "__main__":
    main()
