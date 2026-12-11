//! Schema §5 — Events, Shocks & Tera Media Layer (`EventRecord`, `MediaItem`).
//!
//! Events are ground truth: every field of an [`EventRecord`] is internal.
//! [`EventKind`] is the catalogue of event types; [`crate::newsroom`]
//! generates them and renders their stories.
//! Publications ([`MediaItem`]) are Tera-rendered HTML pages with hidden
//! provenance (event link, template, epistemic label, bias, subjects); the
//! public sees only the page, its channel and its time, through
//! [`crate::public::PublishedDocument`].
//!
//! **Events run on the full 24-hour clock.** `occurred_at` and
//! `published_at` may fall on any hour, overnight, weekends and holidays
//! included; only their *price* effect waits for the next bar the market
//! produces.
//!
//! | schema field | here | visibility |
//! |---|---|---|
//! | `event_id` | [`EventRecord::event_id`] | internal |
//! | `event_scope` | [`EventScope`] | internal |
//! | `true_drift_impulse (J)` | [`EventRecord::true_drift_impulse`] | internal |
//! | `vol_multiplier (M)` | [`EventRecord::vol_multiplier`] | internal |
//! | `decay_half_life_hours (h)` | [`EventRecord::decay_half_life_hours`] | internal |
//! | `media_channel` | [`MediaChannel`] | public |
//! | *(added)* outlet | [`MediaItem::outlet`] | internal (the page shows its site) |
//! | `template_id` | [`TemplateId`] | internal |
//! | `epistemic_label` | [`EpistemicLabel`] | internal |
//! | `bias_axis` | [`MediaItem::bias_axis`] | internal |
//! | `headline & body` | inside [`MediaItem::html`] (rendered by [`crate::render`]); headline also in [`MediaItem::title`] | public |
//! | *(added)* rarity | [`Tier`] on [`EventRecord::tier`] | internal |
//! | `published_at` | [`MediaItem::published_at`] | public |
//!
//! Added: [`EventTarget`] (what the shock applies to), `name` (the event's
//! front-facing name for the run log), `occurred_at`, and the media item's
//! own id and subjects (internal: which corporations a page is about is for
//! the agent to read, not to be told).

use crate::clock::SimTime;
use crate::ids::{CorpId, EventId, MediaId, SectorId};
use serde::{Deserialize, Serialize};

/// What kind of shock an event is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventScope {
    MacroGlobal,
    PoliticalCampaign,
    Legislative,
    GovContract,
    Sector,
    Corporate,
}

impl EventScope {
    /// Template directory for the category (`config/templates/<set>/<channel>/<dir>/…`).
    pub fn dir(self) -> &'static str {
        match self {
            EventScope::MacroGlobal => "macro",
            EventScope::PoliticalCampaign => "political",
            EventScope::Legislative => "legislative",
            EventScope::GovContract => "gov_contract",
            EventScope::Sector => "sector",
            EventScope::Corporate => "corporate",
        }
    }
}

/// The catalogue of event types the engine can generate (see
/// [`crate::newsroom`]). Each kind belongs to one [`EventScope`], its
/// category, and its templates live under that category's directory:
/// `<channel>/<scope>/<kind>/<name>.html` (e.g.
/// `filing/corporate/earnings_report/form_10q.html`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EventKind {
    /// A public corporation's scheduled quarterly results.
    EarningsReport,
    /// Congress changes the corporate tax rate.
    CorporateTaxChange,
    /// The government contracts out work it lacks the staff for.
    ContractAward,
    /// A new public-opinion poll is released.
    PollRelease,
    /// Demand for a sector's products rises or falls.
    SectorDemandShift,
    /// A public corporation announces the date of its next quarterly
    /// report, a few weeks ahead (how a person learns earnings dates).
    EarningsNotice,
}

impl EventKind {
    /// Every kind, in discriminant order.
    pub const ALL: [EventKind; 6] = [
        EventKind::EarningsReport,
        EventKind::CorporateTaxChange,
        EventKind::ContractAward,
        EventKind::PollRelease,
        EventKind::SectorDemandShift,
        EventKind::EarningsNotice,
    ];

