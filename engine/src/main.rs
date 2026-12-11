//! Engine entry point: load config and baseline, initialize the world, then
//! run tick after tick ([`engine::run`]) until the `[run] days` deadline or a
//! stop signal (SIGINT/SIGTERM), whichever comes first. A signal is honoured
//! between ticks, so the run always ends on a whole tick with its summary.
//!
//! Logs are structured JSON, one line per tick (`"tick"`) plus a
//! `"run started"` and a `"run complete"` line, for review and
//! observability.
//!
//! Publishing is on when `FWM_EXCHANGE_INGEST_URL` is set (see
//! [`engine::publish`]).
//!
//! Usage: `engine [CONFIG]` (default: `$FWM_CONFIG`, then
//! `config/world.toml`).

use anyhow::{Context, Result};
use engine::baseline::Baseline;
use engine::clock::{SESSION_BAR_END_HOURS, SimTime};
use engine::config::WorldConfig;
use engine::newsroom::Newsroom;
use engine::publish::{Publisher, PublisherConfig};
use engine::run::{Run, TickReport};
use engine::world::{World, calibration_summary};
use signal_hook::consts::{SIGINT, SIGTERM};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use tracing::{info, warn};

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    // Stop signals only set a flag, checked between ticks. Installed first,
    // so a stop during the slow startup still ends cleanly: the run then
    // stops before its first tick, with a summary.
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(&stop))
            .context("installing the stop-signal handler")?;
    }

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
    let world = World::initialize(baseline, &cfg).context("initializing world")?;
    let state = world.state();
    let (calibrated, fallback) = calibration_summary(state);
    let sectors = world.sector_report();
    info!(
        seed = cfg.seed.0,
        day0 = %world.day0(),
        now = %state.now,
        round = state.round,
        corporations = state.corps.len(),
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

    let day0 = world.day0();
    let mut run = Run::start(world, &newsroom, publisher).context("starting the run")?;
    let head = run.chain().head();
    info!(
        day0 = %day0,
        from = %head.at,
        deadline = %run.deadline(),
        deadline_et = %et(run.deadline()),
        days = cfg.run.days,
        events_per_tick = cfg.scaffold.events_per_tick,
        released = run.totals().released,
        state = %head.state_hex(),
        chain = %head.chain_hex(),
        "run started"
    );

    let started = Instant::now();
    let reason = run
        .run_until(&stop, |r| log_tick(r, day0))
        .context("running")?;

    let head = run.chain().head();
    let state = run.world().state();
    let totals = run.totals();
    info!(
        reason = %reason,
        ticks = head.tick,
        now = %state.now,
        now_et = %et(state.now),
        deadline = %run.deadline(),
        round = state.round,
        events = totals.events,
        skipped = totals.skipped,
        documents = state.media.len(),
        released = totals.released,
        unreleased = state.media.len() - totals.released,
        batches = run.batches(),
        state = %head.state_hex(),
        chain = %head.chain_hex(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "run complete"
    );
    Ok(())
}

/// One log line per tick: when it is (UTC and ET, day since day 0), what
/// the market did, which events fired, what was released, and the hashes.
fn log_tick(r: &TickReport, day0: engine::clock::Date) {
    let at = r.record.at;
    let day = at.et_date().days_since_epoch() - day0.days_since_epoch();
    let session = match r.session_slot {
        Some(slot) => format!("bar {:02}:00", SESSION_BAR_END_HOURS[slot]),
        None => "closed".to_owned(),
    };
    let events: Vec<String> = r
        .emitted
        .iter()
        .map(|(kind, id)| format!("{kind:?}#{}", id.0))
        .collect();
    for (kind, reason) in &r.skipped {
        warn!(tick = r.record.tick, ?kind, %reason, "scaffold event skipped");
    }
    info!(
        tick = r.record.tick,
        at = %at,
        et = %et(at),
        day,
        round = r.round,
        session = %session,
        events = %events.join(","),
        skipped = r.skipped.len(),
        documents = r.documents,
        released = r.released,
        state = %r.record.state_hex(),
        chain = %r.record.chain_hex(),
        "tick"
    );
}

/// `YYYY-MM-DD HH:MM ET`.
fn et(t: SimTime) -> String {
    let (h, m) = t.et_hm();
    format!("{} {h:02}:{m:02} ET", t.et_date())
}
