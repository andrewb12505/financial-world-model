//! Starter events and their wire stories, rendered from the repository's
//! template corpus (`config/templates`).
//!
//! The honesty checks read figures back out of the HTML with a parser that
//! is independent of the engine's formatter and compare them to hidden
//! state.

mod common;

use common::*;
use engine::clock::SimTime;
use engine::events::{EpistemicLabel, EventKind, EventTarget, MediaChannel};
use engine::newsroom::{Newsroom, NewsroomError, template_id};
use engine::public;
use engine::render::Renderer;
use engine::world::World;

fn newsroom() -> Newsroom {
    Newsroom::load(&templates_dir()).unwrap()
}

/// A world with private firms and a guaranteed staffing shortfall.
fn world(seed: u64, dir: &std::path::Path) -> World {
    let mut w =
        World::initialize(standard_baseline(dir), &config_with_private(seed, dir, 12)).unwrap();
    let gov = &mut w.state_mut().gov;
    gov.gov_workload = gov.gov_headcount + 40_000;
    w
}

fn hours_after(t: SimTime, h: i64) -> SimTime {
    t.add_minutes(60 * h)
}

/// Text after the first occurrence of `anchor`.
fn after<'a>(html: &'a str, anchor: &str) -> &'a str {
    let i = html
        .find(anchor)
        .unwrap_or_else(|| panic!("{anchor:?} not in {html}"));
    &html[i + anchor.len()..]
}

/// Parse a leading `$1.23 billion` / `$456.70 million` / `$12,345` figure.
fn parse_usd(text: &str) -> f64 {
    let text = text.strip_prefix('$').expect("dollar figure");
    let num: String = text
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    let value: f64 = num.replace(',', "").parse().unwrap();
    let rest = text[num.len()..].trim_start();
    let scale = [("trillion", 1e12), ("billion", 1e9), ("million", 1e6)]
        .iter()
        .find(|(u, _)| rest.starts_with(u))
        .map_or(1.0, |(_, s)| *s);
    value * scale
}

/// Parse a leading `21.5%` as a fraction.
fn parse_pct(text: &str) -> f64 {
    let num: String = text
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    assert!(text[num.len()..].starts_with('%'), "{text}");
    num.parse::<f64>().unwrap() / 100.0
}

/// Within display rounding: 3 significant digits for money.
fn close(shown: f64, truth: f64) -> bool {
    (shown - truth).abs() <= 0.005 * truth.abs().max(1.0)
}

#[test]
fn the_corpus_covers_every_kind() {
    let n = newsroom();
    for kind in EventKind::ALL {
        assert!(
            n.renderer()
                .has(&template_id(MediaChannel::WireJournalism, kind))
        );
    }
    assert_eq!(
        template_id(MediaChannel::WireJournalism, EventKind::EarningsReport).0,
        "wire/corporate/earnings_report.html"
    );
}

#[test]
fn a_missing_template_fails_fast() {
    let r = Renderer::from_sources([("wire/corporate/earnings_report.html", "x")]).unwrap();
    assert!(matches!(
        Newsroom::new(r),
        Err(NewsroomError::MissingTemplate(_))
    ));
}

#[test]
fn every_kind_publishes_one_honest_wire_story() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(5, dir.path());
    let n = newsroom();
    let t0 = w.state().now;
    for (i, kind) in EventKind::ALL.into_iter().enumerate() {
        n.emit(&mut w, kind, hours_after(t0, i as i64 + 1)).unwrap();
    }
    let s = w.state();
    assert_eq!(s.events.len(), 5);
    assert_eq!(s.media.len(), 5);
    for (e, m) in s.events.iter().zip(&s.media) {
        assert_eq!(m.event_id, e.event_id);
        assert_eq!(e.scope, e.kind.scope());
        assert_eq!(m.channel, MediaChannel::WireJournalism);
        assert_eq!(m.epistemic_label, EpistemicLabel::TruthUnbiased);
        assert_eq!(m.bias_axis, 0.0);
        assert_eq!(m.published_at, e.occurred_at);
        assert_eq!(m.template_id, template_id(m.channel, e.kind));
        assert!(m.html.starts_with("<!DOCTYPE html>"), "{}", m.html);
        assert!(m.html.contains("Ledgerline Wire"));
        assert!(m.html.contains(&format!("datetime=\"{}\"", m.published_at)));
        assert!(!m.html.contains("{{") && !m.html.contains("{%"));
    }
}

