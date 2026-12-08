# harness/configs

Configuration for the harness's **agentic interface** and **LLM API connectors**:

- **Agent-facing prompts** — versioned prompts the harness hands to participating agents.
- **Model adapters / LLM API connectors** — per-provider connector configuration (endpoints, sampling defaults, auth *references* — never secrets).

## Boundaries (keep this directory clean)

| Content | Lives in |
|---|---|
| Golden prompt, golden config, benchmark code & config | root `benchmark/` |
| Run config (`world.toml`, `arena.toml`) — injected read-only into the engine | root `config/` |
| Scoring scripts, CSV export, leaderboard builder | `harness/scripts/` |
| Curated model scorecards | root `scorecards/` |

Secrets never live here — environment / docker-secrets only (technical_document.md §6).
