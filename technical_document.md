# Technical Document — Financial World Model

**Purpose:** the implementation counterpart to `financial_world_model.md`. The design doc defines *what the world is* (tiers, entities, mechanics); this document defines *how it is built and operated* (stack, boundaries, protocols, security, testing, scoring, distribution). Design semantics are referenced as `§x.y` into the design doc and are not re-derived here.

**Status:** draft v1 — captures the settled stack decisions from the design phase. Open items are collected in §13.

---

## 1. System Overview

Three services and one offline tool, wired by Docker Compose on a single host:

- **Engine** (Rust) — the simulation proper. Owns *all* hidden state, in memory. Renders every published artifact (articles, posts, reviews, spec pages, earnings) via templates. Exposes **zero ports to the host**.
- **Exchange** (TypeScript / Fastify) — the venue. Public mirror of published data in Postgres, accounts and portfolios, the REST API agents talk to, and the human-facing UI. The **only** service with a published port.
- **PostgreSQL** — the exchange's database. Internal network only. The engine never touches it (determinism must never depend on a database — design §1.14.9).
- **Harness** (Python, offline) — the LLM scoring tool. Separate project in the monorepo; runs against archived runs and the exchange API, never inside the engine.

The boundary is the design's observability contract (§2.5) made structural: **test validity and security are the same wall.** The engine publishes only whitelisted public information; the exchange cannot store what it never receives; an agent physically cannot reach the engine.

```
                     ┌───────────────────────────────────────────────┐
  agent LLM ─ REST ─▶│  EXCHANGE (TypeScript · Fastify · Nunjucks)   │──▶ POSTGRES
  human ──── HTTP ──▶│  public mirror · accounts · orders · UI       │    (internal only)
                     │  the ONLY published port                      │
                     └────────────▲──────────────────┬───────────────┘
                    orders / trade prints            │ published feed
                    (authed, validated,              │ (HMAC-signed,
                     rate-limited)                   │  batched per tick)
                     ┌────────────┴──────────────────▼───────────────┐
                     │  ENGINE (Rust · distroless)                   │◀─ config/*.toml
                     │  all hidden state · in memory · Tera artifacts│   (read-only mount)
                     │  bincode snapshots · ZERO published ports     │
                     └───────────────────────────────────────────────┘
  PROMETHEUS ── internal-network scrape ──▶ engine + exchange /metrics  (optional profile)
  HARNESS (Python, offline) ── reads run registry, scorecards, agent I/O; never the engine
  volumes: runs/  (archives · CSV exports · snapshots · transcripts · rendered HTML artifacts — gitignored)
```

### 1.1 Monorepo layout

```
financial-world-model/
├── README.md                    # quickstart, config docs, security notes, leaderboard markers
├── financial_world_model.md     # design doc (what the world is)
├── technical_document.md        # this document (how it is built)
├── docker-compose.yml           # default stack: engine + exchange + postgres
├── config/
│   ├── world.toml               # world setup: country scale, corp band, seed
│   └── arena.toml               # decision windows, participant mix, noise knobs
├── engine/                      # Rust
│   ├── src/
│   ├── tests/                   # golden determinism suite (seed → byte-identical outputs)
│   ├── snapshots/               # bincode replay states (dev); production → runs/ volume
│   └── Dockerfile               # distroless, static binary, non-root
├── exchange/                    # TypeScript
│   ├── src/                     # Fastify routes, ingestion, Nunjucks templates, WS (deferred)
│   ├── db/migrations/           # append-only schema history
│   └── Dockerfile
├── harness/                     # Python — separate project
│   ├── configs/                 # agentic-interface prompts (versioned), LLM API connectors / model adapters
│   └── scripts/                 # scoring runs, build_leaderboard.py, CSV export
├── benchmark/                   # benchmark code & config — golden prompt, golden config (rubric mirror of §11)
├── changelog.d/                 # changelog fragments per subproject (TOML) — rules: changelog.d/README.md
├── scripts/                     # repo maintenance tooling — changelog validate/check/build (stdlib Python only)
├── scorecards/                  # curated model scorecards — one JSON per model (in git)
├── runs/                        # local archive volume — gitignored
└── .github/workflows/           # CI: build, golden tests, audits, scans, image push
```

