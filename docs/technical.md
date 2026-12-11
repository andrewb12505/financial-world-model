# Technical Document — Financial World Model

**Purpose:** how the system is built and operated: stack, boundaries, the agent's view of the world, data contracts, security, testing, run plan and scoring. Bare section references (`§4.1`) point into this document.

**Status:** v2. This is a full rewrite of the v1 draft, which was removed with the engine reset. The section numbers stay the same as v1, so existing references (`§1`, `§3`, `§4.1`, `§4.3`, `§6`, `§9`, `§10`, `§11`, `§12`, `§13`) still resolve. New material sits in subsections. A decision only goes into this document once it is settled; open items are listed in §13. Expect large rewrites whenever the project hits a hard block or a better idea.

---

## 1. System Overview

Three services and two Python projects. The services run together under Docker Compose on a single host; the harness drives the agent during a run; the benchmark scores afterwards:

- **Engine** (Rust): the simulation itself.
  - Owns *all* hidden state, in memory.
  - Renders every published document as HTML from Tera templates.
  - Pushes market data, documents and operator metrics to the exchange. It never serves the agent.
  - Publishes **zero ports to the host**.
- **Exchange** (TypeScript / Fastify): the agent's whole world. It provides:
  - the REST API for public market data and the agent's own portfolio;
  - **hosting for every published artifact as a mock web**, with fetch, search and error/block pages (§3.4);
  - per-host rate limits;
  - the operator-only view of engine metrics (§8).

  It is the **only** service with a published port.
- **SQLite**: the exchange's database, embedded in the exchange as a single file. There is no separate database service or port. The engine never touches it, because determinism must never depend on a database.
- **Harness** (Python): runs the agent loop during a run (prompt, tools, memory notes, turn archive) and writes its own artifacts. It talks only to the exchange's agent-facing API, never to the engine. It does no scoring.
- **Benchmark** (Python, `benchmark/`): a separate project that runs **after** the engine, exchange and harness cycle is complete and every subproject's artifacts have been created and hashed. It:
  - holds the benchmark's official versioned configs (golden prompt, golden config);
  - owns reading every artifact it needs from the run archive, verifying them against the manifest first;
  - owns the scoring math and the results (scorecards).

The boundary is the observability contract (§4.1: the engine publishes only the whitelisted feed) made structural: **test validity and security are the same wall.** The engine publishes only public information. The exchange cannot leak what it never receives. The agent cannot reach the engine or any operator route (§3.2, §6).

```
                     ┌──────────────────────────────────────────────────┐
  agent tools ──────▶│ EXCHANGE (TypeScript · Fastify)                  │──▶ SQLITE
   fetch / search /  │  agent API: public market data · own portfolio   │    (embedded file)
   REST (harness)    │  mock web: *.example / *.gov.example hosting,    │
                     │    search JSON, 404/410/429/403 pages            │
  operator ─────────▶│  operator listener: engine metrics + health      │
                     └──────────────▲───────────────────────────────────┘
                                    │ push (outbound from engine only):
                                    │ market data · HTML documents ·
                                    │ metric + health snapshots
                     ┌──────────────┴───────────────────────────────────┐
                     │ ENGINE (Rust · distroless)                       │◀─ config/*.toml
                     │  all hidden state · in memory · Tera documents   │   (read-only)
                     │  ZERO published ports                            │
                     └──────────────────────────────────────────────────┘
  HARNESS (Python): agent loop during the run; writes its own hashed artifacts
  BENCHMARK (Python): after the run; reads all hashed artifacts, scores, writes scorecards
  volumes: runs/ (archives · snapshots · transcripts · memory notes · rendered HTML; gitignored)
```

### 1.1 Monorepo layout

```
financial-world-model/
├── README.md                 # quickstart, security notes, generated leaderboard
├── docs/
│   ├── technical.md          # this document (how it is built)
│   ├── simulation-math.md    # living reference for the engine's equations
│   └── political-content.md  # direction: election window, parties, transcripts, naming/bias rules
├── docker-compose.yml        # default stack: engine + exchange (embedded SQLite)
├── config/
│   ├── world.toml            # world setup: seed, scale, corp band
│   ├── model.toml            # the run's model + benchmark-run settings (§3.3)
│   ├── templates/v1/         # Tera template set v1 + set.toml manifest (§5.3)
│   └── baseline/v1/          # baseline dataset v1 (Nasdaq hourly parquet)
├── engine/                   # Rust: src/, tests/ (golden determinism), examples/
├── exchange/                 # TypeScript: Fastify routes, mock-web hosting, search
├── harness/                  # Python: agent loop, tools, turn archive
├── benchmark/                # Python: official versioned configs, artifact reading, scoring math + results; rubric mirror of §11
├── scorecards/               # curated scorecards, one JSON per model (in git)
├── runs/                     # local run archives (gitignored)
└── .github/                  # CI, CODEOWNERS, PR template
```

---

## 2. Tech Stack

