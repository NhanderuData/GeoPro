# GeoPro — Nerópolis (GO)

Painel territorial 2D e relevo 3D de Nerópolis, com a interface do
[GeoAtlas](https://github.com/DanielCarvalhoOut/Mapa-Mundi): superfícies em
vidro, tema escuro/claro, painel inspetor, busca `Ctrl+K`, legenda dinâmica,
barra de status com coordenadas e escala.

## Abrir os mapas

As páginas são autocontidas e abrem direto no navegador:

```powershell
Start-Process .\dados\neropolis\painel_territorial_neropolis.html
Start-Process .\dados\neropolis\mapa_3d_neropolis_sem_vegetacao.html
```

| Página | O que mostra |
| --- | --- |
| Painel territorial | População, densidade, domicílios e situação urbano/rural por setor censitário; saúde (CNES), educação, equipamentos públicos, parques, hidrografia, vias e faixa de atenção hídrica de 100 m; cobertura de saúde e educação (raio de 1,5 km); relevo sombreado e declividade (classes EMBRAPA), com altitude e declividade sob o cursor. Clique em um setor ou equipamento para detalhar. |
| Relevo 3D | Superfície Copernicus GLO-30 com curvas de nível, limite municipal, Prefeitura e pontos extremos; vistas pré-definidas, exagero vertical, histograma altimétrico e declividade sob o cursor. |

No menu de camadas do painel há dois estilos prontos:

- **GeoAtlas** (padrão): fundo neutro, cores sóbrias e entorno escurecido.
- **Detalhado**: imagem de satélite (Esri World Imagery), setores translúcidos
  em amarelo → vermelho e bordas brancas.

O mapa base (neutro, satélite, topográfico, cinza, ruas ou CARTO) e as cores
dos setores também podem ser trocados à parte. A escolha fica salva no
navegador. Os mapas base vêm da internet; sem conexão, use o fundo neutro.

Atalhos: `Ctrl+K` busca · `+`/`-` zoom · `0` restaura o enquadramento ·
`Esc` volta um nível ou fecha menus.

## Gerar novamente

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
python -m geopro            # painel + relevo
python -m geopro painel     # só o painel
python -m geopro relevo     # só o relevo
```

A geração usa apenas os arquivos de Nerópolis em `dados/neropolis/`. O modelo
de elevação (`*.tif`, ~40 MB) não é versionado e é baixado na primeira vez que
o relevo é gerado. Para buscar dados novos na web (geobr, IBGE, CNES e OSM):

```powershell
python -m geopro atualizar
```

Os scripts antigos continuam funcionando como atalhos:
`carregar_neropolis.py`, `gerar_painel_territorial.py` e
`gerar_relevo_3d_neropolis.py`.

## Estrutura

```
geopro/                      pacote Python
  config.py                  caminhos, município, URLs e constantes
  fontes/                    uma fonte por módulo
    ibge.py  cnes.py  osm.py  dem.py  rede.py
  geo.py                     recortes, medidas e GeoJSON compacto
  texto.py                   limpeza de nomes (acentos do CNES)
  cobertura.py               alcance por raio e cobertura de cada setor
  terreno.py                 relevo sombreado, declividade e leitura do cursor (2D)
  painel.py  relevo.py       preparam os dados de cada página
  interface.py               empacota os componentes em um HTML único
interface/
  base/                      tokens.css, base.css, nucleo.js (formatação, tema, atalhos)
  componentes/<nome>/        <nome>.css + <nome>.js + trechos .html
    abas  barra-status  busca  cabecalho  camadas  cartao  dica
    diretorio  histograma  inspetor  legenda  trilha  zoom
  paginas/<pagina>/          pagina.json (manifesto), pagina.html e scripts próprios
    painel/  tematica.js  mapa.js  app.js
    relevo/  cena.js  app.js
dados/neropolis/             dados locais de Nerópolis e páginas geradas
```

Cada página declara em `pagina.json` os componentes que usa. No modelo
`pagina.html`, `<!--@componente nome-->` insere o HTML do componente, e
`<!--@estilos-->` / `<!--@scripts-->` recebem o CSS e o JS de base, dos
componentes e da página, além dos dados em `window.GEOPRO_DADOS`. Os
componentes JS se registram em `window.GeoAtlas` (ex.: `GeoAtlas.Dica()`,
`GeoAtlas.Camadas({...})`) e não conhecem a página que os usa.

Para criar um componente novo, crie `interface/componentes/<nome>/` com os
arquivos `<nome>.css`/`<nome>.js` e liste-o no `pagina.json` da página.

## Fontes

- IBGE — malha municipal e setores censitários 2022 (via geobr), Censo 2022 (população e domicílios por setor)
- CNES / SES-GO — estabelecimentos de saúde
- © OpenStreetMap contributors (ODbL) — educação, equipamentos, hidrografia e vias
- Copernicus GLO-30 © DLR/Airbus — modelo digital de superfície
- Mapas base opcionais: imagens e mapas © Esri, © OpenStreetMap, © CARTO

A faixa de atenção hídrica é uma triagem de 100 m ao redor dos cursos d'água
do OSM, não um mapeamento oficial de risco. A cobertura de saúde e educação
usa distância em linha reta (1,5 km) até o equipamento mais próximo, não o
caminho pelas ruas; é uma triagem de acesso. A declividade vem de um modelo
de superfície (inclui copas e telhados), suavizado para reduzir esse efeito.
