//! The starter event generators and the facts their documents report.
//!
//! Each generator is pure: it reads hidden state, draws from the event's own
//! `(Events, event_id)` stream, and returns a story: the plan of what the
//! event does plus the facts every document about it may print. A fact
//! appears in up to three forms, and each template uses the form its
//! real-world counterpart would:
//!
//! - exact prose (`$11.05 billion`) and statement tables (`11,053.2`) for
//!   filings, releases and notices, from [`super::format`];
//! - generalized wording (`about $11 billion`) for journalism, from
//!   [`super::approx`], grouped under each facts struct's `approx`.
//!
//! Facts hold only what a source would state publicly. Alignment, sentiment,
//! net worth and market share are never passed to a template.

use super::approx::{self, Move};
use super::format::{self, Change, Unit};
use super::profile::{self, Profile};
use super::sites::sample;
use super::{Effect, Plan, QUARTER_SESSIONS, Story};
use crate::clock::{SimTime, TradingDay};
use crate::corp::{CorpState, Filing, ListingStatus, income, next_period_end, period_end_before};
use crate::events::{EventKind, EventTarget, Tier};
use crate::ids::{ContractId, CorpId, SectorId};
use crate::politics::{Contract, Party, Poll};
use crate::rng::{SimRng, StreamDomain};
use crate::schedule::{AFTER_CLOSE_HOUR, earnings_habit};
use crate::world::{World, WorldState};
use rand::RngExt;
use rand_distr::{Distribution, StandardNormal};
use serde::Serialize;

/// Log-normal noise of reported revenue around the run-rate.
const EARNINGS_REVENUE_NOISE_SD: f64 = 0.05;
const EARNINGS_SENSITIVITY: f64 = 0.5;
const EARNINGS_IMPULSE_CAP: f64 = 0.15;
/// Risk factors a quarterly report repeats.
const RISK_FACTORS: usize = 6;
/// Sector peers an earnings story may mention.
const EARNINGS_PEERS: usize = 3;
/// Annualized revenue at which a filer is presented as a large accelerated
/// filer (a stand-in for the public-float test).
const LARGE_FILER_REVENUE: f64 = 1e9;
const TAX_STEP: f64 = 0.005;
const TAX_MAX_STEPS: u8 = 6;
const TAX_MIN: f64 = 0.10;
const TAX_MAX: f64 = 0.40;
const TAX_SENSITIVITY: f64 = 0.6;
/// A passing margin at or under this many votes is reported as narrow.
const NARROW_VOTES: u16 = 20;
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

const QUARTER_WORDS: [&str; 4] = ["first", "second", "third", "fourth"];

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

fn pick<'a>(rng: &mut SimRng, pool: &[&'a str]) -> &'a str {
    pool[rng.random_range(0..pool.len())]
}

/// How many earlier events of `kind` the world has seen.
fn prior_count(s: &WorldState, kind: EventKind) -> usize {
    s.events.iter().filter(|e| e.kind == kind).count()
}

/// A listed company named in a document.
#[derive(Clone, Debug, Serialize)]
pub struct CompanyRef {
    pub name: String,
    pub symbol: String,
}

/// Up to `k` listed members of `sector` other than `except`, sorted by
/// symbol.
fn listed_members(
    s: &WorldState,
    rng: &mut SimRng,
    sector: SectorId,
    except: Option<CorpId>,
    k: usize,
) -> Vec<(CorpId, CompanyRef)> {
    let listed: Vec<(CorpId, CompanyRef)> = s
        .corps
        .iter()
        .filter(|c| {
            c.sector_id == sector
                && c.listing_status == ListingStatus::Public
                && Some(c.corp_id) != except
        })
        .filter_map(|c| {
            Some((
                c.corp_id,
                CompanyRef {
                    name: c.name.clone(),
                    symbol: symbol_of(s, c)?,
                },
            ))
        })
        .collect();
    let mut named: Vec<(CorpId, CompanyRef)> = sample(rng, listed.len(), k)
        .into_iter()
        .map(|i| listed[i].clone())
        .collect();
    named.sort_by(|x, y| x.1.symbol.cmp(&y.1.symbol));
    named
}

// --- earnings report -------------------------------------------------------

