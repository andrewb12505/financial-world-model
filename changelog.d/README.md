# changelog.d — fragments

One small TOML fragment per user-facing change. Fragments are the human record of
*why* something changed, written at PR time; `scripts/changelog.py` aggregates them
into changelogs at release time. Authoritative convention: AGENTS.md
("Changelog & versioning") + technical_document.md §10.1.

## Layout

```
changelog.d/
├── engine/       # engine changes      → engine/CHANGELOG.md
├── exchange/     # exchange changes    → exchange/CHANGELOG.md
├── harness/      # harness changes     → harness/CHANGELOG.md
├── benchmark/    # benchmark changes   → benchmark/CHANGELOG.md
├── repo/         # cross-cutting (config, scripts, scorecards, baseline) → root CHANGELOG.md
├── README.md     # this file
└── TEMPLATE.toml # copy → <area>/<PR>.<type>.toml
```

## Rules (short form)

- **Filename:** `<PR-number>.<type>.toml`, type ∈ `added | changed | deprecated |
  removed | fixed | security`. Orphan fragments (no PR — e.g. baseline work) use a
  slug, with the `pr` key omitted (TOML has no `null`). A numeric filename
  requires a matching `pr`. The `type` field must match the filename.
- **Every PR that changes behavior** adds ≥1 fragment in each affected area directory.
  Exempt: docs-only PRs (markdown outside `benchmark/`), `.github/**`-only PRs, and
  lockfile-only diffs (`package-lock.json`, `Cargo.lock`, `poetry.lock`, `uv.lock`,
  `pnpm-lock.yaml`, `yarn.lock`) — a pure dependency bump is not a behavior change;
  mixed PRs still need fragments for their code changes.
  Escape hatch: the `skip-changelog` label (create it in repo settings after first
  publish — GitHub labels are not versioned in git).
- **Schema:** `type`, `note` required; `pr` (int), `breaking`, `area`, `refs` optional.
  Unknown keys are rejected (deny-by-default). See `TEMPLATE.toml`.
- **`note`** is the rendered bullet: one paragraph, imperative mood, user-facing.
  Multi-line TOML strings are collapsed to a single line at render time.
- **Contract cross-references:** PRs touching the published engine↔exchange feed add
  cross-referenced fragments in *both* `engine/` and `exchange/`
  (`refs = ["contract:feed-vN", "exchange#46"]`).

## Lifecycle

1. PR adds fragment(s) → CI runs `validate` (schema) + `check --base …` (presence).
2. **Component tag** (`engine-vX.Y.Z`): `build --part engine --version engine-v0.2.0`
   renders the section into `engine/CHANGELOG.md` (Keep-a-Changelog headings, breaking
   entries lifted to the top) and **deletes** the consumed fragments.
3. **Stack release** (`vX.Y.Z`): `build --stack --version v0.1.0 --parts engine=…,…`
   digests component versions + repo-level entries into the root `CHANGELOG.md`. It
   **copies** breaking entries out of the component areas (component tags still consume
   them later) and consumes `repo/`.

## Version derivation (summary)

| Movement | Bump |
|---|---|
| Any `breaking = true` fragment in a component | that component's **major** |
| Non-breaking `added` fragment | component **minor** |
| Other types (`changed`/`fixed`/…) | component **patch** |
| `config/` change | `config_version` in the file itself — fragment records it; patch-level for the stack |
| `benchmark/` change | the `benchmark_spec` / `catalog_version` / `prompt_version` axis — rubric-level = **major**, stands alone (noted in the stack digest; never forces a stack major) |
| Stack release | **major** if engine/exchange broke since the last stack tag; **minor** if any `added`; **patch** if config/fixed-only |
