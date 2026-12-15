# GeoPro — Inteligência Territorial, Relevo 3D e Análise Espacial

Plataforma modular de **Geoprocessamento e Inteligência Territorial** construída em Python para analisar **qualquer município brasileiro** integrando dados oficiais de demografia, infraestrutura pública, relevo e declividade.

---

## Demonstração Online (GitHub Pages)

O projeto inclui um portal web unificado ([`index.html`](index.html)) com os mapas 2D, relevo/declividade 3D, gráficos estatísticos e relatório executivo de **Nerópolis (GO)**.

- **URL do Portal:** `https://nhanderudata.github.io/GeoPro/`
- Para ativar no repositório: **Settings → Pages → Branch `main` → `/ (root)` → Save**.

---

## Principais Recursos

### 1. Painel Territorial 2D Interativo (Folium)
- **Mapas base selecionáveis (sem API key):** Mapa Claro Topográfico (Esri), Cinza Minimalista (Esri), Ruas (OpenStreetMap), Satélite (Esri World Imagery) e Fundo Neutro.
- **Demografia por setor censitário (IBGE Censo 2022):** população, domicílios, densidade (`hab/km²`) e situação (urbano/rural).
- **Cobertura de Saúde e Educação:** distância métrica (projeção SIRGAS 2000 UTM automática) de cada setor até a unidade mais próxima, destacando setores dentro e fora do raio configurado.
- **Declividade do terreno (EMBRAPA):** camada raster gerada a partir do DEM Copernicus 30 m sobreposta ao mapa 2D.
- **Infraestrutura e Meio Ambiente:** unidades de saúde (CNES/SES-GO em Goiás; OSM nos demais estados), escolas filtradas estritamente no limite municipal, equipamentos públicos, rios, vias e faixa indicativa de atenção hídrica configurável.

### 2. Relevo & Declividade 3D Interativo (Plotly)
- Download e mosaico automático de tiles **Copernicus GLO-30 (30 m)** para qualquer município do Brasil.
- **Alternância em tempo real no 3D** entre **Altitude (m)** e **Declividade (%)**.
- Limite municipal, cursos d'água (OSM) e sede/prefeitura projetados com interpolação bilinear exata sobre o terreno.

### 3. Painel de Gráficos, Estatísticas & Relatório
- Top 10 setores censitários mais populosos.
- Distribuição **Urbano vs. Rural** (população e domicílios).
- **Perfil de altitude (hipsometria)** e **classes de declividade EMBRAPA**.
- **Cobertura populacional** de saúde e educação + ranking de **setores prioritários**.
- Exportação de relatório imprimível/PDF (`.html`), Markdown (`.md`), indicadores (`.json`) e tabela de setores (`.csv`).

### 4. Aplicativo Interativo Multi-Municípios (Streamlit)
- Escolha **qualquer UF e município do Brasil** direto na interface.
- Ajuste ao vivo o **raio de cobertura de saúde/educação**, **faixa hídrica**, **exagero vertical 3D** e **suavização do DEM**.
- Baixe os mapas HTML, CSV enriquecido e relatório executivo em 1 clique.

---

## Como Executar

### 1. Instalar dependências
```powershell
python -m pip install -r requirements.txt
```

### 2. Abrir o App Interativo (Streamlit — qualquer cidade do Brasil)
```powershell
streamlit run app.py
```

### 3. Gerar pela linha de comando (CLI)
```powershell
# Exemplo padrão: Nerópolis (GO)
python -m geopro --codigo-ibge 5214507 --uf GO

# Qualquer outro município do Brasil, com parâmetros customizados
python -m geopro --municipio "Anápolis" --uf GO --raio-saude 2.0 --raio-educacao 1.5 --faixa-hidrica 150
```

### 4. Abrir o portal local no navegador (Windows)
```powershell
Start-Process .\index.html
```

---

## Arquitetura do Projeto

```text
GeoPro/
├── app.py                        # Aplicativo web interativo (Streamlit)
├── index.html                    # Portal web unificado (GitHub Pages)
├── geopro/
│   ├── config.py                 # Constantes, parâmetros e cálculo automático de UTM SIRGAS 2000
│   ├── dados.py                  # Coleta + cache (geobr, IBGE 2022, CNES, Overpass OSM, Copernicus DEM)
│   ├── analise.py                # Declividade EMBRAPA, cobertura de serviços, faixa hídrica e KPIs
│   ├── relevo3d.py               # Mapa 3D interativo (Altitude/Declividade + Hidrografia)
│   ├── painel2d.py               # Painel 2D (Satélite/Ruas/Claro + Cobertura + Raster Declividade)
│   ├── graficos.py               # Painel de gráficos estatísticos (Plotly)
│   ├── relatorio.py              # Relatórios executivos (HTML imprimível, Markdown e JSON)
│   └── cli.py                    # Pipeline completo e CLI (`python -m geopro`)
├── dados/neropolis/              # Artefatos publicados de Nerópolis (GO)
└── requirements.txt
```

---

## Fontes de Dados
- **Limites e Setores Censitários:** IBGE via `geobr` (malha 2022)
- **População e Domicílios:** IBGE — Censo Demográfico 2022 (Agregados por Setor Censitário)
- **Saúde:** CNES / SES-GO (em Goiás) e OpenStreetMap (demais estados)
- **Educação, Equipamentos, Hidrografia e Vias:** © OpenStreetMap contributors (Overpass API, ODbL)
- **Elevação / Relevo:** Copernicus Digital Elevation Model GLO-30 (30 m, AWS Open Data)

> **Aviso metodológico:** A faixa de atenção hídrica é uma triagem geométrica indicativa baseada em distância aos cursos d'água do OSM e não substitui mapeamentos oficiais de risco hidrológico ou geológico.