    /// Whether news outlets ever write about the kind. A kind without
    /// coverage publishes only its primary sources and needs no article
    /// templates.
    pub fn has_coverage(self) -> bool {
        self != EventKind::EarningsNotice
    }

    pub fn scope(self) -> EventScope {
        match self {
            EventKind::EarningsReport => EventScope::Corporate,
            EventKind::CorporateTaxChange => EventScope::Legislative,
            EventKind::ContractAward => EventScope::GovContract,
            EventKind::PollRelease => EventScope::PoliticalCampaign,
            EventKind::SectorDemandShift => EventScope::Sector,
            EventKind::EarningsNotice => EventScope::Corporate,
        }
    }

    /// Template file stem for the kind.
    pub fn stem(self) -> &'static str {
        match self {
            EventKind::EarningsReport => "earnings_report",
            EventKind::CorporateTaxChange => "corporate_tax_change",
            EventKind::ContractAward => "contract_award",
            EventKind::PollRelease => "poll_release",
            EventKind::SectorDemandShift => "sector_demand_shift",
            EventKind::EarningsNotice => "earnings_notice",
        }
    }
}

impl MediaChannel {
    /// Template directory for the channel.
    pub fn dir(self) -> &'static str {
        match self {
            MediaChannel::WireJournalism => "news",
            MediaChannel::CorporatePR => "pr",
            MediaChannel::SocialMedia => "social",
            MediaChannel::OfficialFiling => "filing",
        }
    }
}

/// How notable an event is: how much journalism it draws. Every event
/// publishes its primary sources; the tier sets how many outlets cover it
/// on top ([`Tier::outlets`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tier {
    /// Primary sources only: a small company's filing, a date notice.
    Routine,
    /// Covered by one or two outlets.
    Notable,
    /// Covered widely: a large company's results, a change in the law.
    Major,
}

impl Tier {
    /// Every tier, least notable first.
    pub const ALL: [Tier; 3] = [Tier::Routine, Tier::Notable, Tier::Major];

    /// How many outlets cover an event of this tier, inclusive.
    pub fn outlets(self) -> (usize, usize) {
        match self {
            Tier::Routine => (0, 0),
            Tier::Notable => (1, 2),
            Tier::Major => (2, 4),
        }
    }
}

/// Which prices a shock moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventTarget {
    /// Every listing, scaled by its β.
    Market,
    Sector(SectorId),
    Corp(CorpId),
}

/// A ground-truth shock (schema §5). Entirely internal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventRecord {
    pub event_id: EventId,
    pub kind: EventKind,
    /// Always `kind.scope()`; kept as its own field to mirror the schema.
    pub scope: EventScope,
    pub target: EventTarget,
    /// Front-facing name, used in the run's event log.
    pub name: String,
    /// When the event happened. Any hour of the day.
    pub occurred_at: SimTime,
    /// How notable the event is (how much coverage it drew).
    pub tier: Tier,
    /// J: initial log-return impulse; `0.0` for a fabricated rumor or an
    /// event with no direct price effect (a poll).
    pub true_drift_impulse: f64,
    /// M: initial volatility multiplier, `>= 1`.
    pub vol_multiplier: f64,
    /// h: half-life of the impact, in hours (> 0).
    pub decay_half_life_hours: f64,
}

impl EventRecord {
    /// Remaining fraction of the impact `elapsed_hours` after the event:
    /// `0.5^(t/h)`, and `0` before it happens.
    pub fn decay(&self, elapsed_hours: f64) -> f64 {
        if elapsed_hours < 0.0 || self.decay_half_life_hours <= 0.0 {
            return 0.0;
        }
        0.5f64.powf(elapsed_hours / self.decay_half_life_hours)
    }

    /// Drift impulse still active `elapsed_hours` after the event.
    pub fn drift_at(&self, elapsed_hours: f64) -> f64 {
        self.true_drift_impulse * self.decay(elapsed_hours)
    }