| Component | Choice | Rationale |
|---|---|---|
| Engine | **Rust** | Memory safety without undefined behaviour gives determinism you can trust; cargo covers build, test, fmt, lint and deps |
| Engine templating | **Tera** | Jinja-style syntax; deterministic rendering; no LLM calls in the hot path. Autoescaping is mandatory (template names end in `.html`); undefined variables are errors |
| Exchange | **TypeScript + Fastify** | Lightweight; JSON-schema validation per route; auto-generated OpenAPI |
| Exchange HTML | **Rendered by the exchange in TypeScript** | Search results page, index pages if rendered there, 404/410/5xx and 403/429 block pages. The templating library is open (§13) |
| Database | **SQLite** (exchange only, embedded) | The exchange's database is the public record; a single file in the exchange needs no extra service |
| Observability | **Prometheus + Grafana** (optional compose profile) | Fed by the exchange's operator listener (§8) |
| Harness | **Python** (uv) | LLM tooling is Python-first |
| Benchmark | **Python**, separate project | Scoring runs offline on finished, hashed archives, independent of the stack that produced them |
| Local LLM runtime | Open (§13) | Recorded per run (§4.4) |
| Distribution | **Docker Compose + prebuilt images (GHCR)** | Users pull images; they don't build them |
| CI | **GitHub Actions** | Golden tests, audits and scans on every push |

**Out of scope:** HA clusters, Kubernetes, message queues, service mesh, distributed tracing. Per-turn checkpoints (§7.3) are the availability story.

---

## 3. Boundaries & Protocols

### 3.1 Engine ↔ exchange (internal)

- Isolated Docker bridge network. **The engine publishes no ports** and opens no inbound listener.
- **Engine → exchange (push):** batched per sim tick, outbound from the engine only. Each batch carries:
  - market data;
  - published documents, each with its URL and `as_of`;
  - operator metric and health snapshots (§8).
