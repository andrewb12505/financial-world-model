//! The newsroom: events, the documents their sources publish, and the
//! journalism that covers them.
//!
//! [`Newsroom::emit`] generates one event of an [`EventKind`] at a given
//! time and publishes everything the public would see about it:
//!
//! 1. **Primary sources**, at the moment of the event, through the channel
//!    a real issuer uses. They state figures exactly and carry the
//!    structure and boilerplate of their real counterparts.
//! 2. **Coverage** by one or more news outlets, each after its own
//!    reporting lag. Articles generalize figures the way reporters do
//!    ("about $11 billion", "rose about 5%"; see [`approx`]) and sit inside
//!    the outlet's page clutter (see [`sites`]).
//!
//! | kind | primary sources (site) | tier |
//! |---|---|---|
//! | earnings notice | date announcement press release (company IR site) | Routine |
//! | earnings report | press release (company IR site); Form 10-Q (securities registry) | by company size |
//! | corporate tax change | public law text and roll call (legislative record) | Major |
//! | contract award | award announcement (procurement site) | Notable |
//! | poll release | topline release (pollster site) | Notable |
//! | sector demand shift | data release (industry statistics bureau) | Notable |
//!
//! The event's [`Tier`] sets its coverage: Routine gets no outlets, Notable
//! 1–2, Major 2–4. An earnings report is Major for the largest 2% of public
//! companies, Notable for the top 15%, Routine otherwise; every company still
//! files. Earnings notices never get coverage.
//!
//! Everything is rendered before anything changes, so a template error
//! leaves the world untouched. The pages become [`MediaItem`]s; the public
//! sees each through [`crate::public::documents`] once its `published_at`
//! has passed.
//!
//! # Honest, unbiased content
//!
//! Every publication is labelled [`EpistemicLabel::TruthUnbiased`]
//! with `bias_axis = 0`:
//!
//! - Exact figures are the figures in hidden state after the event, rounded
//!   only for display ([`mod@format`]); generalized figures stay within the
//!   bounds [`approx`] documents. Tests read both back out of the HTML.
//! - Articles carry no forecasts or adjectives of judgement; their verbs of
//!   change follow fixed size bands.
//! - Facts hold only what a source would publicly state; alignment,
//!   sentiment, net worth and market share are never passed to a template.
//!   Page clutter links only to earlier, already-published articles.
//!
//! # Templates
//!
//! Bodies live at `<channel>/<scope>/<kind>/<name>.html`: primary sources
//! under `filing/` and `pr/` with fixed names ([`officials`]), articles under
//! `news/` as any number of variants. Each body renders an `<h1>` (the page
//! title is taken from it) and receives `story` (the kind's facts in
//! [`kinds`]), `published` and `event` datelines, `byline` and a `pick`
//! number for choosing among phrasings. The body is then wrapped by
//! `sites/<slug>.html`, which receives `page` (`title`, `body`, `published`,
//! `path`), `story`, `fluff` (outlets only) and `pick`. Ad fragments live
//! under `fragments/ads/` and risk-factor fragments under
//! `fragments/risk_factors/`. [`Newsroom::new`] fails fast if anything a kind
//! needs is missing.
//!
//! An outlet does not reuse an article variant on the same UTC day while it
//! has unused ones, and outlets covering the same event prefer different
//! variants, so pages that appear together do not read alike.
//!
//! # Determinism
//!
//! Event `n` draws its numbers only from stream `(Events, n)` and its
//! publishing choices (outlets, lags, variants, bylines, clutter) only from
//! `(Media, n)`; company presentation details come from
//! `(Disclosure, corp_id)` ([`profile`]). Nothing depends on how many draws
//! earlier events made, and restyling pages never moves an event's numbers.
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

pub mod approx;
pub mod format;
pub mod kinds;
pub mod profile;
pub mod sites;

use crate::clock::{SimTime, TradingDay};
use crate::corp::Filing;
use crate::events::{
    EpistemicLabel, EventKind, EventRecord, EventTarget, MediaChannel, MediaItem, TemplateId, Tier,
};
use crate::ids::{CorpId, EventId, MediaId, SectorId};
use crate::politics::{Contract, Poll};
use crate::render::{RenderError, Renderer};
use crate::rng::{SimRng, StreamDomain};
use crate::world::{World, WorldState};
use rand::RngExt;
use serde::Serialize;
use sites::{Fluff, Host, OUTLETS, Outlet};
use std::collections::BTreeMap;
use std::path::Path;

/// Trading sessions between a company's quarterly reports.
pub const QUARTER_SESSIONS: u64 = 63;