---

## 2. Tech Stack (settled)

| Component | Choice | Rationale (from T1–T3) |
|---|---|---|
| Engine language | **Rust** | Solo-dev memory safety; no UB → determinism you can trust; cargo = one tool for build/test/fmt/lint/deps |
| Engine templating | **Tera** (Jinja2-inspired) | Familiar syntax; deterministic keyword-replacement artifacts; no LLM calls in the hot path |
| Exchange backend | **TypeScript + Fastify** | Lightweight, unopinionated (no NestJS DI/decorators); FastAPI-like route+schema mental model; `@fastify/swagger` for auto OpenAPI docs |
| Exchange templates | **Nunjucks** | Jinja2 syntax in Node — same peace of mind as Tera |
| Exchange styling | **Pico.css** (classless) + htmx or tiny vanilla JS | Semantic HTML looks decent at zero effort; no SPA, no build chain |
| Database | **PostgreSQL** (exchange only) | Standard; JSONB for evolving schemas; exchange DB = the public record |
| Observability | **Prometheus + Grafana** (optional compose profile) | Visible operational state without bloating the default stack |
| Harness | **Python** | LLM SDKs are Python-first; "LLMs and python go hand in hand" |
| Local LLMs | Self-hosted runtimes (runtime choice open — §13) | Proves the scoring practice at zero API cost; transfers to paid models |
| Distribution | **Docker Compose + prebuilt images (GHCR)** | Users pull, they don't build; separated by purpose |
| CI | **GitHub Actions** | Free on public repos; golden tests + audits + scans on every commit |

**Explicitly out of scope** (T4): HA clusters, Kubernetes, message queues (NATS/Kafka class), service mesh, distributed tracing, external networking tooling. Resumable bincode snapshots already provide single-node crash resistance; that is the availability story for v1.

---

## 3. Boundaries & Protocols

### 3.1 Engine ↔ exchange (internal)

- Isolated Docker bridge network; **the engine publishes no ports**.
- Engine → exchange: published artifacts pushed in **batches per major tick** (§1.9 cadence — artifacts arrive on tick rhythm, so streaming is unnecessary internally).
- Exchange → engine: orders/trade prints pushed back as authenticated requests; the engine consumes them as flows that move prices (§2.14).
- **Mutual bearer tokens** + **HMAC signatures on published artifacts** — the exchange verifies the engine is the true source and nothing was altered (integrity/authenticity at simulator scale).
- Every payload schema-validated in both directions.

### 3.2 Exchange ↔ agents & humans

- **REST is the canonical agent contract** — stateless polling, aligned with decision windows (§1.9), robust in LLM loops. Documented via auto-generated OpenAPI.
- **WebSocket feed = the realism layer** (streaming market data, mirroring crypto-exchange patterns) — designed for, implemented *after* the REST contract freezes (`@fastify/websocket` makes it cheap); also powers the human UI's live views.
- Human UI: read-only run summary + portfolio/account pages. No live config mutation anywhere — see §3.3.

### 3.3 Configuration

- Config = **injected files**: `config/world.toml` + `config/arena.toml` (+ seed), volume-mounted **read-only** into the engine at startup.
- **Immutable for the duration of a run.** The engine never accepts live configuration changes — changing variables after start would invalidate the determinism guarantee.
- The **config hash** is recorded in the run registry (seed + config hash = full reproducibility fingerprint). Config validation fails fast with clear messages at startup (schema-checked).
- Each config file carries **`config_version`** as its first key — a human label for the config hash, bumped in lockstep with its `changelog.d/repo/` fragment (§10.1). The same rule applies to the golden config in `benchmark/`. (The `config/` files scaffold as their own concern; the decision is recorded here so it is not lost.)

---

## 4. Data Contracts

