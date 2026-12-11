//! The observation boundary: only public-internet information leaves the
//! engine. Market numbers go out as structured data; everything else only
//! as rendered documents.

mod common;

use common::*;
use engine::clock::SimTime;
use engine::events::{EpistemicLabel, MediaChannel, MediaItem, TemplateId};
use engine::ids::{CorpId, EventId, MediaId};
use engine::public::{self, MarketSnapshot, PublishedDocument};
use engine::world::World;
use serde_json::Value;
use std::collections::BTreeSet;

/// Every key the structured market channel may carry. Anything else, such as
/// fundamentals, sentiment, alignment, sectors or estimates, is a leak.
const MARKET_KEYS: &[&str] = &[
    "as_of",
    "quotes",
    "symbol",
    "sector",
    "current_price",
    "last_close",
    "last_close_at",
    "is_tradable",
    "session_bars",
    "bar_end",
    "open",
    "high",
    "low",
    "close",
    "volume",
];
const DOCUMENT_KEYS: &[&str] = &[
    "document_id",
    "url",
    "channel",
    "published_at",
    "html",
    "html_sha256",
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

fn key_set(json: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    keys(&serde_json::from_str(json).unwrap(), &mut found);
    found
}

fn world(dir: &std::path::Path) -> World {
    World::initialize(standard_baseline(dir), &config_with_private(11, dir, 25)).unwrap()
}

const HTML: &str = "<article><h1>BBB insiders loading up?</h1><p>Sources say...</p></article>";

fn media(id: u64, at: SimTime) -> MediaItem {
    MediaItem {
        media_id: MediaId(id),
        event_id: EventId(900 + id),
        channel: MediaChannel::SocialMedia,
        template_id: TemplateId("social/insider_rumor.html".into()),
        epistemic_label: EpistemicLabel::FabricatedRumor,
        bias_axis: 0.8,
        subjects: vec![CorpId(1)],
        outlet: "forum".into(),
        url: format!("https://forum.example/t/{id}"),
        title: "BBB insiders loading up?".into(),
        html: Some(HTML.into()),
        html_sha256: engine::public::sha256_hex(HTML.as_bytes()),
        published_at: at,
    }
}

#[test]
fn market_channel_carries_only_quote_board_fields() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let json = public::to_json(&public::market_snapshot(&w, w.state().now)).unwrap();
    let extra: Vec<String> = key_set(&json)
        .into_iter()
        .filter(|k| !MARKET_KEYS.contains(&k.as_str()))
        .collect();
    assert!(extra.is_empty(), "non-market fields published: {extra:?}");
    // Each quote carries its company's sector, tied to the ticker.
    let snap = public::market_snapshot(&w, w.state().now);
    let s = w.state();
    for q in &snap.quotes {
        let t = s.market.by_symbol(&q.symbol).unwrap();
        let corp = &s.corps[t.corp_id.0 as usize];
        assert_eq!(q.sector, s.sectors[usize::from(corp.sector_id.0)].name);
    }
    // Private corporations exist in hidden state but never in market data.
    let private: Vec<_> = s.corps.iter().filter(|c| c.ticker_id.is_none()).collect();
    assert_eq!(private.len(), 25);
    assert_eq!(snap.quotes.len(), 3);
    for c in private {
        assert!(!json.contains(&c.name), "private firm {} leaked", c.name);
    }
}

#[test]
fn documents_carry_only_the_page_not_its_provenance() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(dir.path());
    let now = w.state().now;
    w.state_mut().media.push(media(1, now));
    let json = public::to_json(&public::documents(&w, now)).unwrap();
    let found = key_set(&json);
    assert!(
        found.iter().all(|k| DOCUMENT_KEYS.contains(&k.as_str())),
        "unexpected document fields: {found:?}"
    );
    assert!(!json.contains("insider_rumor"), "template id leaked");
    assert!(!json.contains("FabricatedRumor"), "epistemic label leaked");
    assert!(
        json.contains("BBB insiders loading up?"),
        "page text must be published"
    );
}

#[test]
fn nothing_is_visible_before_it_is_published() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(dir.path());
    let close = w.state().now;
    // An overnight post at 03:00 UTC, before the round-1 session.
    let overnight = SimTime::from_utc(date("2026-12-10"), 3, 0);
    w.state_mut().media.push(media(2, overnight));

    // An hour before the day-0 close only CCC (which last traded days
    // earlier) has a quote; AAA and BBB close at 16:00 ET.
    let before = public::market_snapshot(&w, close.add_minutes(-60));
    let quoted: Vec<&str> = before.quotes.iter().map(|q| q.symbol.as_str()).collect();
    assert_eq!(quoted, ["CCC"]);

    assert_eq!(public::market_snapshot(&w, close).quotes.len(), 3);
    assert!(public::documents(&w, close).is_empty());

    // The overnight post is visible after 03:00 UTC though the market is shut.
    assert!(!overnight.is_market_open());
    let docs = public::documents(&w, overnight);
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].published_at.to_string(), "2026-12-10T03:00:00Z");
}

#[test]
fn published_types_round_trip_and_reject_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(dir.path());
    let now = w.state().now;
    w.state_mut().media.push(media(3, now));

    let snap = public::market_snapshot(&w, now);
    let json = public::to_json(&snap).unwrap();
    assert_eq!(serde_json::from_str::<MarketSnapshot>(&json).unwrap(), snap);
    let mut v: Value = serde_json::from_str(&json).unwrap();
    v["quotes"][0]["market_beta"] = Value::from(1.1);
    assert!(serde_json::from_value::<MarketSnapshot>(v).is_err());

    let docs = public::documents(&w, now);
    let json = public::to_json(&docs).unwrap();
    assert_eq!(
        serde_json::from_str::<Vec<PublishedDocument>>(&json).unwrap(),
        docs
    );
    let mut v: Value = serde_json::from_str(&json).unwrap();
    v[0]["epistemic_label"] = Value::from("TruthUnbiased");
    assert!(serde_json::from_value::<Vec<PublishedDocument>>(v).is_err());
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
