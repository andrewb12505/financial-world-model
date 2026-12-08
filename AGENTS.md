# AGENTS.md — Conventions & Expectations

Guidance for everyone working in this monorepo, human or AI agent. Read alongside `technical_document.md` (how the system is built and operated) and `financial_world_model.md` (what the simulation models).

## What this repo is

- `financial_world_model.md` — the design doc: world tiers, entities, mechanics.
- `technical_document.md` — the technical doc: stack, boundaries, protocols, security, testing, scoring, leaderboard.
- `engine/` — Rust simulation engine (all hidden state, in memory).
- `exchange/` — TypeScript (Fastify) mock exchange: public mirror, accounts, REST API, UI.
- `harness/` — Python scoring harness (separate project; runs offline against archives and the exchange API).
- `benchmark/` — benchmark code and config: golden prompt, golden config, and the scoring rubric (mirrored in `benchmark/README.md` from technical_document.md §11).
- `changelog.d/` — per-subproject changelog fragments (TOML), aggregated by `scripts/changelog.py` into per-part and root `CHANGELOG.md` files.
- `scripts/` — repo maintenance tooling (stdlib Python only; not part of any codebase).
- `config/` — injected run configuration (`world.toml`, `arena.toml`); read-only at runtime.
- `scorecards/` — curated benchmark scorecards, one JSON per model.
- `runs/` — local run archives; **gitignored, never committed**.

## Git conventions

- **Branches are named after the feature or issue they work against** — e.g. `feat/exchange-accounts-api`, `fix/engine-replay-diff`, `docs/leaderboard-contract`. Type prefixes are optional but recommended; keep names short and kebab-case.
- **`main` is the stable baseline.** All work happens on separate branches; a branch merges into `main` **only once approved by a human**. No direct commits to `main` for ongoing work.
- **One concern per branch** — don't mix unrelated changes; it keeps review and rollback clean.
- Commit style (general standard): imperative-mood subject line, details in the body; small focused commits over big blobs.
- **AI co-authorship transparency.** Commits made with AI assistance follow the normal co-authoring flow — the `Co-Authored-By:` trailer emitted by the AI tool. If a model/tool has no such trailer, substitute the co-authored-by field with a note that "this commit was made with AI assistance." Either way, readers should always be able to tell whether a commit involved AI — transparency over ambiguity.
- **PR human verification.** `.github/PULL_REQUEST_TEMPLATE.md` carries a human-verification attestation section (AI use + tool/model, manual review of AI-generated changes, whole-diff read, fragment status). **Agents and LLMs preparing a PR must leave that section blank** — the human author completes it manually as a personal attestation; an agent may draft the other sections. A PR whose verification section is untouched is not ready for review, and reviewers should send it back.
- **CODEOWNERS.** `.github/CODEOWNERS` declares the human accountable per area — convention files (`AGENTS.md`, the design/technical docs, `changelog.d/`, `scripts/`, `.github/`) get dedicated owner lines because they encode internal preferences, and drift there causes workflow inconsistency. `require_code_owner_review` is enabled in the Protect-main ruleset; the owner's bypass-actor entry keeps solo merges working. When collaborators join, give them ownership of their component area.
- **GitHub-side actions fire only on explicit user command.** Agents may prepare branches, commit, and validate locally — then stop. `git push`, pull requests, merges, and any other `gh` operation happen only when the user asks. Wide work is split into phases: finish the git phase (commits + validation), let the driver review the branch at their leisure, then fire the gh phase (push → PR → merge) on command. No unsolicited PRs.

## Documentation workflow

