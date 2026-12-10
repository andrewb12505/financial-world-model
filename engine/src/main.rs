//! Engine entry point: load config and baseline, initialize the world, emit
//! the configured starter events (`[starter]` in `world.toml`; scaffolding
//! until the simulation loop exists), push everything published to the
//! exchange, and report a run summary.
//!
//! Publishing is on when `FWM_EXCHANGE_INGEST_URL` is set (see
//! [`engine::publish`]).
//!
//! Usage: `engine [CONFIG]` (default: `$FWM_CONFIG`, then
//! `config/world.toml`).

use anyhow::{Context, Result};
use engine::baseline::Baseline;
use engine::config::WorldConfig;
use engine::newsroom::Newsroom;
use engine::publish::{Publisher, PublisherConfig};
use engine::world::{World, calibration_summary};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tracing::info;

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let config_path: PathBuf = std::env::args_os()
        .nth(1)
        .or_else(|| std::env::var_os("FWM_CONFIG"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("config/world.toml"));
    let cfg = WorldConfig::load(&config_path)
        .with_context(|| format!("loading {}", config_path.display()))?;
    // Fail fast on a half-configured publisher, before the slow loads.
    let publisher = PublisherConfig::from_env()
        .context("publisher configuration")?
        .map(Publisher::new);
    info!(enabled = publisher.is_some(), "exchange publishing");

    // Templates first: a broken corpus should fail before the slow loads.
    let newsroom = Newsroom::load(&cfg.templates_dir)
        .with_context(|| format!("loading templates from {}", cfg.templates_dir.display()))?;
    info!(
        templates = newsroom.renderer().templates().len(),
        "templates loaded"
    );

    let started = Instant::now();
    let baseline = Arc::new(
        Baseline::load_dir(&cfg.baseline_dir)
            .with_context(|| format!("loading baseline from {}", cfg.baseline_dir.display()))?,
    );
    info!(
        files = baseline.source_files().len(),
        rows = baseline.rows(),
        tickers = baseline.series().len(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "baseline loaded"
    );

    let started = Instant::now();
    let mut world = World::initialize(baseline, &cfg).context("initializing world")?;
    for (kind, at, reason) in newsroom.emit_starter_rounds(&mut world, cfg.starter.rounds) {
        info!(?kind, %at, %reason, "starter event skipped");
    }
    let state = world.state();
    let (calibrated, fallback) = calibration_summary(state);
    let sectors = world.sector_report();
    info!(
        seed = cfg.seed.0,
        day0 = %world.day0(),
        now = %state.now,
        round = state.round,
        corporations = state.corps.len(),
        events = state.events.len(),
        documents = state.media.len(),
        calibrated,
        fallback,
        sectors = state.sectors.len(),
        sector_clustered = sectors.clustered,
        sector_random = sectors.random,
        sector_cohesion = sectors.cohesion,
        sector_separation = sectors.separation,
        sector_iterations = sectors.iterations,
        fingerprint = %world.fingerprint_hex()?,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "world initialized"
    );
    if let Some(mut publisher) = publisher {
        // Everything emitted so far, including coverage published after
        // `now` (outlets lag the event).
        let as_of = state
            .media
            .iter()
            .map(|m| m.published_at)
            .max()
            .unwrap_or(state.now);
        let sent = publisher
            .publish(&world, as_of)
            .context("publishing to the exchange")?;
        info!(
            documents = sent,
            batch = publisher.acknowledged(),
            "published"
        );
    }
    Ok(())
}