/// One column of a condensed statement of operations, in table units.
#[derive(Clone, Debug, Serialize)]
pub struct Lines {
    pub revenue: String,
    pub cost_of_revenue: String,
    pub gross_profit: String,
    pub research: String,
    pub sga: String,
    pub total_opex: String,
    pub operating_income: String,
    pub income_tax: String,
    pub net_income: String,
}

/// Build a statement column. Components are rounded to table units and
/// every subtotal is computed from the rounded components, so the table
/// foots exactly, as a real statement does.
fn lines(unit: Unit, f: &Filing, p: &Profile) -> Lines {
    let costs = f.quarterly_revenue - f.operating_income;
    let cogs = costs * p.cost_of_revenue_share;
    let opex = costs - cogs;
    let research = opex * p.research_share;
    let sga = opex - research;
    let r = unit.steps(f.quarterly_revenue);
    let c = unit.steps(cogs);
    let g = r - c;
    let d = unit.steps(research);
    let a = unit.steps(sga);
    let o = d + a;
    let oi = g - o;
    let t = unit.steps(f.income_tax);
    Lines {
        revenue: unit.show(r),
        cost_of_revenue: unit.show(c),
        gross_profit: unit.show(g),
        research: unit.show(d),
        sga: unit.show(a),
        total_opex: unit.show(o),
        operating_income: unit.show(oi),
        income_tax: unit.show(t),
        net_income: unit.show(oi - t),
    }
}

/// A government contract the company has been awarded (public notice).
#[derive(Clone, Debug, Serialize)]
pub struct ContractLine {
    pub value: String,
    pub value_approx: String,
    pub years: u32,
    pub awarded: String,
}

/// Generalized earnings figures, for journalism.
#[derive(Clone, Debug, Serialize)]
pub struct EarningsApprox {
    pub revenue: String,
    pub prior_revenue: String,
    pub revenue_move: Move,
    /// Absolute value; see `net_loss`.
    pub net_income: String,
    pub cash: String,
    pub cash_move: Move,
}

/// Facts of a quarterly report, as the company states them.
#[derive(Clone, Debug, Serialize)]
pub struct EarningsFacts {
    pub company: String,
    pub symbol: String,
    pub exchange: &'static str,
    pub sector: String,
    pub quarter: u8,
    pub quarter_word: &'static str,
    pub year: i32,
    pub period_end: String,
    pub prior_period_end: String,
    pub large_filer: bool,
    pub unit: &'static str,
    pub current: Lines,
    pub prior: Lines,
    pub cash_table: String,
    pub prior_cash_table: String,
    pub cash_change_table: String,
    pub revenue: String,
    pub prior_revenue: String,
    pub revenue_change: Change,
    /// Absolute value; see `operating_loss`.
    pub operating_income: String,
    pub operating_loss: bool,
    /// Absolute value; see `net_loss`.
    pub net_income: String,
    pub net_loss: bool,
    pub prior_net_income: String,
    pub prior_net_loss: bool,
    pub cash: String,
    pub prior_cash: String,
    pub cash_change: Change,
    /// A net loss with less than four quarters of cash at that rate: the
    /// filing must disclose doubt about continuing as a going concern.
    pub going_concern: bool,
    pub tax_rate: String,
    pub approx: EarningsApprox,
    pub profile: Profile,
    /// Pre-rendered risk-factor fragments (trusted corpus HTML).
    pub risk_factors: Vec<String>,
    pub contracts: Vec<ContractLine>,
    pub peers: Vec<CompanyRef>,
}

/// The risk factors `corp` repeats every quarter: a stable pick from the
/// pool, in pool order, from a disclosure sub-stream kept apart from the
/// profile's draws.
fn risk_factors(world: &World, corp: CorpId, pool: &[String]) -> Vec<String> {
    let rng = &mut world
        .seeds()
        .stream(StreamDomain::Disclosure, corp.0 | 0x8000_0000);
    let mut picks = sample(rng, pool.len(), RISK_FACTORS);
    picks.sort_unstable();
    picks.into_iter().map(|i| pool[i].clone()).collect()
}

/// A listed company with a scheduled report: `subject` if given, else the
/// one reporting soonest.
fn reporting(s: &WorldState, subject: Option<CorpId>) -> Option<(TradingDay, &CorpState)> {
    let mut listed = s
        .corps
        .iter()
        .filter(|c| c.listing_status == ListingStatus::Public)
        .filter_map(|c| Some((c.next_earnings_day?, c)));
    match subject {
        Some(id) => listed.find(|(_, c)| c.corp_id == id),
        None => listed.min_by_key(|(day, c)| (*day, c.corp_id)),
    }
}