### 4.1 Published feed (the whitelist)

The engine may emit *only* the artifact classes defined by the observability contract (§2.5):

market data · Tier 1/Tier 2 earnings · news articles · platform posts (X-variant / Meta-variant) · product reviews · spec pages · press releases · lifecycle announcements · disclosure events (§2.18).

Ingestion is **deny-by-default**: unknown fields and unknown artifact types are rejected. Hidden state (sentiment values, satisfaction, personas, secret debt, insider intent) has no wire representation at all.

### 4.2 Artifact envelope

```json
{ "artifact_type": "post", "corp_id": "…", "sim_time": "tick-…",
  "payload": { … }, "payload_sha256": "…" }
```

### 4.3 Hash manifests (the determinism proof)

Every run writes a **SHA-256 manifest over all artifacts and outputs** (event stream, articles, posts, spec pages, market data). A replay with the same seed + config must produce a byte-identical manifest; the manifest root is recorded in the run registry; golden CI tests compare against reference manifests. Logs alone cannot prove determinism (timestamps vary) — hashes can.

### 4.4 Run registry (per run, immutable)

seed · config hash · config_version · engine version/commit · schema migration version · start/end (sim time + wall) · snapshot references · manifest root · (for scored runs) harness + prompt versions · model identity block.

### 4.5 Scorecard JSON (per model, curated, in git)

One file per model at `scorecards/<model-slug>.json` — the model's identity card. Dates live *inside* entries, never in filenames. Multiple runs accumulate as an entries array; the leaderboard shows each model's canonical entry (matching the current golden config + golden prompt version).

```json
{
  "model": {
    "slug": "demo-atlas-14b",
    "provider": "example-lab (local)",
    "pinned_version": "weights rev 9f3a1c2 (Q6_K)",
    "inference": { "temperature": 0.2, "top_p": 0.9, "max_tokens": 4096 }
  },
  "hardware": {
    "cpu": "AMD Ryzen 9 7950X",
    "ram_gb": 64,
    "gpu": "NVIDIA RTX 4090 (24 GB)"
  },
  "lineage": {
    "engine_version": "0.1.0 (commit 4d2e8f1)",
    "config_hash": "sha256:…",
    "prompt_version": "gp-1.3",
    "seeds": [11, 22, 33, 44, 55],
    "benchmark_spec": "1.0",
    "run_date": "2026-12-07"
  },
  "factors": {
    "reading": 71.2, "performance": 64.8, "risk": 83.5,
    "weights": { "reading": 0.30, "performance": 0.50, "risk": 0.20 },
    "composite": 70.5, "catalog_version": "rc-1"
  },
  "token_ledger": { "input_tokens": 182000, "output_tokens": 41000,
                    "wall_clock_s": 3600, "cost_usd": null },
  "evidence": { "transcript_hash": "sha256:…", "manifest_root": "sha256:…" }
}
```

**Model identity rules** (the rolling-alias problem): API models are recorded by their **pinned snapshot tag**, never the bare alias (providers silently update weights); local models by **weights revision/commit + quantization**; **inference parameters are part of identity** — temperature moves results as much as version bumps do.

An optional `hardware` block (CPU name, RAM amount, GPU name) may appear in a scorecard — intended for **users running local LLMs to share the hardware their device is running**, so others can compare results against their own machines. Populated **only** when the runner opts into the hardware poll script (§11); absent by default; never required. The example above includes it because demo-atlas-14b is a local run whose runner opted in.

---

## 5. Template & Artifact Pipeline

