//! The newsroom: starter events and the wire stories that report them.
//!
//! [`Newsroom::emit`] generates one event of an [`EventKind`] at a given
//! time. It picks the subject and draws the event's numbers from hidden
//! state, renders the kind's wire story, and only then applies the event to
//! the world, so a template error leaves the world untouched. The rendered
//! page becomes a [`MediaItem`]; the public sees it through
//! [`crate::public::documents`] once `published_at` has passed.
//!
//! # Honest, unbiased coverage
//!
//! Starter stories are wire journalism labelled
//! [`EpistemicLabel::TruthUnbiased`] with `bias_axis = 0`:
//!
//! - Every figure printed is the figure in hidden state after the event,
//!   rounded only for display (see [`mod@format`]). Tests read the numbers back
//!   out of the HTML and compare them to state.
//! - Templates state facts with neutral verbs ("rose", "fell") and carry no
//!   forecasts or adjectives of judgement.
//! - A story's context holds only what its source would publicly state.
//!   Alignment, sentiment, margins, net worth and market share are never
//!   passed to a template.
//!
//! # Templates
//!
//! One template per kind at [`template_id`]: `<channel>/<scope>/<kind>.html`,
//! e.g. `wire/corporate/earnings_report.html`, extending
//! `layout/wire.html`. Each receives `published` (the dateline) and `story`
//! (the kind's facts struct below). [`Newsroom::new`] fails fast if a kind
//! has no template.
//!
//! # Determinism
//!
//! Event `n` draws only from stream `(Events, n)`, so its numbers depend on
//! the seed, the world state and its id, never on how many draws earlier
//! events made.
//!
//! # Starter events
//!
//! | kind | category | subject | state change | price impulse `J` |
//! |---|---|---|---|---|
//! | earnings report | corporate | listed firm with the earliest scheduled report | new filing; cash += net income; next report +63 sessions | `0.5 × ln(revenue / prior revenue)`, ±15% cap |
//! | corporate tax change | legislative | market | tax rate ±0.5–3 points, held in [10%, 40%] | `−0.6 × Δrate` |
//! | contract award | gov contract | firm weighted by size, tilted toward the executive's party | new contract for 5–25% of the staffing shortfall | `0.5 × value / net worth`, 10% cap |
//! | poll release | political | electorate | latest poll (sampling error from its sample size) | none |
//! | sector demand shift | sector | random sector | demand × (1 + δ), δ ~ N(0, 4%) capped ±15%; members' revenue follows | `0.8 × ln(1 + δ)` |

use crate::clock::{SimTime, TradingDay};
use crate::corp::{CorpState, Filing, ListingStatus, net_income};
use crate::events::{
    EpistemicLabel, EventKind, EventRecord, EventTarget, MediaChannel, MediaItem, TemplateId,
};
use crate::ids::{ContractId, CorpId, EventId, MediaId, SectorId};
use crate::politics::{Contract, Party, Poll};
use crate::render::{RenderError, Renderer};
use crate::rng::{SimRng, StreamDomain};
use crate::world::{World, WorldState};
use rand::RngExt;
use rand_distr::{Distribution, StandardNormal};
use serde::Serialize;
use std::path::Path;

/// The channel every starter story is published on.
pub const STARTER_CHANNEL: MediaChannel = MediaChannel::WireJournalism;

/// Trading sessions between a company's quarterly reports.
pub const QUARTER_SESSIONS: u64 = 63;
/// Log-normal noise of reported revenue around the run-rate.
const EARNINGS_REVENUE_NOISE_SD: f64 = 0.05;
const EARNINGS_SENSITIVITY: f64 = 0.5;
const EARNINGS_IMPULSE_CAP: f64 = 0.15;
const TAX_STEP: f64 = 0.005;
const TAX_MAX_STEPS: u8 = 6;
const TAX_MIN: f64 = 0.10;
const TAX_MAX: f64 = 0.40;
const TAX_SENSITIVITY: f64 = 0.6;
/// Contractor cost of one position for one year (USD).
const COST_PER_POSITION_YEAR: f64 = 150_000.0;
/// How much party alignment tilts the award odds: weight × (1 ± tilt).
const CONTRACT_ALIGNMENT_TILT: f64 = 0.5;
const CONTRACT_SENSITIVITY: f64 = 0.5;
const CONTRACT_IMPULSE_CAP: f64 = 0.10;
const POLL_SAMPLE_MIN: u32 = 800;
const POLL_SAMPLE_MAX: u32 = 2_000;
/// z for a 95% margin of error.
const POLL_Z: f64 = 1.96;
const SECTOR_SHIFT_SD: f64 = 0.04;
const SECTOR_SHIFT_MAX: f64 = 0.15;
const SECTOR_SENSITIVITY: f64 = 0.8;
/// Listed companies a sector story names.
const SECTOR_MENTIONS: usize = 4;

