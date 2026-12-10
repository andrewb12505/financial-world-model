//! Golden determinism suite: same seed + same config + same baseline gives a
//! bit-identical world, and seeds only move the values they should.

mod common;

use common::*;
use engine::baseline::Baseline;
use engine::calibration::CalibrationQuality;
use engine::corp::ListingStatus;
use engine::world::World;
use std::sync::Arc;

#[test]
fn same_seed_same_world() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let a = World::initialize(b.clone(), &config(42, dir.path())).unwrap();
    // A separately loaded baseline, too: nothing may depend on allocation or
    // load order.
    let b2 = Arc::new(Baseline::load_dir(dir.path()).unwrap());
    let c = World::initialize(b2, &config(42, dir.path())).unwrap();
    assert_eq!(a.state(), c.state());
    assert_eq!(a.fingerprint().unwrap(), c.fingerprint().unwrap());
}

#[test]
fn different_seed_moves_only_drawn_values() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let a = World::initialize(b.clone(), &config(1, dir.path())).unwrap();
    let c = World::initialize(b, &config(2, dir.path())).unwrap();
    assert_ne!(a.fingerprint().unwrap(), c.fingerprint().unwrap());
    // Baseline-derived market state is seed-independent...
    assert_eq!(a.state().market, c.state().market);
    // ...latent draws are not.
    assert_ne!(
        a.state().corps[0].public_sentiment,
        c.state().corps[0].public_sentiment
    );
}

/// A corporation's draws come from its own addressed sub-stream: removing an
/// unrelated ticker (CCC, in its own file) leaves AAA's and BBB's traits
/// bit-identical.
#[test]
fn corporations_draw_independently() {
    let dir = tempfile::tempdir().unwrap();
    let paths = standard_fixture(dir.path());
    let full = Arc::new(Baseline::load_files(&paths).unwrap());
    let partial = Arc::new(Baseline::load_files(&paths[..1]).unwrap());
    let cfg = config(7, dir.path());
    let a = World::initialize(full, &cfg).unwrap();
    let c = World::initialize(partial, &cfg).unwrap();
    for i in 0..2 {
        let (x, y) = (&a.state().corps[i], &c.state().corps[i]);
        assert_eq!(x.public_sentiment.to_bits(), y.public_sentiment.to_bits());
        assert_eq!(x.party_alignment.to_bits(), y.party_alignment.to_bits());
        assert_eq!(x.operating_margin.to_bits(), y.operating_margin.to_bits());
        assert_eq!(x.spin_propensity.to_bits(), y.spin_propensity.to_bits());
        assert_eq!(x.next_earnings_day, y.next_earnings_day);
    }
}

#[test]
fn every_baseline_ticker_enters_round_one_listed() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let w = World::initialize(b.clone(), &config(3, dir.path())).unwrap();
    let s = w.state();
    assert_eq!(s.round, 1);
    assert_eq!(s.now.to_string(), "2026-12-09T21:00:00Z"); // 16:00 ET day-0 close
    assert_eq!(s.corps.len(), b.series().len());
    for (i, (corp, series)) in s.corps.iter().zip(b.series()).enumerate() {
        let t = &s.market.tickers[i];
        assert_eq!(corp.corp_id.0 as usize, i);
        assert_eq!(corp.ticker_id, Some(t.ticker_id));
        assert_eq!(&t.symbol, series.symbol());
        assert_eq!(corp.listing_status, ListingStatus::Public);
        assert!(t.is_tradable);
        // Day-0 price is the final real close, bit for bit.
        let last = series.last_bar().unwrap();
        assert_eq!(t.last_close.to_bits(), last.close.to_bits());
        assert_eq!(t.current_price.to_bits(), last.close.to_bits());
        assert_eq!(t.last_close_at, last.bar_end());
    }
    // Market shares sum to 1 within each sector; demand sums to the total.
    for sector in &s.sectors {
        let shares: f64 = s
            .corps
            .iter()
            .filter(|c| c.sector_id == sector.sector_id)
            .map(|c| c.market_share)
            .sum();
        assert!(
            shares == 0.0 || (shares - 1.0).abs() < 1e-12,
            "{}",
            sector.name
        );
    }
    let demand: f64 = s.sectors.iter().map(|x| x.quarterly_demand).sum();
    assert!((demand - 6.0e12).abs() < 1.0);
    // CCC is too sparse to calibrate on its own.
    assert!(matches!(
        s.market.tickers[2].calibration,
        CalibrationQuality::Fallback { .. }
    ));
    assert!(matches!(
        s.market.tickers[0].calibration,
        CalibrationQuality::Calibrated { .. }
    ));
}

/// The pinned reference fingerprint of the standard fixture at seed 42.
/// A change here means every world built from a seed has changed: update it
/// only for a deliberate, reviewed change to initialization or the RNG.
/// Sectors: the configured count, distinct seeded names, every corporation
/// in a valid sector; the names (not the clustering) change with the seed.
#[test]
fn sectors_are_assigned_and_named_from_the_seed() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let a = World::initialize(b.clone(), &config(5, dir.path())).unwrap();
    let s = a.state();
    assert_eq!(s.sectors.len(), 2);
    assert_ne!(s.sectors[0].name, s.sectors[1].name);
    assert!(
        s.corps
            .iter()
            .all(|c| usize::from(c.sector_id.0) < s.sectors.len())
    );
    // AAA and BBB cluster; CCC is too sparse and draws at random.
    assert_eq!(a.sector_report().clustered, 2);
    assert_eq!(a.sector_report().random, 1);
    let names = |w: &World| {
        w.state()
            .sectors
            .iter()
            .map(|x| x.name.clone())
            .collect::<Vec<_>>()
    };
    let other = (6..40)
        .map(|seed| World::initialize(b.clone(), &config(seed, dir.path())).unwrap())
        .any(|w| names(&w) != names(&a));
    assert!(other, "sector names never vary with the seed");
}

#[test]
fn golden_fingerprint() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let w = World::initialize(b, &config(42, dir.path())).unwrap();
    assert_eq!(w.fingerprint_hex().unwrap(), GOLDEN_SEED_42);
}

const GOLDEN_SEED_42: &str = "6e9fbbbf316538cacc38165803114f182ad76e04e48c36e9472df950d73a06a0";
