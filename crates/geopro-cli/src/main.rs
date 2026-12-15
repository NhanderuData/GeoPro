//! Binario principal `geopro`: gerador estatico ultrarrapido (Rayon), gestor de contas PBKDF2
//! e servidor web escalavel (Axum + Tokio).

use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use geopro_core::{
    auth::{definir_conta, listar_usuarios, remover_conta},
    config::{CaminhosProjeto, SLUG_PADRAO},
    entrada::gerar_entrada_estatica,
    fontes::{atualizar_osm_web, atualizar_populacao_web, atualizar_saude_web, ler_limite},
    painel::gerar_painel_estatico,
    relevo::gerar_relevo_estatico,
};
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "geopro",
    version,
    about = "GeoPro (Rust) — Motor Escalavel de Inteligencia Territorial, Relevo 3D e Servidor Web GeoAtlas"
)]
struct Cli {
    /// Slug do municipio em dados/<slug>/ (padrao: neropolis)
    #[arg(long, global = true, default_value = SLUG_PADRAO)]
    municipio: String,

    #[command(subcommand)]
    comando: Option<Comando>,
}

#[derive(Subcommand, Debug)]
enum Comando {
    /// Gera todas as paginas estaticas (login.html + painel 2D + relevo 3D)
    Tudo,
    /// Gera apenas o Painel Territorial 2D
    Painel,
    /// Gera apenas o Relevo 3D
    Relevo,
    /// Gera apenas a tela de entrada (login.html)
    Entrada,
    /// Atualiza dados remotos da web (IBGE, CNES e OpenStreetMap)
    Atualizar,
    /// Inicia o servidor web escalavel (Axum + Tokio + Sessao HttpOnly + Cache DashMap)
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
    /// Lista todas as contas cadastradas
    Listar,
    /// Adiciona uma nova conta de usuario
    Adicionar {
        email: String,
        #[arg(long)]
        nome: String,
        #[arg(long)]
        organizacao: Option<String>,
        #[arg(long, default_value = "Analista")]
        perfil: String,
        /// Opcional: passar senha direto por flag (se omitido, solicita com ocultacao no terminal)
        #[arg(long)]
        senha: Option<String>,
    },
    /// Altera a senha de uma conta existente
    Senha {
        email: String,
        #[arg(long)]
        senha: Option<String>,
    },
    /// Remove uma conta existente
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
    let slug = cli.municipio.trim().to_lowercase();

    match cli.comando.unwrap_or(Comando::Tudo) {
        Comando::Tudo => {
            let t0 = std::time::Instant::now();
            gerar_entrada_estatica(&caminhos, &slug)?;
            gerar_painel_estatico(&caminhos, &slug)?;
            gerar_relevo_estatico(&caminhos, &slug)?;
            println!("Concluido em {:.2}s (Rust + Rayon).", t0.elapsed().as_secs_f64());
        }
        Comando::Painel => {
            gerar_painel_estatico(&caminhos, &slug)?;
        }
        Comando::Relevo => {
            gerar_relevo_estatico(&caminhos, &slug)?;
        }
        Comando::Entrada => {
            gerar_entrada_estatica(&caminhos, &slug)?;
        }
        Comando::Atualizar => {
            let arq = caminhos.arquivos_municipio(&slug);
            let lim = ler_limite(&arq)?;
            if let Err(e) = atualizar_populacao_web(&arq, &lim.codigo_ibge) {
                eprintln!("Aviso: populacao nao atualizada ({e}); mantendo arquivo local.");
            }
            if let Err(e) = atualizar_saude_web(&arq, &lim) {
                eprintln!("Aviso: saude nao atualizada ({e}); mantendo arquivo local.");
            }
            if let Err(e) = atualizar_osm_web(&arq, &lim) {
                eprintln!("Aviso: OSM nao atualizado ({e}); mantendo arquivo local.");
            }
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
                    println!("No servidor (`geopro servir`) ja vale imediatamente; para paginas estaticas rode: geopro");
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