/// The template a kind's story is rendered from on `channel`.
pub fn template_id(channel: MediaChannel, kind: EventKind) -> TemplateId {
    TemplateId(format!(
        "{}/{}/{}.html",
        channel.dir(),
        kind.scope().dir(),
        kind.stem()
    ))
}

#[derive(Debug, thiserror::Error)]
pub enum NewsroomError {
    #[error(transparent)]
    Render(#[from] RenderError),
    #[error("template {0} is missing from the corpus")]
    MissingTemplate(String),
    #[error("event at {at} precedes the world clock ({now})")]
    Backdated { at: SimTime, now: SimTime },
    #[error("no {0:?} event is possible in the current state")]
    NotApplicable(EventKind),
    #[error("event id {0} is beyond the event RNG stream space")]
    IdSpace(u64),
}

/// The template corpus, checked to cover every [`EventKind`].
#[derive(Debug)]
pub struct Newsroom {
    renderer: Renderer,
}

impl Newsroom {
    /// Load templates from `dir` (normally `WorldConfig::templates_dir`).
    pub fn load(dir: &Path) -> Result<Self, NewsroomError> {
        Self::new(Renderer::load_dir(dir)?)
    }

    /// Wrap a renderer, failing if any kind lacks its starter template.
    pub fn new(renderer: Renderer) -> Result<Self, NewsroomError> {
        for kind in EventKind::ALL {
            let id = template_id(STARTER_CHANNEL, kind);
            if !renderer.has(&id) {
                return Err(NewsroomError::MissingTemplate(id.0));
            }
        }
        Ok(Self { renderer })
    }

    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// Generate one `kind` event at `at`, publish its wire story at the same
    /// time, and apply it to the world. Returns the new event's id.
    pub fn emit(
        &self,
        world: &mut World,
        kind: EventKind,
        at: SimTime,
    ) -> Result<EventId, NewsroomError> {
        let now = world.state().now;
        if at < now {
            return Err(NewsroomError::Backdated { at, now });
        }
        let event_id = EventId(world.state().next_event_id);
        let entity = u32::try_from(event_id.0).map_err(|_| NewsroomError::IdSpace(event_id.0))?;
        let mut rng = world.seeds().stream(StreamDomain::Events, entity);
        let w: &World = world;
        let rng = &mut rng;
        let (plan, html) = match kind {
            EventKind::EarningsReport => self.draft(kind, at, earnings_report(w, rng, at))?,
            EventKind::CorporateTaxChange => self.draft(kind, at, tax_change(w, rng))?,
            EventKind::ContractAward => self.draft(kind, at, contract_award(w, rng, at))?,
            EventKind::PollRelease => self.draft(kind, at, poll_release(w, rng, at))?,
            EventKind::SectorDemandShift => self.draft(kind, at, sector_demand_shift(w, rng))?,
        };

        // Nothing has changed until here.
        let state = world.state_mut();
        plan.effect.apply(state);
        state.events.push(EventRecord {
            event_id,
            kind,
            scope: kind.scope(),
            target: plan.target,
            name: plan.name,
            occurred_at: at,
            true_drift_impulse: plan.impulse,
            vol_multiplier: plan.vol_multiplier,
            decay_half_life_hours: plan.half_life_hours,
        });
        state.media.push(MediaItem {
            media_id: MediaId(state.next_media_id),
            event_id,
            channel: STARTER_CHANNEL,
            template_id: template_id(STARTER_CHANNEL, kind),
            epistemic_label: EpistemicLabel::TruthUnbiased,
            bias_axis: 0.0,
            subjects: plan.subjects,
            html,
            published_at: at,
        });
        state.next_event_id += 1;
        state.next_media_id += 1;
        Ok(event_id)
    }

