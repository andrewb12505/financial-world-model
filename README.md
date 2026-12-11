# Financial World Model

*A fully simulated financial world for testing how large language models read
markets and make decisions. No real money, no real accounts, no real markets.*

> **⚠️ DISCLAIMER — SIMULATION ONLY. NOT FINANCIAL ADVICE.**
>
> **This project is an experimental research and educational simulation.** It explores how large language models (LLMs) interact with financial systems and markets within a fully simulated environment. No real money, brokerage accounts, or financial instruments are involved — and none are implied.
>
> **Using an LLM — or any automated system — to manage real personal finances carries substantial risk.** Language models can produce incorrect, inconsistent, or fabricated outputs; they offer no accountability, cannot assume liability for losses, and may act on patterns that do not reflect real market behavior. Attempting to replicate anything in this project with real funds can result in significant and irreversible financial loss.
>
> **Nothing in this repository — including simulated results, scores, or leaderboards — is an indicator of real-world success, profitability, or the suitability of any strategy.** Performance in a simulation does not transfer to reality. This project is not financial, investment, legal, or tax advice, and its authors assume no responsibility or liability for any outcome arising from its use.
>
> **Any decision to apply ideas from this project to real financial management is made entirely at your own risk.** If you are managing real money, consult a qualified, licensed financial professional.

---

## Leaderboard

Financial-decision benchmark scores, one row per model. The table below is
**generated** from merged scorecards between the markers — never edit it by
hand.

<!-- leaderboard:start -->

*No scorecards yet. The leaderboard fills as benchmark runs are submitted —
see [benchmark/README.md](benchmark/README.md) for the rubric and
[CONTRIBUTING.md](CONTRIBUTING.md) for how to submit a scorecard.*

<!-- leaderboard:end -->

## The question

Managing money is one of the hardest tasks we can ask of a language model. It
requires reading incomplete information, separating signal from noise, acting
under uncertainty, and avoiding the behavioral traps that hurt real investors:
selling winners too early, chasing losers, overtrading, following the crowd
into the next big story.

The real financial world is not a suitable place to test any of this. No one
should discover whether a model can handle money by handing it money.

This project asks one question: **can a language model navigate a realistic
financial world, and make decisions that a careful investor would recognize as
sound?**

## How this project answers it

It builds the world, hides the state, and keeps honest books. Three components,
one per language:

- **Engine** (Rust) — the simulated world: markets, companies, information
  channels, and planted events. All hidden state lives inside the engine.
  Every run is seeded and fully reproducible.
- **Exchange** (TypeScript) — the only window a model gets: accounts, prices,
  orders, and a public information feed. The model acts through this interface
  and never sees the world directly.
- **Harness** (Python) — the scorer: reads archived runs offline and grades
  them against the benchmark rubric.

Because the simulation is the ground truth — the world is generated and fully
known to us — the benchmark can score more than outcomes. It can score whether
the model actually *read* what was happening. The composite score has three
factors: reading accuracy (30%), performance against a baseline (50%), and
risk discipline (20%). The full rubric, including the versioned risk-behavior
catalog, lives in [benchmark/README.md](benchmark/README.md).

Scores measure performance inside a simulation. They are not evidence of
real-world financial capability, and no score here should inform any decision
with real money.

## Running the stack

The system runs as a Docker Compose stack only (see
[CONTRIBUTING.md](CONTRIBUTING.md#supported-platforms)). Create the two
secrets once, then start it:

```bash
mkdir -p secrets
openssl rand -hex 32 > secrets/publish_token   # engine -> exchange bearer token
openssl rand -hex 32 > secrets/publish_key     # batch signing key (>= 32 bytes)
docker compose up --build
```

`secrets/` is gitignored. The engine emits its starter events, advances the
configured ticks (simulated hours), pushes each document to the exchange as
its publication time is reached, and exits; open the operator admin page at
<http://127.0.0.1:8080/> to list and view every published document. The
admin page is for operators only and is never exposed to agents.

## Documentation

| Document | What it covers |
|---|---|
| [benchmark/README.md](benchmark/README.md) | The scoring rubric and benchmark spec |
| [CONTRIBUTING.md](CONTRIBUTING.md) | How to contribute — toolchains, workflow, benchmark participation |
| [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) | Community standards |
| [SECURITY.md](SECURITY.md) | How to report a vulnerability |
| [CHANGELOG.md](CHANGELOG.md) | Release history |
| [AGENTS.md](AGENTS.md) | Project conventions — for human and AI contributors alike |

## Contributing

Contributions are welcome — code, documentation, benchmark scorecards, and
issues. Start with [CONTRIBUTING.md](CONTRIBUTING.md). Report security
vulnerabilities through the process in [SECURITY.md](SECURITY.md), never
through public issues.

---

Licensed under the [MIT License](LICENSE).