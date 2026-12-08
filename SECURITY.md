# Security Policy

This repository is a **private financial simulation** — an experimental
research and educational sandbox, not a production service. This policy
describes what counts as a security issue here, what does not, and how to
report one.

## Supported deployment posture

The supported deployment is the default stack described in `technical_document.md`:

- **localhost-bound** services; the engine container is **distroless with zero
  published ports**.
- The engine has **no network egress** except the whitelisted artifacts it
  publishes for the exchange (design §2.5 / technical_document.md §4.1); the
  exchange is the only intended consumer, and ingestion rejects unknown fields.
- All state is in-memory and ephemeral; runs regenerate from seed + config.

**Public-facing deployment is neither recommended nor supported.** Findings of
the form "if you expose this stack to the internet it is insecure" describe an
unsupported configuration, not a vulnerability, and are out of scope. Code-level
hardening still follows process parity with real practice (that is the point of
the project), so the boundary here is about *supported configurations*, not about
lowering the bar on the code.

## In scope

Reports should state which part of the monorepo the vulnerability resonates
from — the components are functionally distinct, and the attack surface is not
evenly distributed. The **exchange** is the only network-facing component and
the **engine**'s risk lives at its isolation boundary; the harness and
benchmark are local, offline tooling with a much smaller surface (the
benchmark's configs are a golden set for weighing LLM financial-decision
effectiveness, not a service).

- **`engine/`** — isolation-boundary violations: unexpected outbound network
  traffic, published ports, ingestion of non-whitelisted artifacts, secrets or
  internal state leaking through logs or error responses.
- **`exchange/`** — account/API authentication flaws, injection (SQL or
  otherwise), information leakage in error responses and logs, validation
  bypasses on routes.
- **`harness/`** — unsafe handling of run archives or external API data (path
  traversal, injection via crafted inputs).
- **`benchmark/`, `config/`** — config or rubric injection that could alter
  scoring or execution beyond the declared axes.
- **`scripts/`, CI workflows, Dockerfiles** — supply-chain and
  workflow-injection issues: untrusted input reaching shell steps, image-build
  tampering, secret exposure in pipelines.
- **Repo-wide** — committed secrets, broken secret-scanning/push-protection
  assumptions.

## Out of scope

- **Third-party dependency vulnerabilities.** Report these **upstream** to the
  affected project first. CI already runs `cargo audit`, `npm audit`, and
  dependabot security updates, so pinned-version issues usually surface
  automatically. **Carve-out:** if this repo *ships a pinned vulnerable version
  without mitigation*, that is in scope here — the fix (bump, patch, or a
  deliberate documented exemption) lands in this repository.
- **Simulation realism.** Unrealistic scores, market behavior, or model
  performance are quality and disclaimer matters (see the README disclaimer),
  never security issues.
- Unsupported public-facing deployment configurations (see above).
- **Misuse or misrepresentation of the project** — e.g., someone rebranding
  the simulation as a real exchange, or modifying it to touch real money.
  These concerns are addressed by the README disclaimer and the LICENSE's
  liability exclusion, not by the security process; they are out of scope for
  vulnerability reports.
- Denial of service against a local, single-user simulation.
- Social engineering, physical attacks, and findings from automated scanners
  without a reproducible proof of concept.

## Reporting a vulnerability

Use **GitHub private vulnerability reporting** (the "Report a vulnerability"
button on the Security tab). Do not open public issues, pull requests, or
discussions about an unpatched vulnerability.

Please include:

1. **Affected area** — which component(s) of the monorepo the issue lives in
   (engine, exchange, harness, benchmark/config, scripts/CI/Docker, repo-wide).
2. **Version or commit** — the SHA or release you observed it on.
3. **Reproduction** — steps, config, or seed sufficient to reproduce.
4. **Impact** — what an attacker gains or what breaks, in your assessment.

## Process

This is a solo-maintainer project; response is best-effort, but the flow is:

- Acknowledgment target: within ~7 days (a best-effort figure for a solo
  maintainer; it will be adjusted if circumstances change).
- Triage → fix on a private branch → coordinated disclosure once the fix is
  merged; a GitHub Security Advisory (GHSA) is issued where warranted.
- Credit is given to reporters in the advisory and changelog unless anonymity
  is requested. There is no bounty — the project involves no funds.

## Existing supply-chain posture

For context when assessing reports: lockfiles are committed and enforced
(`Cargo.lock`, `package-lock.json`, `uv.lock`), dependency install scripts are
disabled in the exchange (`ignore-scripts=true`), audits run in CI
(`cargo audit`, `npm audit`), and secret scanning with push protection is
enabled on the repository.

## Contact evolution

Reporting is currently advisory-UI-only, which is the right channel for a solo
maintainer. If the project grows past a single maintainer, a dedicated
`security@` contact and GPG key will be added here as the documented escalation
path. Until then, the Security tab is the channel; the contact address in
`CODE_OF_CONDUCT.md` is for conduct matters, not vulnerability reports.