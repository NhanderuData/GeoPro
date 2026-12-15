use anyhow::Result;
use geopro_core::config::CaminhosProjeto;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();

    let host = std::env::var("GEOPRO_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let porta: u16 = std::env::var("GEOPRO_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);

    let caminhos = CaminhosProjeto::detectar();
    geopro_server::iniciar_servidor(caminhos, &host, porta).await
}