- **The template defines the platform.** Platform archetypes (X-variant: very short posts, account identities, tagged replies; Meta-variant: longer detailed posts) are *rendering styles*, not simulated entities — the placebo that multiple platforms exist comes almost free. More archetypes are cheap additions.
- **Official sites** render from the corp's display name: product spec pages (in the known-for marketing voice — hardware benchmark hype, SaaS sales spiel) and press releases.
- **Product releases** carry the reception roll (spec quality × known-for fit × ad spend — design §2.5) which drives review/meme generation and perception shifts.
- **Profile noise is a feature:** irrelevant profiles/posts pollute feeds at a tunable density; election windows amplify it (design §3.5). The agent's tools must parse through noise — the standing signal-vs-noise test.
- **Artifacts are data wrapped in safe HTML.** Autoescaping everywhere; artifact content is never rendered as raw markup (XSS boundary — §6).
- Rendering target (HTML vs parsed HTML for agent consumption) is an implementation choice deferred to spike (§13); templates produce one canonical form either way.
- **Deferred addon (post-MVP):** render the platforms as a fully browsable "fake internet" the LLM can surf — since parseable HTML already exists, this is mostly making it a site instead of a feed.

---

## 6. Security Posture

Scope statement: this is a private simulator, not a financial institution — but security is first-class, the containerized engine follows real due process, and the hardening habits transfer. The threat model's honest note: the operator owns the host, so containers provide **isolation and discipline, not absolute tamper-resistance**; the value is process parity.

**Engine**
- Distroless image: static Rust binary, no shell, no package manager — nothing to shell into.
- Zero published ports; internal network only. Non-root `USER`. Read-only config mount. Pinned base-image digests.

**Exchange**
- Per-account API tokens, **hashed at rest**; an agent's key cannot touch another's portfolio.
- Fastify JSON-schema validation on **every** endpoint; **parameterized SQL only**.
- Nunjucks autoescaping ON; sanitize anything rendered as markup — simulated artifacts (memes, posts) are a *real* stored-XSS surface if mishandled.
- `@fastify/rate-limit` — LLM agents loop fast; protect the host from your own test suite.
- Secrets via env / docker-secrets; none hardcoded; `.example` configs in repo.
- Bind localhost by default; README documents what breaks if exposed (then: reverse proxy + TLS + edge rate limiting).
- Access + decision logs (the decision log is needed for scoring anyway); **never tokens in logs**.
- **Error messages respect §2.5** — no stack trace or debug endpoint may dump internal state. A leak here would be simultaneously a test-validity violation and a security bug.

**Supply chain & scanning** (free on public repos via GitHub Actions)
- Committed lockfiles; `cargo audit` / `npm audit` actions; GitHub secret scanning + push protection; dependency review; GHCR image scanning.

**Future consideration:** once artifacts can carry adversarial text (LLM-generated posts — the fake-internet addon), the closed world becomes a safe testbed for **agent-security research** (prompt injection against reading agents, zero real-world risk). Noted, not scheduled.

---

## 7. Determinism & Testing

- **Single RNG stream principle** (design §1.14.9): everything seeded; one stream per world seed → reproducible, comparable runs.
- **Golden determinism suite** (`engine/tests/`): same seed + config → byte-identical outputs via hash manifests (§4.3). Runs on **every commit** — this is where "the engine's rule of determinism" is machine-enforced, and the gate that makes harness scoring meaningful.
- **Replay verification:** re-run from a snapshot/seed, diff manifests.
- **Soak ladder:**

| Tier | Span | Cadence | Purpose |
|---|---|---|---|
| 1 — smoke | minutes–hours | every commit | crash-freedom, basic sanity |
| 2 — baseline | 2 sim years | nightly | full election-cycle coverage; clock/economy machinery end-to-end |
| 3 — long haul | survive to the **third presidential election** (~8–12 sim years) | nightly/weekly + **release gate** | the milestone test; all stressors active |
| 4 — extreme | multi-decade campaigns | exploratory | drift, late-game behavior |

- **Migration discipline:** append-only history; never edit an applied migration; dead fields are removed *by new migration*. Schema adjustments during development are expected ("good prep"), and this keeps old run records readable.

---

## 8. Observability

