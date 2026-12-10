//! Render the starter events against the real world and write the pages to
//! disk for reading.
//!
//! ```text
//! cargo run --release --example starter_events [CONFIG] [ROUNDS]
//! ```
//!
//! Builds the world from `CONFIG` (default `config/world.toml`), then emits
//! `ROUNDS` (default 2) rounds of the five starter events, spread over the
//! 24-hour clock from the day-0 close. Writes to
//! `runs/starter-events/seed-<seed>/`:
//!
//! - `NNN-<kind>-<site>.html`: each published page, exactly as the public
//!   sees it (primary sources and every outlet's coverage);
//! - `events.json`: the internal event log with each page's provenance.
//!   This is ground truth for inspection; it is never published.
//!
//! `runs/` is gitignored: output regenerates from seed + config.

use anyhow::{Context, Result};
use engine::baseline::Baseline;
use engine::config::WorldConfig;
use engine::events::EventKind;
use engine::newsroom::Newsroom;
use engine::publish::{Publisher, PublisherConfig};
use engine::world::World;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let config_path = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("config/world.toml"));
    let rounds: usize = args.next().map(|r| r.parse()).transpose()?.unwrap_or(2);

    let cfg = WorldConfig::load(&config_path)
        .with_context(|| format!("loading {}", config_path.display()))?;
    let newsroom = Newsroom::load(&cfg.templates_dir).context("loading templates")?;
    let baseline = Arc::new(Baseline::load_dir(&cfg.baseline_dir).context("loading baseline")?);
    let mut world = World::initialize(baseline, &cfg).context("initializing world")?;

    // Every 3 hours from the close, so stories land overnight and on the
    // next session alike.
    let t0 = world.state().now;
    let mut slot = 0;
    for _ in 0..rounds {
        for kind in EventKind::ALL {
            slot += 1;
            let at = t0.add_minutes(180 * slot);
            match newsroom.emit(&mut world, kind, at) {
                Ok(_) => {}
                Err(e) => eprintln!("skipped {kind:?} at {at}: {e}"),
            }
        }
    }

    // Planned layout (future work, not built yet): every run writes its
    // artifacts to its own directory keyed by seed and config hash,
    // runs/<seed>-<config hash>/run_<n>/, one run_<n> per repeat of the
    // same setup, so runs are identifiable without clearing old output. The
    // benchmark checks that the engine artifacts of a setup's runs are
    // identical (technical_document.md §9). Until then this example
    // overwrites one directory per seed.
    let out = root
        .join("runs/starter-events")
        .join(format!("seed-{}", cfg.seed.0));
    std::fs::create_dir_all(&out)?;
    let s = world.state();
    let mut log = vec![];
    // Clear pages from earlier runs: the page set changes with templates.
    for entry in std::fs::read_dir(&out)? {
        let path = entry?.path();
        if path.extension().is_some_and(|x| x == "html") {
            std::fs::remove_file(path)?;
        }
    }
    for e in &s.events {
        let pages: Vec<_> = s
            .media
            .iter()
            .filter(|m| m.event_id == e.event_id)
            .collect();
        let mut files = vec![];
        for m in &pages {
            let file = format!("{:03}-{}-{}.html", m.media_id.0, e.kind.stem(), m.outlet);
            std::fs::write(out.join(&file), &m.html)?;
            files.push(serde_json::json!({
                "file": file, "media_id": m.media_id, "channel": m.channel,
                "outlet": m.outlet, "url": m.url, "template_id": m.template_id,
                "epistemic_label": m.epistemic_label, "bias_axis": m.bias_axis,
                "subjects": m.subjects, "published_at": m.published_at,
            }));
        }
        log.push(serde_json::json!({ "event": e, "media": files }));
    }
    std::fs::write(out.join("events.json"), serde_json::to_string_pretty(&log)?)?;
    // Optionally push the pages to an exchange (FWM_EXCHANGE_INGEST_URL).
    if let Some(publish) = PublisherConfig::from_env()? {
        let as_of = s
            .media
            .iter()
            .map(|m| m.published_at)
            .max()
            .unwrap_or(s.now);
        let sent = Publisher::new(publish).publish(&world, as_of)?;
        println!("pushed {sent} documents to the exchange");
    }
    println!(
        "{} pages -> {}\nworld fingerprint {}",
        s.media.len(),
        out.display(),
        world.fingerprint_hex()?
    );
    Ok(())
}