#[test]
fn earnings_story_matches_the_filing() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(6, dir.path());
    let n = newsroom();
    let before = w.state().clone();
    let at = hours_after(before.now, 12);
    n.emit(&mut w, EventKind::EarningsReport, at).unwrap();
    let s = w.state();
    let html = &s.media[0].html;
    let EventTarget::Corp(id) = s.events[0].target else {
        panic!("earnings targets a corporation")
    };
    let (old, new) = (&before.corps[id.0 as usize], &s.corps[id.0 as usize]);
    // The subject is the listed firm reporting soonest.
    let soonest = before
        .corps
        .iter()
        .filter_map(|c| c.next_earnings_day)
        .min()
        .unwrap();
    assert_eq!(old.next_earnings_day, Some(soonest));
    assert_eq!(new.next_earnings_day.unwrap().0, soonest.0 + 63);

    let (prior, filing) = (
        old.last_filing.as_ref().unwrap(),
        new.last_filing.as_ref().unwrap(),
    );
    assert_eq!(filing.period, prior.period.next());
    assert_eq!(filing.filed_at, at);
    assert_eq!(new.cash_reserve, filing.cash_reserve);
    assert!(html.contains(&new.name));
    let sym = &s.market.get(new.ticker_id.unwrap()).unwrap().symbol;
    assert!(html.contains(&format!("(Nasdaq: {sym})")));

    let rev = parse_usd(after(html, "reported revenue of "));
    assert!(close(rev, filing.quarterly_revenue), "{rev} vs {filing:?}");
    let prior_rev = parse_usd(after(after(html, "reported revenue of "), " from "));
    assert!(close(prior_rev, prior.quarterly_revenue));
    let shown_ni = if filing.net_income < 0.0 {
        parse_usd(after(html, "net loss of "))
    } else {
        parse_usd(after(html, "Net income was "))
    };
    assert!(close(shown_ni, filing.net_income.abs()));
    let cash = parse_usd(after(html, "Cash and equivalents were "));
    assert!(close(cash, filing.cash_reserve));
    // Direction and size of the revenue change.
    let growth = filing.quarterly_revenue / prior.quarterly_revenue - 1.0;
    let word = if growth > 0.0 { "up " } else { "down " };
    let pct = parse_pct(after(html, word));
    assert!(
        (pct - growth.abs()).abs() <= 0.0005 + 1e-12,
        "{pct} {growth}"
    );
}

#[test]
fn tax_story_matches_the_new_rate() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(7, dir.path());
    let n = newsroom();
    let old = w.state().gov.corp_tax_rate;
    let now = w.state().now;
    n.emit(&mut w, EventKind::CorporateTaxChange, now).unwrap();
    let s = w.state();
    let new = s.gov.corp_tax_rate;
    assert_ne!(old, new);
    assert!((0.10..=0.40).contains(&new));
    let html = &s.media[0].html;
    let body = after(html, "corporate income tax rate from ");
    assert!((parse_pct(body) - old).abs() < 0.0005);
    assert!((parse_pct(after(body, " to ")) - new).abs() < 0.0005);
    assert!(html.contains(if new > old { "raise" } else { "lower" }));
    let seats = s.politics.congress;
    let (hi, lo) = (
        seats.party_a.max(seats.party_b),
        seats.party_a.min(seats.party_b),
    );
    assert!(html.contains(&format!("voted {hi} to {lo}")));
    // A tax rise is bad news for the whole market, a cut good news.
    let e = &s.events[0];
    assert_eq!(e.target, EventTarget::Market);
    assert!((e.true_drift_impulse < 0.0) == (new > old));
}