/// Template prefix of ad fragments.
pub const ADS_PREFIX: &str = "fragments/ads/";
/// Template prefix of risk-factor fragments.
pub const RISK_FACTORS_PREFIX: &str = "fragments/risk_factors/";

/// A primary-source document a kind publishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Official {
    pub channel: MediaChannel,
    /// Body template stem under the kind's directory.
    pub name: &'static str,
    /// Site template stem under `sites/`.
    pub site: &'static str,
    /// The issuer's host (per company or pollster where it varies).
    pub host: Host,
}

/// The primary sources of `kind`, in publication order.
pub fn officials(kind: EventKind) -> &'static [Official] {
    use MediaChannel::{CorporatePR, OfficialFiling};
    const fn o(
        channel: MediaChannel,
        name: &'static str,
        site: &'static str,
        host: Host,
    ) -> Official {
        Official {
            channel,
            name,
            site,
            host,
        }
    }
    // Each company's investor-relations site, and each pollster, has its
    // own host; government bodies have one each.
    const IR: Host = Host::PerEntity {
        prefix: "investors.",
        suffix: ".example",
    };
    const POLLSTER: Host = Host::PerEntity {
        prefix: "",
        suffix: ".example",
    };
    const EARNINGS: [Official; 2] = [
        o(CorporatePR, "press_release", "investor_relations", IR),
        o(
            OfficialFiling,
            "form_10q",
            "securities_registry",
            Host::Fixed("nsds.smc.gov.example"),
        ),
    ];
    const TAX: [Official; 1] = [o(
        OfficialFiling,
        "public_law",
        "legislative_record",
        Host::Fixed("legrecord.gov.example"),
    )];
    const CONTRACT: [Official; 1] = [o(
        OfficialFiling,
        "award_notice",
        "procurement_awards",
        Host::Fixed("procurement.gov.example"),
    )];
    const POLL: [Official; 1] = [o(OfficialFiling, "topline", "pollster", POLLSTER)];
    const NOTICE: [Official; 1] = [o(CorporatePR, "press_release", "investor_relations", IR)];
    const SECTOR: [Official; 1] = [o(
        OfficialFiling,
        "data_release",
        "industry_statistics",
        Host::Fixed("bis.gov.example"),
    )];
    match kind {
        EventKind::EarningsReport => &EARNINGS,
        EventKind::CorporateTaxChange => &TAX,
        EventKind::ContractAward => &CONTRACT,
        EventKind::PollRelease => &POLL,
        EventKind::SectorDemandShift => &SECTOR,
        EventKind::EarningsNotice => &NOTICE,
    }
}

/// Body template of a document `name` of `kind` on `channel`.
pub fn body_template(channel: MediaChannel, kind: EventKind, name: &str) -> TemplateId {
    TemplateId(format!(
        "{}/{}/{}/{name}.html",
        channel.dir(),
        kind.scope().dir(),
        kind.stem()
    ))
}

/// Template prefix of `kind`'s article variants.
pub fn news_prefix(kind: EventKind) -> String {
    format!(
        "{}/{}/{}/",
        MediaChannel::WireJournalism.dir(),
        kind.scope().dir(),
        kind.stem()
    )
}

/// Template of the site `slug`.
pub fn site_template(slug: &str) -> TemplateId {
    TemplateId(format!("sites/{slug}.html"))
}