/// How much coverage `corp`'s results draw: by its size rank among public
/// companies (`[events.earnings]` `major_fraction`, `notable_fraction`).
pub(crate) fn earnings_tier(world: &World, corp: CorpId) -> Tier {
    let s = world.state();
    let Some(me) = s.corps.get(corp.0 as usize) else {
        return Tier::Routine;
    };
    let public = s
        .corps
        .iter()
        .filter(|c| c.listing_status == ListingStatus::Public);
    let (mut n, mut larger) = (0usize, 0usize);
    for c in public {
        n += 1;
        if (c.net_worth, std::cmp::Reverse(c.corp_id)) > (me.net_worth, std::cmp::Reverse(corp)) {
            larger += 1;
        }
    }
    let rank = larger as f64 / n.max(1) as f64;
    let p = &world.config().events.earnings;
    if rank < p.major_fraction {
        Tier::Major
    } else if rank < p.notable_fraction {
        Tier::Notable
    } else {
        Tier::Routine
    }
}

pub(super) fn earnings_report(
    world: &World,
    rng: &mut SimRng,
    at: SimTime,
    risk_pool: &[String],
    subject: Option<CorpId>,
) -> Option<Story<EarningsFacts>> {
    let s = world.state();
    let (due, corp) = reporting(s, subject)?;
    let prior = corp.last_filing.as_ref()?;
    let symbol = symbol_of(s, corp)?;
    let sector = sector_name(s, corp.sector_id)?;

    let revenue = corp.quarterly_revenue * gauss(rng, EARNINGS_REVENUE_NOISE_SD).exp();
    let inc = income(revenue, corp.operating_margin, s.gov.corp_tax_rate);
    let cash = (corp.cash_reserve + inc.net_income).max(0.0);
    let growth = if prior.quarterly_revenue > 0.0 {
        revenue / prior.quarterly_revenue
    } else {
        1.0
    };
    // Three months after the last report's quarter, but never a quarter
    // that has not closed in time to report on.
    let period_end = next_period_end(prior.period_end)
        .min(period_end_before(at.et_date()))
        .max(prior.period_end.add_days(1));
    let filing = Filing {
        period: prior.period.next(),
        period_end,
        filed_at: at,
        quarterly_revenue: revenue,
        operating_income: inc.operating_income,
        income_tax: inc.income_tax,
        net_income: inc.net_income,
        cash_reserve: cash,
    };
    let peers = listed_members(s, rng, corp.sector_id, Some(corp.corp_id), EARNINGS_PEERS);

    let profile = profile::profile(world, corp.corp_id);
    let unit = Unit::for_revenue(revenue);
    let cash_delta = unit.steps(cash) - unit.steps(prior.cash_reserve);
    let cash_growth = if prior.cash_reserve > 0.0 {
        cash / prior.cash_reserve - 1.0
    } else {
        0.0
    };
    let contracts = s
        .gov
        .active_contracts
        .iter()
        .filter(|c| c.corp_id == corp.corp_id && c.awarded_at <= at)
        .map(|c| ContractLine {
            value: format::usd(c.dollar_value),
            value_approx: approx::usd(c.dollar_value),
            years: c.duration_days / 365,
            awarded: c.awarded_at.et_date().long(),
        })
        .collect();
    let facts = EarningsFacts {
        company: corp.name.clone(),
        symbol: symbol.clone(),
        exchange: "Nasdaq",
        sector,
        quarter: filing.period.quarter,
        quarter_word: QUARTER_WORDS[usize::from(filing.period.quarter.clamp(1, 4)) - 1],
        year: filing.period.year,
        period_end: period_end.long(),
        prior_period_end: prior.period_end.long(),
        large_filer: revenue * 4.0 >= LARGE_FILER_REVENUE,
        unit: unit.label(),
        current: lines(unit, &filing, &profile),
        prior: lines(unit, prior, &profile),
        cash_table: unit.show(unit.steps(cash)),
        prior_cash_table: unit.show(unit.steps(prior.cash_reserve)),
        cash_change_table: unit.show(cash_delta),
        revenue: format::usd(revenue),
        prior_revenue: format::usd(prior.quarterly_revenue),
        revenue_change: format::change(growth - 1.0),
        operating_income: format::usd(inc.operating_income.abs()),
        operating_loss: inc.operating_income < 0.0,
        net_income: format::usd(inc.net_income.abs()),
        net_loss: inc.net_income < 0.0,
        prior_net_income: format::usd(prior.net_income.abs()),
        prior_net_loss: prior.net_income < 0.0,
        cash: format::usd(cash),
        prior_cash: format::usd(prior.cash_reserve),
        cash_change: format::change(cash_growth),
        going_concern: inc.net_income < 0.0 && cash < 4.0 * inc.net_income.abs(),
        tax_rate: format::percent(s.gov.corp_tax_rate),
        approx: EarningsApprox {
            revenue: approx::usd(revenue),
            prior_revenue: approx::usd(prior.quarterly_revenue),
            revenue_move: approx::change(growth - 1.0),
            net_income: approx::usd(inc.net_income),
            cash: approx::usd(cash),
            cash_move: approx::change(cash_growth),
        },
        risk_factors: risk_factors(world, corp.corp_id, risk_pool),
        profile,
        contracts,
        peers: peers.into_iter().map(|(_, c)| c).collect(),
    };
    Some(Story {
        plan: Plan {
            tier: earnings_tier(world, corp.corp_id),
            target: EventTarget::Corp(corp.corp_id),
            name: format!(
                "earnings_report {symbol} {}Q{}",
                filing.period.year, filing.period.quarter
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
        host_entity: Some(symbol.to_string()),
        facts,
    })
}

// --- corporate tax change --------------------------------------------------

const RAISE_ACTS: &[&str] = &[
    "Corporate Fair Share Act",
    "Revenue Stabilization Act",
    "Deficit Reduction and Corporate Responsibility Act",
];
const CUT_ACTS: &[&str] = &[
    "American Enterprise Competitiveness Act",
    "Jobs and Investment Act",
    "Business Tax Relief Act",
];

/// Facts of a corporate tax law.
#[derive(Clone, Debug, Serialize)]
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
    pub minority: &'static str,
    /// Passed by 20 votes or fewer.
    pub narrow: bool,
    pub bill: String,
    pub act: String,
    pub public_law: String,
    pub roll_call: u32,
    /// US-Eastern date of enactment.
    pub enacted: String,
    /// The change in annual tax on $100 million of taxable income, as an
    /// article states it (`about $1.5 million`).
    pub per_100m: String,
}

pub(super) fn tax_change(world: &World, rng: &mut SimRng, at: SimTime) -> Option<Story<TaxFacts>> {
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
    let (votes_for, votes_against, minority) = match majority {
        Party::PartyA => (seats.party_a, seats.party_b, Party::PartyB),
        Party::PartyB => (seats.party_b, seats.party_a, Party::PartyA),
    };
    let raised = new > old;
    let date = at.et_date();
    let act = format!(
        "{} of {}",
        pick(rng, if raised { RAISE_ACTS } else { CUT_ACTS }),
        date.year()
    );
    let facts = TaxFacts {
        old_rate: format::percent(old),
        new_rate: format::percent(new),
        direction: if raised { "up" } else { "down" },
        change_points: format::points(new - old),
        votes_for,
        votes_against,
        majority: majority.name(),
        minority: minority.name(),
        narrow: votes_for - votes_against <= NARROW_VOTES,
        bill: format!("H.R. {}", rng.random_range(1_000..9_999u32)),
        act,
        public_law: format!(
            "{}-{}",
            date.year(),
            prior_count(s, EventKind::CorporateTaxChange) + 1
        ),
        roll_call: rng.random_range(40..640u32),
        enacted: date.long(),
        per_100m: approx::usd(1e8 * (new - old).abs()),
    };
    Some(Story {
        plan: Plan {
            tier: Tier::Major,
            target: EventTarget::Market,
            name: format!("corporate_tax_change {old:.4} -> {new:.4}"),
            impulse: -TAX_SENSITIVITY * (new - old),
            vol_multiplier: 1.2,
            half_life_hours: 72.0,
            subjects: vec![],
            effect: Effect::TaxRate(new),
        },
        host_entity: None,
        facts,
    })
}

// --- contract award --------------------------------------------------------

/// `(agency, abbreviation)`.
const AGENCIES: &[(&str, &str)] = &[
    ("Federal Administrative Services Agency", "FASA"),
    ("Department of Civil Operations", "DCO"),
    ("National Records and Archives Service", "NRAS"),
    ("Department of Public Works and Infrastructure", "DPWI"),
    ("Federal Benefits Administration", "FBA"),
];
const SERVICES: &[&str] = &[
    "administrative and case-processing support services",
    "information technology help desk and records management support",
    "facilities, logistics and fleet support services",
    "program management and data-entry support services",
    "call center and constituent services support",
];

/// Generalized contract figures, for journalism.
#[derive(Clone, Debug, Serialize)]
pub struct ContractApprox {
    pub value: String,
    pub positions: String,
}

/// Facts of a contract award, as the agency announces it.
#[derive(Clone, Debug, Serialize)]
pub struct ContractFacts {
    pub company: String,
    /// `None` for a privately held company.
    pub symbol: Option<String>,
    pub sector: String,
    pub city: &'static str,
    pub state: &'static str,
    /// `$7.61 billion`.
    pub value: String,
    /// `$7,612,500,000`.
    pub value_exact: String,
    /// First-year funds obligated at award.
    pub obligated: String,
    pub years: u32,
    pub positions: String,
    pub agency: &'static str,
    pub agency_abbr: &'static str,
    pub contract_number: String,
    pub services: &'static str,
    pub offers: u32,
    pub awarded: String,
    pub completion: String,
    /// Government fiscal year of the obligation (October–September).
    pub fiscal_year: i32,
    pub approx: ContractApprox,
}

pub(super) fn contract_award(
    world: &World,
    rng: &mut SimRng,
    at: SimTime,
) -> Option<Story<ContractFacts>> {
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
    let (agency, agency_abbr) = AGENCIES[rng.random_range(0..AGENCIES.len())];
    let services = pick(rng, SERVICES);
    let offers = rng.random_range(2..=9u32);
    let symbol = symbol_of(s, corp);
    let profile = profile::profile(world, corp.corp_id);
    let date = at.et_date();
    let fiscal_year = if date.month() >= 10 {
        date.year() + 1
    } else {
        date.year()
    };
    let contract_id = ContractId(s.next_contract_id);
    let facts = ContractFacts {
        company: corp.name.clone(),
        symbol: symbol.clone(),
        sector: sector_name(s, corp.sector_id)?,
        city: profile.city,
        state: profile.state,
        value: format::usd(value),
        value_exact: format::dollars(value),
        obligated: format::dollars(value / f64::from(years)),
        years,
        positions: format::count(u64::from(positions)),
        agency,
        agency_abbr,
        contract_number: format!(
            "{agency_abbr}-{:02}-C-{:04}",
            fiscal_year.rem_euclid(100),
            contract_id.0 + 1
        ),
        services,
        offers,
        awarded: date.long(),
        completion: date.add_days(365 * i64::from(years)).long(),
        fiscal_year,
        approx: ContractApprox {
            value: approx::usd(value),
            positions: approx::count(u64::from(positions)),
        },
    };
    Some(Story {
        plan: Plan {
            tier: Tier::Notable,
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
                contract_id,
                corp_id: corp.corp_id,
                sector_id: corp.sector_id,
                dollar_value: value,
                duration_days: 365 * years,
                awarded_at: at,
            }),
        },
        host_entity: None,
        facts,
    })
}