- `financial_world_model.md` (design) and `technical_document.md` (technical) are the source-of-truth docs — updated **only when a decision is settled**, never let them drift ahead of agreement.
- **Rust documentation follows cargo's built-in flow:** write doc comments in the source (`///` on items, `//!` on modules and the crate root) and generate the API docs with `cargo doc`. Code documentation lives with the code, not in separate hand-maintained files — update it in the same change as the code it describes.
- Run artifacts are never committed: the project regenerates from seed + config (see technical_document.md §9). The exceptions are curated data: `scorecards/` and generated tables.
- The leaderboard in `README.md` is generated between its markers — never hand-edit it.
- **Personal LLM preferences live in `AGENTS.local.md`** — copy `AGENTS.local.md.example` to create it; the `*.local.md` gitignore pattern keeps such files local and uncommitted. They exist so personal tool/model choices and style notes never end up as edits to project-level guidance — `AGENTS.md` changes only through CODEOWNERS review, like any convention file.
- **`CLAUDE.md` is a Claude Code compatibility shim, not a copy.** It `@`-imports `AGENTS.md` (the line `@AGENTS.md`) so Claude Code picks up project conventions without doubling context for harnesses that read both files. Claude-specific conventions may be appended to `CLAUDE.md`; `AGENTS.md` itself stays portable — no harness-specific syntax. Never sync it as a full copy.
- **The repo deliberately ships no `CLAUDE.local.md` (and no example).** Claude Code's precedence system treats a personal `CLAUDE.local.md` as a `CLAUDE.md` and silently stops reading the team's `AGENTS.md` — no warning. Personal Claude Code preferences belong in user scope (`~/.claude/CLAUDE.md`); harness-agnostic personal preferences belong in `AGENTS.local.md` (gitignored).

## Commands

### Engine (Rust) — run from `engine/`

| Command | Purpose |
|---|---|
| `cargo build` | compile |
| `cargo test` | tests, including the golden determinism suite |
| `cargo fmt` | formatting — run before every commit |
| `cargo clippy -- -D warnings` | lints — CI enforces, keep it clean |
| `cargo doc --no-deps --open` | generate API docs from doc comments — the documentation flow (see Documentation workflow) |
| `cargo audit` | dependency vulnerability audit |

### Exchange (TypeScript) — run from `exchange/`

| Command | Purpose |
|---|---|
| `npm ci` | install exact lockfile versions (never drift the lockfile by accident) |
| `npm run build` | compile |
| `npm test` | tests |
| `npm run lint` | ESLint — CI enforces |
| `npm audit` | dependency vulnerability audit |

### Harness (Python) — run from `harness/`

- Use **uv**: `uv sync` (creates `.venv` + installs from the committed `uv.lock`); run scripts with `uv run python -m scripts.<name>`. Python is pinned in `harness/.python-version` (3.12, matching `requires-python` and CI). Keep dependencies minimal — the harness talks to APIs and reads archives, nothing more; `uv.lock` is committed for reproducible installs.

### Docker

- `docker compose up` — default stack: engine + exchange + postgres.
- `docker compose --profile observability up` — adds Prometheus + Grafana.
- `docker compose up --build -d` — rebuild images and start the stack detached (dev-loop entry point).
- `docker compose logs -f <service>` — tail `engine` / `exchange` / `postgres` logs.
- `docker compose ps` — container status.
- `docker compose down` — stop and remove the stack's containers; add `--volumes` only when you intend to discard compose-defined volumes (run archives live there).
- Config is **immutable during a run**: edit `config/*.toml` before startup; there is no hot reload, by design.

### GitHub CLI (`gh`) — repo, PR, and release flow

| Command | Purpose |
|---|---|
| `gh auth status` | Verify auth — output masks tokens; never paste raw tokens anywhere |
| `gh repo create financial-world-model --source . --remote origin --push` | First publish: create the GitHub repo, wire `origin`, push the baseline (choose `--private` / `--public` per visibility) |
| `gh pr create --fill` | Open a PR from the current branch — title/body derived from the commit messages |
| `gh pr checks --watch` | Follow the PR's CI status until it completes |
| `gh run list` / `gh run watch` | Inspect and follow GitHub Actions runs |
| `gh release create vX.Y.Z --generate-notes` | Cut a release after tagging — on tag, CI pushes pinned images to GHCR (technical_document.md §10) |

### Common command chains

- **Pre-commit validation (mirrors CI — technical_document.md §10):**
  ```bash
  # engine (from repo root)
  cd engine && cargo fmt && cargo clippy -- -D warnings && cargo test && cargo audit  # audit needs network

  # exchange
  cd exchange && npm ci && npm run lint && npm run build && npm test && npm audit

  # harness — deps minimal by design; uv manages venv + lockfile
  cd harness && uv sync --frozen   # plain `uv sync` after intentional dep changes
  uv run python -m scripts.<name>   # scripts run as modules
  ```