#[derive(Debug, thiserror::Error)]
pub enum NewsroomError {
    #[error(transparent)]
    Render(#[from] RenderError),
    #[error("template {0} is missing from the corpus")]
    MissingTemplate(String),
    #[error("no article variants under {0}")]
    NoVariants(String),
    #[error("template {0} rendered no <h1> headline")]
    NoHeadline(String),
    #[error("site {0} has no host for this event")]
    NoHost(&'static str),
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
    variants: BTreeMap<EventKind, Vec<TemplateId>>,
    ads: Vec<String>,
    risk_factors: Vec<String>,
}

/// Every template name under `prefix`, sorted.
fn under(renderer: &Renderer, prefix: &str) -> Vec<TemplateId> {
    renderer
        .templates()
        .iter()
        .filter(|n| n.starts_with(prefix))
        .map(|n| TemplateId(n.clone()))
        .collect()
}

impl Newsroom {
    /// Load templates from `dir` (normally `WorldConfig::templates_dir`).
    pub fn load(dir: &Path) -> Result<Self, NewsroomError> {
        Self::new(Renderer::load_dir(dir)?)
    }

    /// Wrap a renderer, failing if anything a kind needs is missing.
    /// Fragments (ads, risk factors) are optional pools and are rendered
    /// once here.
    pub fn new(renderer: Renderer) -> Result<Self, NewsroomError> {
        let require = |id: TemplateId| {
            if renderer.has(&id) {
                Ok(())
            } else {
                Err(NewsroomError::MissingTemplate(id.0))
            }
        };
        let mut variants = BTreeMap::new();
        for kind in EventKind::ALL {
            for o in officials(kind) {
                require(body_template(o.channel, kind, o.name))?;
                require(site_template(o.site))?;
            }
            if !kind.has_coverage() {
                continue;
            }
            let found = under(&renderer, &news_prefix(kind));
            if found.is_empty() {
                return Err(NewsroomError::NoVariants(news_prefix(kind)));
            }
            variants.insert(kind, found);
        }
        for outlet in OUTLETS {
            require(site_template(outlet.slug))?;
        }
        let empty = BTreeMap::<&str, &str>::new();
        let render_all = |prefix: &str| -> Result<Vec<String>, NewsroomError> {
            under(&renderer, prefix)
                .iter()
                .map(|t| Ok(renderer.render(t, &empty)?))
                .collect()
        };
        let ads = render_all(ADS_PREFIX)?;
        let risk_factors = render_all(RISK_FACTORS_PREFIX)?;
        Ok(Self {
            renderer,
            variants,
            ads,
            risk_factors,
        })
    }

    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// The article variants of `kind`, sorted.
    pub fn variants(&self, kind: EventKind) -> &[TemplateId] {
        self.variants.get(&kind).map_or(&[], Vec::as_slice)
    }

    /// Emit `rounds` rounds of every starter kind, one event every three
    /// hours from the world's present (so stories land overnight and in the
    /// next session alike). Events the current state does not allow are
    /// skipped and returned with their reason; the rest are applied.
    pub fn emit_starter_rounds(
        &self,
        world: &mut World,
        rounds: u32,
    ) -> Vec<(EventKind, SimTime, NewsroomError)> {
        let t0 = world.state().now;
        let mut skipped = vec![];
        let mut slot = 0;
        for _ in 0..rounds {
            for kind in EventKind::ALL {
                slot += 1;
                let at = t0.add_minutes(180 * slot);
                if let Err(e) = self.emit(world, kind, at) {
                    skipped.push((kind, at, e));
                }
            }
        }
        skipped
    }

    /// Generate one `kind` event at `at`, publish its primary sources at the
    /// same time and its coverage after each outlet's lag, and apply it to
    /// the world. Returns the new event's id. The kind picks its own subject
    /// (for earnings: the company with the earliest scheduled report); see
    /// [`Newsroom::emit_for`] to name one.
    pub fn emit(
        &self,
        world: &mut World,
        kind: EventKind,
        at: SimTime,
    ) -> Result<EventId, NewsroomError> {
        self.emit_for(world, kind, at, None)
    }

    /// [`Newsroom::emit`] about a given company, for company kinds
    /// (earnings reports and notices); other kinds ignore `subject`.
    pub fn emit_for(
        &self,
        world: &mut World,
        kind: EventKind,
        at: SimTime,
        subject: Option<CorpId>,
    ) -> Result<EventId, NewsroomError> {
        let now = world.state().now;
        if at < now {
            return Err(NewsroomError::Backdated { at, now });
        }
        let event_id = EventId(world.state().next_event_id);
        let entity = u32::try_from(event_id.0).map_err(|_| NewsroomError::IdSpace(event_id.0))?;
        let mut rng = world.seeds().stream(StreamDomain::Events, entity);
        let mut media_rng = world.seeds().stream(StreamDomain::Media, entity);
        let w: &World = world;
        let (rng, m) = (&mut rng, &mut media_rng);
        let (plan, docs) = match kind {
            EventKind::EarningsReport => self.publish(
                w,
                kind,
                event_id,
                at,
                kinds::earnings_report(w, rng, at, &self.risk_factors, subject),
                m,
            )?,
            EventKind::EarningsNotice => self.publish(
                w,
                kind,
                event_id,
                at,
                kinds::earnings_notice(w, at, subject),
                m,
            )?,
            EventKind::CorporateTaxChange => {
                self.publish(w, kind, event_id, at, kinds::tax_change(w, rng, at), m)?
            }
            EventKind::ContractAward => {
                self.publish(w, kind, event_id, at, kinds::contract_award(w, rng, at), m)?
            }
            EventKind::PollRelease => {
                self.publish(w, kind, event_id, at, kinds::poll_release(w, rng, at), m)?
            }
            EventKind::SectorDemandShift => self.publish(
                w,
                kind,
                event_id,
                at,
                kinds::sector_demand_shift(w, rng, at),
                m,
            )?,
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
            tier: plan.tier,
            true_drift_impulse: plan.impulse,
            vol_multiplier: plan.vol_multiplier,
            decay_half_life_hours: plan.half_life_hours,
        });
        state.next_event_id += 1;
        for doc in docs {
            let media_id = MediaId(world.state().next_media_id);
            world.push_media(MediaItem {
                media_id,
                event_id,
                channel: doc.channel,
                template_id: doc.template_id,
                epistemic_label: EpistemicLabel::TruthUnbiased,
                bias_axis: 0.0,
                subjects: plan.subjects.clone(),
                outlet: doc.site.to_owned(),
                url: doc.url,
                title: doc.title,
                html_sha256: crate::public::sha256_hex(doc.html.as_bytes()),
                html: Some(doc.html),
                published_at: doc.published_at,
            });
            world.state_mut().next_media_id += 1;
        }
        Ok(event_id)
    }

    /// Schedule and render every document about a drafted event.
    fn publish<F: Serialize>(
        &self,
        world: &World,
        kind: EventKind,
        event_id: EventId,
        at: SimTime,
        story: Option<Story<F>>,
        rng: &mut SimRng,
    ) -> Result<(Plan, Vec<Doc>), NewsroomError> {
        let story = story.ok_or(NewsroomError::NotApplicable(kind))?;
        let mut specs: Vec<Spec> = officials(kind)
            .iter()
            .map(|o| {
                Ok(Spec {
                    channel: o.channel,
                    body: body_template(o.channel, kind, o.name),
                    site: o.site,
                    host: o
                        .host
                        .resolve(story.host_entity.as_deref())
                        .ok_or(NewsroomError::NoHost(o.site))?,
                    outlet: None,
                    published_at: at,
                })
            })
            .collect::<Result<_, NewsroomError>>()?;

        let (lo, hi) = story.plan.tier.outlets();
        let n = if hi == 0 || !kind.has_coverage() {
            0
        } else {
            rng.random_range(lo..=hi).min(OUTLETS.len())
        };
        let mut stories: Vec<Spec> = vec![];
        for i in sites::sample(rng, OUTLETS.len(), n) {
            let outlet = &OUTLETS[i];
            let lag = rng.random_range(outlet.lag_minutes.0..=outlet.lag_minutes.1);
            let published_at = at.add_minutes(lag);
            let body = self.pick_variant(world, kind, outlet, published_at, &stories, rng);
            stories.push(Spec {
                channel: MediaChannel::WireJournalism,
                body,
                site: outlet.slug,
                host: outlet.host.to_owned(),
                outlet: Some(outlet),
                published_at,
            });
        }
        stories.sort_by_key(|s| (s.published_at, s.site));
        specs.extend(stories);

        let event = format::dateline(at);
        let mut docs: Vec<Doc> = Vec::with_capacity(specs.len());
        for spec in specs {
            let doc = self.render(world, event_id, &event, &story.facts, spec, &docs, rng)?;
            docs.push(doc);
        }
        Ok((story.plan, docs))
    }

    /// An article variant for `outlet`, preferring, in order: one the outlet
    /// has not used on `at`'s UTC day and no other outlet uses for this
    /// event; one the outlet has not used that day; any.
    fn pick_variant(
        &self,
        world: &World,
        kind: EventKind,
        outlet: &Outlet,
        at: SimTime,
        batch: &[Spec],
        rng: &mut SimRng,
    ) -> TemplateId {
        let all = self.variants(kind);
        let day = at.utc_date();
        let own_used = |t: &TemplateId| {
            world
                .outlet_articles(outlet.slug)
                .any(|m| &m.template_id == t && m.published_at.utc_date() == day)
        };
        let in_batch = |t: &TemplateId| batch.iter().any(|s| &s.body == t);
        let tiers: [Vec<&TemplateId>; 2] = [
            all.iter()
                .filter(|t| !own_used(t) && !in_batch(t))
                .collect(),
            all.iter().filter(|t| !own_used(t)).collect(),
        ];
        match tiers.iter().find(|t| !t.is_empty()) {
            Some(tier) => tier[rng.random_range(0..tier.len())].clone(),
            None => all[rng.random_range(0..all.len())].clone(),
        }
    }

    /// Render one document: body, then its site around it. `batch` holds
    /// the documents already rendered for this event, whose URLs are taken.
    #[allow(clippy::too_many_arguments)]
    fn render<F: Serialize>(
        &self,
        world: &World,
        event_id: EventId,
        event: &format::Dateline,
        facts: &F,
        spec: Spec,
        batch: &[Doc],
        rng: &mut SimRng,
    ) -> Result<Doc, NewsroomError> {
        let published = format::dateline(spec.published_at);
        let byline = spec.outlet.map(|_| profile::person_name(rng));
        let body = self.renderer.render(
            &spec.body,
            &BodyPage {
                published: &published,
                event,
                story: facts,
                byline,
                pick: rng.random(),
            },
        )?;
        let title =
            sites::headline(&body).ok_or_else(|| NewsroomError::NoHeadline(spec.body.0.clone()))?;
        let section = match spec.outlet {
            Some(_) => "news",
            None => match spec.channel {
                MediaChannel::CorporatePR => "news-releases",
                _ => "documents",
            },
        };
        let origin = format!("https://{}", spec.host);
        let path = sites::unique_path(
            &sites::article_path(section, &published.path, &title),
            |p| {
                let url = format!("{origin}{p}");
                world.has_url(&url) || batch.iter().any(|d| d.url == url)
            },
        );
        let url = format!("{origin}{path}");
        let page_title = title.clone();
        let fluff = spec.outlet.map(|o| {
            sites::fluff(
                rng,
                o,
                event_id,
                spec.published_at,
                world.outlet_articles(o.slug),
                &self.ads,
                &body,
            )
        });
        let html = self.renderer.render(
            &site_template(spec.site),
            &SitePage {
                page: PageInfo {
                    title,
                    body,
                    published: &published,
                    path,
                    url: url.clone(),
                    host: spec.host.clone(),
                },
                story: facts,
                fluff,
                pick: rng.random(),
            },
        )?;
        Ok(Doc {
            channel: spec.channel,
            template_id: spec.body,
            site: spec.site,
            published_at: spec.published_at,
            url,
            title: page_title,
            html,
        })
    }
}

/// A scheduled document.
struct Spec {
    channel: MediaChannel,
    body: TemplateId,
    site: &'static str,
    /// Resolved host name.
    host: String,
    outlet: Option<&'static Outlet>,
    published_at: SimTime,
}

/// A rendered document.
struct Doc {
    channel: MediaChannel,
    template_id: TemplateId,
    site: &'static str,
    published_at: SimTime,
    url: String,
    /// The body's `<h1>`, escaped.
    title: String,
    html: String,
}

/// The context a body template receives.
#[derive(Serialize)]
struct BodyPage<'a, F> {
    published: &'a format::Dateline,
    /// When the event itself happened.
    event: &'a format::Dateline,
    story: &'a F,
    /// Reporter's name, articles only.
    byline: Option<String>,
    /// A free draw for choosing among phrasings (`pick % n`).
    pick: u32,
}