    /// Render a drafted story; the plan is returned for applying.
    fn draft<F: Serialize>(
        &self,
        kind: EventKind,
        at: SimTime,
        story: Option<Story<F>>,
    ) -> Result<(Plan, String), NewsroomError> {
        let story = story.ok_or(NewsroomError::NotApplicable(kind))?;
        let page = Page {
            published: format::dateline(at),
            story: &story.facts,
        };
        let html = self
            .renderer
            .render(&template_id(STARTER_CHANNEL, kind), &page)?;
        Ok((story.plan, html))
    }
}

/// The context every template receives.
#[derive(Serialize)]
struct Page<'a, F> {
    published: format::Dateline,
    story: &'a F,
}

/// A drafted event: what it does, and the facts its story reports.
struct Story<F> {
    plan: Plan,
    facts: F,
}

/// Everything an event does, computed before anything is applied.
struct Plan {
    target: EventTarget,
    name: String,
    impulse: f64,
    vol_multiplier: f64,
    half_life_hours: f64,
    subjects: Vec<CorpId>,
    effect: Effect,
}

/// The hidden-state change an event makes.
enum Effect {
    Earnings {
        corp: CorpId,
        filing: Filing,
        next_earnings_day: TradingDay,
    },
    TaxRate(f64),
    Contract(Contract),
    Poll(Poll),
    SectorDemand {
        sector: SectorId,
        demand: f64,
    },
}

impl Effect {
    fn apply(self, s: &mut WorldState) {
        match self {
            Effect::Earnings {
                corp,
                filing,
                next_earnings_day,
            } => {
                if let Some(c) = s.corps.get_mut(corp.0 as usize) {
                    c.cash_reserve = filing.cash_reserve;
                    c.last_filing = Some(filing);
                    c.next_earnings_day = Some(next_earnings_day);
                }
            }
            Effect::TaxRate(rate) => s.gov.corp_tax_rate = rate,
            Effect::Contract(contract) => {
                s.gov.active_contracts.push(contract);
                s.next_contract_id += 1;
            }
            Effect::Poll(poll) => s.politics.latest_poll = Some(poll),
            Effect::SectorDemand { sector, demand } => {
                if let Some(sec) = s.sectors.get_mut(usize::from(sector.0)) {
                    sec.quarterly_demand = demand;
                }
                for c in s.corps.iter_mut().filter(|c| c.sector_id == sector) {
                    c.quarterly_revenue = demand * c.market_share;
                }
            }
        }
    }
}

fn gauss(rng: &mut SimRng, sd: f64) -> f64 {
    let z: f64 = StandardNormal.sample(rng);
    z * sd
}

fn sector_name(s: &WorldState, sector: SectorId) -> Option<String> {
    s.sectors
        .get(usize::from(sector.0))
        .map(|sec| sec.name.clone())
}

fn symbol_of(s: &WorldState, corp: &CorpState) -> Option<String> {
    corp.ticker_id
        .and_then(|t| s.market.get(t))
        .map(|t| t.symbol.to_string())
}

// --- earnings report -------------------------------------------------------

/// Facts of an earnings story, as the company's report states them.
#[derive(Serialize)]
pub struct EarningsFacts {
    pub company: String,
    pub symbol: String,
    pub sector: String,
    pub quarter: u8,
    pub year: i32,
    pub revenue: String,
    pub prior_revenue: String,
    pub revenue_change: format::Change,
    /// Absolute value; see `net_loss`.
    pub net_income: String,
    pub net_loss: bool,
    pub cash: String,
    pub prior_cash: String,
}

