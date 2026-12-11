# Contributing

Thanks for your interest in **Financial World Model** — an experimental,
fully simulated world used to study how LLMs interact with financial systems,
and (soon) a benchmark for financial decision-making capability.

> **Read the disclaimer first.** This is a simulation and test sandbox. No
> real money, no real markets, and nothing in this repository — scores,
> leaderboards, or otherwise — indicates real-world capability or
> performance. See the README disclaimer; it is absolute and never removed.

## Code of Conduct

This project adopts the [Contributor Covenant](CODE_OF_CONDUCT.md). Conduct
matters reach the maintainer via the contact address published there.
Vulnerabilities do **not** go there — see [SECURITY.md](SECURITY.md).

In issues, discussions, and pull requests, **professionalism and respect are
expected of every participant, without exception**. This is our professional
standard. Dialect and diction are welcome; how people are treated is what
matters.

## Ways to contribute

- **Code** — engine (Rust), exchange (TypeScript), harness (Python), repo tooling.
- **Benchmark scorecards** — run a model against the benchmark locally and
  submit a scorecard JSON (see [Benchmark participation](#benchmark-participation)).
- **Docs & conventions** — `docs/`, README, this guide.
- **Issues & discussion** — bug reports, feature ideas, benchmark questions.

## Repo map

| Path | What lives there |
|---|---|
| `engine/` | Rust simulation engine — all hidden state, in memory, seeded RNG only |
| `exchange/` | TypeScript (Fastify) mock exchange — public mirror, accounts, REST API, UI |
| `harness/` | Python agent harness — runs the agent loop against the exchange API; no scoring |
| `benchmark/` | Separate Python project: official versioned configs, artifact reading, scoring math and results |
| `config/` | Injected run configuration (`world.toml`, `model.toml`) — read-only at runtime |
| `scorecards/` | Curated benchmark scorecards, one JSON per model |
| `CHANGELOG.md` | Root stack-release digest + per-part `CHANGELOG.md` files — edited directly |
| `runs/` | Local run archives — gitignored, never committed |

The authoritative conventions live in **[AGENTS.md](AGENTS.md)** — read it
before your first PR. The system is documented in
`docs/technical.md` (how it is built and operated).

## Getting started — choose your toolchain

Each major component has its own language and stack. **You only need the
toolchain for the area you intend to work in** — pick the one that matches
your specialty or the issue you are tackling, and skip the rest. You never
need the full environment to make a valuable contribution to one part of the
system; beginners are welcome in any lane.

```bash
git clone https://github.com/andrewb12505/financial-world-model.git
cd financial-world-model
```

The GitHub CLI (`gh`) is useful for any lane if you open PRs from the command
line; Docker with Compose v2 is only needed if you want to run the full stack
locally.

### Supported platforms

The system runs **only as a Docker Compose stack**; that is the one supported
way to run it. Native development (building and testing a component outside
Docker) works on **Linux, macOS and Windows**. On Windows, WSL 2 is also an
option if you prefer a Linux environment.

If you work natively on Windows, two things can trip you up:

- **Line endings.** The repository's `.gitattributes` checks text files out
  with LF endings on every platform. The engine hashes template and config
  bytes, so CRLF endings break the golden determinism tests. If you cloned
  before `.gitattributes` existed, refresh your checkout once (with no
  uncommitted work): `git rm -r --cached . && git reset --hard`.
- **`python` opens the Microsoft Store.** Windows ships "app execution
  aliases" named `python` and `python3` that open the Store instead of
  running Python. uv does not need them (`uv run python` always works), but
  if you want a plain `python` command, turn the aliases off. See
  [Why does running python.exe open the Microsoft Store?](https://learn.microsoft.com/en-us/windows/dev-environment/python#frequently-asked-questions)
  in the Microsoft documentation. If you install a system Python, match the
  project's pinned version (3.12).

### Engine — Rust

Prerequisites: [rustup](https://rustup.rs). The exact toolchain (with
`rustfmt` and `clippy`) is pinned in `engine/rust-toolchain.toml`, and
rustup installs it the first time you run `cargo` in `engine/`.

The dependency checks use two cargo tools that are **not** part of the
default Rust install. Install them once:

```bash
cargo install --locked cargo-audit cargo-deny
```

`cargo audit` checks dependencies for known vulnerabilities. `cargo deny
check` enforces the license and source policy in `engine/deny.toml`; CI
runs it on every push.

```bash
cd engine && cargo build && cargo test
```

Conventions that matter most here: all randomness is seeded (single-RNG
stream — reproducibility is the point), no `unwrap()` in runtime paths, and
the golden determinism suite must pass before anything merges.

### Exchange — TypeScript / Node

Prerequisites: Node 22+, npm (lockfile-pinned via `npm ci`).

```bash
cd exchange && npm ci && npm run build && npm test
```

Conventions that matter most here: strict mode, ESLint clean, Fastify
JSON-schema validation on every route, parameterized SQL only, and dependency
install scripts stay disabled (`ignore-scripts=true`) — a deliberate
supply-chain decision.

### Harness — Python

Prerequisites: [uv](https://docs.astral.sh/uv/) (it provisions the pinned
Python 3.12 itself — no system Python surgery needed).

**uv is the preferred and suggested tool for Python in this project, on
every platform** (Linux, macOS and Windows). It manages the Python version,
the virtual environment and the dependencies from the committed `uv.lock`.
Installation steps are in the [uv documentation](https://docs.astral.sh/uv/).

```bash
cd harness && uv sync --frozen && uv run python -m scripts.<name>
```

The benchmark (`benchmark/`) is a separate uv project with the same layout
and commands. `uv sync` also installs the dev tools: [Ruff](https://docs.astral.sh/ruff/)
for linting and formatting, and [mypy](https://mypy.readthedocs.io/) for type
checking. Run them before you commit, the same way CI does:

```bash
uv run ruff format && uv run ruff check && uv run mypy scripts
```

Conventions that matter most here: small focused scripts over frameworks,
type hints on all code (mypy runs in strict mode), and a deliberately minimal
dependency surface — the harness talks to APIs and reads archives, nothing
more.

### Everyone

The repository ships an `.editorconfig` with shared editor settings (LF line
endings, indentation per language). JetBrains IDEs and Visual Studio read it
without setup; VS Code needs the
[EditorConfig extension](https://marketplace.visualstudio.com/items?itemName=EditorConfig.EditorConfig).

Personal agent/LLM preferences (if you use one) belong in a gitignored
`AGENTS.local.md` — copy `AGENTS.local.md.example` to get started. Never edit
`AGENTS.md` for your own setup.

## Development workflow

1. **Branch** from `main`, named after the concern: `feat/…`, `fix/…`,
   `docs/…`, `chore/…` — kebab-case, one concern per branch. `main` is stable;
   it merges only with human approval.
2. **Work & validate.** Run the chain for whatever you touched (the full set
   is in AGENTS.md §Commands):
   - engine: `cargo fmt && cargo clippy -- -D warnings && cargo test`
   - exchange: `npm ci && npm run lint && npm run build && npm test`
   - harness and benchmark: `uv sync --frozen && uv run ruff format --check && uv run ruff check && uv run mypy scripts`
3. **Changelog.** Every user-facing change updates the relevant part's
   `CHANGELOG.md` directly under `[Unreleased]` (Keep-a-Changelog sections;
   root `CHANGELOG.md` for repo-level entries — rules in docs/technical.md
   §10.1). Docs-only changes outside `benchmark/`, `.github/**`-only changes,
   and lockfile-only diffs are exempt.
4. **PR.** Open against `main` and fill in the template's Summary. Human
   verification is optional for now, while the template is redesigned (see
   below). CI gates the PR; a human approves before merge.

### Human verification & AI assistance

> **Temporary: human verification is not required.** The PR template's
> Human verification section is being redesigned, so the template does not
> include it for now. You may still add a verification note to your PR in
> your own words, in any form: what you checked, what you ran, and what you
> caught. Once the redesigned template is in place, human verification will
> be required again.

AI-assisted contributions are welcome — and must be transparent:

- Human verification is the author's personal attestation. **Agents and
  LLMs must not write it**; only the human author may add one, by hand.
- AI-assisted commits carry a `Co-Authored-By:` trailer, or — where the tool
  emits no such trailer — an explicit "made with AI assistance" note.
- The author is expected to have **read the entire diff** and verified any
  AI-generated changes before requesting review.

**Golden example:** [PR #6](https://github.com/andrewb12505/financial-world-model/pull/6)
shows a completed attestation under the previous template — a Summary written
in the author's own words, verification claims that name what was checked and
how, and honest answers a reviewer can interrogate. Its fields are retired,
but the approach still applies to a free-form verification note.

## Benchmark participation

The benchmark asks a question no public LLM benchmark answers today: **can a
model read, reason about, and manage money-like situations without falling
into the documented traps of real markets?** It scores a three-factor
composite — reading accuracy (0.30), performance vs baseline (0.50), and risk
discipline (0.20) — over a seeded suite, with a versioned risk-behavior catalog
grounded in citable finance literature. Full rubric:
[`benchmark/README.md`](benchmark/README.md).

To participate:

1. Run the model against the benchmark locally (the harness supports both
   paid-API and self-hosted local-LLM paths; the token ledger records cost and
   tokens either way).
2. Submit a **scorecard JSON** as a PR: identity block + factors + ledger +
   transcript/manifest hash referencing your locally archived raw run.
3. CI validates the golden config hash, golden prompt version, and identity
   completeness; the leaderboard regenerates on merge.

Scores count only under the **golden prompt version**; every axis
(`benchmark_spec`, `catalog_version`, `prompt_version`) is versioned, and
rubric-level changes stand alone as a new lineage. Simulated scores are never
evidence of real-world financial capability — the disclaimer applies to the
leaderboard too.

## Code style

The per-lane highlights above are a starter, not the full picture — the
authoritative per-language conventions (and the hard rules behind them) live
in **AGENTS.md §Code conventions**. Tests accompany code changes; the golden
determinism suite must pass before anything merges.

## Documentation & writing style

Write documentation and in-code comments — doc comments and docstrings — in
**plain, simple English**. The goal is that any reader, whatever their native
language or reading background, understands the project on a first read.
This is an accessibility standard, not a test of anyone's abilities: clarity
is a courtesy to the reader.

- Short, direct sentences. One idea per sentence.
- No contractions — write "do not" instead of "don't". Contractions are
  harder to parse for some readers and expand inconsistently across tools.
- Avoid idioms, puns, and nuanced phrasings that only land for native
  speakers; say the thing directly.
- Prefer common words over rare synonyms ("use" over "utilise", "start" over
  "commence").
- Define a term or link to its definition the first time you use it.
- Keep the tone respectful and welcoming — simple language never means
  simplified thinking.
- Use inclusive language. Prefer terms that describe the thing itself rather
  than carrying social or political weight: neutral technical vocabulary
  ("allow list" / "deny list", "main" / "primary"), gender-neutral pronouns
  where the person is unknown, and no ableist or culturally specific idioms.
  The standard is simple: no reader should feel excluded or diminished by the
  words chosen to describe them, their work, or their group.

This applies to markdown documentation, code doc comments (`///` and `//!` in
Rust, docstrings in Python, comments in TypeScript), changelog
notes, and PR descriptions. Existing documents are being aligned over time;
new and touched prose should follow this standard from the start.

## Reporting problems

- **Bugs & features:** GitHub issues.
- **Security vulnerabilities:** follow [SECURITY.md](SECURITY.md) — private
  vulnerability reporting only, never public issues.