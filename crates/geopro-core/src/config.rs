//! Configuracao central, caminhos, constantes cartograficas e metadados do GeoPro em Rust.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const CODIGO_IBGE_PADRAO: u32 = 5214507;
pub const UF_PADRAO: &str = "GO";
pub const SLUG_PADRAO: &str = "neropolis";

pub const RAIO_COBERTURA_M: f64 = 1500.0;
pub const LIMIAR_ATENDIDO: f64 = 0.8;
pub const LIMIAR_INTERMEDIARIO: f64 = 0.3;
pub const FAIXA_HIDRICA_M: f64 = 100.0;

pub const KM_POR_GRAU_LAT: f64 = 111.32;
pub const M_POR_GRAU: f64 = 111_320.0;
pub const EQUIDISTANCIA_CURVAS_M: f64 = 25.0;
pub const CELULAS_3D_PADRAO: usize = 400;

pub const USER_AGENT: &str = "GeoPro-Rust/3.0 (plataforma escalavel de inteligencia territorial)";

pub const URL_IBGE_SETORES: &str = "https://ftp.ibge.gov.br/Censos/Censo_Demografico_2022/Agregados_por_Setores_Censitarios/Agregados_por_Setor_csv/Agregados_por_setores_basico_BR_20260520.zip";
pub const URL_IBGE_DEMOGRAFIA: &str = "https://ftp.ibge.gov.br/Censos/Censo_Demografico_2022/Agregados_por_Setores_Censitarios/Agregados_por_Setor_csv/Agregados_por_setores_demografia_BR.zip";
pub const URL_IBGE_DOMICILIO2: &str = "https://ftp.ibge.gov.br/Censos/Censo_Demografico_2022/Agregados_por_Setores_Censitarios/Agregados_por_Setor_csv/Agregados_por_setores_caracteristicas_domicilio2_BR_20250417.zip";
pub const URL_ESA_WORLDCOVER_BASE: &str = "https://esa-worldcover.s3.eu-central-1.amazonaws.com/v200/2021/map";
pub const URL_CNES_GOIAS: &str = "https://dadosabertos.go.gov.br/dataset/29fae0d4-170e-4f59-927e-a5070e917fe3/resource/7559175a-98ac-4719-bf30-5e6455ba57c5/download/cnes-estabelecimentos-de-saude-goias.csv";
pub const URL_COPERNICUS_BASE: &str = "https://copernicus-dem-30m.s3.amazonaws.com";

