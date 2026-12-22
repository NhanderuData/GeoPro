//! Binario principal `geopro`: renderizacao sob demanda de qualquer um dos 5.570 municipios
//! brasileiros (IBGE + GeoPackage + OSM + Copernicus DEM), gestor de contas e servidor web Axum.

use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use geopro_core::{
    auth::{definir_conta, listar_usuarios, remover_conta},
    bootstrap::garantir_dados_municipio,
    config::{CaminhosProjeto, SLUG_PADRAO},
    entrada::gerar_entrada_estatica,
    painel::gerar_painel_estatico,
    relatorio::gerar_arquivos_relatorio_e_exportacao,
    relevo::gerar_relevo_estatico,
};
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "geopro",
    version,
    about = "GeoPro (Rust) — Renderiza qualquer municipio do Brasil (Painel 2D + Relevo 3D + Servidor Web)"
)]
struct Cli {
    /// Nome da cidade, codigo IBGE (7 digitos) ou slug (ex.: "Pirenópolis", "Anápolis", "5201108", "neropolis")
    #[arg(short, long, global = true, default_value = SLUG_PADRAO)]
    municipio: String,

    /// Sigla da UF (ex.: GO, SP, MG, SC, DF). Recomendado quando houver cidades homonimas em estados diferentes.
    #[arg(long, global = true)]
    uf: Option<String>,

    #[command(subcommand)]
    comando: Option<Comando>,
}

#[derive(Subcommand, Debug)]
enum Comando {
    /// Baixa automaticamente os dados (se necessario) e gera entrada + painel 2D + relevo 3D
    Tudo,
    /// Gera apenas o Painel Territorial 2D do municipio
    Painel,
    /// Gera apenas o Relevo 3D do municipio
    Relevo,
    /// Gera apenas a tela de entrada
    Entrada,
    /// Gera o Laudo / Relatorio Executivo Municipal (A4/PDF) + Planilha CSV Excel + GeoJSON QGIS
    Relatorio,
    /// Forca o redownload/atualizacao dos dados da web (IBGE, GeoPackage, CNES e OSM)
    Atualizar,
    /// Inicia o servidor web escalavel (qualquer cidade do Brasil acessivel sob demanda em /m/<cidade>/painel)
    Servir {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(short, long, default_value_t = 8080)]
        porta: u16,
    },
    /// Gerencia contas de acesso (PBKDF2-HMAC-SHA256 em contas.json)
    Conta {
        #[command(subcommand)]
        acao: AcaoConta,
    },
}

#[derive(Subcommand, Debug)]
enum AcaoConta {
    Listar,
    Adicionar {
        email: String,
        #[arg(long)]
        nome: String,
        #[arg(long)]
        organizacao: Option<String>,
        #[arg(long, default_value = "Analista")]
        perfil: String,
        #[arg(long)]
        senha: Option<String>,
    },
    Senha {
        email: String,
        #[arg(long)]
        senha: Option<String>,
    },
    Remover { email: String },
}

fn pedir_senha_terminal(confirmar: bool) -> Result<String> {
    let s1 = rpassword::prompt_password("Senha: ")?;
    if confirmar {
        let s2 = rpassword::prompt_password("Repita a senha: ")?;
        if s1 != s2 {
            bail!("As senhas não conferem.");
        }
    }
    Ok(s1)
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")))
        .init();

    let cli = Cli::parse();
    let caminhos = CaminhosProjeto::detectar();

    match cli.comando.unwrap_or(Comando::Tudo) {
        Comando::Tudo => {
            let t0 = std::time::Instant::now();
            let meta = garantir_dados_municipio(&caminhos, &cli.municipio, cli.uf.as_deref(), false)?;
            gerar_entrada_estatica(&caminhos, &meta.slug)?;
            gerar_painel_estatico(&caminhos, &meta.slug)?;
            gerar_relevo_estatico(&caminhos, &meta.slug)?;
            gerar_arquivos_relatorio_e_exportacao(&caminhos, &meta.slug)?;
            println!(
                "Concluido para {} ({}) em {:.2}s (Rust + Rayon).",
                meta.nome,
                meta.uf,
                t0.elapsed().as_secs_f64()
            );
        }
        Comando::Painel => {
            let meta = garantir_dados_municipio(&caminhos, &cli.municipio, cli.uf.as_deref(), false)?;
            gerar_painel_estatico(&caminhos, &meta.slug)?;
        }
        Comando::Relevo => {
            let meta = garantir_dados_municipio(&caminhos, &cli.municipio, cli.uf.as_deref(), false)?;
            gerar_relevo_estatico(&caminhos, &meta.slug)?;
        }
        Comando::Entrada => {
            let meta = garantir_dados_municipio(&caminhos, &cli.municipio, cli.uf.as_deref(), false)?;
            gerar_entrada_estatica(&caminhos, &meta.slug)?;
        }
        Comando::Relatorio => {
            let meta = garantir_dados_municipio(&caminhos, &cli.municipio, cli.uf.as_deref(), false)?;
            gerar_arquivos_relatorio_e_exportacao(&caminhos, &meta.slug)?;
        }
        Comando::Atualizar => {
            let meta = garantir_dados_municipio(&caminhos, &cli.municipio, cli.uf.as_deref(), true)?;
            println!("Bases de {} ({}) atualizadas em dados/{}/.", meta.nome, meta.uf, meta.slug);
        }
        Comando::Servir { host, porta } => {
            geopro_server::iniciar_servidor(caminhos, &host, porta).await?;
        }
        Comando::Conta { acao } => {
            let arq_contas = caminhos.arquivo_contas();
            match acao {
                AcaoConta::Listar => {
                    for c in listar_usuarios(&arq_contas)? {
                        let org = if c.organizacao.is_empty() {
                            String::new()
                        } else {
                            format!(" | {}", c.organizacao)
                        };
                        println!("{:<34} {:<14} {}{}", c.email, c.perfil, c.nome, org);
                    }
                }
                AcaoConta::Adicionar {
                    email,
                    nome,
                    organizacao,
                    perfil,
                    senha,
                } => {
                    let existentes = listar_usuarios(&arq_contas)?;
                    if existentes.iter().any(|c| c.email == email.trim().to_lowercase()) {
                        bail!("Essa conta já existe; para trocar a senha use: geopro conta senha EMAIL");
                    }
                    let pwd = match senha {
                        Some(s) => s,
                        None => pedir_senha_terminal(true)?,
                    };
                    let c = definir_conta(
                        &arq_contas,
                        &email,
                        &pwd,
                        Some(&nome),
                        organizacao.as_deref(),
                        Some(&perfil),
                    )?;
                    println!("Conta criada: {} ({})", c.email, c.perfil);
                    println!("No servidor (`geopro servir`) ja vale imediatamente; para paginas estaticas rode: geopro");
                }
                AcaoConta::Senha { email, senha } => {
                    let existentes = listar_usuarios(&arq_contas)?;
                    if !existentes.iter().any(|c| c.email == email.trim().to_lowercase()) {
                        bail!("Conta não encontrada.");
                    }
                    let pwd = match senha {
                        Some(s) => s,
                        None => pedir_senha_terminal(true)?,
                    };
                    let c = definir_conta(&arq_contas, &email, &pwd, None, None, None)?;
                    println!("Senha atualizada: {}", c.email);
                }
                AcaoConta::Remover { email } => {
                    if !remover_conta(&arq_contas, &email)? {
                        bail!("Conta não encontrada.");
                    }
                    println!("Conta removida: {email}");
                }
            }
        }
    }

    Ok(())
}