fn earnings_report(world: &World, rng: &mut SimRng, at: SimTime) -> Option<Story<EarningsFacts>> {
    let s = world.state();
    let (due, corp) = s
        .corps
        .iter()
        .filter(|c| c.listing_status == ListingStatus::Public)
        .filter_map(|c| Some((c.next_earnings_day?, c)))
        .min_by_key(|(day, c)| (*day, c.corp_id))?;
    let prior = corp.last_filing.as_ref()?;
    let symbol = symbol_of(s, corp)?;
    let sector = sector_name(s, corp.sector_id)?;

    let revenue = corp.quarterly_revenue * gauss(rng, EARNINGS_REVENUE_NOISE_SD).exp();
    let income = net_income(revenue, corp.operating_margin, s.gov.corp_tax_rate);
    let cash = (corp.cash_reserve + income).max(0.0);
    let growth = if prior.quarterly_revenue > 0.0 {
        revenue / prior.quarterly_revenue
    } else {
        1.0
    };
    let period = prior.period.next();
    let filing = Filing {
        period,
        filed_at: at,
        quarterly_revenue: revenue,
        net_income: income,
        cash_reserve: cash,
    };
    let facts = EarningsFacts {
        company: corp.name.clone(),
        symbol: symbol.clone(),
        sector,
        quarter: period.quarter,
        year: period.year,
        revenue: format::usd(revenue),
        prior_revenue: format::usd(prior.quarterly_revenue),
        revenue_change: format::change(growth - 1.0),
        net_income: format::usd(income.abs()),
        net_loss: income < 0.0,
        cash: format::usd(cash),
        prior_cash: format::usd(prior.cash_reserve),
    };
    Some(Story {
        plan: Plan {
            target: EventTarget::Corp(corp.corp_id),
            name: format!(
                "earnings_report {symbol} {}Q{}",
                period.year, period.quarter
            ),
            impulse: (EARNINGS_SENSITIVITY * growth.ln())
                .clamp(-EARNINGS_IMPULSE_CAP, EARNINGS_IMPULSE_CAP),
            vol_multiplier: 1.5,
            half_life_hours: 48.0,
            subjects: vec![corp.corp_id],
            effect: Effect::Earnings {
                corp: corp.corp_id,
                filing,
                next_earnings_day: TradingDay(due.0 + QUARTER_SESSIONS),
            },
        },
        facts,
    })
}

// --- corporate tax change --------------------------------------------------

/// Facts of a tax-change story.
#[derive(Serialize)]
pub struct TaxFacts {
    pub old_rate: String,
    pub new_rate: String,
    /// `"up"` or `"down"`.
    pub direction: &'static str,
    /// Size of the change in percentage points, e.g. `"1.5"`.
    pub change_points: String,
    pub votes_for: u16,
    pub votes_against: u16,
    pub majority: &'static str,
}

fn tax_change(world: &World, rng: &mut SimRng) -> Option<Story<TaxFacts>> {
    let s = world.state();
    let old = s.gov.corp_tax_rate;
    let step = f64::from(rng.random_range(1..=TAX_MAX_STEPS)) * TAX_STEP;
    let up = rng.random_bool(0.5);
    let to = |delta: f64| (((old + delta) * 1e4).round() / 1e4).clamp(TAX_MIN, TAX_MAX);
    let mut new = to(if up { step } else { -step });
    if (new - old).abs() < 1e-9 {
        // Pinned at a bound: the bill goes the other way.
        new = to(if up { -step } else { step });
    }
    let seats = s.politics.congress;
    let majority = seats.majority()?; // a tied chamber passes nothing
    let (votes_for, votes_against) = match majority {
        Party::PartyA => (seats.party_a, seats.party_b),
        Party::PartyB => (seats.party_b, seats.party_a),
    };
    let facts = TaxFacts {
        old_rate: format::percent(old),
        new_rate: format::percent(new),
        direction: if new > old { "up" } else { "down" },
        change_points: format::points(new - old),
        votes_for,
        votes_against,
        majority: majority.name(),
    };
    Some(Story {
        plan: Plan {
            target: EventTarget::Market,
            name: format!("corporate_tax_change {old:.4} -> {new:.4}"),
            impulse: -TAX_SENSITIVITY * (new - old),
            vol_multiplier: 1.2,
            half_life_hours: 72.0,
            subjects: vec![],
            effect: Effect::TaxRate(new),
        },
        facts,
    })
}

