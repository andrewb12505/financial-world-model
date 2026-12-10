//! Checks against the real `config/baseline/v1` baseline (≈12.5M rows). Ignored by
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
#[ignore = "needs config/baseline/v1 (~210 MB); run with --release -- --ignored"]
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
    assert_eq!(
        s.corps.len(),
        4_675 + 500,
        "baseline + config private.count"
    );
    let (public, private) = s.corps.split_at(4_675);
    assert!(
        public
            .iter()
            .all(|c| c.listing_status == ListingStatus::Public)
    );
    assert!(
        private
            .iter()
            .all(|c| c.listing_status == ListingStatus::Private
                && c.ticker_id.is_none()
                && c.last_filing.is_none())
    );
    // Every private firm sits inside its sector's public net-worth range.
    for c in private {
        let (lo, hi) = public
            .iter()
            .filter(|p| p.sector_id == c.sector_id && p.net_worth > 0.0)
            .fold((f64::INFINITY, 0.0f64), |(lo, hi), p| {
                (lo.min(p.net_worth), hi.max(p.net_worth))
            });
        assert!(c.net_worth >= lo && c.net_worth <= hi, "{}", c.name);
    }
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

    // Day-0 prices against references computed independently with pyarrow
    // from the raw files (last regular-session print per ticker): liquid
    // names, a mid-session last print (AAAP), a ticker that stopped days
    // early (SUMAU), and the stalest ticker in the dump (CRNX, 2026-08-31).
    // Stale tickers still enter round 1 at their last real price.
    let expect = [
        ("AAPL", 352.5, "2026-12-09T21:00:00Z"),
        ("MSFT", 457.85, "2026-12-09T21:00:00Z"),
        ("NVDA", 132.9056, "2026-12-09T21:00:00Z"),
        ("AAAP", 25.2601, "2026-12-09T18:00:00Z"),
        ("SUMAU", 10.25, "2026-12-04T15:00:00Z"),
        ("CRNX", 84.95, "2026-08-31T20:00:00Z"),
    ];
    let ticker = |sym: &str| {
        s.market
            .by_symbol(&engine::ids::Symbol::new(sym).unwrap())
            .unwrap_or_else(|| panic!("{sym} missing from round 1"))
    };
    for (sym, close, at) in expect {
        let t = ticker(sym);
        assert_eq!(t.last_close, close, "{sym}");
        assert_eq!(t.last_close_at.to_string(), at, "{sym}");
        assert!(t.is_tradable, "{sym}");
    }

    // Sectors group genuine peers: co-movement clustering puts recognizable
    // industry groups together (their names are random labels), and
    // cohesion clearly beats separation. A time-shuffled null control gave a
    // gap of ~0.045 versus ~0.14 here.
    let sector = |sym: &str| s.corps[ticker(sym).corp_id.0 as usize].sector_id;
    for group in [
        &[
            "NVDA", "AMD", "AVGO", "MU", "INTC", "QCOM", "AMAT", "LRCX", "KLAC", "MRVL",
        ][..],
        &[
            "VRTX", "REGN", "GILD", "AMGN", "BIIB", "ALNY", "INCY", "BMRN",
        ][..],
        &[
            "HBAN", "ZION", "CBSH", "WTFC", "UMBF", "COLB", "OZK", "FULT",
        ][..],
    ] {
        assert!(
            group.iter().all(|g| sector(g) == sector(group[0])),
            "{group:?} split"
        );
    }
    let r = a.sector_report();
    assert!(r.cohesion - r.separation > 0.1, "{r:?}");
    assert_eq!(s.sectors.len(), 12);
}
