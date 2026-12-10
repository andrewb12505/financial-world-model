//! The observation boundary: only exchange-visible data leaves the engine.

mod common;

use common::*;
use engine::clock::SimTime;
use engine::events::{EpistemicLabel, MediaChannel, MediaItem, TemplateId};
use engine::ids::{CorpId, EventId, MediaId};
use engine::public::{self, ExchangeSnapshot};
use engine::world::World;
use serde_json::Value;
use std::collections::BTreeSet;

/// Field names of hidden state that must never appear in published JSON.
const FORBIDDEN: &[&str] = &[
    "corp_id",
    "ticker_id",
    "event_id",
    "contract_id",
    "public_sentiment",
    "party_alignment",
    "operating_margin",
    "spin_propensity",
    "market_share",
    "quarterly_demand",
    "base_daily_drift",
    "base_daily_vol",
    "base_daily_volume",
    "effective_drift",
    "effective_vol",
    "market_beta",
    "calibration",
    "voter_lean",
    "voter_turnout",
    "gov_headcount",
    "gov_workload",
    "template_id",
    "epistemic_label",
    "bias_axis",
    "true_drift_impulse",
    "vol_multiplier",
    "decay_half_life_hours",
    "scope",
    "target",
    "seed",
];

fn keys(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                out.insert(k.clone());
                keys(v, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|v| keys(v, out)),
        _ => {}
    }
}

fn world(dir: &std::path::Path) -> World {
    World::initialize(standard_baseline(dir), &config(11, dir)).unwrap()
}

fn media(id: u64, at: SimTime) -> MediaItem {
    MediaItem {
        media_id: MediaId(id),
        event_id: EventId(900 + id),
        channel: MediaChannel::SocialMedia,
        template_id: TemplateId("rumor/insider_buy_03".into()),
        epistemic_label: EpistemicLabel::FabricatedRumor,
        bias_axis: 0.8,
        subjects: vec![CorpId(1)],
        headline: "BBB insiders loading up?".into(),
        body: "Sources say...".into(),
        published_at: at,
    }
}

#[test]
fn published_json_carries_no_hidden_fields() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(dir.path());
    let now = w.state().now;
    w.state_mut().media.push(media(1, now));
    let json = public::to_json(&public::snapshot(&w, now)).unwrap();
    let mut found = BTreeSet::new();
    keys(&serde_json::from_str(&json).unwrap(), &mut found);
    let leaked: Vec<_> = FORBIDDEN.iter().filter(|k| found.contains(**k)).collect();
    assert!(leaked.is_empty(), "hidden fields published: {leaked:?}");
    // Provenance values are absent too, not just their keys.
    assert!(!json.contains("rumor/insider_buy_03"));
    assert!(!json.contains("FabricatedRumor"));
    // Subjects are published by symbol.
    assert!(json.contains("\"subjects\":[\"BBB\"]"));
}

#[test]
fn estimates_not_truths_are_published() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let snap = public::snapshot(&w, w.state().now);
    for (company, corp) in snap.companies.iter().zip(&w.state().corps) {
        assert_eq!(company.party_alignment_est, corp.party_alignment_published);
    }
    let poll = w.state().politics.latest_poll.unwrap();
    assert_eq!(snap.politics.poll_lean_estimate, Some(poll.lean_estimate));
}

#[test]
fn nothing_is_visible_before_it_is_published() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(dir.path());
    let close = w.state().now;
    // An overnight post at 03:00 UTC, before the round-1 session.
    let overnight = SimTime::from_utc(date("2026-12-10"), 3, 0);
    w.state_mut().media.push(media(2, overnight));

    // Before the day-0 close: no day-0 filing, poll or reported share, and
    // no quote whose last close is the day-0 close (AAA, BBB). CCC last
    // traded days earlier, so its quote legitimately exists.
    let before = public::snapshot(&w, close.add_minutes(-60));
    let quoted: Vec<&str> = before.quotes.iter().map(|q| q.symbol.as_str()).collect();
    assert_eq!(quoted, ["CCC"]);
    assert!(before.companies.iter().all(|c| c.last_filing.is_none()));
    assert!(
        before
            .companies
            .iter()
            .all(|c| c.market_share_reported.is_none())
    );
    assert_eq!(before.politics.poll_lean_estimate, None);

    // At the close: day-0 disclosures visible, overnight post not yet.
    let at_close = public::snapshot(&w, close);
    assert_eq!(at_close.quotes.len(), 3);
    assert!(at_close.companies.iter().all(|c| c.last_filing.is_some()));
    assert!(at_close.media.is_empty());

    // After 03:00 UTC: the overnight post is visible though the market is shut.
    assert!(!overnight.is_market_open());
    let later = public::snapshot(&w, overnight);
    assert_eq!(later.media.len(), 1);
    assert_eq!(
        later.media[0].published_at.to_string(),
        "2026-12-10T03:00:00Z"
    );
}

#[test]
fn snapshot_round_trips_and_rejects_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let snap = public::snapshot(&w, w.state().now);
    let json = public::to_json(&snap).unwrap();
    let back: ExchangeSnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(back, snap);
    let mut v: Value = serde_json::from_str(&json).unwrap();
    v["politics"]["voter_lean"] = Value::from(0.1);
    assert!(serde_json::from_value::<ExchangeSnapshot>(v).is_err());
}

#[test]
fn baseline_history_is_published_unaltered_and_time_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let series = &w.baseline().series()[0];
    let cutoff = SimTime::from_et(date("2026-11-03"), 12, 0);
    let hist = public::baseline_history(series, cutoff);
    // Nov 2 full session + Nov 3 bars ending 10:00, 11:00, 12:00 ET.
    assert_eq!(hist.len(), 7 + 3);
    assert!(hist.iter().all(|b| b.bar_end <= cutoff));
    for (pubbar, bar) in hist.iter().zip(series.bars()) {
        assert_eq!(pubbar.close.to_bits(), bar.close.to_bits());
        assert_eq!(pubbar.volume.to_bits(), bar.volume.to_bits());
    }
}
