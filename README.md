# GeoPro — Motor Escalável em Rust (Inteligência Territorial & Relevo 3D)

Plataforma de **Geoprocessamento, Inteligência Territorial e Relevo 3D** 100% escrita em **Rust** (`Axum` + `Tokio` + `Rayon`), combinando um **servidor web assíncrono de alta concorrência**, **API REST**, **autenticação segura no servidor (`HttpOnly` + `PBKDF2-HMAC-SHA256`)** e **geração estática ultrarrápida** da interface modular [GeoAtlas](https://github.com/DanielCarvalhoOut/Mapa-Mundi).

---

## Destaques da Arquitetura em Rust

- **Zero dependências C/C++ de sistema (`GDAL`/`PROJ`/`GEOS`):**
  - Leitor **Cloud-Optimized GeoTIFF (Copernicus GLO-30)** puro em Rust com descompressão paralela apenas dos *tiles* que intersectam o município (`Zlib` + *TIFF Predictor 3 Floating-Point*).
  - Remoção morfológica de dossel (copas e telhados), suavização Gaussiana separável $O(N)$, sombreamento (*hillshade*), declividade EMBRAPA e estatística zonal paralelizados em todos os núcleos da CPU com **`Rayon`**.
  - Projeção cartográfica **Transversa de Mercator SIRGAS 2000 / UTM** (ida e volta) e operações vetoriais (`buffers`, cobertura por raio de 1,5 km, faixa hídrica de 100 m e recortes) puras em Rust.
- **Servidor Web Escalável (`geopro-server` / `geopro servir`):**
  - Construído com **`Axum` + `Tokio` + `Tower-HTTP` (compressão Gzip)** e cache concorrente *lock-free* por município (**`DashMap`**).
  - **Segurança real no backend:** no modo servidor, nenhum hash de senha é enviado ao navegador; o login ocorre via `POST /api/auth/login` emitindo cookie `HttpOnly; SameSite=Lax` assinado com `HMAC-SHA256`.
- **Compatibilidade total com GitHub Pages:**
  - O comando `geopro` continua gerando páginas HTML autocontidas (`login.html`, `painel_territorial_neropolis.html`, `mapa_3d_neropolis_sem_vegetacao.html`) prontas para hospedagem estática gratuita.

---

## Como Executar

### 1. Servidor Web Escalável (Recomendado para produção / multiusuários)
```powershell
cargo run --release --bin geopro -- servir --porta 8080
```
Acesse no navegador:
- **Tela de Login (Backend Auth):** `http://127.0.0.1:8080/login`
- **Painel Territorial 2D:** `http://127.0.0.1:8080/painel` *(ou `/m/<municipio>/painel`)*
- **Relevo 3D:** `http://127.0.0.1:8080/relevo` *(ou `/m/<municipio>/relevo`)*
- **Healthcheck & API REST:** `http://127.0.0.1:8080/api/health` e `/api/municipios`

### 2. Gerar páginas HTML estáticas (para abrir local ou publicar no GitHub Pages)
```powershell
cargo run --release --bin geopro              # gera login.html + painel 2D + relevo 3D
cargo run --release --bin geopro -- painel    # gera só o painel 2D
cargo run --release --bin geopro -- relevo    # gera só o relevo 3D
cargo run --release --bin geopro -- entrada   # gera só a tela de entrada (login.html)
cargo run --release --bin geopro -- atualizar # atualiza dados da web (IBGE, CNES e OSM)
```

Abrir páginas estáticas direto no Windows:
```powershell
Start-Process .\login.html
Start-Process .\dados\neropolis\painel_territorial_neropolis.html
Start-Process .\dados\neropolis\mapa_3d_neropolis_sem_vegetacao.html
```

### 3. Gerenciar Contas de Acesso (`PBKDF2-HMAC-SHA256`)
As contas ficam em `interface/componentes/login/contas.json` (200.000 iterações + sal aleatório):
```powershell
cargo run --release --bin geopro -- conta listar
cargo run --release --bin geopro -- conta adicionar pessoa@exemplo.gov.br --nome "Nome Sobrenome" --perfil Administrador
cargo run --release --bin geopro -- conta senha pessoa@exemplo.gov.br
cargo run --release --bin geopro -- conta remover pessoa@exemplo.gov.br
```
*(No servidor `geopro servir`, novas contas e trocas de senha valem na hora; para páginas estáticas, rode `cargo run --release --bin geopro` em seguida.)*

### 4. Deploy com Docker
```powershell
docker build -t geopro-rust .
docker run -p 8080:8080 -e GEOPRO_SECRET="troque-por-uma-chave-secreta-longa" geopro-rust
```

---

## Estrutura do Workspace Rust

```text
GeoPro/
├── Cargo.toml                    # Workspace Cargo (resolver v2, perfil release LTO)
├── Dockerfile                    # Build multi-stage para deploy em nuvem
├── crates/
│   ├── geopro-core/              # Motor geoespacial, DEM/terreno paralelo (Rayon), auth e bundler
│   │   └── src/
│   │       ├── auth.rs           # PBKDF2-HMAC-SHA256 (contas.json) + sessões HMAC-SHA256
│   │       ├── bundler.rs        # Empacotador modular dos componentes GeoAtlas
│   │       ├── config.rs         # Constantes, caminhos e metadados multi-municípios
│   │       ├── dem.rs            # Leitor GeoTIFF COG puro em Rust + remoção de dossel
│   │       ├── entrada.rs        # Arte sombreada e contorno SVG da tela de entrada
│   │       ├── fontes.rs         # Leitura e atualização HTTP (IBGE, CNES, Overpass OSM)
│   │       ├── geo_ops.rs        # Buffers métricos, cobertura por raio, recortes e GeoJSON
│   │       ├── painel.rs         # Pipeline completo do Painel Territorial 2D
│   │       ├── proj.rs           # Projeção Transversa de Mercator SIRGAS 2000 / UTM
│   │       ├── relevo.rs         # Pipeline completo do Relevo 3D e estatísticas altimétricas
│   │       ├── terreno.rs        # Hillshade, declividade EMBRAPA, PNG RGBA e estatística zonal
│   │       └── texto.rs          # Restauração de acentos e capitalização PT-BR (CNES/OSM)
│   ├── geopro-server/            # Servidor HTTP assíncrono (Axum + Tokio + DashMap + Gzip)
│   └── geopro-cli/               # CLI unificada `geopro` (build estático, contas e `servir`)
├── interface/                    # Design system e componentes front-end GeoAtlas (HTML/CSS/JS)
└── dados/neropolis/              # Bases vetoriais locais e páginas geradas de Nerópolis (GO)
```

---

## Fontes de Dados & Notas Metodológicas
- **IBGE:** Malha municipal, setores censitários e Censo Demográfico 2022.
- **CNES / SES-GO:** Estabelecimentos de saúde georreferenciados.
- **© OpenStreetMap contributors (ODbL):** Educação, equipamentos públicos, hidrografia e vias.
- **Copernicus GLO-30 © DLR/Airbus:** Modelo Digital de Superfície (30 m), filtrado morfologicamente para remoção de dossel.

> A faixa de atenção hídrica (100 m) e a cobertura por raio (1,5 km em linha reta) são triagens geométricas indicativas e não substituem estudos viários ou mapeamentos oficiais de risco hidrológico/geológico.