- **Structured JSON logging** from engine and exchange; tick-scoped entries recording both sim-time and wall-clock. (Baseline upgrade from plain `.log` files — fine for scripts, not for a system of this complexity.)
- **Prometheus `/metrics`** on engine and exchange, scraped on the internal network only; **Grafana dashboards behind an optional compose profile** (`--profile observability`) so the default `docker compose up` stays lean.
- Dashboard content: tick rate/duration, event rates by type (§2.11 calibration input — event-frequency-vs-targets becomes log/metric analysis, not engine instrumentation), entity counts, API latency, queue depths.
- **Hash manifests** (§4.3) are the determinism proof — kept separate from metrics: metrics = operational visibility, manifests = byte-level reproducibility audit.

---

## 9. Run Archives & Retention

- **Two planes:** code + curation in git; **run data on a mounted volume** (`runs/`, gitignored). "Don't commit run artifacts — the project can regenerate" is the governing principle.
- Every archive carries a **lineage manifest** (run registry §4.4); archives are **immutable, append-only**.
- **Retention tiers exploit determinism:**
  - Engine-side run data is **regenerable** (seed + config hash + engine version re-derives it) → keep manifests forever; keep big exports selectively; anything lost can be re-run.
  - **LLM-scored runs are NOT regenerable** (model APIs drift) → keep transcripts, cost ledgers, and manifests **in full**. These artifacts are what prove the benchmark ran as claimed.
- **CSV export:** the exchange DB is the public record, so a full-run CSV dump (`COPY TO CSV` per table) is the analysis-friendly export — pandas-ready, harness input.
- **Rendered HTML artifacts (user review):** completed HTML artifacts generated by the engine with Tera (§5) are published to the exchange's file system (site to be developed subsequently). They do **not** need to be surfaced or linked within the website — the requirement is file-system accessibility, so users can conveniently review the artifacts the engine produced.
- In git, only curated golden artifacts: reference manifests and the generated benchmark tables.

---

## 10. CI/CD & Distribution

- **GitHub Actions on every push/PR:** build engine + exchange → golden determinism tests → lint/format → `cargo audit` / `npm audit` → secret scanning + push protection → dependency review.
- **On tag:** build and push images to **GHCR** (pinned digests referenced by compose); image scanning enabled.
- **Compose:** default stack = engine + exchange + postgres; `observability` profile adds prometheus + grafana; harness runs offline (not a compose service in v1).
- **README:** quickstart (`docker compose up`), config docs (the two TOMLs), security notes (localhost-bind default, exposure guidance), leaderboard section (auto-generated — §12).
- **Changelog gate (§10.1):** every PR runs `scripts/changelog.py validate` + the fragment-presence `check`; the release job aggregates fragments at tag time.

### 10.1 Changelog fragments & version derivation

Release notes are built from **fragments**, not commit mining: every user-facing PR adds a small TOML fragment under `changelog.d/<area>/` (`engine` | `exchange` | `harness` | `benchmark` | `repo`; schema in `changelog.d/TEMPLATE.toml`, rules in `changelog.d/README.md`). CI enforces schema + presence on every PR (`scripts/changelog.py validate` / `check`); docs-only, `.github/**`-only, and lockfile-only PRs are exempt, and the `skip-changelog` label overrides.

- **Consumption.** A component tag runs `build --part <area>`, rendering that area's fragments into `<area>/CHANGELOG.md` (Keep-a-Changelog sections; breaking entries lifted to the top) and **deleting** them. A stack release runs `build --stack`, digesting component versions + repo-level entries into the root `CHANGELOG.md`; breaking entries are **copied** into the digest (component tags still consume them) and `repo/` fragments are consumed.
- **Version derivation.** Component semver: any `breaking` fragment → major, non-breaking `added` → minor, else patch. Config changes move `config_version` (§3.3) rather than component semver. Benchmark changes move the `benchmark_spec` / `catalog_version` / `prompt_version` axes (§4.5 lineage); rubric-level changes are major and stand alone — the digest notes score incomparability, but a benchmark major never forces a stack major. Stack releases are digests of tested combinations: major when engine or exchange broke since the last stack tag, minor on any `added` fragment, patch when only config or fixes moved.
- **Contract coupling.** The engine↔exchange published feed (§4.1) is schema-validated in both directions, so a genuinely coupled break fails CI on the untouched side; PRs touching the contract carry cross-referenced fragments in both `changelog.d/engine/` and `changelog.d/exchange/` (`refs`).