#[test]
fn contract_story_matches_the_contract() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(8, dir.path());
    let n = newsroom();
    let mut seen_private = false;
    let mut seen_public = false;
    for i in 0..40 {
        let at = hours_after(w.state().now, i);
        n.emit(&mut w, EventKind::ContractAward, at).unwrap();
        let s = w.state();
        let c = s.gov.active_contracts.last().unwrap();
        let corp = &s.corps[c.corp_id.0 as usize];
        let html = &s.media.last().unwrap().html;
        assert_eq!(s.gov.active_contracts.len(), i as usize + 1);
        assert_eq!(c.contract_id.0, i as u64);
        assert_eq!(c.awarded_at, at);
        assert!(html.contains(&corp.name));
        let years = c.duration_days / 365;
        assert!(html.contains(&format!("{years}-year contract")));
        assert!(close(
            parse_usd(after(html, "contract valued at ")),
            c.dollar_value
        ));
        match corp.ticker_id {
            Some(t) => {
                seen_public = true;
                let sym = &s.market.get(t).unwrap().symbol;
                assert!(html.contains(&format!("(Nasdaq: {sym})")));
            }
            None => {
                seen_private = true;
                assert!(html.contains("a privately held company"));
            }
        }
    }
    // Private firms win contracts too: one way their existence surfaces.
    assert!(seen_public && seen_private);
}

#[test]
fn contracts_need_a_staffing_shortfall() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(8, dir.path());
    let gov = &mut w.state_mut().gov;
    gov.gov_workload = gov.gov_headcount;
    let before = w.fingerprint().unwrap();
    let now = w.state().now;
    let r = newsroom().emit(&mut w, EventKind::ContractAward, now);
    assert!(matches!(r, Err(NewsroomError::NotApplicable(_))));
    assert_eq!(w.fingerprint().unwrap(), before);
}

#[test]
fn poll_story_matches_the_poll() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(9, dir.path());
    let n = newsroom();
    for i in 0..20 {
        let now = w.state().now;
        n.emit(&mut w, EventKind::PollRelease, hours_after(now, i))
            .unwrap();
        let s = w.state();
        let p = s.politics.latest_poll.unwrap();
        let html = &s.media.last().unwrap().html;
        let a = parse_pct(after(html, "support for Party A at "));
        let b = parse_pct(after(html, "for Party B at "));
        assert!((a + b - 1.0).abs() < 1e-9, "shares sum to 100%");
        // lean = B − A, within the rounding of two shares.
        assert!((b - a - p.lean_estimate).abs() <= 0.001 + 1e-9);
        let moe = after(html, "margin of error is plus or minus ");
        let moe: f64 = moe[..moe.find(' ').unwrap()].parse().unwrap();
        assert!((moe / 100.0 - p.margin_of_error / 2.0).abs() <= 0.0005);
        // Reported sampling error is the poll's actual sampling error.
        assert!((0.0219..=0.0347).contains(&(p.margin_of_error / 2.0)));
        assert_eq!(p.published_at, s.media.last().unwrap().published_at);
    }
}

#[test]
fn sector_story_matches_demand_and_moves_every_member() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(10, dir.path());
    let n = newsroom();
    let before = w.state().clone();
    let now = w.state().now;
    n.emit(&mut w, EventKind::SectorDemandShift, now).unwrap();
    let s = w.state();
    let EventTarget::Sector(id) = s.events[0].target else {
        panic!("sector target")
    };
    let j = usize::from(id.0);
    let (old, new) = (
        before.sectors[j].quarterly_demand,
        s.sectors[j].quarterly_demand,
    );
    let html = &s.media[0].html;
    assert!(html.contains(&s.sectors[j].name));
    if html.contains("was unchanged at") {
        assert!((new / old - 1.0).abs() < 0.0005);
    } else {
        assert!(close(parse_usd(after(html, "to an estimated ")), new));
        let word = if new > old { "rose " } else { "fell " };
        assert!((parse_pct(after(html, word)) - (new / old - 1.0).abs()).abs() <= 0.0005 + 1e-12);
    }
    // Public and private members' revenue follows demand; shares are kept.
    let mut sum = 0.0;
    for (a, b) in before.corps.iter().zip(&s.corps) {
        assert_eq!(a.market_share, b.market_share);
        if b.sector_id == id {
            assert!((b.quarterly_revenue - new * b.market_share).abs() <= 1e-6 * new);
            sum += b.quarterly_revenue;
        } else {
            assert_eq!(a.quarterly_revenue, b.quarterly_revenue);
        }
    }
    assert!((sum - new).abs() <= 1e-6 * new);
    // Named companies are listed members of the sector.
    for c in &s.media[0].subjects {
        let corp = &s.corps[c.0 as usize];
        assert_eq!(corp.sector_id, id);
        let sym = &s.market.get(corp.ticker_id.unwrap()).unwrap().symbol;
        assert!(html.contains(&corp.name) && html.contains(sym.as_str()));
    }
}