// --- poll release ----------------------------------------------------------

const POLLSTERS: &[&str] = &[
    "Halvorsen Research Group",
    "Civic Pulse Polling",
    "Meridian Opinion Research",
    "Northstar Survey Institute",
];
const POLL_METHODS: &[&str] = &[
    "an online panel weighted to the national voter file",
    "live-interviewer telephone calls to landlines and cell phones",
    "a mixed-mode design: text-to-web invitations and live telephone calls",
    "a probability-based online panel",
];

/// Generalized poll figures, for journalism: whole percentages.
#[derive(Clone, Debug, Serialize)]
pub struct PollApprox {
    pub party_a: String,
    pub party_b: String,
    /// The lead rounded to whole points; `0` reads as even.
    pub lead_points: i64,
    pub turnout: String,
}

/// Facts of a poll, as the pollster releases it.
#[derive(Clone, Debug, Serialize)]
pub struct PollFacts {
    pub pollster: &'static str,
    pub method: &'static str,
    pub field_start: String,
    pub field_end: String,
    pub sample_size: String,
    pub party_a: String,
    pub party_b: String,
    /// `None` when the rounded shares are tied.
    pub leader: Option<&'static str>,
    pub trailer: Option<&'static str>,
    /// Lead in percentage points, from the rounded shares.
    pub lead_points: String,
    /// 95% margin of error on each party's share, in points.
    pub margin_of_error: String,
    /// Whether the lead is within the margin of error of the difference.
    pub lead_within_margin: bool,
    pub turnout: String,
    pub approx: PollApprox,
}