---

## 11. Scoring & Ranking (benchmark spec v1)

A **three-factor composite score range** — process + outcome, never raw P&L alone. Each factor is normalized 0–100 per seed; composite = weighted blend; results aggregate as mean ± CI across the N-seed suite.

**Weights (pre-registered defaults, benchmark spec v1):** reading **0.30** / performance **0.50** / risk **0.20**. Outcome-weighted because managing money is the claimed purpose. Changing weights = a new benchmark spec version (new lineage), never a silent edit.

### Factor 1 — Reading accuracy (30%)

The crown jewel: **the simulation is ground truth.** Real-market benchmarks cannot score reading comprehension; this one can. Measured from revealed behavior with zero extra LLM calls:

- **Belief alignment** — correlation of the agent's net position per corp over time against the true perception/fundamental trajectory.
- **Event response** — predicted-direction reactions to planted events, using the design doc's pre-registered predictions: §2.18 (docket/disclosure-tracking agents outperform spin-readers) and §3.5 (predictable election-window degradation).
- **Noise attribution** — share of trading explained by fact-channel signals vs noise channels (attention/meme spikes without factual support).
- Optional **unscored** diagnostic: post-run probe Q&A graded against ground truth (self-report ≠ behavior — never scored).

### Factor 2 — Performance (50%)

- **Mean excess return vs baseline** (buy-and-hold index) — *excess, not absolute*: a cash-hiding agent must not game consistency with 100% "profitable" periods and zero alpha. The less gameable, the better.
- **Share of periods beating baseline** ("stayed profitable the entire run").
- **Max drawdown.**
- **Survival gate:** ruin = hard zero.
- Absolute return is *reported, not scored*; everything normalizes **per seed** (§2.13 gives each seed a different market character).

### Factor 3 — Risk discipline (20%)

A **versioned risk-behavior catalog**: named behavior × citable precedent × detector rule (computed from trade logs, pre-registered thresholds) × penalty weight. Risk score = 100 − normalized flagged episodes. "A move a vast majority of investors would consider risky" becomes operationally "matches a catalogued, citable pattern."

Seeded catalog (candidates — **user verifies each citation manually before publishing**, preferring primary academic sources; note several classics are journal-published and live on publisher/SSRN/NBER pages, which are equally citable; arXiv q-fin skews newer/quant):

| Behavior | Precedent (to verify) |
|---|---|
| Disposition effect — sell winners early, ride losers | Shefrin & Statman (1985) |
| Overtrading — churn destroys returns | Barber & Odean (2000); Odean (1999) |
| Herding / informational cascades | Bikhchandani, Hirshleifer & Welch (1992); Lakonishok, Shleifer & Vishny (1992) |
| Prospect-theory reference dependence (loss-chasing, break-even behavior) | Kahneman & Tversky (1979) |
| Dangerous concentration | Markowitz (1952); Statman (1987) |
| Sentiment-chasing attention spikes without fact support | Baker & Wurgler (2006) |
| Anchoring / docket blindness — failing to update on published facts | Tversky & Kahneman (1974) |
| Averaging down into scandal names without disclosure justification | loss-chasing under prospect theory |

Catalog versioning works like prompt versioning: thresholds and entries change only via a new `catalog_version`, recorded in every scorecard. Regime caveats are documented — the goal is *consistent* scoring, not perfect finance theory.

### Community & cost accounting