    /// Volatility multiplier `elapsed_hours` after the event; decays toward 1.
    pub fn vol_multiplier_at(&self, elapsed_hours: f64) -> f64 {
        1.0 + (self.vol_multiplier - 1.0) * self.decay(elapsed_hours)
    }
}

/// What kind of source a publication is. Public.
///
/// - [`OfficialFiling`](MediaChannel::OfficialFiling): a primary-source
///   document from the issuer itself (a company's quarterly report, a
///   public law, an agency's award notice, a pollster's release, a
///   statistics bureau's data release). States figures exactly.
/// - [`CorporatePR`](MediaChannel::CorporatePR): a company's own press
///   release on its investor-relations site.
/// - [`WireJournalism`](MediaChannel::WireJournalism): coverage by a news
///   outlet, published after a reporting lag, generalizing figures.
/// - [`SocialMedia`](MediaChannel::SocialMedia): posts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaChannel {
    WireJournalism,
    CorporatePR,
    SocialMedia,
    OfficialFiling,
}

/// Ground-truth epistemic tag of a publication. Internal: the scorer uses it;
/// the agent must infer it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EpistemicLabel {
    TruthUnbiased,
    TruthSlanted,
    Prediction,
    SpinOmission,
    Hype,
    FabricatedRumor,
}

/// Identifier of the `.tera` template a publication was rendered from
/// (drawn from the per-category deterministic shuffle deck). Internal.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TemplateId(pub String);

/// A publication (schema §5): a rendered page plus hidden provenance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaItem {
    /// Public id, independent of `event_id`.
    pub media_id: MediaId,
    /// The event this publication is about. Internal.
    pub event_id: EventId,
    pub channel: MediaChannel,
    /// Internal.
    pub template_id: TemplateId,
    /// Internal.
    pub epistemic_label: EpistemicLabel,
    /// Directional slant, `[-1, 1]` (partisan or corporate positivity).
    /// Internal.
    pub bias_axis: f64,
    /// Corporations the piece is about. Internal (for the evaluator).
    pub subjects: Vec<CorpId>,
    /// The site the page appears on: its template stem under `sites/`
    /// (an outlet such as `market_courier`, or an official site such as
    /// `securities_registry`). Internal; the page itself shows its site.
    pub outlet: String,
    /// The page's one URL, `https://{host}{path}`: the authoring site's
    /// host (docs/technical.md §3.4) and a path unique on it. Public.
    pub url: String,
    /// The page's headline as rendered (HTML-escaped), kept so later pages
    /// can link to it after its HTML is released. Public.
    pub title: String,
    /// The rendered HTML page, headline and body included, until the page
    /// has been released ([`crate::world::World::release_html`]); then
    /// `None`, and [`MediaItem::html_sha256`] still commits to it. Not part
    /// of the state fingerprint (the hash is). Public.
    #[serde(skip)]
    pub html: Option<String>,
    /// Lowercase hex SHA-256 of the HTML's UTF-8 bytes. Public.
    pub html_sha256: String,
    /// When the item becomes visible (includes reporting lag). Any hour.
    /// Public.
    pub published_at: SimTime,
}

impl MediaItem {
    /// The page's HTML, or `""` once released (see [`MediaItem::html`]).
    pub fn page(&self) -> &str {
        self.html.as_deref().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event() -> EventRecord {
        EventRecord {
            event_id: EventId(1),
            kind: EventKind::EarningsReport,
            scope: EventScope::Corporate,
            target: EventTarget::Corp(CorpId(0)),
            name: "test".into(),
            occurred_at: SimTime::from_utc_minutes(0),
            tier: Tier::Notable,
            true_drift_impulse: -0.08,
            vol_multiplier: 3.0,
            decay_half_life_hours: 24.0,
        }
    }

    #[test]
    fn impact_halves_each_half_life() {
        let e = event();
        assert_eq!(e.decay(-1.0), 0.0);
        assert_eq!(e.decay(0.0), 1.0);
        assert!((e.drift_at(24.0) - -0.04).abs() < 1e-15);
        assert!((e.vol_multiplier_at(48.0) - 1.5).abs() < 1e-15);
    }
}
