# Changelog — Financial World Model

**Stack-release changelog** for the repository, in digest style: it records
repo-level releases — the shipped component versions, breaking changes pulled
through from the parts, and repo-level entries. Per-part detail lives in each
component's own changelog:

[engine](engine/CHANGELOG.md) · [exchange](exchange/CHANGELOG.md)

Changelogs are **edited directly**: each part keeps its own `CHANGELOG.md`
(Keep a Changelog sections under `[Unreleased]`), and this root file records
repo-level releases. Component versions follow [SemVer](https://semver.org).

## [Unreleased]

- harness, benchmark: Python code style and types are enforced. Both
  projects lint and format with Ruff and type-check with mypy in strict
  mode; CI runs all three. `benchmark/` is now its own uv project
  (`pyproject.toml`, `uv.lock`, `.python-version`, `scripts/`) with no
  runtime dependencies yet.
- engine: an event scheduler replaces scaffold events. Every public
  company reports earnings every 63 sessions, after a date notice; other
  kinds fire as Poisson draws weighted by hour of day. Events carry a tier
  (Routine, Notable, Major) that sets their news coverage. Released pages
  drop their HTML, so memory and per-tick time stay flat
  (`config/world.toml` 0.3.0).
- docs: `docs/simulation-math.md`, a living reference for the engine's
  equations.
- engine: runs tick by tick until a deadline counted in calendar days
  (`[run] days`) or a stop signal, logging every tick, with scaffold
  market bars and one scaffold event per tick (`config/world.toml` 0.2.0).
  `docker compose stop` now ends a run cleanly with a summary.
- engine: drops the unused `subtle` dependency and updates the
  `prometheus` note to the push-only metrics design (§8).
- engine: the clock moves. The engine advances `[run] ticks` simulated
  hours (copy-forward state for now), records a tick hash chain, and
  publishes to the exchange tick by tick.
- docs: the technical document moves to `docs/technical.md`; every
  reference across the repo points there. References to the retired design
  doc (`financial_world_model.md`) are removed, and its `design §` cross-
  references now point to the matching technical-doc sections (§4.1, §7.1).
- stack: first runnable Docker Compose stack (`docker-compose.yml`):
  engine and exchange images, an internal-only network between them,
  publish token and key as docker secrets, and the exchange admin page on
  `127.0.0.1:8080`. The engine emits its starter events at startup and
  pushes them; the exchange ingests and lists them.
- docs: `CONTRIBUTING.md` states supported platforms: the stack runs only
  under Docker Compose; Windows is out of scope.
- docs: `technical_document.md` rewritten (v2, same section numbers) with
  the exchange-hosted mock web, agent tools and limits, access model,
  per-turn prompt and memory notes, operator metrics, run plan
  (3 × 8.5-year runs, short-term score at 4.5 years) and deferred scoring
  principles; `benchmark/README.md` mirrors its §11.
- repo: `benchmark/` is a separate Python project that scores finished,
  hashed run archives; the harness only runs the agent loop. The planned
  `arena.toml` is replaced by `model.toml` (`AGENTS.md`, `CONTRIBUTING.md`).
- config: `config/model.toml` stub for benchmark-run settings, with the
  settled tool limits, memory cap and a versioned `[prompt]` section for the
  system prompt; template set and baseline live under
  `config/templates/v1/` and `config/baseline/v1/`.
- engine: deterministic seeded RNG, baseline Parquet ingest, schema §2–§5
  world state, co-movement sectors, hidden private corporations, two-channel
  public boundary (market data + rendered documents), `config/world.toml`.
- engine: five starter events, each published as primary-source documents
  (10-Q, press release, public law, award notice, poll topline, data
  release) and covered by multiple fictional news outlets with generalized
  figures and realistic page clutter (template set v1,
  `config/templates/v1/`).