/// Loaded words a neutral wire story must not use.
const LOADED: &[&str] = &[
    "soar",
    "plunge",
    "plummet",
    "surge",
    "skyrocket",
    "crash",
    "slump",
    "tumble",
    "rocket",
    "stunning",
    "shocking",
    "disappointing",
    "impressive",
    "dismal",
    "strong",
    "weak",
    "boost",
    "blow",
    "expected",
    "analyst",
    "likely to",
    "could ",
    "should ",
    "will ",
];

/// Hidden quantities no story may mention.
const HIDDEN: &[&str] = &[
    "alignment",
    "sentiment",
    "net worth",
    "market share",
    "margin of profit",
    "operating margin",
    "spin",
    "headcount",
    "corp_id",
];

#[test]
fn stories_are_neutral_and_leak_no_hidden_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(11, dir.path());
    let n = newsroom();
    for round in 0..8 {
        for (i, kind) in EventKind::ALL.into_iter().enumerate() {
            let at = hours_after(w.state().now, round * 5 + i as i64);
            n.emit(&mut w, kind, at).unwrap();
        }
    }
    let s = w.state();
    assert_eq!(s.media.len(), 40);
    for m in &s.media {
        let text = m.html.to_lowercase();
        for word in LOADED.iter().chain(HIDDEN) {
            assert!(!text.contains(word), "{word:?} in {}", m.html);
        }
        for c in &s.corps {
            assert!(!m.html.contains(&format!("{}", c.party_alignment)));
        }
    }
}

#[test]
fn stories_appear_publicly_only_once_published() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(12, dir.path());
    let n = newsroom();
    // Overnight: 03:00 UTC, market closed. Events run on the 24-hour clock.
    let t0 = w.state().now;
    let at = hours_after(t0, 6);
    assert!(!at.is_market_open());
    n.emit(&mut w, EventKind::PollRelease, at).unwrap();
    assert!(public::documents(&w, hours_after(at, -1)).is_empty());
    let docs = public::documents(&w, at);
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].html, w.state().media[0].html);
    assert_eq!(docs[0].published_at, at);
    let json = public::to_json(&docs).unwrap();
    for internal in ["event_id", "template_id", "epistemic", "bias", "subjects"] {
        assert!(!json.contains(internal), "{internal} leaked");
    }
}

#[test]
fn backdated_events_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(13, dir.path());
    let before = w.fingerprint().unwrap();
    let at = hours_after(w.state().now, -1);
    let r = newsroom().emit(&mut w, EventKind::PollRelease, at);
    assert!(matches!(r, Err(NewsroomError::Backdated { .. })));
    assert_eq!(w.fingerprint().unwrap(), before);
}

#[test]
fn a_render_failure_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(14, dir.path());
    let mut sources: Vec<(String, String)> = EventKind::ALL
        .iter()
        .map(|k| (template_id(MediaChannel::WireJournalism, *k).0, "ok".into()))
        .collect();
    sources[0].1 = "{{ story.no_such_field }}".into();
    let r = Renderer::from_sources(sources.iter().map(|(n, s)| (n.as_str(), s.as_str()))).unwrap();
    let n = Newsroom::new(r).unwrap();
    let before = w.fingerprint().unwrap();
    let now = w.state().now;
    let r = n.emit(&mut w, EventKind::EarningsReport, now);
    assert!(matches!(r, Err(NewsroomError::Render(_))), "{r:?}");
    assert_eq!(w.fingerprint().unwrap(), before);
}
