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

```powershell
python -m pip install -r requirements.txt
python -m geopro            # entrada (login.html) + painel + relevo
python -m geopro painel     # só o painel
python -m geopro relevo     # só o relevo
python -m geopro entrada    # só a tela de entrada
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

## Acesso (login)

O GeoPro só tem **entrada**: não há cadastro aberto nem conta de
demonstração. Quem administra cria as contas pela linha de comando; a senha é
pedida no terminal e guardada só como hash (PBKDF2-SHA256 com sal) em
`interface/componentes/login/contas.json`:

```powershell
python -m geopro conta adicionar pessoa@exemplo.gov.br --nome "Nome Sobrenome"
python -m geopro conta adicionar chefe@exemplo.gov.br --nome "Nome" --perfil Administrador
python -m geopro conta senha pessoa@exemplo.gov.br
python -m geopro conta remover pessoa@exemplo.gov.br
python -m geopro conta listar
```

Depois de mudar as contas, gere as páginas de novo (`python -m geopro`) e
publique: as páginas HTML levam a lista de contas embutida. O app Streamlit lê
o mesmo arquivo na hora.

A tela de entrada é `login.html` (fundo com o relevo de Nerópolis); o painel e
o relevo também pedem login quando abertos direto. A sessão fica no navegador
(chave `geopro_sessao_v1`), a mesma que o portal `index.html` confere.

Atenção: nas páginas estáticas (arquivo local ou GitHub Pages) o login é uma
porta de entrada, não uma proteção forte. Os dados já estão dentro do HTML, e
quem souber usar as ferramentas do navegador consegue passar pela tela. Para
restringir de verdade, publique em um servidor com autenticação (ou use o app
Streamlit atrás de um login do servidor).

## App multimunicípios, portal e relatórios

Além das páginas acima, o repositório tem um pipeline que roda para qualquer
município do Brasil, com parâmetros ajustáveis (raio de cobertura, faixa
hídrica, exagero do 3D, suavização do DEM):

```powershell
streamlit run app.py
```

```powershell
python -m geopro.cli --codigo-ibge 5214507 --uf GO
```

Ele baixa os dados de cada município para `dados/<municipio>/` (com cache em
`dados/_cache/`) e gera painel 2D (Folium), relevo 3D, análise estatística e
relatório (`.html`, `.md`, `.json`, `.csv`). O portal [`index.html`](index.html)
reúne as páginas de Nerópolis para publicar no GitHub Pages.

Atenção: para Nerópolis o `geopro.cli` grava com os mesmos nomes do painel e do
relevo GeoAtlas (`painel_territorial_neropolis.html`,
`mapa_3d_neropolis_sem_vegetacao.html`). Depois de rodá-lo, use
`python -m geopro` para gerar de novo as versões GeoAtlas.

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
  entrada.py                 tela de entrada (login.html) com o relevo do município
  auth.py                    contas de acesso (somente entrar; ver "Acesso")
  cli.py  dados.py  analise.py  graficos.py  painel2d.py  relevo3d.py  relatorio.py
                             pipeline multimunicípios (app.py / geopro.cli)
  interface.py               empacota os componentes em um HTML único
interface/
  base/                      tokens.css, base.css, nucleo.js (formatação, tema, atalhos)
                             marca.svg (marca do GeoPro, também ícone da aba)
  componentes/<nome>/        <nome>.css + <nome>.js + trechos .html
    abas  barra-status  busca  cabecalho  camadas  cartao  dica
    diretorio  histograma  inspetor  legenda  login  trilha  zoom
  paginas/<pagina>/          pagina.json (manifesto), pagina.html e scripts próprios
    painel/  tematica.js  mapa.js  app.js
    relevo/  cena.js  app.js
    entrada/ entrada.js  (gera login.html na raiz)
dados/neropolis/             dados locais de Nerópolis e páginas geradas
app.py  index.html           app Streamlit e portal web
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
caminho pelas ruas; é uma triagem de acesso. O Copernicus GLO-30 é um modelo
de superfície (inclui copas e telhados). Antes de gerar o relevo e a
declividade, o GeoPro aproxima o terreno nu: remove objetos elevados em
forma de platô (copas, construções; até 16 m de altura e 300 m de largura)
e preserva morros e encostas. A malha 3D é reduzida por média de blocos
(~60 m), sem serrilhado.
