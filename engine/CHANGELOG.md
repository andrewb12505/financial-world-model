# Changelog — engine

Notable changes to the **engine** component, edited directly under
`[Unreleased]`.

Follows [Keep a Changelog](https://keepachangelog.com) and [SemVer](https://semver.org)
(breaking → major, non-breaking addition → minor, else patch).

## [Unreleased]

### Added

- Event scheduler (`schedule`) replaces scaffold events. Each tick it
  decides which events are due:
  - **Earnings:** every public company reports every 63 sessions from its
    first earnings day, at a per-company habit hour (07:00 ET premarket or
    17:00 ET after the close; stream `EarningsHabit`).
  - **Date notices:** each report is announced at 08:00 ET 10–20 sessions
    before it is due.
  - **Backlog:** notices already inside their lead time at day 0 are
    published at day 0's close, so notices run at a steady rate from the
    first session.
  - **Random kinds** (tax change, contract award, poll, sector shift) are
    Poisson draws at `per_day × day factor × ET hour weight`, one stream
    per (tick, kind) (stream `EventSchedule`).
  - Rates are set in `[events.*]` in `world.toml`.
- Event tiers (`events::Tier`: Routine, Notable, Major), recorded on each
  `EventRecord`; the tier sets how many outlets cover the event (0, 1–2,
  2–4). An earnings report's tier comes from the company's size rank among
  public companies (`major_fraction` 0.02, `notable_fraction` 0.15).
- `EventKind::EarningsNotice` and its official template
  (`pr/corporate/earnings_notice/press_release.html.tera`): the report date,
  premarket or after-close timing, and the conference-call time.
  `CorpState::earnings_announced` tracks it for each cycle.
- `"day"` log line per ET day: events by tier and kind, documents created
  and released. The tick line lists events by kind and names Notable and
  Major ones; `"run started"` reports the backlog.
- `docs/simulation-math.md`: a living reference for the engine's equations
  (calibration, initialization, scheduler rates, tiers, cadence, impulses).

- Run loop (`run`): `Run` ticks the world until the `[run] days`
  deadline or a stop flag, whichever comes first. The deadline is counted
  in calendar days: the 16:00 ET close `days` days after day 0
  (`run::deadline`; 365 from 2026-12-09 ends at the 2027-12-09 close). The
  stop flag is checked between ticks, so a run always ends on a whole tick.
  `TickChain::step_with` runs a tick's work (its events) before
  fingerprinting, so each tick's events are inside its own state hash.
- The engine binary installs SIGINT/SIGTERM handlers first thing
  (`signal-hook`). A stop at any point, including during startup, ends the
  run cleanly with a `"run complete"` summary (`reason`: `deadline` or
  `stopped`). Logs: one structured `"tick"` line per tick (UTC and ET time,
  day since day 0, round, session bar, events emitted and skipped,
  documents created and released, state and chain hashes), plus
  `"run started"` and `"run complete"`.
- Scaffold market step (`market::scaffold_session_bar`, temporary): on
  every regular-session hour each listing gets a bar copying the open,
  high, low and close of its last baseline row. Volume is a seeded draw
  (calibrated daily volume × the slot's U-shaped weight × log-normal noise)
  on a new `MarketScaffold` RNG domain, so no existing stream shifts. The
  16:00 bar prints the official close, and `round` moves on at each close.
- Scaffold events (`[scaffold] events_per_tick`, temporary): the run loop
  emits that many events at every tick, cycling through every event kind,
  until the event system weighs whether, when and what fires.
- Ticks (`tick`): one tick is one simulated hour. `World::advance_tick`
  moves the clock and, for now, carries the rest of the state forward
  unchanged. `TickChain` records each tick's state fingerprint and a hash
  chain over them (golden-tested in `tests/ticks.rs`).
- `[run] ticks` in `world.toml` (at most 100,000; `config/world.toml` sets
  40): the engine binary advances that many ticks after initializing and
  publishes after each one, `as_of` the tick's time, so documents reach the
  exchange when their publication time arrives instead of all at once. It
  logs every tick and ends with a run summary including the chain head.
- `[starter] rounds` in `world.toml` (temporary scaffolding until the
  simulation loop exists): the engine binary emits that many rounds of
  starter events at startup (`Newsroom::emit_starter_rounds`, shared with
  the `starter_events` example), then pushes every resulting document to
  the exchange. `config/world.toml` sets 2 rounds.
- Push publishing (`publish`): `Publisher` sends newly visible documents
  to the exchange as a signed `public::DocumentBatch`. It POSTs to
  `FWM_EXCHANGE_INGEST_URL` with a bearer token and an HMAC-SHA256
  signature of the raw body. Sequences start at 1, an unacknowledged batch
  is re-sent unchanged, and transient failures are retried with backoff.
  Secrets come from env or docker-secret files and are never logged.
  Publishing is off without an endpoint. Wired into the engine binary and
  the `starter_events` example. The engine still opens no inbound port.
  Plain HTTP only: `ureq` is built without default features (no TLS, no
  gzip), since the stack talks over its internal compose network. The
  TLS-only license allowances (ISC, MIT-0, CDLA-Permissive-2.0) are gone
  from `deny.toml`.
- Page URLs (technical_document.md §3.4): every published page has one URL
  on its authoring entity's host: a fixed host per outlet and government
  body (`.example`, `.gov.example`), and one per company investor-relations
  site and per pollster. Paths stay unique per host (`-2`, `-3`, …), site
  templates render their canonical link from it, and `MediaItem` and
  `public::PublishedDocument` carry it. `PublishedDocument` also carries
  `html_sha256`.
- Starter events (`newsroom`, `events::EventKind`): earnings report,
  corporate tax change, government contract award, poll release and sector
  demand shift. Each is drawn from hidden state on its own
  `(Events, event_id)` stream, fully rendered, and only then applied to
  state, so a template error leaves the world untouched. Events run on the
  24-hour clock; each page becomes public at its `published_at`.
- Primary-source documents for every event, through the channel a real
  issuer uses and with exact figures: a Form 10-Q (cover page, condensed
  statements that foot, notes, MD&A with going-concern language when cash
  runs short, risk factors, controls, exhibits, signatures) and an
  investor-relations press release for earnings; enrolled public-law text
  with roll call for tax changes; an agency award announcement for
  contracts; a pollster's topline and methodology for polls; a statistics
  bureau data release for sector demand.
- Multi-outlet journalism: four fictional outlets with their own reporting
  lags cover each event (1–4 articles). Articles generalize figures the way
  reporters do (`newsroom::approx`: two significant figures with honest
  hedges, change verbs from fixed size bands) and sit in realistic page
  clutter: navigation, consent and paywall prompts, newsletter modals, ads
  (`fragments/ads/`), comment counts and "related"/"most read" rails that
  link only to the same outlet's earlier, already-published articles.
  Several article variants per kind; an outlet avoids repeating a variant
  on the same day.
- Template set `v1` in `config/templates/v1/` (`templates_dir` in
  `world.toml`; manifest in `set.toml`), the set the initial benchmark
  version ships with. Later wording changes go into a new set. Bodies at `<channel>/<category>/<kind>/<name>.html.tera` (`filing/`,
  `pr/`, `news/`), site chrome at `sites/<slug>.html.tera`, fragments under
  `fragments/`. Bodies render first and are wrapped by their site; the
  engine loads and checks the corpus at startup.
- Contamination canary for template set v1 (`canary` in `set.toml`): a
  leading Tera comment in every template file, and an HTML comment in every
  rendered page, never part of the visible text.
- htmx placeholders in the outlet and investor-relations site wrappers:
  each site loads htmx from its own host and lazy-loads widgets (comments,
  more stories, video, ad slots, paywall meter, newsletter, audio,
  recommendations, stock quote) from same-host paths. A parser that runs no
  JavaScript sees only loading placeholders, as on modern sites. The
  partials are not served yet; no placeholder carries article content.
- Filings carry `period_end` (fiscal quarter end, always before the report
  date), `operating_income`, `income_tax` and `net_income` (losses
  untaxed). Statement line items (cost of revenue, R&D, SG&A) split costs
  by a per-company profile drawn from the new `Disclosure` RNG domain,
  stable across quarters without being stored.
- `MediaItem::outlet` (internal): the site a page appears on.
- `Date::end_of_month`, `Date::add_months`, `Date::long`, `Weekday::name`.
- `starter_events` example: renders events against the real world into
  `runs/starter-events/` for reading, one file per page.

- Deterministic RNG (`rng`): master seed → SHA-256-derived ChaCha8 key →
  addressed `(domain, entity)` sub-streams. Same seed always reproduces the
  same values, independent of entity count or draw order. Known-answer
  vectors cross-checked against an independent from-spec ChaCha8.
- Baseline ingest (`baseline`): loads `config/baseline/v1/*.parquet` (Nasdaq hourly
  bars through the 2026-12-09 close) with fail-fast schema/value validation;
  strips the `.US` ticker suffix; parsed data is immutable.
- Schema §2–§5 as hidden state: `market` (`TickerState`, `HourlyBar`,
  `IntradayProfile`), `corp` (`CorpState`, filings, sectors), `politics`
  (`PoliticsState`, `GovState`, contracts), `events` (`EventRecord`,
  `MediaItem`). §1 and §6 are deferred.
- Calibration (`calibration`): winsorized daily drift/volatility, market
  beta and intraday volume/variance profile from 2026 baseline history.
- Observation boundary (`public`): two outbound channels only: raw market
  data (quotes, hourly bars) and Tera-rendered documents. No structured
  fundamentals, politics, sectors, estimates or alignment ever leave the
  engine; sealed `Publishable` trait; no internal ids; `as_of` disclosure
  timing.
- Document rendering (`render`): Tera with `preserve_order` (deterministic
  map iteration), mandatory autoescaping, strict undefined variables, and
  sorted directory loading.
- Sector assignment (`sectors`): baseline corporations grouped by
  co-movement (market-residual returns, seeded spherical k-means); names
  drawn from a seeded pool; thin histories get a seeded random sector.
- Private corporations (`private`, `[private]` in `world.toml`, 500 in the
  dev config): hidden, unlisted, never reporting. Sized from a random
  same-sector public peer and clamped to that sector's public net-worth
  range; they compete with public firms for sector demand by `net_worth`.
  Public sentiment and other latent traits apply to them too.
- `net_worth` on every corporation (public: implied from dollar volume and
  `public_daily_turnover`); market share is net worth within the sector.
- Quotes carry the listed company's sector next to its ticker.
- `World::initialize`: every baseline ticker enters round 1 as a listed,
  tradable corporation at its final real close; state fingerprint for
  determinism tests.
- Time (`clock`): canonical UTC `SimTime`, hourly 24-hour clock (events and
  media at any hour), Nasdaq session calendar, Warsaw→UTC baseline mapping.
- `config/world.toml` run configuration (seed, calibration, initial
  conditions); unknown keys rejected. Its first key is a required,
  non-empty `config_version`.
- `clippy.toml` determinism guards: bans `HashMap`/`HashSet`, entropy-seeded
  and ad-hoc RNGs, and `SystemTime::now`.
- Tests: unit tests, golden determinism suite with pinned fingerprint,
  baseline-ingest fidelity, visibility boundary, and an opt-in real-data
  test (`cargo test --release --test real_baseline -- --ignored`).

### Changed

- Released pages drop their HTML: after a document is pushed,
  `World::release_html` frees it, and `MediaItem` keeps only its `title` and
  `html_sha256` (`html` is now `Option` and not serialized). The state
  fingerprint folds the append-only event and media logs into cached,
  chained digests, and URL and per-outlet indexes replace whole-log scans,
  so memory and per-tick time stay flat over long runs.
- `config/world.toml` is 0.3.0: `[scaffold]` is replaced by `[events.*]`.
- Golden values updated (`GOLDEN_SEED_42`, `GOLDEN_EVENTS_SEED_42`, the tick
  chain head, and a new 30-day run chain): the earnings notice kind and
  tiers change the world state.

- `[run] ticks` is replaced by `[run] days` (1–3653, default 1), and
  `[starter] rounds` by `[scaffold] events_per_tick` (0–5). The binary no
  longer emits starter events at startup; `Newsroom::emit_starter_rounds`
  stays for the `starter_events` example and tests. `config/world.toml` is
  0.2.0: `days = 1`, `events_per_tick = 1`.
- Golden tick-chain head (`tests/ticks.rs`) updated: its 24 ticks now
  include a scaffold session, so the state changes on session hours.
- `tera` built with `preserve_order` so rendered documents are identical for
  identical seeds.

- `serde_json` built with `float_roundtrip` so published floats parse back
  bit-exactly.

### Removed

- `[scaffold] events_per_tick` and the scaffold event loop; the scheduler
  replaces them.

- `subtle` dependency. The engine is publish-only: it signs batches and
  never verifies a received secret, so it needs no constant-time compare
  (the exchange does the verifying). The BSD-3-Clause license allowance in
  `deny.toml` stays, now justified by parquet's compression codecs.

### Fixed

- Publisher tests no longer read `/dev/urandom`. Their HMAC keys now come
  from a seeded `SeedTree` stream, so the tests run on every platform,
  including Windows.