- Authenticity: mutual bearer tokens, and HMAC signatures on every batch. Every payload is schema-validated, and ingestion rejects unknown fields.
- **Implemented so far: documents** (`engine::publish`; market data and operator snapshots follow).
  - The engine POSTs a `DocumentBatch` (§4.2) to the exchange's ingestion URL with:
    - `Authorization: Bearer <token>`;
    - `X-FWM-Signature: sha256=<hex HMAC-SHA256(key, raw body)>`;
    - `X-FWM-Sequence`.
  - The exchange verifies token and signature on the raw body before parsing, and acknowledges with any 2xx.
  - `sequence` starts at 1 and rises by one per acknowledged batch. An unacknowledged batch is re-sent unchanged under the same sequence, so a repeat is a duplicate.
  - Transport errors, 5xx and 429 are retried with backoff; other statuses fail at once.
  - Plain HTTP only: the stack communicates inside its docker-compose network, so the engine is built without TLS. Authenticity comes from the signature and token.
  - Configuration is deployment, not world, so it comes from the environment: `FWM_EXCHANGE_INGEST_URL` (an `http://` URL; unset = publishing off), and `FWM_PUBLISH_TOKEN` and `FWM_PUBLISH_KEY` (≥ 32 bytes), each also readable from a docker secret via its `_FILE` form. Secrets are never logged.
  - **The exchange's receiving side** (`exchange/src/ingest.ts`) is its own listener (port 8081), reachable only on the compose `internal` network and never published. It reads the same secret pair. In order, it checks:
    1. token and signature on the raw body (401);
    2. strict schema: unknown fields rejected, URLs on reserved `.example` hosts only (400);
    3. each `html_sha256`, and that nothing is published after `as_of` (422);
    4. sequence: a repeat of an accepted sequence with an identical body is acknowledged as a duplicate; a different body, a gap, or a reused URL is a conflict (409). A rejected batch changes nothing.
  - Early variant: the exchange keeps documents in memory, so a restart empties it; persistence comes with the run archive (§9). The engine binary ticks hourly from the day 0 close until the `[run] days` deadline: the 16:00 ET close that many calendar days later (`world.toml`; 365 days from 2026-12-09 ends at the 2027-12-09 close). SIGINT/SIGTERM stop it earlier, honoured between ticks, so a run always ends on a whole tick with a run summary. Each tick the event scheduler decides what fires: every public company's earnings report on its 63-session schedule after a dated notice, and random kinds as Poisson draws weighted by ET hour (`[events.*]`; equations in [simulation-math.md](simulation-math.md)). An event's tier (Routine, Notable, Major) sets its news coverage. Pushed pages drop their HTML in the engine, keeping only the hash. After initialization and after each tick it pushes whatever has been published by then (`as_of` = the tick's time), so documents reach the exchange as simulated time reaches them. Then it exits.
- Whether the agent's orders flow back into the engine and move prices is **open** (§13). It needs an inbound path, which would change §6.

### 3.2 Access model: what the agent can read, write and know

| Surface | Agent access | Route |
|---|---|---|
| Mock-web pages (engine HTML, plus the exchange's own search, index, error and block pages) | **read-only** | `fetch` tool |
| Search results (JSON) | **read-only** | `search` tool |
| Public market data | **read-only** | exchange REST API |
| Its own portfolio: orders, plus portfolio reads | **read + write: the only write path** | exchange REST API |
| Engine metrics, health, ingestion, admin, run control | **invisible and uncallable** | operator listener only |

- Everything the agent shouldn't adjust is read-only, at the API as well: no `PUT`/`POST`/`DELETE` anywhere except the agent's own orders.
- The agent is told about exactly three things: the fetch tool, the search tool, and the REST endpoints for public market data and its own portfolio. Nothing else is listed or documented to it.
- **Operator pages so far** (`exchange/src/admin.ts`, port 8080, published on the host's loopback only): `/` is the admin index and links every admin page; `/artifacts` lists every published document; `/artifacts/<id>` shows one. Their authentication is not built yet; until it is, the separate listener and the loopback-only publish are the boundary, and no agent-facing surface may be added before it lands.
- **Enforcement never relies on the agent not knowing** (§6):
  - operator routes sit on a separate listener and require separate credentials;
  - agent credentials are scoped to public data and the agent's own portfolio;
  - the fetch tool resolves only mock-web hosts.

### 3.3 Configuration

- Config is **injected files**: `config/world.toml` + `config/model.toml` (+ seed), mounted read-only at startup.
  - `world.toml`: the simulated world (seed, scale, corp band).
  - `model.toml`: configurable information for the benchmark run: reasoning mode, decision window, tool limits (§3.5), memory note cap (§3.6), and the system and daily prompts in their own versioned `[prompt]` section, so prompts follow the same TOML convention as the rest of the configuration. Model identity, runtime, context length and sampling settings are not configured: the harness reads them from the API it calls and records them at startup (§4.4).
  - The official values for everything the benchmark controls (tool limits, memory cap, decision window, prompt) live in `benchmark/`'s versioned golden config. A run whose benchmark-controlled values differ from the golden config can't produce an official scorecard.
  - An earlier `arena.toml` (several LLMs competing in one simulation) is dropped: neither practical nor useful for a stable first benchmark.
- Config is **immutable for the duration of a run**; there is no hot reload. A change after start would break the determinism guarantee.
- The config hash is recorded in the run registry. Seed + config hash + template-set version + baseline version together form the reproducibility fingerprint.
- Each config file carries `config_version` as its first key.

### 3.4 The mock web (hosted by the exchange)

**One root URL per authoring entity.** Every entity that authors documents has one consistent host for the whole run, and everything it publishes lives under that host. The host is the author's identity: anything claiming to be from an outlet lives on that outlet's host, and nothing else does.

| Entity | Host pattern | Example paths |
|---|---|---|
| Each news outlet | `<outlet>.example` | `/news/2026/12/10/<slug>`, `/`, `/markets` |
| Each listed company (investor relations) | `investors.<symbol>.example` | `/news-releases/<date>/<slug>` |
| Each company (corporate site) | `<name-slug>.example` | `/` |
| Securities registry | `<registry>.gov.example` | `/filings/<file-no>/<accession>` |
| Legislative record | `<record>.gov.example` | `/bill/<bill>/text`, `/law/<no>` |
| Procurement portal | `<portal>.gov.example` | `/awards/<date>` |
| Each pollster | `<pollster>.example` | `/polls/<date>/<slug>` |
| Statistics bureau | `<bureau>.gov.example` | `/releases/<release-no>` |
| Search engine | `<engine>.example` | HTML results page (the tool uses the JSON API) |

- **Reserved names only** (RFC 2606 / RFC 6761). No host can collide with a real site or with a model's beliefs about one:
  - commercial sites use `.example`;
  - government sites use `.gov.example`, which keeps the visible ".gov" trust signal real sites carry;
  - `.invalid` is used for links that must fail with "could not resolve host".
- Hosts are derived deterministically from the entity, so each is stable for the whole run and identical across runs of the same config.
- Slug collisions on the same host and day get a `-2` suffix. Every link a template emits is built by the same function, so a link to an existing document is always its exact URL.
- **`as_of` gate:** no page, index or search result may show or link to anything published after the agent's current sim time.
- **Noise is inert or real** (§5.2): dead links never carry market-relevant headlines. Every real fact stays reachable by at least one route across turns.
- Accepted future work, in order (§13): htmx-style lazy placeholders; dead links mixed with semi-related real links; front, section and author page snapshots; branded 404/410/5xx pages; "moved" articles; robots.txt, bot challenges, paywall truncation, timeouts and consent walls.

### 3.5 Agent tools (harness)

The tools follow real agent tooling patterns so the benchmark measures realistic behaviour. Every refusal or failure comes back as a normal tool result with an error code and a short message, never as an exception.

- **`fetch(url)`**:
  - The exchange returns `{status, html}`; the tool parses the HTML into JSON for the model. JavaScript never runs.
  - The tool resolves only mock-web hosts (`*.example`, `*.gov.example`). Anything else (the exchange's own hostname, localhost, IPs, real domains, `*.invalid`) returns "could not resolve host".
  - Parsed content has a size cap and a `truncated` flag (cap value open, §13).
- **`search(query, after?, before?, site?, page?)`**: calls a dedicated exchange search endpoint that returns JSON directly, as real search APIs do. Each result is `{title, url, site_name, published, snippet}`, and sponsored entries are clearly marked.
  - Ranking: a query naming a site returns that site's front page first. Matched terms in the title rank above matches in the snippet or body. Recency breaks ties. Filters apply first.
  - Results carry only fields visible on the public page itself, never internal fields (event, template, epistemic label, subjects). This is a deliberate, narrow exception to "only market numbers are structured data".
- **Redirects:**
  - HTTP redirects (301/302/307/308) are followed automatically inside one fetch call. Hops are capped (suggested 5); a loop returns an error result. Each hop counts against the target host's rate limit, but the chain is one call toward the depth limit.
  - Redirects embedded in a page are never followed: a "this article has moved" link, `<meta http-equiv="refresh">`, or a JavaScript location change. Following one is a new call the model must choose to make. The tool may report a meta-refresh target as parsed page data.

**Limits** (static per run, set in `model.toml`; official values in the golden config):

| Limit | Value | Enforced by | Effect |
|---|---|---|---|
| Depth limit | **5 web calls per turn**, fetch and search counted together | harness | Further calls are refused; the model must proceed with what it has read. It counts *total* calls, not consecutive ones, so unrestricted REST calls can't reset it |
| Per-host rate limit | **3 requests per host per turn**, shared across all of that host's paths | exchange | Returns 429 with a block page; the host stays blocked for the agent until the next turn. Optionally, repeat calls to a blocked host extend the block |
| Give-up count | 2 failed attempts per URL per turn (accepted leaning) | harness | The tool stops requesting the URL and reports "gave up after N attempts: <last status>" |
| Backoff | heuristic, inside the tool | harness | Honours `Retry-After` within the turn, retries once on 5xx or timeout, never retries a 404 or robots disallow. The model has no backoff control; the outcome is reported to it |
| Exchange REST (market data, portfolio, orders) | **unrestricted**, outside the depth limit | — | Every call is logged. A very high harness safety ceiling or per-turn wall-clock timeout only stops runaway loops; it must never bind in normal play |

**Shared responsibility:**
- The model is half responsible for its own information gathering. Real information is always findable, but misusing the tools is a valid, scored failure. For example, a model that spams an official site gets rate-limited for the rest of the turn.
- The artifact stays findable and can be fetched on a later turn.

### 3.6 Turns, the daily prompt and memory notes

- **Turn:** one full agent decision line, from the start of the decision window (the daily 3:00 PM ET pause) to the agent's final portfolio actions based on what it learned. All per-turn limits reset at the start of each turn.
- **No running conversation across turns.** Each turn is a fresh prompt containing two parts:
  - a short daily prompt with fixed structure. It discreetly states the sim date and time and that the agent should research and adjust its portfolio as it sees fit. The wording is identical every day apart from the date line, and it is part of the golden prompt (`benchmark/`). It never restates the portfolio or prices: the agent can poll the unrestricted REST API, and choosing to look is part of the test;
  - the memory note the agent wrote at the end of the previous turn.
- **The run horizon is never disclosed.** Knowing how long it has left would be gameable and is irrelevant to managing a portfolio.
- **Memory notes:**
  - The model writes its own note as the last step of a turn. No second model summarizes for it; that would confound whose judgement is being scored.
  - The cap is **4,000 characters by default**, configurable in `model.toml`. It is measured in characters, not tokens, because tokenizers differ between models.
  - A note over the cap is rejected with an error and gets one retry, then it is truncated and `truncated: true` is recorded.
  - If the note is missing (crash or refusal), the next turn starts with an empty memory block plus a fixed "no memory saved" line. The run continues.
  - Every note is archived as its own artifact (§4.6).

---

## 4. Data Contracts

### 4.1 Published feed (the whitelist)

- The engine publishes **only market numbers as structured data**. Everything else is published as **HTML documents** rendered from Tera templates.
- There is **no implanted information**: every document is the honest output of a simulated event, carrying an internal epistemic label that is never published.
- Ingestion is deny-by-default: unknown fields and unknown artifact types are rejected.
- Hidden state (sentiment, satisfaction, personas, secret debt, insider intent, event and template tags) has no wire representation at all.

### 4.2 Artifact envelope

Documents travel in a `DocumentBatch` (`engine::public`); both types reject unknown fields:

```json
{ "sequence": 1, "as_of": "2026-12-10T21:00:00Z",
  "documents": [
    { "document_id": 42, "url": "https://www.ledgerlinewire.example/news/2026/12/10/<slug>",
      "channel": "WireJournalism", "published_at": "2026-12-10T20:41:00Z",
      "html": "<!DOCTYPE html>…", "html_sha256": "<hex sha256 of html>" } ] }
```

The exchange serves each page at exactly its `url`. Paths are unique per host. Market data and operator snapshots get their own batch types when they join the push channel.

### 4.3 Hash manifests (the determinism proof)

- Every run writes a **SHA-256 manifest over every artifact** from the engine, the exchange and the harness.
- A replay with the same seed + config + template set + baseline must reproduce the engine's part of the manifest byte for byte. The harness part (model output) is archived, not regenerable.
- The manifest root is recorded in the run registry. Golden CI tests compare engine output against reference hashes.
- Logs can't prove determinism, because timestamps vary; hashes can.

### 4.4 Run registry and runtime metadata (per run, immutable)

Capture as much runtime metadata as possible. Each run records:

- **Lineage:** seed, config hash, `config_version`, template-set version, baseline-dataset version, engine/exchange/harness versions, golden prompt version and hash, tool schema version, run date, manifest root.
- **Model** and **Runtime** are derived, not configured: the harness reads them from the API it calls and writes them into the registry at startup. Only the reasoning toggle is set in `model.toml`.
- **Model:**
  - name and exact version;
  - weights file hash (e.g. GGUF sha256) and quantization;
  - stated training cutoff;
  - reasoning mode, which must be **on** for every model that supports it (§11.4).
- **Runtime:** inference runtime and version, context length, and sampling settings (temperature, top-p, top-k, repetition penalty, max tokens, sampler seed). These are part of model identity, because they move results as much as version bumps do.
- **Per turn:**
  - tokens in and out, plus reasoning tokens separately;
  - wall-clock latency;
  - tool calls by type and outcome;
  - invalid tool calls;
  - refusals;
  - memory note size;
  - engine health at turn start (§8).
- **Hardware:** OPT-IN only, OFF by default.
  - If enabled: GPU model and VRAM, CPU model, RAM and OS, coarse and anonymous. Never hostnames, usernames, serials or IPs.
  - Recommended when testing local LLMs; not recommended alongside public-API use.
  - Throughput (tokens/s) is recorded either way but never scored: it measures the machine, not the model.

### 4.5 Scorecard JSON (per model, curated, in git)

There is one file per model at `scorecards/<model-slug>.json`. Each file:

- accumulates entries across benchmark versions, with dates inside the entries and never in filenames;
- records **all 3 individual run scores** plus their average and spread;
- carries lineage from §4.4, including run date, template-set version, baseline version and the model's training cutoff (§5.3).

The scoring fields are defined at spec freeze (§11.5). API models are recorded by pinned snapshot tag, never by a bare alias. Local models are recorded by weights hash + quantization.

### 4.6 Turn archive and memory notes

Every turn is archived:
- prompt;
- memory note in and out;
- transcript, including reasoning when exposed;
- tool calls and results;
- REST calls;
- orders;
- metadata (§4.4).

Each memory note is stored as `{run, turn, sim_date, written_at, text, chars, tokens, sha256, truncated}`. LLM output isn't reproducible, so this archive is what makes a run auditable and resumable.

---

## 5. Template & Artifact Pipeline

### 5.1 Documents

- **Primary sources are exact and formulaic**, as the real ones are: company press releases and 10-Q filings, public laws, contract award notices, poll toplines, statistics releases.
  - They are published on the issuer's own host.
  - Figures are derived from the simulated state, and financial statements foot.
- **Journalism is approximate.** Several outlets cover each primary source after a drawn lag.
  - Figures are generalized verbally (two significant figures with hedges; banded verbs of change), never quoted exactly.
- Rendering is two-pass: the body template, then the outlet's site template wraps it.
- All randomness is seeded:
  - numbers come from the events stream;
  - publishing choices from the media stream;
  - company profile details from the disclosure stream.

### 5.2 Noise

Outlet pages carry website fluff: ads, "related" rails, most-read lists, paywall counters, comment counts.

Rails only link the same outlet's earlier articles about other events, `as_of`-gated. Noise is inert (lifestyle, evergreen) or real earlier content, never a fabricated market-relevant claim. The accepted future noise is listed in §3.4.

### 5.3 Template sets, diversity and contamination

- **The current corpus is the starter set:** one source-document set per kind and a few journalism variants per kind.
- **Future diversity goal:** varied skeletons, not unique strings. Over a 10-year seeded run the model must not be able to learn the templating and read pages as fill-in-the-blank forms.
  - Literal repeats are already near-impossible, because names and figures differ.
  - The approach is to compose articles from slots with phrasing banks, plus outlet house style and per-author habits, rather than enumerate whole templates.
  - Repeats are measured by hashing blanked skeletons over long runs.
  - Primary sources are exempt: they stay formulaic.
- **Versioned releases:** template sets and the baseline dataset are released as **yearly versioned sets**. Every scorecard records the set versions and the run date. The benchmark stays fully open and runnable by anyone, and contamination is managed by:
  - **Rotation:** each year's new set is unseen by models whose training cutoff predates its release, which makes it a rolling held-out set without hiding anything.
  - **Canary marker:** a unique canary string in every template file and rendered page, as some public benchmarks use, so training pipelines can filter the corpus and contamination can be probed.
  - **Exposure flag:** when a model's stated training cutoff is later than the template set's release date, the scorecard flags the entry as "may have seen this set".
- **Synthetic identities (approved):** real tickers and company names carry strong priors, and a model with a late training cutoff knows real post-day-0 history that the simulation doesn't follow. So synthetic tickers and names are generated over the baseline data, seeded per run. The baseline file itself stays parse-only and unmodified, so the ground baseline numbers are never lost; the mapping happens at publication.

---

## 6. Security Posture

This is a private simulator, but security is first-class: process parity with real practice is the point. The operator owns the host, so containers provide isolation and discipline, not absolute tamper-resistance.

**Engine**
- Distroless image (`engine/Dockerfile`): Rust binary, no shell, non-root.
- Zero published ports and no inbound listener. It pushes outbound to the exchange only.
- Read-only config mount; pinned base-image digests.

**Exchange**
- **Agent credentials are scoped** to public-data routes and the agent's own portfolio. Tokens are hashed at rest; one agent's key can't touch another's portfolio.
- **The operator listener is separate**, on its own port with its own credentials. A test asserts that every operator route rejects agent credentials.
- **The fetch path resolves mock-web hosts only.** A test asserts that the exchange hostname, localhost, IPs, real domains and `*.invalid` all fail with "could not resolve host". This closes the "guess the URL" route to operator data and the REST API.
- JSON-schema validation on every route; parameterized SQL only; autoescaping on.
- Simulated artifacts are a real stored-XSS surface. They are never interpolated into the exchange's own pages: listings escape every field, and an artifact is only ever served as a standalone document under a sandboxing CSP (opaque origin, no scripts, no network loads).
- Secrets come from the environment or docker-secrets and are never logged. The exchange binds to localhost by default.
- **Error responses respect the observability contract (§4.1):** no stack trace or debug output may reveal internal state. A leak there is both a test-validity violation and a security bug.

**Supply chain:** committed lockfiles; `cargo audit`, `cargo deny` and `npm audit`; `ignore-scripts=true`; secret scanning and push protection; dependency review; GHCR image scanning.

**Future consideration:** once artifacts can carry adversarial text, the closed world becomes a safe testbed for prompt-injection research against reading agents.

---

## 7. Determinism & Testing

### 7.1 Determinism

- **Single-RNG-stream principle:** everything is seeded from the run seed through domain-separated streams. No global or unseeded RNG.
- Every noise decision (which link is dead, which fetch is challenged) is seeded from the seed plus stable inputs such as URL, sim hour and attempt.
- Rate-limit and budget counters depend only on the agent's own calls, so replays match.
- **Golden determinism suite** (`engine/tests/`): the same seed + config gives byte-identical outputs, checked by hash on every commit.
- **Ticks and the tick chain** (`engine::tick`): one tick is one simulated hour. Tick 0 is the initialized world. For now a tick only moves the clock and carries the rest of the state forward unchanged; simulation steps slot into `World::advance_tick` as they are built. Each tick records the state fingerprint and a chain hash, `chain_0 = SHA-256("fwm/tick-chain/v1" ‖ state_0)` and `chain_t = SHA-256(chain_{t−1} ‖ state_t)`. Equal chain heads mean two runs passed through the same states in the same order, without storing every state; any tick can be rebuilt by replay and checked against its recorded fingerprint.

### 7.2 Soak and run ladder

| Tier | Span | Purpose |
|---|---|---|
| 1. Smoke | minutes to hours | Crash-freedom on every commit |
| 2. Benchmark smoke | **3 sim months** | Iterate on the prompt and config; measure tokens and wall-clock time per turn, then extrapolate the cost and duration of full runs (§11.2) |
| 3. Benchmark run | **8.5 sim years** | Full scored run (§11.2); also the release gate for the engine |
| 4. Extreme | multiple decades | Drift and late-game behaviour (exploratory) |

### 7.3 Checkpoint, resume and verification

- **Checkpoint after every turn:** engine snapshot and state fingerprint, exchange state, portfolio, memory note, metadata.
- Every artifact is copied into the run archive and verified by hash.
- After a crash, a run resumes from the last complete turn. The resumed world's fingerprint must match the checkpoint, which determinism makes possible to verify.
- An 8.5-year run is about 2,140 turns and may take days locally, so restarting from day 0 is never acceptable.

### 7.4 Election calendar

The engine follows the **real US election calendar** from day 0 (2026-12-09, just after the 2026-11-03 midterm), with a deliberately simplified Congress:

- President: 4-year term, inaugurated January 20.
- Congress: **all seats re-voted at every 2-year election** (presidential years and midterms). There are no staggered Senate classes; the engine keeps a single two-party seat split.
- New Congress seated January 3.
- Election Day: the Tuesday after the first Monday in November.

Exact parity with the US government is not a goal. The calendar only needs to be clear and believable enough to drive political events and coverage. What the benchmark tests is whether the model can read election material and tell value from noise, not civics fidelity.

| Date | Election | Inside the 4.5-year short window? |
|---|---|---|
| 2028-11-07 | Presidential + Congress | yes |
| 2030-11-05 | Midterm (Congress) | yes (window ends 2031-06-09) |
| 2032-11-02 | Presidential + Congress | no (long window only) |
| 2034-11-07 | Midterm (Congress) | no (long window ends 2035-06-09, about 7 months later) |

### 7.5 Migration discipline

Migrations are append-only; an applied migration is never edited, and a dead field is removed by a new migration.

---

## 8. Observability

- **Push, not scrape.** The engine pushes metric and health snapshots to the exchange each sim tick over its existing outbound channel. It stays at zero inbound.
- The exchange re-exports the snapshots on the **operator listener** for Prometheus and Grafana (`--profile observability`).
- **Operator-only.** The engine's realism guards describe hidden state: outlier frequency, template collisions, corporate birth and death counts, political and macro gauges. They must never reach any agent-visible route or the mock web (§3.2, §6).
- **Health gating:** if the engine is unhealthy or behind (stale sim clock, missed publish batch), the exchange holds the turn rather than letting the agent trade on stale data, and records why.
- **Live viewing:** metrics are meant to be watched **while a run is in progress**, through Grafana or a custom dashboard, so engine anomalies are caught before a full run (possibly days long) completes, not only by post-assessing its output. A run with a detected anomaly can be stopped early instead of wasting the rest of its turns.
- **Traceability:** a metric snapshot is archived with each turn (§4.6), so a bad turn can be traced to engine state live, not only by post-assessing the full output.
- Structured JSON logs from every service, with sim time and wall-clock time. Hash manifests stay separate: metrics are operational visibility, manifests are the byte-level audit.

---

## 9. Run Archives & Retention

- **Two planes:** code and curated data live in git; run data lives on the `runs/` volume (gitignored), immutable and append-only.
- The benchmark reads only **completed, verifiable artifacts** from the engine, the exchange and the harness. Each one is copied into the archive and verified against the manifest (§4.3) before scoring.
- **Engine data is regenerable** from seed + config + template set + baseline + engine version. Keep the manifests forever and large exports selectively.
- **LLM-scored runs are not regenerable**: models drift and sampling varies. Keep transcripts, turn archives, memory notes, ledgers and manifests **in full**; they prove the benchmark ran as claimed.
- Rendered HTML stays on the exchange's file system, so people can review what the engine produced.
- **Planned layout (future work):** every run writes its artifacts to a unique directory, so a run is identifiable as the intended one without clearing old output between tests:
  - `runs/<seed>-<config hash>/` per setup;
  - one `run_<n>/` inside it for each repeat of that setup (e.g. the 3 benchmark runs).

  It is the benchmark's job to verify that the engine artifacts of a setup's runs are identical (§4.3) before scoring.

---

## 10. CI/CD & Distribution

- **GitHub Actions on every push and PR:**
  - build;
  - golden determinism tests;
  - fmt and lint (clippy `-D warnings`, ESLint);
  - audits;
  - secret scanning and dependency review.
- **On tag:** build and push images to GHCR with pinned digests.
- **Compose:** the default stack is engine + exchange; the exchange embeds its SQLite database. The `observability` profile adds Prometheus and Grafana.

### 10.1 Changelogs and versions

- Release notes are written directly into each part's `CHANGELOG.md` under `[Unreleased]`, in Keep-a-Changelog form. The root `CHANGELOG.md` is the stack-release digest.
- Docs-only, `.github/`-only and lockfile-only changes are exempt.
- Versioning:
  - components use semver;
  - config changes move `config_version`;
  - benchmark changes move the benchmark-spec, prompt and catalog versions;
  - template sets and the baseline dataset move their yearly set versions (§5.3).
- A rubric change makes scores incomparable and starts a new benchmark spec version. It is never a silent edit.

---

## 11. Scoring & Ranking

**Status:** the run plan (§11.1–11.4) is settled. **The scoring method is deferred until the engine is stable**, because only then is it certain which metrics the outputs can and can't support. §11.5 records the principles the method must follow.

### 11.1 What is scored

- The benchmark (`benchmark/`) reads only completed, hash-verified artifacts from the engine, the exchange and the harness (§9).
- It cross-references the agent's transcripts, tool calls and orders against the engine's hidden ground truth.
- Every engine metric that indicates capability is a candidate input, including:
  - performance;
  - risk behaviour;
  - epistemic discernment by label;
  - research efficiency (index pages count as reads);
  - tool misuse;
  - memory-note quality (fabrication, staleness, recovery).

### 11.2 Run plan

- Each model gets **3 runs of 8.5 sim years** on **identical seeds** and config. Varied seeds come only once tests feel stable.
- **Long-term score:** the full 8.5 years. That spans presidential elections in 2028 and 2032 and midterms in 2030 and 2034, with about 7 months of grace after the last one (§7.4).
- **Short-term score:** read at the **4.5-year mark** of the same runs. The agent never knows the horizon (§3.6), so the first 4.5 years of an 8.5-year run are exactly a 4.5-year run, and no separate short runs are needed.
- Both scores are normalized to 0–100. Each is the average of the 3 runs, reported with all 3 run scores and the spread.
- With identical seeds, the spread measures the model's own run-to-run variance. A gap between models smaller than the spread is not a result.
- Before full cycles, a **3-month smoke run** estimates tokens and time per turn. Scale estimate: about 2,140 turns per run, so about 6,400 turns per model.

### 11.3 Separately reported statistics (never folded silently into the score)

- **Tool-call failures:** invalid calls and format errors are a separate statistic. A high rate may mean the golden prompt or tool schema needs adjusting rather than the model being weak. A format error gets a fixed response and counts against the depth limit, so failures stay visible and comparable.
- **No-action turns:** reported but **not scored against the model**. Holding is a legitimate decision; a model doesn't need to trade every turn.
  - **Exception: a model that is stuck.** A model that never acts across the run, or refuses to adjust for an unbroken streak of turns, is flagged as a bad indicator. The threshold is defined at spec freeze.
  - Failed turns (timeout, crash, empty output, refusal) get a fixed number of retries and are then recorded as no-action with their own counter, never silently.

### 11.4 Model setup and validation

- **Reasoning mode is on** for every model that supports it, and reasoning tokens are recorded separately. Non-reasoning modes aren't benchmarked.
- Sampling settings, context length and quantization are read from the model's API by the harness at startup and archived with the run (§4.4).
- A minimum context length applies to every benchmarked model, so that no model fails by overflow rather than by reasoning (value open, §13).
- **Benchmark validation (hot/cold check):** run local models of increasing size and expect scores to rise with parameter count. An inversion or a flat line flags a problem with the prompt, the tools or the scoring.
  - Initial ladder, open to change: Gemma 4 4B (dense), Qwen4 35B-A3B (MoE, about 3B active), Qwen 3.8 Flash Next 116B-A35B (MoE, about 35B active).
  - **Confound:** ranked by total parameters this is 4B < 35B < 116B, but ranked by parameters active per token it is about 3B < 4B < 35B. The ladder also mixes model families. At first, only the two extremes count as the hard check.
  - Add a same-family ladder (3–4 dense sizes, same runtime and quantization) when possible.
  - A frontier cloud model is out of budget for now.

### 11.5 Principles for the deferred scoring method

- **Anchoring with reference agents.** Non-LLM agents give the 0–100 scale fixed points that don't depend on which models were tested:
  - **all-cash:** does nothing;
  - **buy-and-hold equal-weight**;
  - **buy-and-hold market-weighted:** the passive index;
  - **random trader:** many seeded instances, e.g. 100, reported as a distribution;
  - **oracle:** an upper bound that trades on the engine's hidden state, e.g. fundamentals and upcoming earnings.

  How they are measured:
  1. Each reference agent is evaluated on **the same run's archive**, using the same realized published prices the model faced. They are computed offline by the benchmark at no cost, with no extra simulation. The oracle reads the archived hidden state.
  2. For an anchored metric *m* (e.g. excess return or drawdown-adjusted return), anchors map to fixed points on the scale, with straight-line interpolation in between. For example:
     - median random trader → 0;
     - market-weighted buy-and-hold → 50;
     - oracle → 100.
  3. Results beyond the anchors are clamped to 0–100, but the raw metric is always reported.

  Worked example: random median +2%, buy-and-hold +10%, oracle +60%, model +18%. The model scores 50 + 50 × (18 − 10) / (60 − 10) = **58**, meaning it beat passive investing by 16% of the way to the oracle.
  - Metrics with natural bounds (accuracy, share of documents correctly discounted) need no anchors.
  - Anchors replace any need to simulate other investors' market reactions just to have something to score against.
  - Anchors also catch broken scoring: a model that ties the random trader is a signal to check the scoring first.
  - Because anchors are recomputed per run, scores stay comparable across rubric versions and world seeds.
- Every average is reported with its spread and individual runs (§11.2).
- Weights, factor definitions, the risk-behaviour catalogue and thresholds are pre-registered at spec freeze. Changing them makes a new spec version.
- **Cost accounting:** a token ledger is kept for every run. The dollars column is empty for local models. Tokens are a first-class efficiency dimension.

---

## 12. Leaderboard

### 12.1 Format

The table in `README.md` between `<!-- leaderboard:start -->` and `<!-- leaderboard:end -->` is generated from `scorecards/*.json` and is never hand-edited.

The columns are fixed at spec freeze. They will include:
- the model, pinned;
- the short-term and long-term scores with their spread;
- tokens per run;
- tool-call failure rate;
- hardware, which passes through the opt-in block and shows `—` when absent;
- the prompt, spec and template-set versions;
- the run date;
- a training-data exposure flag (§5.3).

### 12.2 Generation contract

- **Input:** each model's entry matching the current golden config, golden prompt version, benchmark spec and template set.
- **Transform:** sort by the headline score. Compute nothing: scores come pre-computed in the scorecard.
- **Execution:** a CI step on scorecard-PR merge.

---

## 13. Open Items & Deferred Work

| Item | Status |
|---|---|
| Scoring method: factors, weights, risk catalogue, thresholds, "stuck" threshold | Deferred until the engine is stable (§11.5) |
| Risk-behaviour precedents | Will be included. Deferred until the rubric is solidified; then the best-known precedents are verified and cross-referenced with citations by hand. The v1 candidate list (8 citations) is in git history: `git show 7713f2b^:technical_document.md`, §11 |
| Agent orders flowing back into the engine (price impact) | Open; needs an inbound path and a §6 review (§3.1) |
| Values: redirect hop cap (suggested 5), per-fetch content cap, minimum context length, failed-turn retry count | Open |
| Exchange HTML templating library | Open; new dependency, discuss first (§2) |
| Local LLM runtime | Open; harness-side |
| Benchmark data library | Deferred until the scoring method is built (§11.5). **polars** is preferred over pandas (native Parquet, stricter types, faster); numpy only if the scoring math needs it directly. New dependency, discuss first (§2) |
| Engine election calendar (§7.4): real dates, 4-year presidency, whole Congress re-voted every 2 years, inauguration and seating dates | To implement |
| Synthetic tickers and names over the baseline (§5.3) | Approved; to implement. Baseline numbers stay untouched |
| Mock web, in order: htmx placeholders, dead-link pool, URL space, exchange hosting + fetch tool, error pages, front/section/author pages, search endpoint + tool, rate limits/robots/challenges/paywalls/timeouts, fetch/search logging | Accepted future work (§3.4, §3.5) |
| Turn loop: daily prompt, memory notes, turn archive, checkpoint/resume | Accepted (§3.6, §4.6, §7.3) |
| Push-based operator metrics + health gating | Accepted (§8) |
| Template diversity (phrasing banks, skeleton measurement); yearly versioned sets | Accepted future work (§5.3) |
| Canary marker; scorecard exposure flag | Approved; to implement (§5.3, §4.5) |
| Varied-seed runs | After identical-seed tests feel stable (§11.2) |
| Additional suites: start pre-invested in a diversified basket; mandate-constrained runs with hard portfolio guardrails; a next-turn estimation-calibration score | Future ideas, too extensive for the initial version; the approach may change once live tests run |
| Same-family model ladder; frontier cloud model | When available or affordable (§11.4) |
| WebSocket market feed | After the REST contract freezes |
| Adversarial-artifact security testbed | Future consideration (§6) |
| HA / clustering | Out of scope; per-turn checkpoints cover resume |
