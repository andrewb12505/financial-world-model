//! Engine binary — thin entrypoint around the simulation library.
//!
//! Distroless container, non-root, **zero published ports**
//! (technical_document.md §3.1, §6). Currently a smoke path: load config
//! (or defaults), generate the seeded world, validate it, and print the
//! state fingerprint. The simulation loop lands with later branches.

use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, bail};
use engine::config::EngineConfig;
use engine::worldgen;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("engine: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config_path = match args.as_slice() {
        [] => None,
        [flag, path] if flag == "--config" => Some(Path::new(path)),
        _ => bail!("usage: engine [--config <path/to/world.toml>]"),
    };

    let config = match config_path {
        Some(path) => EngineConfig::from_path(path)
            .with_context(|| format!("loading config {}", path.display()))?,
        None => {
            eprintln!("no --config given; using defaults");
            EngineConfig::default()
        }
    };

    let state = worldgen::generate(&config);
    state
        .validate()
        .context("generated world failed invariant validation")?;

    println!(
        "engine v{} seed={} config_version={} countries={} corporations={}",
        engine::version(),
        state.seed,
        state.config_version,
        state.countries.len(),
        state.corporations.len(),
    );
    println!("state_sha256={}", engine::state_sha256_hex(&state));
    Ok(())
}
