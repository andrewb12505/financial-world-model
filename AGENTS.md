# AGENTS.md — Conventions & Expectations

Guidance for everyone working in this monorepo, human or AI agent. Read alongside `docs/technical.md` (how the system is built and operated).

## What this repo is

- `docs/` — project documentation. `docs/technical.md` is the technical doc: stack, boundaries, protocols, security, testing, scoring, leaderboard.
- `engine/` — Rust simulation engine (all hidden state, in memory).
- `exchange/` — TypeScript (Fastify) mock exchange: public mirror, accounts, REST API, UI.
- `harness/` — Python agent harness: runs the agent loop against the exchange API during a run; no scoring.
- `benchmark/` — separate Python project run after the engine/exchange/harness cycle: official versioned configs (golden prompt, golden config), reading of all hashed artifacts, scoring math and results (rubric mirrored in `benchmark/README.md` from docs/technical.md §11).
- `CHANGELOG.md` (root) + per-part `CHANGELOG.md` files — release notes, edited directly (Keep-a-Changelog schema; root is the stack-release digest).
- `config/` — injected run configuration (`world.toml`, `model.toml`); read-only at runtime.
- `scorecards/` — curated benchmark scorecards, one JSON per model.
- `runs/` — local run archives; **gitignored, never committed**.

## Git conventions

- **Branches are named after the feature or issue they work against** — e.g. `feat/exchange-accounts-api`, `fix/engine-replay-diff`, `docs/leaderboard-contract`. Type prefixes are optional but recommended; keep names short and kebab-case.
- **`main` is the stable baseline.** All work happens on separate branches; a branch merges into `main` **only once approved by a human**. No direct commits to `main` for ongoing work.
- **One concern per branch** — don't mix unrelated changes; it keeps review and rollback clean.
- Commit style (general standard): imperative-mood subject line, details in the body; small focused commits over big blobs.
- **AI co-authorship transparency.** Commits made with AI assistance follow the normal co-authoring flow — the `Co-Authored-By:` trailer emitted by the AI tool. If a model/tool has no such trailer, substitute the co-authored-by field with a note that "this commit was made with AI assistance." Either way, readers should always be able to tell whether a commit involved AI — transparency over ambiguity.
- **PR human verification.** `.github/PULL_REQUEST_TEMPLATE.md` carries a human-verification attestation section (AI use + tool/model, manual review of AI-generated changes, whole-diff read, changelog status). **Agents and LLMs preparing a PR must leave that section blank** — the human author completes it manually as a personal attestation; an agent may draft the other sections. A PR whose verification section is untouched is not ready for review, and reviewers should send it back.
- **CODEOWNERS.** `.github/CODEOWNERS` declares the human accountable per area — convention files (`AGENTS.md`, the design/technical docs, `.github/`) get dedicated owner lines because they encode internal preferences, and drift there causes workflow inconsistency. Code owner review is **not** enforced while the project is worked on solo (the Protect-main ruleset has `require_code_owner_review` off); turn it on when collaborators join, and give them ownership of their component area.
- **GitHub-side actions fire only on explicit user command.** Agents may prepare branches, commit, and validate locally — then stop. `git push`, pull requests, merges, and any other `gh` operation happen only when the user asks. Wide work is split into phases: finish the git phase (commits + validation), let the driver review the branch at their leisure, then fire the gh phase (push → PR → merge) on command. No unsolicited PRs.

## Documentation workflow

- `docs/technical.md` is the source-of-truth doc — updated **only when a decision is settled**, never let it drift ahead of agreement.
- **Rust documentation follows cargo's built-in flow:** write doc comments in the source (`///` on items, `//!` on modules and the crate root) and generate the API docs with `cargo doc`. Code documentation lives with the code, not in separate hand-maintained files — update it in the same change as the code it describes.
- Run artifacts are never committed: the project regenerates from seed + config (see docs/technical.md §9). The exceptions are curated data: `scorecards/` and generated tables.
- The leaderboard in `README.md` is generated between its markers — never hand-edit it.
- **Personal LLM preferences live in `AGENTS.local.md`** — copy `AGENTS.local.md.example` to create it; the `*.local.md` gitignore pattern keeps such files local and uncommitted. They exist so personal tool/model choices and style notes never end up as edits to project-level guidance — `AGENTS.md` changes only through a PR its code owner approves, like any convention file.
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

### Harness and benchmark (Python) — run from `harness/` or `benchmark/`

- Use **uv**: `uv sync` (creates `.venv` + installs from the committed `uv.lock`, dev tools included); run scripts with `uv run python -m scripts.<name>`. Python is pinned in each project's `.python-version` (3.12, matching `requires-python` and CI). Keep dependencies minimal — the harness talks to APIs and reads archives, nothing more; `uv.lock` is committed for reproducible installs.

