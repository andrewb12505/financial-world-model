# Changelog — engine

Notable changes to the **engine** component, edited directly under
`[Unreleased]`.

Follows [Keep a Changelog](https://keepachangelog.com) and [SemVer](https://semver.org)
(breaking → major, non-breaking addition → minor, else patch).

## [Unreleased]

### Added

- Starter events and wire journalism (`newsroom`, `events::EventKind`):
  earnings report, corporate tax change, government contract award, poll
  release and sector demand shift. Each is drawn from hidden state on its
  own `(Events, event_id)` stream, rendered to an honest, unbiased wire
  story (`TruthUnbiased`, no bias), and applied to state only after
  rendering succeeds. Stories run on the 24-hour clock and become public
  at `published_at`.
- Template corpus in `config/templates/` (`templates_dir` in `world.toml`),
  organised `<channel>/<category>/<kind>.html.tera` with a shared
  `layout/wire.html` layout. The engine loads and checks it at startup.
- `net_income` on filings (after-tax operating income; losses untaxed).
- `starter_events` example: renders events against the real world into
  `runs/starter-events/` for reading.

- Deterministic RNG (`rng`): master seed → SHA-256-derived ChaCha8 key →
  addressed `(domain, entity)` sub-streams. Same seed always reproduces the
  same values, independent of entity count or draw order. Known-answer
  vectors cross-checked against an independent from-spec ChaCha8.
- Baseline ingest (`baseline`): loads `config/v1/*.parquet` (Nasdaq hourly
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
  conditions); unknown keys rejected.
- `clippy.toml` determinism guards: bans `HashMap`/`HashSet`, entropy-seeded
  and ad-hoc RNGs, and `SystemTime::now`.
- Tests: unit tests, golden determinism suite with pinned fingerprint,
  baseline-ingest fidelity, visibility boundary, and an opt-in real-data
  test (`cargo test --release --test real_baseline -- --ignored`).

### Changed

- `tera` built with `preserve_order` so rendered documents are identical for
  identical seeds.

- `serde_json` built with `float_roundtrip` so published floats parse back
  bit-exactly.
