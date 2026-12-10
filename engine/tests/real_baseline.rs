//! Checks against the real `config/v1` baseline (≈12.5M rows). Ignored by
//! default because it needs the committed data and takes a while in debug
//! builds. Run with:
//!
//! ```text
//! cargo test --release --test real_baseline -- --ignored
//! ```

use engine::baseline::Baseline;
use engine::clock::{TradingCalendar, session_slot};
use engine::config::WorldConfig;
use engine::corp::ListingStatus;
use engine::world::World;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

fn load() -> (WorldConfig, Arc<Baseline>) {
    let cfg =
        WorldConfig::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../config/world.toml"))
            .unwrap();
    let b = Arc::new(Baseline::load_dir(&cfg.baseline_dir).unwrap());
    (cfg, b)
}

#[test]
#[ignore = "needs config/v1 (~210 MB); run with --release -- --ignored"]
fn real_baseline_initializes_deterministically() {
    let (cfg, b) = load();
    assert_eq!(b.rows(), 12_468_639);
    assert_eq!(b.series().len(), 4_675);
    assert!(
        b.series()
            .iter()
            .all(|s| !s.symbol().as_str().ends_with(".US"))
    );
    assert_eq!(b.last_session_date().unwrap().to_string(), "2026-12-09");

    // Every baseline session date is a calendar session (holiday rules never
    // reject a real trading day), and every regular-session bar ends on the
    // 10:00-16:00 ET grid.
    let mut sessions = BTreeSet::new();
    for s in b.series() {
        for bar in s.bars() {
            let end = bar.bar_end();
            let (h, m) = end.et_hm();
            if session_slot(h, m).is_some() {
                sessions.insert(end.et_date());
            } else {
                assert_eq!((h, m), (17, 0), "{} {}", s.symbol(), bar.source_datetime);
            }
        }
    }
    let non_sessions: Vec<_> = sessions
        .iter()
        .filter(|d| !TradingCalendar::is_session(**d))
        .collect();
    assert!(
        non_sessions.is_empty(),
        "baseline trades on calendar holidays: {non_sessions:?}"
    );

    let a = World::initialize(b.clone(), &cfg).unwrap();
    let c = World::initialize(b.clone(), &cfg).unwrap();
    assert_eq!(a.fingerprint().unwrap(), c.fingerprint().unwrap());
    let s = a.state();
    assert_eq!(s.corps.len(), 4_675);
    assert!(
        s.corps
            .iter()
            .all(|c| c.listing_status == ListingStatus::Public)
    );
    assert!(
        s.market
            .tickers
            .iter()
            .all(|t| t.is_tradable && t.last_close > 0.0)
    );
    assert!(
        s.market
            .tickers
            .iter()
            .all(|t| t.base_daily_vol.is_finite())
    );
}