// --- contract award --------------------------------------------------------

/// Facts of a contract-award story.
#[derive(Serialize)]
pub struct ContractFacts {
    pub company: String,
    /// `None` for a privately held company.
    pub symbol: Option<String>,
    pub sector: String,
    pub value: String,
    pub years: u32,
    pub positions: String,
}

fn contract_award(world: &World, rng: &mut SimRng, at: SimTime) -> Option<Story<ContractFacts>> {
    let s = world.state();
    let short = s.gov.gov_workload.saturating_sub(s.gov.gov_headcount);
    if short == 0 {
        return None;
    }
    let exec = match s.politics.executive_party {
        Party::PartyA => -1.0,
        Party::PartyB => 1.0,
    };
    let weights: Vec<f64> = s
        .corps
        .iter()
        .map(|c| {
            if c.listing_status == ListingStatus::Delisted || c.net_worth <= 0.0 {
                0.0
            } else {
                c.net_worth * (1.0 + CONTRACT_ALIGNMENT_TILT * c.party_alignment * exec)
            }
        })
        .collect();
    if !weights.iter().any(|w| *w > 0.0) {
        return None;
    }
    let corp = &s.corps[crate::private::weighted_index(rng, &weights)];
    let share = rng.random_range(0.05..0.25);
    let positions = ((f64::from(short) * share).round() as u32).clamp(1, short);
    let years: u32 = rng.random_range(1..=3);
    let value = f64::from(positions) * COST_PER_POSITION_YEAR * f64::from(years);
    let symbol = symbol_of(s, corp);
    let facts = ContractFacts {
        company: corp.name.clone(),
        symbol: symbol.clone(),
        sector: sector_name(s, corp.sector_id)?,
        value: format::usd(value),
        years,
        positions: format::count(u64::from(positions)),
    };
    Some(Story {
        plan: Plan {
            target: EventTarget::Corp(corp.corp_id),
            name: format!(
                "contract_award {} {value:.0}",
                symbol.as_deref().unwrap_or(&corp.name)
            ),
            impulse: (CONTRACT_SENSITIVITY * value / corp.net_worth).min(CONTRACT_IMPULSE_CAP),
            vol_multiplier: 1.2,
            half_life_hours: 48.0,
            subjects: vec![corp.corp_id],
            effect: Effect::Contract(Contract {
                contract_id: ContractId(s.next_contract_id),
                corp_id: corp.corp_id,
                sector_id: corp.sector_id,
                dollar_value: value,
                duration_days: 365 * years,
                awarded_at: at,
            }),
        },
        facts,
    })
}

// --- poll release ----------------------------------------------------------

/// Facts of a poll story.
#[derive(Serialize)]
pub struct PollFacts {
    pub sample_size: String,
    pub party_a: String,
    pub party_b: String,
    /// `None` when the rounded shares are tied.
    pub leader: Option<&'static str>,
    /// Lead in percentage points, from the rounded shares.
    pub lead_points: String,
    /// 95% margin of error on each party's share, in points.
    pub margin_of_error: String,
    /// Whether the lead is within the margin of error of the difference.
    pub lead_within_margin: bool,
    pub turnout: String,
}