pub(super) fn poll_release(
    world: &World,
    rng: &mut SimRng,
    at: SimTime,
) -> Option<Story<PollFacts>> {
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
    let pollster = pick(rng, POLLSTERS);
    let method = pick(rng, POLL_METHODS);
    let field_end = at.et_date().add_days(-rng.random_range(1..=3i64));
    let field_start = field_end.add_days(-rng.random_range(2..=5i64));
    let (leader, trailer) = match b.cmp(&a) {
        std::cmp::Ordering::Greater => (Some(Party::PartyB.name()), Some(Party::PartyA.name())),
        std::cmp::Ordering::Less => (Some(Party::PartyA.name()), Some(Party::PartyB.name())),
        std::cmp::Ordering::Equal => (None, None),
    };
    let (a_int, b_int) = (
        (a as f64 / 10.0).round() as i64,
        (b as f64 / 10.0).round() as i64,
    );
    let facts = PollFacts {
        pollster,
        method,
        field_start: field_start.long(),
        field_end: field_end.long(),
        sample_size: format::count(u64::from(n)),
        party_a: format!("{}%", format::tenths(a)),
        party_b: format!("{}%", format::tenths(b)),
        leader,
        trailer,
        lead_points: format::tenths(lead),
        margin_of_error: format::points(moe / 2.0),
        lead_within_margin: lean.abs() <= moe,
        turnout: format::percent(turnout),
        approx: PollApprox {
            party_a: format!("{a_int}%"),
            party_b: format!("{b_int}%"),
            lead_points: (lead as f64 / 10.0).round() as i64,
            turnout: approx::whole_percent(turnout),
        },
    };
    Some(Story {
        plan: Plan {
            tier: Tier::Notable,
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
        host_entity: Some(pollster.to_owned()),
        facts,
    })
}

// --- sector demand shift ---------------------------------------------------

/// Generalized sector figures, for journalism.
#[derive(Clone, Debug, Serialize)]
pub struct SectorApprox {
    pub demand: String,
    pub prior_demand: String,
    pub demand_move: Move,
}

/// Facts of a sector-demand data release.
#[derive(Clone, Debug, Serialize)]
pub struct SectorFacts {
    pub sector: String,
    pub change: Change,
    pub demand: String,
    pub prior_demand: String,
    /// In millions, one decimal: `412,503.7`.
    pub demand_table: String,
    pub prior_demand_table: String,
    pub change_table: String,
    /// `fourth quarter of 2026`.
    pub reference_period: String,
    pub release_number: String,
    /// A few listed members, sorted by symbol (journalism only).
    pub companies: Vec<CompanyRef>,
    pub approx: SectorApprox,
}

pub(super) fn sector_demand_shift(
    world: &World,
    rng: &mut SimRng,
    at: SimTime,
) -> Option<Story<SectorFacts>> {
    let s = world.state();
    if s.sectors.is_empty() {
        return None;
    }
    let sector = &s.sectors[rng.random_range(0..s.sectors.len())];
    let delta = gauss(rng, SECTOR_SHIFT_SD).clamp(-SECTOR_SHIFT_MAX, SECTOR_SHIFT_MAX);
    let demand = sector.quarterly_demand * (1.0 + delta);
    let named = listed_members(s, rng, sector.sector_id, None, SECTOR_MENTIONS);

    let unit = Unit::Millions;
    let (now, before) = (unit.steps(demand), unit.steps(sector.quarterly_demand));
    let date = at.et_date();
    let facts = SectorFacts {
        sector: sector.name.clone(),
        change: format::change(delta),
        demand: format::usd(demand),
        prior_demand: format::usd(sector.quarterly_demand),
        demand_table: unit.show(now),
        prior_demand_table: unit.show(before),
        change_table: unit.show(now - before),
        reference_period: format!(
            "{} quarter of {}",
            QUARTER_WORDS[usize::from((date.month() - 1) / 3)],
            date.year()
        ),
        release_number: format!(
            "BIS {:02}-{:03}",
            date.year().rem_euclid(100),
            prior_count(s, EventKind::SectorDemandShift) + 1
        ),
        companies: named.iter().map(|(_, c)| c.clone()).collect(),
        approx: SectorApprox {
            demand: approx::usd(demand),
            prior_demand: approx::usd(sector.quarterly_demand),
            demand_move: approx::change(delta),
        },
    };
    Some(Story {
        plan: Plan {
            tier: Tier::Notable,
            target: EventTarget::Sector(sector.sector_id),
            name: format!("sector_demand_shift {} {delta:+.4}", sector.name),
            impulse: SECTOR_SENSITIVITY * (1.0 + delta).ln(),
            vol_multiplier: 1.2,
            half_life_hours: 96.0,
            subjects: named.iter().map(|(id, _)| *id).collect(),
            effect: Effect::SectorDemand {
                sector: sector.sector_id,
                demand,
            },
        },
        host_entity: None,
        facts,
    })
}

// --- earnings date notice --------------------------------------------------

/// Facts of an earnings date announcement.
#[derive(Clone, Debug, Serialize)]
pub struct NoticeFacts {
    pub company: String,
    pub symbol: String,
    pub exchange: &'static str,
    pub sector: String,
    pub quarter: u8,
    pub quarter_word: &'static str,
    pub year: i32,
    /// The report date, `Tuesday, February 2, 2027`.
    pub report_date: String,
    /// `true`: before the market opens; `false`: after it closes.
    pub premarket: bool,
    /// The conference call's ET time, `8:30 a.m.` or `5:00 p.m.`.
    pub call_time: String,
    pub profile: Profile,
}

/// A company announces when it will report next. Its own scheduled
/// report: the date is the session [`CorpState::next_earnings_day`] falls
/// on, the timing its fixed habit ([`earnings_habit`]). No price effect.
pub(super) fn earnings_notice(
    world: &World,
    at: SimTime,
    subject: Option<CorpId>,
) -> Option<Story<NoticeFacts>> {
    let s = world.state();
    let (due, corp) = match subject {
        Some(_) => reporting(s, subject)?,
        None => s
            .corps
            .iter()
            .filter(|c| c.listing_status == ListingStatus::Public && !c.earnings_announced)
            .filter_map(|c| Some((c.next_earnings_day?, c)))
            .min_by_key(|(day, c)| (*day, c.corp_id))?,
    };
    let prior = corp.last_filing.as_ref()?;
    let symbol = symbol_of(s, corp)?;
    let sector = sector_name(s, corp.sector_id)?;
    let date = world.calendar().date_of(due);
    if date < at.et_date() {
        return None;
    }
    let period = prior.period.next();
    let habit = earnings_habit(world, corp.corp_id);
    let call_time = if habit.report_hour() == AFTER_CLOSE_HOUR {
        "5:00 p.m."
    } else {
        "8:30 a.m."
    };
    let facts = NoticeFacts {
        company: corp.name.clone(),
        symbol: symbol.to_string(),
        exchange: "Nasdaq",
        sector,
        quarter: period.quarter,
        quarter_word: QUARTER_WORDS[usize::from(period.quarter.clamp(1, 4)) - 1],
        year: period.year,
        report_date: format!("{}, {}", date.weekday().name(), date.long()),
        premarket: habit.premarket,
        call_time: call_time.to_owned(),
        profile: profile::profile(world, corp.corp_id),
    };
    Some(Story {
        plan: Plan {
            tier: Tier::Routine,
            target: EventTarget::Corp(corp.corp_id),
            name: format!(
                "earnings_notice {symbol} {}Q{}",
                period.year, period.quarter
            ),
            impulse: 0.0,
            vol_multiplier: 1.0,
            half_life_hours: 1.0,
            subjects: vec![corp.corp_id],
            effect: Effect::EarningsNotice { corp: corp.corp_id },
        },
        host_entity: Some(symbol.to_string()),
        facts,
    })
}
