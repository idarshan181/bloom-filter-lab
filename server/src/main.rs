use std::net::SocketAddr;
use std::sync::Arc;

use bloom_filter_lab::lab::{BloomLab, Config};
use bloom_filter_lab::store::PgStore;
use rand::rngs::StdRng;

fn env_or<T: std::str::FromStr>(key: &str, default: T) -> anyhow::Result<T> {
    match std::env::var(key) {
        Err(_) => Ok(default),
        Ok(v) => v
            .parse()
            .map_err(|_| anyhow::anyhow!("{key}={v:?} is not a valid value")),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();

    let port: u16 = env_or("API_PORT", 8002)?;
    let viz_dir = std::env::var("VIZ_DIR").unwrap_or_else(|_| "../viz".into());
    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://app:app@localhost:5502/app".into());
    let cfg = Config {
        expected_elements: env_or("EXPECTED_ELEMENTS", 1_000_000)?,
        false_positive_rate: env_or("FALSE_POSITIVE_RATE", 0.01)?,
    };
    anyhow::ensure!(
        cfg.expected_elements > 0,
        "EXPECTED_ELEMENTS must be greater than 0"
    );
    anyhow::ensure!(
        cfg.false_positive_rate > 0.0 && cfg.false_positive_rate < 1.0,
        "FALSE_POSITIVE_RATE must be strictly between 0 and 1, got {}",
        cfg.false_positive_rate
    );

    let store = Arc::new(PgStore::connect(&database_url)?);
    let lab = Arc::new(BloomLab::new(store, cfg, rand::make_rng::<StdRng>()));

    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port))).await?;
    tracing::info!("listening on http://localhost:{port}, viz from {viz_dir}");
    // The server is up first; init runs behind it and /api/init-status shows progress.
    tokio::spawn({
        let lab = lab.clone();
        async move { lab.init().await }
    });
    axum::serve(listener, bloom_filter_lab::router(lab, viz_dir.into())).await?;
    Ok(())
}