fn poll_release(world: &World, rng: &mut SimRng, at: SimTime) -> Option<Story<PollFacts>> {
    let s = world.state();
    let n = rng.random_range(POLL_SAMPLE_MIN..=POLL_SAMPLE_MAX);
    // Lean = share B − share A, so its sampling error is 2·√(p(1−p)/n) ≈ 1/√n.
    let se = 1.0 / f64::from(n).sqrt();
    let lean = (s.politics.voter_lean + gauss(rng, se)).clamp(-1.0, 1.0);
    let turnout = (s.politics.voter_turnout + gauss(rng, world.config().politics.poll_noise_sd))
        .clamp(0.0, 1.0);
    let moe = POLL_Z * se;
    // Shares in tenths of a point, summing to exactly 100.0.
    let b = ((1.0 + lean) / 2.0 * 1000.0).round() as i64;
    let a = 1000 - b;
    let lead = (b - a).abs();
    let facts = PollFacts {
        sample_size: format::count(u64::from(n)),
        party_a: format!("{}%", format::tenths(a)),
        party_b: format!("{}%", format::tenths(b)),
        leader: match b.cmp(&a) {
            std::cmp::Ordering::Greater => Some(Party::PartyB.name()),
            std::cmp::Ordering::Less => Some(Party::PartyA.name()),
            std::cmp::Ordering::Equal => None,
        },
        lead_points: format::tenths(lead),
        margin_of_error: format::points(moe / 2.0),
        lead_within_margin: lean.abs() <= moe,
        turnout: format::percent(turnout),
    };
    Some(Story {
        plan: Plan {
            target: EventTarget::Market,
            name: format!("poll_release n={n} lean={lean:+.4}"),
            impulse: 0.0,
            vol_multiplier: 1.0,
            half_life_hours: 24.0,
            subjects: vec![],
            effect: Effect::Poll(Poll {
                lean_estimate: lean,
                turnout_estimate: turnout,
                margin_of_error: moe,
                published_at: at,
            }),
        },
        facts,
    })
}

// --- sector demand shift ---------------------------------------------------

/// A listed company named in a story.
#[derive(Serialize)]
pub struct CompanyRef {
    pub name: String,
    pub symbol: String,
}

/// Facts of a sector-demand story.
#[derive(Serialize)]
pub struct SectorFacts {
    pub sector: String,
    pub change: format::Change,
    pub demand: String,
    pub prior_demand: String,
    /// A few listed members, sorted by symbol.
    pub companies: Vec<CompanyRef>,
}

fn sector_demand_shift(world: &World, rng: &mut SimRng) -> Option<Story<SectorFacts>> {
    let s = world.state();
    if s.sectors.is_empty() {
        return None;
    }
    let sector = &s.sectors[rng.random_range(0..s.sectors.len())];
    let delta = gauss(rng, SECTOR_SHIFT_SD).clamp(-SECTOR_SHIFT_MAX, SECTOR_SHIFT_MAX);
    let demand = sector.quarterly_demand * (1.0 + delta);

    let listed: Vec<(&CorpState, String)> = s
        .corps
        .iter()
        .filter(|c| c.sector_id == sector.sector_id && c.listing_status == ListingStatus::Public)
        .filter_map(|c| Some((c, symbol_of(s, c)?)))
        .collect();
    // Partial Fisher–Yates: a uniform sample without replacement.
    let mut order: Vec<usize> = (0..listed.len()).collect();
    let k = SECTOR_MENTIONS.min(order.len());
    for i in 0..k {
        let j = rng.random_range(i..order.len());
        order.swap(i, j);
    }
    let mut named: Vec<&(&CorpState, String)> = order[..k].iter().map(|&i| &listed[i]).collect();
    named.sort_by(|x, y| x.1.cmp(&y.1));

    let facts = SectorFacts {
        sector: sector.name.clone(),
        change: format::change(delta),
        demand: format::usd(demand),
        prior_demand: format::usd(sector.quarterly_demand),
        companies: named
            .iter()
            .map(|(c, sym)| CompanyRef {
                name: c.name.clone(),
                symbol: sym.clone(),
            })
            .collect(),
    };
    Some(Story {
        plan: Plan {
            target: EventTarget::Sector(sector.sector_id),
            name: format!("sector_demand_shift {} {delta:+.4}", sector.name),
            impulse: SECTOR_SENSITIVITY * (1.0 + delta).ln(),
            vol_multiplier: 1.2,
            half_life_hours: 96.0,
            subjects: named.iter().map(|(c, _)| c.corp_id).collect(),
            effect: Effect::SectorDemand {
                sector: sector.sector_id,
                demand,
            },
        },
        facts,
    })
}

/// Display formatting for figures in stories. Every story figure goes
/// through here, so a page's rounding is uniform and testable.
pub mod format {
    use crate::clock::SimTime;
    use serde::Serialize;