- **Feature branch → PR → merge** (one concern per branch; `main` merges only after human approval):
  ```bash
  git checkout -b feat/<name>
  # ... work, validate with the chain above, then ...
  python scripts/changelog.py validate && python scripts/changelog.py check --base main
  git push -u origin feat/<name>
  gh pr create --fill
  gh pr checks --watch
  ```
- **Default stack dev loop:**
  ```bash
  docker compose up --build -d
  docker compose logs -f exchange   # or engine / postgres
  docker compose down               # teardown
  ```
- **Release:**
  ```bash
  git tag vX.Y.Z && git push origin vX.Y.Z   # CI builds + pushes GHCR images (§10)
  gh release create vX.Y.Z --generate-notes
  ```

## Code conventions

**Rust (engine)**
- `rustfmt` formatting; clippy-clean with warnings as errors.
- No `unwrap()` in runtime paths — proper error handling; panics in the engine break soak runs.
- **All randomness is seeded.** Never use a global/unseeded RNG in the engine — the single-RNG-stream principle (design §1.14.9) is what makes every run reproducible.

**TypeScript (exchange)**
- Strict mode; ESLint clean.
- Fastify JSON-schema validation on **every** route; parameterized SQL only.
- Dependency install scripts are disabled via `exchange/.npmrc` (`ignore-scripts=true`) — supply-chain hardening against postinstall-script worms; if a future dependency genuinely needs build scripts, revisit this decision explicitly.
- Never log secrets or tokens; error responses must not leak internal state (design §2.5 applies to error paths too).

**Python (harness)**
- Type hints where practical; small focused scripts over frameworks.

**General**
- The observability contract (design §2.5) is inviolate in code: the engine publishes only whitelisted artifacts; ingestion rejects unknown fields.
- Each codebase directory stays language-pure: `engine/` = Rust code + config only; `exchange/` = npm packages + TypeScript only; `harness/` = Python code + agentic-interface/LLM-connector config only; `benchmark/` = benchmark code/config only.
- Tests accompany code changes; the golden determinism tests must pass before anything merges.
- New published ports, dependencies, or schema changes: discuss before adding — the stack is deliberately lean.

## Changelog & versioning

- **One fragment per PR.** Every user-facing change adds a TOML fragment to `changelog.d/<area>/` — `engine` | `exchange` | `harness` | `benchmark` | `repo` (cross-cutting: config, scripts, scorecards) — named `<PR>.<type>.toml` with `type` ∈ added/changed/deprecated/removed/fixed/security. Schema: `changelog.d/TEMPLATE.toml`; full rules: `changelog.d/README.md`. Exempt: docs-only PRs (markdown outside `benchmark/`), `.github/**`-only PRs, and lockfile-only diffs (pure dependency bumps); override: the `skip-changelog` label (create it in repo settings after first publish — labels are not versioned in git).
- **Contract cross-references.** PRs touching the published engine↔exchange feed (§4.1) add cross-referenced fragments in both `changelog.d/engine/` and `changelog.d/exchange/` (`refs = ["contract:…"]`).
- **Version derivation.** Component bumps: any `breaking` → major, non-breaking `added` → minor, else patch. Config changes move `config_version` in the file itself (technical_document.md §3.3) — the fragment records it; patch-level for the stack. Benchmark changes move the `benchmark_spec`/`catalog_version`/`prompt_version` axes — rubric-level changes are major and stand alone: they invalidate score comparability (noted in the stack digest) but never force a stack major. Stack releases are digests: major if engine/exchange broke since the last stack tag, minor if any `added`, patch if config/fixed-only.
- **Lifecycle.** PR → CI gate (`python scripts/changelog.py validate` + `check --base …`) → component tag consumes that part's fragments into `<part>/CHANGELOG.md` → stack release digests into the root `CHANGELOG.md` → `gh release create`. `build --dry-run` previews without consuming.

## Security summary

Details in technical_document.md §6. The short version: localhost-bind by default; secrets via environment/docker-secrets only; audits and scans run in CI; the engine container is distroless with zero published ports. Security is first-class here even though the system is a private simulator — process parity with real practice is the point.