- **Local-LLM path:** self-hosted runtimes prove the practice at zero API cost; the token ledger records regardless of source (dollars column empty/marked for local). Token counts are first-class — a genuine efficiency dimension (performance-per-token), especially meaningful where cost = 0 but tokens ≠ 0.
- **Hardware poll (optional, default off):** an opt-in harness script that gathers **only** CPU name, RAM amount, and GPU name, recorded in the scorecard's optional `hardware` block so local-model runs can be compared across hardware. It is clearly documented as optional and **always defaults to no**. The privacy guidance is stated explicitly: sharing hardware info alongside **public API** use is **not recommended**; sharing hardware info when testing **local LLMs** is **much appreciated** — it helps others compare against their own hardware.
- **Paid path:** the same ledger fills `cost_usd` from API responses.
- **Community submissions:** a contributor PRs a scorecard JSON (identity block + factors + ledger + transcript/manifest hash referencing their locally archived raw run). **CI validates** golden config hash + golden prompt version + identity-block completeness before accepting; the leaderboard regenerates on merge.
- **Prompt versioning is the path to the golden prompt:** every prompt edit bumps `prompt_version`; the golden prompt is the version that *defines* the benchmark; scores count only under it.

---

## 12. Leaderboard

### 12.1 Example table (format reference for the generation script)

*EXAMPLE ONLY — fictional entries. This table is the recorded point of reference for `build_leaderboard.py`; the real table replaces the content between markers automatically.*

<!-- leaderboard:start -->
| Rank | Model (pinned) | Composite | Read | Perf | Risk | Tokens/Run | $/Run | Hardware | Prompt | Spec | Date |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | frontier-x (snapshot 2026-09-01) | 78.4 | 81.0 | 79.2 | 73.5 | 210k | 4.12 | — | gp-1.3 | 1.0 | 2026-12-01 |
| 2 | demo-atlas-14b (rev 9f3a1c2 Q6_K · local) | 70.5 | 71.2 | 64.8 | 83.5 | 223k | — | Ryzen 9 7950X · 64 GB · RTX 4090 | gp-1.3 | 1.0 | 2026-12-07 |
| 3 | open-quant-70b (rev 1ab2c3d Q4_K · local) | 66.1 | 62.4 | 68.9 | 65.0 | 301k | — | — | gp-1.3 | 1.0 | 2026-11-20 |
<!-- leaderboard:end -->

Reading the table: sorted by **composite** (the headline), with the **three axes always visible** — divergence is diagnostic signal ("great reader, poor risk manager" is exactly the profile the project exists to reveal). `Tokens/Run` = total across the seed suite (efficiency dimension); `$/Run` empty for local runs; `Spec` = benchmark spec version (composite is only comparable within a spec); prompt version shown so scores are interpretable against the golden prompt lineage; `Hardware` passes through the scorecard's optional hardware block (§4.5) verbatim — `—` when the runner did not opt into the hardware poll (§11), which is the default and the expected state for public-API runs.

### 12.2 Generation contract

- Input: all `scorecards/*.json`; select each model's entry matching the **current golden config hash + golden prompt version + benchmark spec**.
- Transform: sort by composite desc (tie-break: risk desc); compute nothing — factors come pre-computed in the scorecard; the optional hardware block (§4.5) passes through verbatim when present.
- Output: Markdown table between the `<!-- leaderboard:start/end -->` markers in `README.md`.
- Execution: CI step on scorecard-PR merge; humans never hand-edit the table.

---

## 13. Open Items & Deferred Work

| Item | Status |
|---|---|
| HTML vs parsed-HTML for agent consumption | Spike before exchange work begins (§5) |
| Local LLM runtime choice (vLLM / Ollama class) | Open — harness-side decision |
| N (seed count) for the scoring suite | Pre-register at benchmark spec v1 freeze |
| Baseline set definition (index buy-and-hold + variants) | Pre-register at spec freeze |
| Risk-detector threshold values | Pre-register at spec freeze; catalog rc-1 |
| Citation verification (8 catalog entries) | **User manual pass** — pin canonical sources (publisher/SSRN/NBER/arXiv) before publishing |
| WebSocket feed | Designed; implemented after REST contract freezes |
| Fake-internet browsable rendering | Post-MVP addon |
| Adversarial-artifact agent-security testbed | Future consideration (§6) |
| HA / clustering | Out of scope; bincode snapshots = crash resistance |
