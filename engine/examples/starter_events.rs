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
//! - `NNN-<kind>.html`: each published page, exactly as the public sees it;
//! - `events.json`: the internal event log with each page's provenance.
//!   This is ground truth for inspection; it is never published.
//!
//! `runs/` is gitignored: output regenerates from seed + config.

use anyhow::{Context, Result};
use engine::baseline::Baseline;
use engine::config::WorldConfig;
use engine::events::EventKind;
use engine::newsroom::Newsroom;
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

    let out = root
        .join("runs/starter-events")
        .join(format!("seed-{}", cfg.seed.0));
    std::fs::create_dir_all(&out)?;
    let s = world.state();
    let mut log = vec![];
    for (m, e) in s.media.iter().zip(&s.events) {
        let file = format!("{:03}-{}.html", m.media_id.0, e.kind.stem());
        std::fs::write(out.join(&file), &m.html)?;
        log.push(serde_json::json!({ "file": file, "event": e, "media": {
            "media_id": m.media_id, "channel": m.channel, "template_id": m.template_id,
            "epistemic_label": m.epistemic_label, "bias_axis": m.bias_axis,
            "subjects": m.subjects, "published_at": m.published_at,
        }}));
    }
    std::fs::write(out.join("events.json"), serde_json::to_string_pretty(&log)?)?;
    println!(
        "{} pages -> {}\nworld fingerprint {}",
        s.media.len(),
        out.display(),
        world.fingerprint_hex()?
    );
    Ok(())
}