/// The context a site template receives.
#[derive(Serialize)]
struct SitePage<'a, F> {
    page: PageInfo<'a>,
    story: &'a F,
    /// Outlet pages only.
    fluff: Option<Fluff>,
    pick: u32,
}

#[derive(Serialize)]
struct PageInfo<'a> {
    /// The body's `<h1>`, already escaped (print with `| safe`).
    title: String,
    /// The rendered body (print with `| safe`).
    body: String,
    published: &'a format::Dateline,
    /// Path on the site's host, unique there.
    path: String,
    /// `https://{host}{path}`: the page's one URL.
    url: String,
    host: String,
}

/// A drafted event: what it does, and the facts its documents report.
pub(crate) struct Story<F> {
    plan: Plan,
    /// The authoring entity for per-entity hosts (a company's symbol, a
    /// pollster's name); `None` when every source has a fixed host.
    host_entity: Option<String>,
    facts: F,
}

/// Everything an event does, computed before anything is applied.
pub(crate) struct Plan {
    target: EventTarget,
    name: String,
    /// How much coverage the event draws.
    tier: Tier,
    impulse: f64,
    vol_multiplier: f64,
    half_life_hours: f64,
    subjects: Vec<CorpId>,
    effect: Effect,
}

/// The hidden-state change an event makes.
pub(crate) enum Effect {
    Earnings {
        corp: CorpId,
        filing: Filing,
        next_earnings_day: TradingDay,
    },
    /// A company announced its next report date.
    EarningsNotice {
        corp: CorpId,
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
                    c.earnings_announced = false;
                }
            }
            Effect::EarningsNotice { corp } => {
                if let Some(c) = s.corps.get_mut(corp.0 as usize) {
                    c.earnings_announced = true;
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