| Command | Purpose |
|---|---|
| `uv run ruff check` | lint — CI enforces (`--fix` applies safe fixes) |
| `uv run ruff format` | formatting — run before every commit; CI runs `--check` |
| `uv run mypy scripts` | type check, strict mode — CI enforces |

### Docker

- `docker compose up` — default stack: engine + exchange (the exchange embeds its SQLite database; there is no database service).
- `docker compose --profile observability up` — adds Prometheus + Grafana.
- `docker compose up --build -d` — rebuild images and start the stack detached (dev-loop entry point).
- `docker compose logs -f <service>` — tail `engine` / `exchange` logs.
- `docker compose ps` — container status.
- `docker compose down` — stop and remove the stack's containers; add `--volumes` only when you intend to discard compose-defined volumes (run archives live there).
- Config is **immutable during a run**: edit `config/*.toml` before startup; there is no hot reload, by design.

### GitHub CLI (`gh`) — repo, PR, and release flow

**NOTE**: **NEVER** use gh commands without explicit authorization from the user.

| Command | Purpose |
|---|---|
| `gh auth status` | Verify auth — output masks tokens; never paste raw tokens anywhere |
| `gh repo create financial-world-model --source . --remote origin --push` | First publish: create the GitHub repo, wire `origin`, push the baseline (choose `--private` / `--public` per visibility) |
| `gh pr create --fill` | Open a PR from the current branch — title/body derived from the commit messages |
| `gh pr checks --watch` | Follow the PR's CI status until it completes |
| `gh run list` / `gh run watch` | Inspect and follow GitHub Actions runs |
| `gh release create vX.Y.Z --generate-notes` | Cut a release after tagging — on tag, CI pushes pinned images to GHCR (docs/technical.md §10) |

### Common command chains

- **Pre-commit validation (mirrors CI — docs/technical.md §10):**
  ```bash
  # engine (from repo root)
  cd engine && cargo fmt && cargo clippy -- -D warnings && cargo test && cargo audit  # audit needs network

  # exchange
  cd exchange && npm ci && npm run lint && npm run build && npm test && npm audit

  # harness / benchmark — deps minimal by design; uv manages venv + lockfile
  cd harness && uv sync --frozen   # plain `uv sync` after intentional dep changes (same in benchmark/)
  uv run ruff format && uv run ruff check && uv run mypy scripts
  uv run python -m scripts.<name>   # scripts run as modules
  ```
- **Feature branch → PR → merge** (one concern per branch; `main` merges only after human approval):
  ```bash
  git checkout -b feat/<name>
  # ... work, validate with the chain above, update the relevant CHANGELOG.md ... then ...
  git push -u origin feat/<name>
  gh pr create --fill
  gh pr checks --watch
  ```
- **Default stack dev loop:**
  ```bash
  docker compose up --build -d
  docker compose logs -f exchange   # or engine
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
- **All randomness is seeded.** Never use a global/unseeded RNG in the engine — the single-RNG-stream principle (docs/technical.md §7.1) is what makes every run reproducible.

**TypeScript (exchange)**
- Strict mode; ESLint clean.
- Fastify JSON-schema validation on **every** route; parameterized SQL only.
- Dependency install scripts are disabled via `exchange/.npmrc` (`ignore-scripts=true`) — supply-chain hardening against postinstall-script worms; if a future dependency genuinely needs build scripts, revisit this decision explicitly.
- Never log secrets or tokens; error responses must not leak internal state (the observability contract, docs/technical.md §4.1, applies to error paths too).

**Python (harness, benchmark)**
- Type hints on all code: mypy runs in strict mode, so unannotated functions fail CI. Typed structures (dataclasses, `TypedDict`) describe schemas.
- Ruff lints and formats; its config lives in each project's `pyproject.toml` (keep the two in step).
- Small focused scripts over frameworks.

**General**
- The observability contract (docs/technical.md §4.1) is inviolate in code: the engine publishes only whitelisted artifacts; ingestion rejects unknown fields.
- Each codebase directory stays language-pure: `engine/` = Rust code + config only; `exchange/` = npm packages + TypeScript only; `harness/` = Python code + agentic-interface/LLM-connector config only; `benchmark/` = benchmark code/config only.
- Tests accompany code changes; the golden determinism tests must pass before anything merges.
- New published ports, dependencies, or schema changes: discuss before adding — the stack is deliberately lean.

## Security summary

Details in docs/technical.md §6. The short version: localhost-bind by default; secrets via environment/docker-secrets only; audits and scans run in CI; the engine container is distroless with zero published ports. Security is first-class here even though the system is a private simulator — process parity with real practice is the point.
