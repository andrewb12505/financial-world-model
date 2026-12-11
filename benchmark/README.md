# Benchmark

This directory holds everything explicitly related to the **benchmark**: the **golden prompt**, the **golden config**, and the benchmark's own code and configuration. Participating agents are scored against this spec, and the leaderboard (docs/technical.md §12) is generated from the resulting scorecards.

**Python project (uv).** The benchmark is its own Python 3.12 project, separate from the harness: `pyproject.toml`, `uv.lock` and code in `scripts/`. Set up with `uv sync`, then run `uv run ruff check`, `uv run ruff format` and `uv run mypy scripts` (see AGENTS.md §Commands). It has no runtime dependencies yet; data libraries come with the scoring method.

The golden prompt and golden config files land here as the benchmark spec is pre-registered at spec freeze (docs/technical.md §13). Until then, this README mirrors the run plan and scoring principles for visibility. The scoring method itself is deferred until the engine is stable.

> **Provenance.** The section below is copied from `docs/technical.md` §11 — the source of truth. If the two ever disagree, `docs/technical.md` wins; update both in the same change. Bare section references (§3.6, §4.4, §7.4, …) point into `docs/technical.md`.

---

## Scoring & Ranking (mirror of docs/technical.md §11)

**Status:** the run plan (§11.1–11.4) is settled. **The scoring method is deferred until the engine is stable**, because only then is it certain which metrics the outputs can and can't support. §11.5 records the principles the method must follow.

### 1 What is scored

- The benchmark (`benchmark/`) reads only completed, hash-verified artifacts from the engine, the exchange and the harness (§9).
- It cross-references the agent's transcripts, tool calls and orders against the engine's hidden ground truth.
- Every engine metric that indicates capability is a candidate input, including:
  - performance;
  - risk behaviour;
  - epistemic discernment by label;
  - research efficiency (index pages count as reads);
  - tool misuse;
  - memory-note quality (fabrication, staleness, recovery).

### 2 Run plan

- Each model gets **3 runs of 8.5 sim years** on **identical seeds** and config. Varied seeds come only once tests feel stable.
- **Long-term score:** the full 8.5 years. That spans presidential elections in 2028 and 2032 and midterms in 2030 and 2034, with about 7 months of grace after the last one (§7.4).
- **Short-term score:** read at the **4.5-year mark** of the same runs. The agent never knows the horizon (§3.6), so the first 4.5 years of an 8.5-year run are exactly a 4.5-year run, and no separate short runs are needed.
- Both scores are normalized to 0–100. Each is the average of the 3 runs, reported with all 3 run scores and the spread.
- With identical seeds, the spread measures the model's own run-to-run variance. A gap between models smaller than the spread is not a result.
- Before full cycles, a **3-month smoke run** estimates tokens and time per turn. Scale estimate: about 2,140 turns per run, so about 6,400 turns per model.

### 3 Separately reported statistics (never folded silently into the score)

- **Tool-call failures:** invalid calls and format errors are a separate statistic. A high rate may mean the golden prompt or tool schema needs adjusting rather than the model being weak. A format error gets a fixed response and counts against the depth limit, so failures stay visible and comparable.
- **No-action turns:** reported but **not scored against the model**. Holding is a legitimate decision; a model doesn't need to trade every turn.
  - **Exception: a model that is stuck.** A model that never acts across the run, or refuses to adjust for an unbroken streak of turns, is flagged as a bad indicator. The threshold is defined at spec freeze.
  - Failed turns (timeout, crash, empty output, refusal) get a fixed number of retries and are then recorded as no-action with their own counter, never silently.

### 4 Model setup and validation

- **Reasoning mode is on** for every model that supports it, and reasoning tokens are recorded separately. Non-reasoning modes aren't benchmarked.
- Sampling settings, context length and quantization are read from the model's API by the harness at startup and archived with the run (§4.4).
- A minimum context length applies to every benchmarked model, so that no model fails by overflow rather than by reasoning (value open, §13).
- **Benchmark validation (hot/cold check):** run local models of increasing size and expect scores to rise with parameter count. An inversion or a flat line flags a problem with the prompt, the tools or the scoring.
  - Initial ladder, open to change: Gemma 4 4B (dense), Qwen4 35B-A3B (MoE, about 3B active), Qwen 3.8 Flash Next 116B-A35B (MoE, about 35B active).
  - **Confound:** ranked by total parameters this is 4B < 35B < 116B, but ranked by parameters active per token it is about 3B < 4B < 35B. The ladder also mixes model families. At first, only the two extremes count as the hard check.
  - Add a same-family ladder (3–4 dense sizes, same runtime and quantization) when possible.
  - A frontier cloud model is out of budget for now.

### 5 Principles for the deferred scoring method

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