pub const OVERPASS_ENDPOINTS: &[&str] = &[
    "https://ovp.dresel.systems/api-sa/interpreter",
    "https://overpass-api.de/api/interpreter",
    "https://overpass.kumi.systems/api/interpreter",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClasseDeclividade {
    pub ate: Option<f64>,
    pub nome: &'static str,
    pub cor: &'static str,
}

pub const CLASSES_DECLIVIDADE: &[ClasseDeclividade] = &[
    ClasseDeclividade { ate: Some(3.0), nome: "Plano", cor: "#1a9850" },
    ClasseDeclividade { ate: Some(8.0), nome: "Suave ondulado", cor: "#91cf60" },
    ClasseDeclividade { ate: Some(20.0), nome: "Ondulado", cor: "#fee08b" },
    ClasseDeclividade { ate: Some(45.0), nome: "Forte ondulado", cor: "#fc8d59" },
    ClasseDeclividade { ate: Some(75.0), nome: "Montanhoso", cor: "#d73027" },
    ClasseDeclividade { ate: None, nome: "Escarpado", cor: "#7f0000" },
];

pub const RAMPA_HIPSOMETRICA: &[(f64, &str)] = &[
    (0.00, "#6f4e2f"),
    (0.22, "#a98252"),
    (0.45, "#d7c79a"),
    (0.68, "#8fa58b"),
    (0.86, "#527d78"),
    (1.00, "#e8f1ef"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrefeituraInfo {
    pub nome: String,
    pub endereco: String,
    pub lat: f64,
    pub lon: f64,
}

impl Default for PrefeituraInfo {
    fn default() -> Self {
        Self {
            nome: "Prefeitura Municipal de Nerópolis".to_string(),
            endereco: "Praça Antônio Dutra, 1 — Centro".to_string(),
            lat: -16.40698,
            lon: -49.21944,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CaminhosProjeto {
    pub raiz: PathBuf,
    pub pasta_dados: PathBuf,
    pub pasta_cache: PathBuf,
    pub pasta_interface: PathBuf,
}

impl CaminhosProjeto {
    pub fn detectar() -> Self {
        let raiz = std::env::var("GEOPRO_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        Self::a_partir_de(&raiz)
    }

    pub fn a_partir_de(raiz: &Path) -> Self {
        let raiz = raiz.to_path_buf();
        let pasta_dados = raiz.join("dados");
        let pasta_cache = pasta_dados.join("_cache");
        let pasta_interface = raiz.join("interface");
        Self {
            raiz,
            pasta_dados,
            pasta_cache,
            pasta_interface,
        }
    }

    pub fn arquivos_municipio(&self, slug: &str) -> ArquivosMunicipio {
        let pasta = self.pasta_dados.join(slug);
        let nome_3d = if slug == "neropolis" {
            "mapa_3d_neropolis_sem_vegetacao.html".to_string()
        } else {
            format!("mapa_3d_{slug}.html")
        };
        ArquivosMunicipio {
            slug: slug.to_string(),
            limite: pasta.join(format!("limite_{slug}.geojson")),
            setores: pasta.join(format!("setores_censitarios_{slug}_2022.geojson")),
            populacao: pasta.join(format!("populacao_setores_{slug}_2022.csv")),
            populacao_alt: pasta.join(format!("populacao_{slug}_2022.csv")),
            saude: pasta.join(format!("saude_cnes_{slug}.geojson")),
            equipamentos: pasta.join(format!("equipamentos_osm_{slug}.geojson")),
            hidrografia: pasta.join(format!("hidrografia_osm_{slug}.geojson")),
            vias: pasta.join(format!("vias_osm_{slug}.geojson")),
            rede_viaria: pasta.join(format!("rede_viaria_osm_{slug}.geojson")),
            censo_indicadores: pasta.join(format!("censo_indicadores_{slug}_2022.json")),
            painel_html: pasta.join(format!("painel_territorial_{slug}.html")),
            relevo_html: pasta.join(nome_3d),
            entrada_html: self.raiz.join("login.html"),
            pasta,
        }
    }

    pub fn arquivo_contas(&self) -> PathBuf {
        self.pasta_interface
            .join("componentes")
            .join("login")
            .join("contas.json")
    }
}

#[derive(Debug, Clone)]
pub struct ArquivosMunicipio {
    pub slug: String,
    pub pasta: PathBuf,
    pub limite: PathBuf,
    pub setores: PathBuf,
    pub populacao: PathBuf,
    pub populacao_alt: PathBuf,
    pub saude: PathBuf,
    pub equipamentos: PathBuf,
    pub hidrografia: PathBuf,
    pub vias: PathBuf,
    pub rede_viaria: PathBuf,
    pub censo_indicadores: PathBuf,
    pub painel_html: PathBuf,
    pub relevo_html: PathBuf,
    pub entrada_html: PathBuf,
}

pub fn slugify(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    let mut ultimo_sub = false;
    for ch in remover_acentos(texto).chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            ultimo_sub = false;
        } else if !ultimo_sub && !out.is_empty() {
            out.push('_');
            ultimo_sub = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "municipio".to_string()
    } else {
        out
    }
}

pub fn remover_acentos(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'ã' | 'â' | 'ä' => 'a',
            'Á' | 'À' | 'Ã' | 'Â' | 'Ä' => 'A',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
            'ó' | 'ò' | 'õ' | 'ô' | 'ö' => 'o',
            'Ó' | 'Ò' | 'Õ' | 'Ô' | 'Ö' => 'O',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
            'ç' => 'c',
            'Ç' => 'C',
            'ñ' => 'n',
            'Ñ' => 'N',
            outro => outro,
        })
        .collect()
}
