# Benchmark

This directory holds everything explicitly related to the **benchmark**: the **golden prompt**, the **golden config**, and the benchmark's own code and configuration. Participating agents are scored against this spec, and the leaderboard (technical_document.md §12) is generated from the resulting scorecards.

The golden prompt and golden config files land here as the benchmark spec is pre-registered at spec freeze (technical_document.md §13). Until then, this README carries the scoring rubric for visibility.

> **Provenance.** The rubric below is copied from `technical_document.md` §11 — the source of truth. If the two ever disagree, `technical_document.md` wins; update both in the same change. Bare section references (§2.13, §2.18, §3.5, …) point into `financial_world_model.md` (design doc) or `technical_document.md`, as cited in context.

---

## Scoring & Ranking (benchmark spec v1)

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