    /// A dateline: machine-readable and human-readable forms of one time.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
    pub struct Dateline {
        /// RFC 3339, for `<time datetime=…>`.
        pub iso: String,
        /// `December 10, 2026`.
        pub date: String,
        /// `21:00 UTC`.
        pub time: String,
    }

    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];

    pub fn dateline(at: SimTime) -> Dateline {
        let d = at.utc_date();
        let (h, m) = at.utc_hm();
        Dateline {
            iso: at.to_string(),
            date: format!(
                "{} {}, {}",
                MONTHS[usize::from(d.month().clamp(1, 12)) - 1],
                d.day(),
                d.year()
            ),
            time: format!("{h:02}:{m:02} UTC"),
        }
    }

    /// A relative change: its rounded size and direction.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
    pub struct Change {
        /// `"up"`, `"down"` or `"unchanged"` (rounds to 0.0%).
        pub direction: &'static str,
        /// Size as a percentage, e.g. `"4.2%"`.
        pub percent: String,
    }

    /// `fraction` = new / old − 1.
    pub fn change(fraction: f64) -> Change {
        let text = percent(fraction.abs());
        let direction = if text == percent(0.0) {
            "unchanged"
        } else if fraction > 0.0 {
            "up"
        } else {
            "down"
        };
        Change {
            direction,
            percent: text,
        }
    }

    /// `0.215` → `"21.5%"`.
    pub fn percent(fraction: f64) -> String {
        format!("{:.1}%", fraction * 100.0)
    }

    /// Size of a difference of fractions in percentage points, unsigned:
    /// `-0.015` → `"1.5"`.
    pub fn points(fraction: f64) -> String {
        format!("{:.1}", fraction.abs() * 100.0)
    }

    /// Tenths as a decimal: `512` → `"51.2"`.
    pub fn tenths(t: i64) -> String {
        let sign = if t < 0 { "-" } else { "" };
        format!("{sign}{}.{}", t.abs() / 10, t.abs() % 10)
    }

    /// `1204` → `"1,204"`.
    pub fn count(n: u64) -> String {
        let digits = n.to_string();
        let mut out = String::with_capacity(digits.len() + digits.len() / 3);
        for (i, ch) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(ch);
        }
        out
    }

    /// Dollars, unsigned: `$1.23 billion`, `$456.70 million`, `$12,345`.
    /// The unit is chosen after rounding, so 999,999,999 is `$1.00 billion`.
    pub fn usd(value: f64) -> String {
        let a = value.abs();
        for (scale, unit) in [(1e12, "trillion"), (1e9, "billion"), (1e6, "million")] {
            let hundredths = (a / scale * 100.0).round();
            if hundredths >= 100.0 {
                return format!("${:.2} {unit}", hundredths / 100.0);
            }
        }
        format!("${}", count(a.round() as u64))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::clock::Date;

        #[test]
        fn money_and_counts() {
            assert_eq!(usd(1_234_567_890.0), "$1.23 billion");
            assert_eq!(usd(999_999_999.0), "$1.00 billion");
            assert_eq!(usd(456_700_000.0), "$456.70 million");
            assert_eq!(usd(2.5e12), "$2.50 trillion");
            assert_eq!(usd(12_345.4), "$12,345");
            assert_eq!(usd(-3e6), "$3.00 million");
            assert_eq!(count(1_204), "1,204");
            assert_eq!(count(999), "999");
            assert_eq!(count(1_000_000), "1,000,000");
        }

        #[test]
        fn rates_and_changes() {
            assert_eq!(percent(0.215), "21.5%");
            assert_eq!(points(-0.015), "1.5");
            assert_eq!(tenths(512), "51.2");
            assert_eq!(tenths(-7), "-0.7");
            assert_eq!(change(0.042).direction, "up");
            assert_eq!(change(-0.042).percent, "4.2%");
            assert_eq!(change(0.0004).direction, "unchanged");
            assert_eq!(change(-0.0004).percent, "0.0%");
        }

        #[test]
        fn datelines_are_utc() {
            let at = SimTime::from_utc(Date::new(2026, 12, 10).unwrap(), 21, 0);
            let d = dateline(at);
            assert_eq!(d.iso, "2026-12-10T21:00:00Z");
            assert_eq!(d.date, "December 10, 2026");
            assert_eq!(d.time, "21:00 UTC");
        }
    }
}
