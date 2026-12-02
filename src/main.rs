
use std::path::PathBuf;
use clap::Parser;
use tracing_subscriber::{prelude::*, filter::LevelFilter, EnvFilter, Layer};
use sentry::integrations::tracing::{LogLayer, SpanLayer};

mod backoff;
mod config;
mod error;
mod executor;
mod nut;
mod publisher;
mod subscriber;


pub const DIRECTORIES_QUALIFIER: &str = "dev.lilyvalley.mqnutd";
pub const DIRECTORIES_ORGANIZATION: &str = "lilyanavalley";
pub const DIRECTORIES_APPLICATION: &str = "mqnutd";

/// MQTT connector for NUT protocol — lightweight UPS power-outage shutdown daemon.
#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Path to the TOML configuration file.
    #[arg(short, long, default_value = "/etc/mqnutd/config.toml")]
    config: PathBuf,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {

    let _guard = sentry::init(
        sentry::ClientOptions::new()
        .dsn("https://abf5174daafe11af9b6902b2fe4856b6@o246148.ingest.us.sentry.io/4512472649826304")
        .traces_sample_rate(0.5)
    );

    // Initialise logging (RUST_LOG controls verbosity, default: info).
    tracing_subscriber::registry()
        .with(SpanLayer::new().with_filter(LevelFilter::INFO))
        .with(LogLayer::new().with_filter(LevelFilter::ERROR))
        .init();

    let args = Args::parse();

    let raw = std::fs::read_to_string(&args.config)
        .map_err(|e| anyhow::anyhow!("Cannot read config file {:?}: {}", args.config, e))?;

    let cfg: config::Config = toml::from_str(&raw)
        .map_err(|e| anyhow::anyhow!("Config parse error: {}", e))?;

    tracing::info!(mode = ?cfg.mode, "mqnutd starting");

    match cfg.mode {
        config::Mode::Publisher => publisher::run(&cfg).await?,
        config::Mode::Subscriber => subscriber::run(&cfg).await?,
    }

    Ok(())
}

