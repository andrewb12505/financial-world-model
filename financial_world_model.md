# Financial World Model

A simulation that models real-world financial systems as accurately as conceivable — world events, nations, corporations, workforces, and public perception, all coupled through shared signals. The user (or an LLM agent) participates as an **investor**: the project is a risk-free, private sandbox for testing how well an LLM manages money and portfolio decisions.

**Status:** Living design document — the world, corporate, and public tiers are settled (Sections 1–3), the social/observability layer in §2.5 and §2.18, and the interaction interface noted in Appendix B. Technical implementation is deferred to a separate technical doc.

## Tier Roadmap

| # | Tier | Scope | Status |
|---|------|-------|--------|
| 1 | **World** | Countries, leaders, diplomacy, intl orgs, conflict, shocks, monetary plumbing, sim clock | ✅ Settled — this document, Section 1 |
| 2 | **Legal / Government** | Laws, regulations, legislative process, lobbying — *taxes and tariffs folded into §1.2 / §1.4* | ✅ Settled — §1.14 (subsection of World Tier) |
| 3 | **Corporate** | ~1,000 corporations, stock market as the hub, sector fields, exec personas, scandal mechanics | ✅ Settled — Section 2 (schema + mechanics, §2.1–§2.18) |
| 4 | **Workforce** | Per-corp workforce ledgers, materialized worker entities, hiring/layoff/benefits mechanics | ✅ Absorbed — handled inside §2.2-D, §2.12, §3.2 (employee fields need no per-person identity); no dedicated section |
| 5 | **Public** | Aggregate public entity: population, voter alignment, per-company perception | ✅ Settled — Section 3 |
| — | **Cross-cutting** | Synthetic participants, financial arena, media/LLM-journalist doors + social layer (§2.5), disclosure pipeline (§2.18), signal bus | Section 1 + §2.5 / §2.18 |
| — | **Tier Map** | Visual overview: tiers, tags, and signal flows | ✅ Appendix A |
| — | **Interface** | Mock stock exchange + REST API for the investor LLM; injected config files | ✅ Appendix B (note — full spec deferred to the technical doc) |

---

# Section 1: World Tier

The world tier is the top of the hierarchy: nations, their leaders, their relationships, the institutions they belong to, the conflicts and shocks that disrupt them, and the monetary plumbing through which all of it reaches asset prices.

## 1.1 Design Principles

- **Home-country focus.** The United States is modeled in full detail as the user's home country and the source of all government-side influences. Every other country is more abstract and broad — but still well detailed and **transient, never static**. No state anywhere in the model is frozen.
- **Scale.** 30–40 notable countries by default; the scale is configurable upward.
- **Purely synthetic, grounded in reality.** The simulation evolves synthetically (no historical replay), but magnitudes stay plausible. All randomness is **seed-based**, so runs are reproducible.
- **Single RNG stream per world seed.** Synthetic actors, event draws, and generated names all derive from one seeded stream per world seed: same seed → same world. This makes runs replayable, auditable, and comparable (see 1.9).
- **Broad at the top.** World-tier fields stay coarse; detail density increases as you descend tiers (corporations carry the richest field sets).
- **Signal bus, not hardcoded formulas.** Influence flows through published signals and subscription paths rather than pairwise equations (see 1.10).
- **Naming rule.** Countries keep real names and geography (grounding). All corporations, tickers, and people are **fictional** — synthetic name generation with people-pools per culture/region — to avoid ambiguity with reality and copyright/trademark issues. User-provided data packs override this and are the user's responsibility.

## 1.2 Country Entity

The same schema applies to every country. The USA runs the full set with full fidelity; non-USA countries carry the same fields but coarser values and fewer actively simulated subfields (abstracted, but still dynamic).

| Group | Fields | Notes |
|-------|--------|-------|
| **Identity** | name, region, capital, population | USA population links to the Tier 5 public aggregate |
| **Government** | gov type (democracy / autocracy / monarchy / theocracy / party-state / junta / …), ruling faction or party in power, political stability index (0–100), corruption level (0–100), leader (→ 1.3), election calendar / next scheduled vote | Gov type drives the succession mechanism and how stability erodes |
| **Treasury / Fiscal** | annual revenue, annual spending, deficit / surplus, total government debt, foreign-held debt share, debt-to-GDP, sovereign credit rating, **tax regime**: corporate tax rate, income tax rates/brackets, payroll & social-insurance burden, withholding | Taxes are a country-level lever on corporate net income (consumed by Tier 3) |
| **Currency / Monetary** | currency name, FX value vs USD (and major pairs → 1.8), reserve-currency status (none / regional / major / global), central bank, policy rate, **inflation (CPI %)** | Inflation lives here; it updates on the monthly macro schedule (1.9) |
| **Economy (broad)** | GDP nominal (+PPP optional), GDP growth, unemployment rate, key industries / exports, energy profile (oil / gas / renewables, production vs consumption), food self-sufficiency, strategic mineral endowments, tech level | Feeds trade composition, shock severity, and conflict behavior |
| **Trade** | export / import composition by category, trade balance, tariff exposure, sanctions exposure, trade-agreement memberships | Tariff *rates* themselves are pairwise — see 1.4 |
| **Military** | personnel size, budget, nuclear status, power projection (none / regional / global), key allies | Feeds the conflict module (1.6) |
| **Demographics** | population, growth rate, age structure (youth / working / elderly shares) | Slow-moving; drifts steadily between shocks |
| **International Posture** | alignment scores vs USA and major blocs (from 1.4 affinity composite), intl org memberships (→ 1.5), sanction / tariff status, diplomatic flags | The country's current "willingness to work with others" |

## 1.3 Leader Entity & Succession

Every country has a **named leader entity** — the figure whose identity changes at intervals via voting or age/death.

- **Fields:** name (generated from a fictional people-pool matching the country's culture/region), age, tenure start, ideology score, approval rating (mainly democratic; feeds election outcomes and stability).
- **Succession mechanics, by gov type:**
  - *Democratic / term-based:* an election calendar per country; leaders change via election loss, term end, death in office, or resignation/scandal.
  - *Lifelong leadership types:* aging → death or retirement events → succession. **Succession-crisis risk** (factional power struggles during transition) feeds the stability index and the conflict module.
- **Leadership ripples:** a new leader is not the same rivalries. Alignment scores in the relationship matrix (1.4) can shift on leadership change — especially in personality-driven or autocratic diplomacy.
- **Scandal notables:** scandal-level events can generate adjacent notable figures (whistleblowers, rivals, regulators) — materialized on demand, the same level-of-detail philosophy used for the workforce.
- **Personality / decision weight:** heads of government — especially the US president — carry a personality profile that weights the choices they make: EO frequency, veto propensity, deployment inclination, appointment ideology, risk appetite. Seed-based, same philosophy as the corporate executive persona (§1.14).

## 1.4 Relationship Matrix (Pairwise)

- **Diplo score:** −100 … +100 per country pair (hostility ↔ alliance).
- **Flags per pair:** ally, rival, trade partner, sanctioned, tariff war.
- **Tariff rates** are pairwise fields (bilateral tariff schedules). *Decision: tariffs live in the world tier* — they are a country-level instrument, like taxes (1.2).
- **Affinity composite:** a weighted similarity of culture + government type + economic structure, producing a baseline alignment prediction. The actual diplo score then diverges from the baseline through events, leadership changes, and conflicts.
- **USA-centric simplification:** the USA's bilateral relations and major bloc-to-bloc relations are tracked in full; all other pairs are abstracted (derived from bloc stances plus a distance heuristic) to keep the matrix tractable.
- **Sanctions:** list-based (targets: individuals / industries / whole country), imposed unilaterally or coordinated through intl orgs (1.5).

## 1.5 International Organizations

- **Candidates:** UN, NATO, EU, IMF, WTO, World Bank, BRICS+, OPEC+, G7, AUKUS.
- **Per-org fields:** member list, authority level (binding resolutions / veto power / moral suasion only), current agenda, US relation (membership status + influence weight), enforcement capability.
- **Outputs:** resolutions, sanction packages, tariff unions, lending with conditions (IMF), output decisions that move commodity prices (OPEC+ → oil → 1.8).
- Org decisions publish signals to member countries, which propagate onward to corporations and the public (1.10).

## 1.6 Conflict Module

- **Per-region state machine:** peace → tension → proxy war → hot war → frozen conflict. Transitions are probability-driven, influenced by the relationship matrix, shocks, and war exhaustion.
- **War fields:** belligerents, start date, duration, front stability, casualties (military / civilian), economic cost per tick, **war exhaustion** (the pressure that drives termination).
- **Third-party behavior:** weapons sales (revenue to seller nations + escalation pressure), volunteers, sanctions on the aggressor (via 1.4 / 1.5), neutral-trade windfalls.
- **Spillovers (published on the signal bus):** refugee flows (destabilize host countries), commodity price shocks (→ 1.8), trade-route disruption (→ trade composition), escalation risk toward great-power war.

## 1.7 Shock / Event Calendar

Implements the core design requirement: *any influence can shift at any time, predictable or otherwise.*

- **Event types:** pandemic, natural disaster, financial crisis, oil shock, food crisis, cyberattack on critical infrastructure, tech breakthrough / disruption, political assassination or scandal.
- **Per-event definition:** probability weights per region and world state, a severity distribution, affected entity types, and transmission paths into the corporate and public tiers.
- The shock calendar is the *unpredictable* counterpart to the *predictable* scheduled macro releases (1.9).

## 1.8 Global Monetary Plumbing

The transmission layer from world events to asset prices — where "money" begins to be represented in simple terms before the Tier 3 stock-market hub visualizes it.

- **Variables:** FX major pairs (from 1.2), commodity spot prices (oil, gold, wheat, copper, …), the US 10-year yield as the global anchor, Fed policy as de facto global central bank, credit spreads, VIX, money-supply aggregates.
- **Example chain:** war → oil shock → inflation (1.2) → policy rates → discount rates → equity valuations (Tier 3).

## 1.9 Simulation Clock & Ticks

A **two-tier clock** separates the simulation's rhythm from the agents' decision rhythm:

- **Hourly minor ticks** — simulation-only event drip: news, corporate and world incidents, minor intraday events seeded through the day (not just overnight phenomena). No agent decision required. Computationally cheap.
- **Daily major tick** — the economic unit: market close/settlement, corporate fundamentals, world and shock events, and macro releases on real-world schedules (**CPI and jobs monthly; GDP and earnings quarterly**). Most days are quiet; a few per month are eventful — that rhythm is itself realism.
- **Real-time compression:** configurable pacing (default: 24 h condensed into 30 min ≈ 48×; 1 sim year ≈ 7.6 real days). Compression is *pacing only* — the seeded sim is deterministic, so outcomes are invariant to speed.
- **Agent decision windows:** frequency is configurable; default is one synchronous decision window per sim day. A think-timeout auto-passes (the agent holds cash), which bounds wall-clock time and keeps arena fairness — every agent sees identical state.
- **Headless / unattended runs:** synthetic rule-based traders stand in for LLM agents, and time compression runs full speed.
- **Replayability & A/B fairness:** seeded RNG + a recorded actions log make any run replayable. Because the synthetic baseline derives from the seed alone, two runs share an identical baseline; agents' trades can create path dependence between them (coupled mode, realistic) or be run against a frozen precomputed baseline (strict A/B comparison mode).

## 1.10 Influence Transmission (Signal Bus)

- Every variable change **publishes a signal**: a typed event carrying magnitude and affected-entity references.
- Entities **subscribe** along transmission paths defined per event type — e.g., oil shock → country inflation (1.2) → policy rates (1.8) → discount rates for all corporations (Tier 3) → consumer perception (Tier 5).
- **Why:** keeps the model transient and extensible, avoids O(n²) hardcoded influence formulas, and makes "never static" a structural property rather than a discipline.

## 1.11 Feedback Loops (World-Tier View)

The loops that make the world behave like the real world:

1. War → defense sector up / airlines & consumer down, commodities up → inflation → rates → equity valuations.
2. Tariffs / sanctions → corporate margins → consumer prices → public tolerance → political shift → policy change.
3. Public perception → voting → policy (taxes, regulation, trade) → corporate revenue → employment & wages → public perception *(closes the loop at Tier 5)*.
4. Leader succession → alignment shifts → relationship matrix → trade and conflict posture.
5. Shocks → monetary plumbing → every tier below.

## 1.12 Data Initialization & Naming

- **Initial state:** a user-provided world data pack is the default path; the fallback is a seeded "reasonable numbers" generator (plausible magnitudes for all 1.2 fields). Architecture implication: **simulation kernel vs. world-data packs**, with an importer — the engine ships generic, data is pluggable.
- **Fictional naming by default:** synthetic company names and tickers, people-pools per culture/region. Generated tickers may coincidentally match real ones — acceptable, or use an exchange prefix.
- User-provided data overrides generated names and is the user's responsibility (typically data they don't want to share anyway).

## 1.13 Carried Forward

- **Inflation:** confirmed covered — CPI is a currency/monetary field (1.2), updated on the monthly macro schedule (1.9).
- **Legal / government substance:** resolved — it became §1.14 (Governance & Legislation), a subsection of this tier. Taxes and tariffs remain country-level fields (§1.2 tax regime; §1.4 pairwise tariff rates).
- **Next:** the design document now covers every tier — Workforce absorbed into §2.2-D / §2.12 / §3.2, the social layer in §2.5, the disclosure pipeline in §2.18, the interface in Appendix B. The next phase is the separate **technical document**: the mock-exchange REST API, HTML template rendering, and the arena harness.

## 1.14 Governance & Legislation

How laws come into being, change, and get contested. **Scope decision:** this tier covers *regulations and market-facing laws* only. Social and civil laws are not simulated as standalone objects — social bias **emerges as a side effect** of corporate- and investor-level decisions: the groups that approve or deny laws benefiting a corporation are the same groups that care about that corporation, and the loop (corporate conduct → sentiment → elections → regulation) is captured by the sentiment and election mechanics below rather than by enumerating social issues. Taxes (§1.2) and tariffs (§1.4) are country-level fields; this section defines the *process* by which they — and regulations — move.

### 1.14.1 Legislative Channels by Government Type

| Gov type | Channel | Character |
|----------|---------|-----------|
| Democracy | Contested bill flow (§1.14.2) | Slow, stage-gated, lobbyable |
| Autocracy / party-state | Ruling-faction decree | Fast, low contestation |
| Monarchy | Leader / royal decree | Fast |
| Junta | Military decree | Fast |

All channels emit the **same signal types** (tax change, regulation change, tariff change, spending program, sanctions authorization), so downstream tiers never care which channel produced a law.

### 1.14.2 US Legislative Process (Home Country, Full Fidelity)

- **Bicameral control variables, not seat-level simulation.** `House control` and `Senate control` (party + margin) are enums flipped by midterm (2-year) and presidential (4-year) cycles. The seat-enumeration trap is deliberately avoided.
- **Rules that ride on top of the control variables:** revenue bills must originate in the House (Art. I §7); veto override requires 2/3 of both chambers (rare in practice, possible); **divided government → gridlock emerges** — a condition investor agents can learn to exploit.
- **Bill lifecycle:** proposal → committee (can die) → House vote → Senate vote → presidential signature/veto → effective date (with lag). Every stage emits signals; lobbying (§1.14.7) acts at the proposal, committee, and vote stages.
- **Senate confirmations** for Supreme Court justices ride the same bill-like flow — a confirmation fight is a political event.
- **War Powers hook** (connects to the conflict module, §1.6): the president can commit forces without prior approval, but a **60-day clock** starts; Congress must then authorize via the bill flow, or a withdrawal event fires (plus a 30-day withdrawal window).

### 1.14.3 Executive Action

- **US:** executive orders are the fragile fast channel — effective immediately, but checkable: courts can strike them (unconstitutional), Congress can legislate around or defund them, and the next president can reverse them.
- **President personality:** the president entity carries a personality / decision-weight profile governing how they exercise authority — EO frequency, veto propensity, deployment inclination, appointment ideology, risk appetite. Seed-based; the same philosophy as the corporate executive persona (Tier 3).
- **Autocracies:** ruling-faction decree replaces the bill flow — fast, low contestation, no veto points. The speed asymmetry between gov types is an emergent property, not a hardcoded rule.

### 1.14.4 Judiciary — Composition, Not Simulation

Per the litigation-as-events decision, there is no standalone simulated judiciary. What exists is **composition**:

- **Supreme Court = 9 lightweight justice entities:** each with an ideological alignment and an age. Lifetime tenure → death/retirement events → Senate confirmation events (§1.14.2). Court composition drifts over decades and shifts the success probability of every pending contest (§1.14.5).
- Confirmation fights are first-class political events: they consume legislative capital, move sentiment, and permanently change precedent via composition.

### 1.14.5 Contests: Corporations & Interest Groups Against Laws

Litigation folds into the event system — rulings are one-off legal determinations generated as weighted events:

1. **Standing:** a corporation (or interest group) may contest a law only if **directly injured** by it — its sector is regulated or costed by the law. No drive-by lawsuits.
2. **Argument types** (small set, each with a base success probability):
   - *Commerce clause* — federal overreach
   - *Takings* — regulation destroys value without compensation
   - *Due process* — arbitrary or excessively burdensome regulation
   - *First amendment* — regulation of speech (ties directly into the journalist/media doors)
   - *Equal protection* — discriminatory application
3. **Modifiers:** court-majority ideological alignment, argument strength — an LLM door is left open here: the argument text itself could later be *generated* by an LLM lawyer and scored for strength. Public context tilts odds as well.
4. **Ruling events:** struck down / upheld / narrowed, plus precedent effects. Ripples: winner/loser corporate sentiment, public perception, interest-group retaliation.
5. **Timing:** filings drip on hourly minor ticks; rulings land on daily major ticks.

### 1.14.6 Regulatory Landscape

- **Standing rules with sector tags:** labor, environmental, antitrust, financial, trade compliance, tech/AI, …
- **Fields:** target sectors, compliance cost, enforcement probability, fines, appealability.
- **Change channels:** bills (§1.14.2), executive action (§1.14.3), or judicial invalidation (§1.14.5). This is the "laws that affect certain corporations" object — a regulation hits the P&L of every tagged sector.

### 1.14.7 Interest Groups & Lobbying

- **Entity types:** nonprofits, trade associations, corporate PACs, unions.
- **Fields:** funds, access score, agenda/causes, coalition partners.
- **Mechanic:** spend funds and access to shift bill support/resistance at each lifecycle stage.
- **Two hats:** a corporation is simultaneously a Tier 3 economic entity and a Tier 1 interest group. Nonprofits get their requested influence path onto government decisions.

### 1.14.8 Sentiment & Elections (Simplified)

Voting heavily affects outcomes in democratic governments, so elections are modeled — but **voter problems are not enumerated** (they change drastically between elections; enumeration is intractable and out of scope). Outcomes are driven by **group sentiment**: tiltable numbers that events, corporate conduct, and media move.

**Three sentiment layers:**
1. **Corp-specific group alignment** — each corporation holds sentiment/alignment toward political groups. Real-world corporate interests align with specific constituencies and potential electors; group generalization captures this without per-person modeling. Feeds lobbying targets and the political cost/benefit of corporate conduct.
2. **Named figures** — legal and political figures that matter individually: the 9 justices (alignment, §1.14.4), the president (personality, §1.14.3), and other notables materialized for scandal-level events (§1.3).
3. **The general public** — the broad aggregate; the Tier 5 public entity's *voter alignment* field feeds election outcomes directly. One shared variable, no duplication.

**Elections:** one national election event per country per cycle (who governs). Outcome = f(sentiment toward incumbents vs challengers, stability, incumbency bonus). Winners replace leaders per §1.3 and flip control variables per §1.14.2. Local/sub-national elections stay simplified — sentiment shifts only, no district-level machinery.

### 1.14.9 Seed & Reproducibility

Everything in this section derives from the single per-seed RNG stream: personality draws, sentiment initial values, confirmation timing, contest probabilities, decree speeds. Same seed → same political world → reproducible, comparable runs for A/B-testing LLM agents (§1.9).

---

# Section 2: Corporate Tier

The center of the simulation: ~1,000 corporations (configurable), the stock market as the hub where money is represented, and the layer carrying the richest field sets in the model. Corporations are simultaneously economic entities and political actors — the two-hat principle from §1.14.7.

## 2.1 Design Principles

- **Scale & visibility.** ~1,000 corporations to start, configurable upward. Simulation visibility mirrors how the real world represents companies: public corps are transparent (market data, earnings), private corps are opaque.
- **Fictional naming** (§1.1): synthetic company names, tickers, products, and brands. Generated tickers may coincidentally match real ones — acceptable, or exchange-prefixed.
- **Uniform core + sector packs.** The engine treats every corp identically against the nine-group schema; uniqueness lives in data-driven **sector extension packs** (§2.4). Adding a sector = adding a pack, zero engine changes.
- **Two hats.** Every corporation is both a Tier 3 economic entity and a Tier 1 interest group (§1.14.7) — lobbying, agenda, and funds are schema fields, not a separate entity type.
- **Level of detail.** Full schema for every corp; individual people (workers, scandal notables) materialize on demand — the same LOD philosophy as §1.3.
- **Seed-based.** Personas, CEO identities, initial financials, scandal draws — all from the per-seed RNG stream; reproducible like everything above (§1.9, §1.14.9).

## 2.2 Corp Schema — Nine Core Groups

**A. Identity & Classification** — fictional name; ticker + exchange (public only); HQ country/region; founded year; sector + industry tags (the taxonomy regulations hang on, §1.14.6); **known-for label** (§2.3); status (active / under investigation / restructuring / bankrupt / acquired / delisted / ipo-pending); size class (mega / large / mid / small); ownership (public / private / state-owned); fictional products & brands; market share within industry; competitor links (corp ids).

**B. Financial Core** (every corp) — revenue TTM + YoY growth; gross / operating / net margins; net income + EPS; cash, total debt, equity; D/E + interest coverage; free cash flow; capex; R&D spend; dividend policy + buyback programs; earnings surprise (expectation vs actual); effective tax rate (pulled from §1.2 regimes). No full line-item balance sheets per corp — summary core + quarterly earnings data (§2.6).

**C. Market Data** (public corps only) — daily OHLC + volume; market cap; shares outstanding + float; institutional vs retail ownership split; index membership (fictional indices); beta / volatility vs market; valuation multiples (P/E, P/B, yield — derived, tracked).

**D. Workforce Interface** (the Tier 4 link) — headcount + workforce-ledger reference (salary distribution, satisfaction, unionization); benefits spend per employee; revenue per employee (efficiency); attrition rate; labor-action risk (derived: satisfaction × unionization). Ledger mechanics live in the Workforce tier.

**E. Governance & Persona** — **exec persona**: greed index, headcount policy (maximize / min-max / optimize-for-growth), risk appetite, hire/fire temperament, dividend-vs-reinvest preference, lobbying aggression, scandal proneness; **named CEO** (fictional; competence, popularity, tenure, salary, age); **board stats** (independence, activist pressure); **shareholder aggregate** (index / pension / hedge / foreign / retail breakdown — no individual shareholder entities).

**F. Political & Regulatory Interface** — interest-group stats (two hats: lobby funds, access score, agenda, coalitions — §1.14.7); applicable sector-tagged regulations + compliance cost (§1.14.6); tariff / trade exposure by region (§1.4); government revenue dependence (% of revenue from contracts/subsidies — critical for defense, ag, energy).

**G. Operations** — supply-chain exposure: key input commodities + source countries (simplified per decision — no supplier network for v1); production capacity utilization; tech level / patents; pricing power.

**H. Reputation & History** — public perception (mirrored from the Tier 5 public entity — one source of truth, §2.5); brand strength / customer loyalty; scandal & controversy log with severity decay; **derived ESG scores** (§2.7); **attention score** (§2.6).

**I. Lifecycle** — status transitions (IPO private→public, acquisition/merger, bankruptcy, delisting) + a major-event log that feeds the journalist doors. Transition mechanics are finer-mechanics territory (to be discussed).

## 2.3 Known-For Label (Topic Tag)

- Every corp carries a single primary **known-for** label from a controlled topic vocabulary: the product or area it is best known for — e.g., "AI", "social media", "electric vehicles", "crypto", "streaming", "gaming", "cannabis", "fossil fuels".
- **Distinct from sector:** sector is the *economic* classification (regulation, taxonomy); known-for is the *reputational* classification (sentiment, targeting). A bank famous for crypto lending stays sector=financial but known_for=crypto — and gets hit by a crypto backlash that never touches the rest of banking.
- **Consumers of the label:**
  1. *Public sentiment* attaches to the corp AND the label — topic waves ("AI boom", "AI backlash") move every labeled corp together.
  2. *Topic-targeted laws, regulations, and shocks* — legislative and event systems carry topic tags alongside sector tags (§1.14.6), hitting labeled corps.
  3. *Decision weighting* — the exec persona weights events in its known-for area more heavily.
- Signals on the bus can be **topic-targeted**: the label is a subscription axis, so topic waves propagate without touching the engine.

## 2.4 Sector Extension Packs

The "most unique fields" mechanism. Each pack adds sector-specific fields to the uniform core:

| Pack | Representative fields |
|------|----------------------|
| Banking | loan book, deposits, net interest margin, capital adequacy |
| Energy | reserves, production rate, refining margin, hedging book |
| Tech / Software | users or customers, ARPU, churn, cloud backlog |
| Pharma | pipeline stages, approval events (regulatory interface), drug revenue concentration |
| Retail | same-store sales, inventory levels, e-commerce share |
| Airlines | available seat miles, load factor, fuel hedging |
| Defense | contract backlog, high government dependence |
| Agriculture | acreage, commodity price exposure, seasonality |
| Conglomerate | blended exposure — one line averaging multiple industries' sensitivities |

**Business-line segments — deferred.** Real segment reporting (per-product-line revenue/profit for mega-caps: sum-of-the-parts valuation, shock absorption across lines, spinoff/divestiture potential) is important information to have — just not yet. The core is already complex; v1 conglomerates use the blended-exposure pack instead. The pack mechanism means full segments can slot in later without engine changes, alongside the lifecycle mechanics that would use them (spinoffs, divestitures).

## 2.5 Observability Contract

The rule that makes this a *testing* sandbox: the investor LLM sees only what a real investor would actually see — and a real investor's information diet is far richer than third-party journalism alone. Official corporate sites, platform posts, reviews, memes, and ads are all part of what the agent reads in practice when judging market state and deciding where the portfolio belongs.

### Three Reliability Tiers

Everything the agent reads belongs to one of three tiers; the core reading skill is reconciling across them:

1. **Published facts** — hard information made official by a corp or by courts/regulators: Tier 1 earnings data (§2.6), product spec pages, press releases, investigation findings, court rulings, disclosure events (§2.18). Spin can no longer contradict a fact once published — only reframe around it (§2.18).
2. **First-party spin** — official channels authored by the corp itself: corporate social accounts, event-response posts, ad campaigns. Persona-driven (§2.2-E); may contradict or omit *unpublished* truths; must reframe after publication.
3. **Third-party chatter** — journalism through outlet lenses, product reviews, memes, user posts. Generated from the engaged minority's state (§3.4); noisy, lensed, sometimes ahead of the facts (meme velocity as an early-warning signal) and sometimes wrong.

### Channels

| Channel | Tier | Content | Generated from |
|---|---|---|---|
| Market-data feed | Facts | OHLC, volume, mcap, multiples (§2.2-C) | Price formation (§2.14) |
| Earnings reports | Facts | Tier 1 structured data; Tier 2 narratives (§2.6) | Quarterly macro schedule (§1.9) |
| Corp official site | Facts + Spin | Product spec pages; press releases | Product defs + persona (below) |
| Corp platform accounts | Spin | Short posts, event responses, tagged replies | Persona + scandal state + events |
| Ad campaigns | Spin | Product ads — paid attention | Marketing spend; attention (§2.6) |
| News outlets | Chatter | Articles through outlet lenses | Reportability filter (§3.5) + events |
| Social platforms (X-like / Meta-like) | Chatter | Short posts and threads / longer detailed posts | Engaged minority + attention |
| Product reviews | Chatter | Release-time reviews and ratings | Reception roll (below) |

**Platform templates — the template defines the platform.** The simulation generates actual HTML (or parsed HTML — technical implementation deferred to the technical doc); the agent reads rendered pages. Platform archetypes are *rendering styles*, not simulated entities — the placebo that multiple platforms exist comes almost free:

- **X-variant:** extremely short posts under account identities; replies to other messages/users with tags.
- **Meta-variant:** more involved, detailed posts.
- Further archetypes can be added cheaply later — each is just another template.
- **Profile noise is a feature:** irrelevant profiles and posts pollute the feed; the agent's tools must parse through it. Noise density is a tunable knob that can ride election-window amplification (§3.5) — the signal-vs-noise testing theme becomes permanent rather than seasonal.
- **Deferred addon (post-MVP):** render these platforms as a fully browsable "fake internet" the LLM can surf and refer to. Since parseable HTML is already generated, the addon is mostly about making it a site instead of a feed.

**Product spec pages — the release artifact.** The product def (schema A fields) generates a specification page in the marketing voice its known-for tag implies: hardware hypes benchmark numbers ("the newest CPU at 4.3 MHz"), a SaaS company delivers a sales spiel on what the platform can do. Product release/update events (unified framework, §2.11) carry a **reception roll** — spec quality × known-for fit × ad spend — driving the review/meme output around the launch and shifting perception (§3.4) and demand/market share. Products stay light (fields + events), but every release publishes a readable artifact the agent can check against later reality.

### What Remains Hidden

- **Never directly visible:** true public sentiment — it must be *derived from context* (article tone/frequency, chatter, official statements); workforce satisfaction; scandal proneness; secret debt; exec persona; insider intent.
- **Leak paths:** hidden state surfaces through events — scandals breaking, leaks, morale-driven earnings misses, insider trades disclosed after the fact, and now investigation findings and court rulings (§2.18).
- **Private corps:** financial opacity holds — no published reports (real private companies file nothing publicly), and balance sheets stay behind the boundary. But *customer-facing* signals are now visible: official site, product specs, ads, reviews, platform accounts. Opacity covers the finances, not the storefront — the Valve/Steam precedent: their strength is visible in reviews, not filings.
- **Consequence:** outlet bias remains gameplay (two LLMs reading different outlets genuinely know different things about the same world), but it now sits among many more channels. The agent's job is cross-tier source reconciliation, not just filtering one noisy feed. The journalist doors remain the *observation interface* between sim and investor; the mock-exchange REST API (Appendix B) is what delivers everything above.

## 2.6 Earnings Reports & Attention

**Report tiering:**
- **Tier 1 — every public corp, every quarter:** structured earnings data — revenue, EPS, margins, guidance. Rendered from a template holding the essentials; genuinely-unique parts left off, with the door open for LLM involvement to make reports more beneficial later (same interface pattern as the journalist doors). Lands on the quarterly macro schedule (§1.9). No LLM required — it is numbers.
- **Tier 2 — selective:** full narrative rendering, for notable corps or ones recently in the news. Template text now, LLM-enriched later.
- **Coverage selection = the attention score.** Every corp carries a derived, decaying **attention score**: baseline notability by size class + spikes from news events (scandals, lawsuits, viral moments, earnings surprises, activist involvement). Tier 2 coverage = attention above a threshold — so an unknown corp that does something nobody likes suddenly jumps the queue: *sometimes a company nobody heard of does something nobody likes, and then people suddenly want to hear about it.*
- Attention also feeds: public perception shifts (Tier 5), retail flow and volatility (attention-driven buying), and journalist assignment.

## 2.7 Derived ESG Scores

Three 0–100 scores **computed from existing fields** — derived aggregates, not tracked state (near-zero cost):

- **E (environmental):** sector baseline + environmental events (spills, emissions incidents, resource damage).
- **S (social):** workforce satisfaction, unionization, labor actions, product-safety events.
- **G (governance):** exec persona, board stats, scandal log, accounting/litigation events.

**Consumers:** institutional flows (ESG mandates and screens tilt buying), public perception, regulation targeting, activist pressure. Real-world function: conduct → scores → flows → cost of capital → price.

## 2.8 Lifecycle Transitions

- **Transitions:** IPO (private → public), acquisition/merger, bankruptcy, delisting — each emits signals and event-log entries (journalist fodder).
- **Governing mechanics:** §2.9–§2.16.

## 2.9 Population Dynamics — Birth Is Stochastic, Death Is Earned

The ~1,000-corp baseline is not a static list. The population lives inside a configurable **band**:

- **Cap** — the ceiling the user sets to stop growth (testing or performance reasons).
- **Floor** — the lowest corporation count present at any moment; extraordinarily rare to approach in practice, because the base corp number is set well above it.
- **Base** — the starting population, above the floor and below the cap.

**The asymmetric lifecycle principle: birth is stochastic, death is earned.** The RNG may create a company; only simulation logic may remove one. Every disappearance — liquidation, acquisition, delisting — must have a traceable cause chain, because that chain is what journalists write about and what investor-LLMs can learn from. Random deaths would teach the test subject nothing.

**Entry.** New corporations are founded by seeded RNG, including their products and known-for labels. Birth draws are weighted by world state: when a technology area heats up, startups in that area spawn more often — sector waves emerge endogenously rather than being scripted. New corps start small and follow one of three paths: grow to an IPO (§2.16), get acquired (§2.8), or fail (§2.10). Acquisition/merger is the alternative death: the corp is absorbed and ceases to exist on its own. (Spinoffs — business lines becoming new corps — arrive later, with full business-line segments.)

## 2.10 Insolvency & the Health State Machine

Corp health is a state machine, not a binary:

**healthy → stress → distressed → reorganization or liquidation**

- **Stress:** missed payments, covenant breaches, deteriorating coverage.
- **Distressed:** junk downgrade, restructuring talks, collapsing stock price.
- **Reorganization** (Chapter 11-style): the corp keeps operating while debt is haircut; many emerge from it — bankruptcy is not automatically a point of no return.
- **Liquidation** (Chapter 7-style): the actual point of no return — delist, dissolve, assets sold off, possibly piecemeal to competitors.

**Drivers:** cash flow vs debt service (interest coverage), earnings misses, shock exposure, regulatory fines, scandal-driven revenue loss (§2.11), rate tightening (§1.8), confidence loss.

**Market effects of failure:** creditor and supplier receivable writedowns, workforce layoffs flowing into the unemployed pool (Public tier), short-seller profits, distressed-asset buyers (§2.13), index removal, coverage spikes. A major-corp bankruptcy is a systemic signal: credit spreads widen through the monetary plumbing (§1.8).

## 2.11 Scandal System

Scandals are generated by a **hazard-rate process, not a schedule** — the requirement is natural rarity and divergence: never exactly every N days, and two scandals hitting the same corp on the same day must be rare but possible.

- **Hazard:** per-corp, per-tick base scandal hazard = f(exec-persona scandal proneness, board independence, governance quality, attention score, industry). Seeded draws produce natural clustering and gaps; a same-day double falls out of two independent low-probability draws, with no special-casing.
- **Severity ladder:** minor (headline noise) → moderate (price move, investigation) → major (exec exit, fines, recall) → **existential** (fraud-level — feeds the §2.10 state machine directly).
- **Cascades:** a scandal at one corp raises hazards for related ones — industry-wide scrutiny waves, supplier contagion. Systemic clusters emerge (the Lehman-2008 pattern: the remembered scandal is the tip of a web).
- **Political mediation:** cascades do not propagate unimpeded through politics. Government can *damp* a cascade (rescue, reinstatement, regulatory cover — e.g., when a corp's known-for label carries national-goal status) or *amplify* one (investigations, subpoenas, hearings). Scandal resolution consults the governance tier (§1.14): who holds power, who has an interest in the corp, and what the political cost of letting it burn is.
- **Unified event framework:** base hazard × modifiers × severity distribution × transmission path — one machinery for every event type in the model, from world-scale shocks (§1.7) to corp-scale scandals to populace-scale events.
- **Calibration harness:** the delicate weight balancing is found by testing, not guessing — headless seeded runs collect event-frequency stats against target distributions (e.g., "X major scandals per 100 corps per year"), and weights are iterated until stats land. The same harness calibrates every event type in the unified framework.

## 2.12 Labor Actions

Labor unrest follows an **escalation ladder**, with seeded durations:

**grievance buildup** (wage stagnation vs inflation, satisfaction decline) → **unionization drive** → **slowdown** → **strike call** → **negotiation** → **settlement** (wage hike = cost, satisfaction recovers)

- Labor-intensive sectors (retail, airlines, autos, services) have higher propensity; highly automated sectors lower.
- **Labor-market tension:** the unemployment pool sets worker bargaining power. Small pool (tight labor market) → more strikes, more wins; large pool → compliance. A Phillips-curve-like relationship falls out of the Public entity's structure (population = employees + unemployed) — macro conditions and labor politics move together.
- **Effects:** efficiency (§2.2-D), wage costs, ESG-S score (§2.7), public sentiment (sometimes sympathy, sometimes not), politicians taking sides (§1.14.8).
- **Strike-wave contagion:** one sector's win emboldens similar sectors via attention and sentiment.

## 2.13 Synthetic Participants

The market is mostly synthetic; LLM investor agents are a minority overlay (§1.9). Participant archetypes, seed-drawn so diversity comes from parameters rather than per-entity scripting:

| Archetype | Profile |
|-----------|---------|
| Index / passive funds | Price-insensitive mechanical flow: buy at index weight, rebalance only on inflows/outflows; dampen volatility |
| Pension funds | Patient, liability-driven, allocation targets, slow rebalancing, rate-sensitive; some with ESG mandates |
| Hedge funds | Strategy families: long/short, macro, quant/CTA trend-following, **activists** (buy stakes, demand change — ties to board activist pressure), **distressed** (buy failing corps' debt — ties to §2.10) |
| Broker-dealers | Market makers (liquidity, spreads), IPO underwriters (§2.16), M&A advisors |
| Retail crowd | Day traders, swing traders, momentum chasers, sentiment-driven herders; attention-reactive; meme-stock potential |
| Algo hobbyists / quants | Periodic strategy redraws within a family (weekly/monthly method adjustment) — creates learnable patterns, a game for the LLM under test |
| Corporate treasuries | Buybacks and issuance, exec-persona driven (§2.2-E) |
| Foreign investors | FX-sensitive cross-border flows (§1.8) |
| Vulture / distressed funds | Appear during bankruptcy cascades (§2.10) |

Each participant = strategy profile + capital + horizon + rebalance frequency + risk tolerance. **The strategy mix defines the market's character per seed:** a quant-heavy seed trends harder, a passive-heavy seed is calmer. Different seeds produce different market regimes — real testing diversity for LLM agents.

## 2.14 Price Formation (Hybrid)

- **Anchor:** fundamentals set value — earnings, with multiples regressing toward sector averages. The anchor moves on earnings surprises (quarterly schedule, §1.9), scandal revelations (§2.11), shock transmission (§1.7), and attention shifts (§2.6).
- **Price:** anchor + flow pressure × an illiquidity coefficient (market-cap based — large caps absorb flow, small caps move). Synthetic participants (§2.13), investor-agent orders, and shock-driven flow all trade against it.
- **Mean reversion:** price drifts back toward the anchor over time — noise and herding displace it, fundamentals pull it back.
- Net effect: world events have grounded influence (the anchor) while trading has emergent influence (flow around it) — the hybrid settled in the world-tier discussion.

## 2.15 Strategic Backing

Large corporations back startups in hot sectors: an equity stake plus a commercial commitment — the startup builds on the backer's products. Vendor-financing flavor: the backer's investment money flows back out as purchases of the backer's own hardware/services.

- **Why it's in the model:** ripple transmission without M&A (a hot known-for label lifts backed *and* backers); ecosystem entrenchment via switching costs; endogenous sector waves (a heated area → big-corp backing → more startups with that label → self-reinforcing boom, composing with §2.9's world-state-weighted entry).
- **Relationship type:** `strategic backing` (backer corp → backed startup): equity %, commercial commitment, ecosystem tie — a new inter-corp relationship on the signal bus, emitting sector-wave and ripple signals.
- **Risk paths:** circular demand — a sector cool-down hits both sides; regulatory-scrutiny events can force divestitures. The real-world legality sits in a gray zone (minority stakes + arms-length terms are generally fine; antitrust bites on de facto control, exclusive foreclosure, or circular revenue inflating reported demand; disclosure rules make it visible) — modeled as a scrutiny probability, not a legal simulation.
- **Exits:** backed startups graduate via IPO (§2.16) or acquisition (§2.8) — a strategically-backed startup going public is the emerging-tech moment par excellence.

## 2.16 The IPO Chain

The private → public transition, fully specified:

1. **Underwriting** — broker-dealers (§2.13) commit to selling shares and price the offering on institutional demand gathered on the roadshow. Offer prices are commonly set below what the market will pay.
2. **Prospectus (S-1)** — the first comprehensive public document. **An IPO is an observability event:** an opaque corp (news and leaks only) becomes fully transparent overnight — financials, risk factors, insider holdings (§2.5).
3. **First-day trading** — the IPO pop, then high-volatility price discovery; retail allocation is attention-driven (§2.6).
4. **Lockup expiry** (~180 days) — insiders and early backers (including strategic backers, §2.15) may sell; price pressure is common.
5. **Normal life** — the corp enters Tier 1 quarterly earnings reporting (§2.6) and index-eligibility conversations (§2.2-C).

**Sector signal:** a cluster of IPOs in one known-for area is an emerging-tech boom indicator — investors, human or LLM, learn to read IPO waves. The attention-score machinery handles the buzz for free: a hot-sector IPO spikes attention across the label, and every available scrap of information about the newly public corps gets devoured.

## 2.17 Government Incentives & Obligations

The government↔corporation interaction channel: the state offers tax breaks and similar benefits for meeting quotas it believes matter for national well-being, and imposes friction obligations on corporate conduct. Everything here moves physical numbers — cash flow, costs, effective tax rates — never vague influence.

**Two subtypes:**

- **Pull incentives** — tax breaks/benefits conditional on quota fulfillment: hiring incentives (steering the unemployed pool toward national targets), regional development, strategic-sector priorities (chips, quantum, energy — these often ride known-for labels).
- **Pushback obligations** — friction on negative corporate actions: layoff pushbacks, where firing without valid justification triggers mandatory continued payment for a noticeable period (the ~2008-era unemployment-crisis mechanic: WARN/Kurzarbeit-style severance friction). Concretely: layoff cost = base severance × a friction multiplier when justification is weak.

**Persona-weighted responses.** The exec persona decides how each corp reacts to the same incentive or obligation: a min-max-headcount persona resists hiring pledges; a growth persona embraces them — and risks breach when the cycle turns. Two corps facing identical policy make different lasting commitments because of who they are.

**Lasting commitments.** Responses create commitment state with a duration:

- Hiring pledges run N quarters — fulfillment keeps the benefit; breach triggers clawback plus a sentiment hit.
- Accepted layoff obligations run N periods of payments.
- Path dependence: today's commitments constrain tomorrow's math.

**Interlocks:**

- *Unemployed pool* — hiring incentives drain it faster; pushback obligations cushion it (§2.12's bargaining-power input).
- *Labor actions* — pushback raises the cost of firing, shifting the §2.12 ladder's settle-vs-fire calculus toward settlement.
- *Group F interface* — the counterpart to government-as-customer (the public-sector contracting channel, §3.6): government-as-subsidizer.
- *Sentiment* — kept pledges read positive, broken ones negative (§1.14.8 sentiment layers).

## 2.18 Disclosure Events (The Truth Pipeline)

The machinery that turns hidden state into published facts — and the reason spin eventually breaks. Most of it already exists: scandal hazards (§2.11) can trigger investigations, interest groups (§1.14.7) and regulators initiate, and litigation rulings are already events (§1.14.5).

**The disclosure event class:**

- **Investigation findings** — seeded draws weighted by scandal severity, governance quality, and attention; they unfold over ticks (filing → probe → findings). The findings are published facts.
- **Court rulings** — corp litigation (consumer suits, securities suits, regulatory contests) resolves through the §1.14.5 machinery; the ruling publishes facts (liability, damages, injunctions).
- **Forced disclosures** — the corp is made to publish (subpoenas, listing requirements, bankruptcy proceedings §2.10).

**The spin rule on publication:** official statements never state falsehoods about already-published facts — they contradict or omit *unpublished* truths, and reframe after publication. When a disclosure event lands, the official line visibly changes tone and the scandal ladder (§2.11) advances toward admission/resolution stages. Doubling down after a ruling escalates consequences (penalties, sentiment spirals).

**Ripples on publication:**

- The price anchor moves (§2.14) — disclosure is hard information; flows reprice around it.
- Public perception inputs update (§3.4).
- Attention spikes (§2.6) — disclosure events are inherently reportable.
- Derived ESG and institutional flows react (§2.7).

**The agent-learnable dynamic:** investigation filings and court dockets become *leading indicators* — the moment spin is about to break. Reconciling first-party claims against dockets and later facts is a deep cross-channel reading skill for the arena, and the simulation should make that skill *pay*: agents who track the truth pipeline should outperform agents who read only the spin.

---

# Section 3: Public Tier

The biggest influence in the real world, aggregated into one entity: the American public. Not a population of individuals — a single aggregate representation with a handful of tiltable fields, coupled to every tier above and below. The governing rule: **emergent where possible** — no standing field for anything that "can vary wildly and even feel somewhat random."

## 3.1 Design Principles

- **One aggregate entity.** The public is a set of numbers, never a crowd of individuals. People materialize only where narrative needs them (materialized workers, scandal notables — the LOD philosophy of §1.3/§2.1).
- **US-centric by design.** The entity models the American public: the two-party system, voter alignment, per-company perception. Other countries' publics stay abstract inside their country entities (§1.2). Scope discipline: the simulation is observably from a US investor's perspective — faithfully modeling every government type and every country's laws would be a project that never ends.
- **Emergent tolerance.** There is no "tolerance" field. Willingness to accept government choices and corporate activity is computed on the fly from pre-existing indicators (alignment, perception, conditions) whenever a decision point needs it — a standing always-on number would be false precision.
- **Believability over accuracy.** The public is modeled so elections and sentiment produce believable financial effects — not so the election itself is 100% accurate.
- **Observability.** Investor-LLMs never see this tier directly; sentiment must be derived from article context (§2.5). The public is what journalism reads *about*, never what the agent reads *from*.

## 3.2 Population Core

A strict partition plus one independent field:

```
total population = employed + unemployed + not_in_labor_force
voters           = seed-drawn % of total population   (independent field)
```

- **employed** = Σ corp workforces + the public-sector residual (§3.6).
- **unemployed** — potential workers: §2.12's bargaining-power input and the hiring-cap pool (no unfounded employee spikes — corps hire from here).
- **not_in_labor_force** — those unable to work for whatever reason.
- **voters** — not bounded by the partition, never summed into anything, capped at total population; a seed-tied percentage with a configurable floor/cap band (real-world US voter-eligible share ≈ 75–80% as the calibration reference). Counts drift over time, with election-period volatility (§3.5).
- The total population may be slightly under-represented — this is an aggregate snapshot, and nothing downstream reads it person-by-person.

## 3.3 Voter Alignment

- **Shape:** per-party vote percentages — mirroring real-world popular-vote visibility, simple to compute and to observe.
- **The electoral college is deliberately not modeled.** What matters is that the election is believable, not that it is 100% accurate: the simulation targets financial effects, not the election itself.
- **Drift drivers:** campaign-driven waves through the sentiment layers (large patterns) plus small idiosyncratic noise (individual flips and non-voting exist but are not dominant). Campaigns and the journalism around them carry the impact (§3.5).
- **Feeds:** elections (§1.14.8) consume alignment directly — one shared variable, no duplication.

## 3.4 Per-Company Perception

- **The engaged minority.** Perception is held by a static percent of the population (slightly variable, relatively low by default): the vast majority has bigger worries than a corp laying off "400 complete strangers." The quiet majority is baseline stability — scores move only when something reaches the engaged.
- **The engaged are noisy.** Their reactions generate articles → attention (§2.6) → the observable channel (§2.5). Perception dynamics: event → engaged-minority reaction → perception shift + article generation → attention spike, exactly when it deserves to be.
- **Source of truth.** The public entity owns per-corp perception; corps hold mirrors (§2.2-H). One variable, two readers.
- **Covers public and private corporations alike.** The private-corp difference is exactly two things: information flows only through leak and product events (§2.5), and private corps compete directly with public corps for customers — for them, perception + market share *is* the demand model (the Valve/Steam precedent).
- **Formation inputs:** article tone/frequency (via the reportability filter), scandal decay (§2.11), labor actions (§2.12), earnings surprises, incentive/pledge fulfillment (§2.17).

## 3.5 Election-Cycle Media Dynamics

US-focused full treatment; the **reportability filter** governs what reaches the investor's channel from anywhere in the world:

| Global occurrence | Reaches journalism? | Treatment |
|---|---|---|
| US election cycle | Yes, heavily | Full noise treatment: event surge + bias amplification + signal-in-noise challenge |
| Overseas war | Yes | Heavy coverage; import/financial effects bleed in, mixed with opinionation about the war |
| Natural disaster | Partially | Local coverage; usable info only where it occurred or if supply lines were hit |
| Foreign elections | Rarely | Background |
| Diplomatic interactions (org↔country, country↔country) | Yes | Covered as events — sector-signal potential via known-for labels |
| Global institutions generally | Background | Glossed over, for simplicity |

- **Event surge:** election-exclusive event types occur only during windows — debate blowups, opposition-research leaks, campaign-finance scandals, election-timed policy announcements — and general event reportability rises (a modifier on the §2.11 hazard machinery).
- **Bias amplification:** outlet lens intensities spike during windows — heavier editorializing and opinion mixing across all fields.
- **Signal vs noise — the testing heart:** effective information quality for the investor-LLM *drops* during windows. Agents face their hardest information environment exactly when political stakes are highest, and performance should degrade predictably in election windows — a measurable property for the calibration harness (§2.11).

## 3.6 Public-Sector Field

`public_employment` — a residual count keeping the partition honest (employed = Σ corp workforces + public sector). One number, cheap, with meaningful cross-tier effects:

- **Contracting channel (the key one):** when in-house public capacity falls below a function's needs, the work goes to contract — aviation software, surveillance, military systems. Contract revenue flows to tagged corps (defense, aerospace, IT services, security), updating group F's government-revenue dependence. Government becomes a *customer* of the corporate tier — cross-tier causality from a single residual number.
- **Government shutdown / budget events:** the budget cycle is a bill flow (§1.14.2); failure means furloughs → the unemployed pool spikes, contractor revenue stops mid-stream, coverage spikes (home country — it passes the reportability filter). Periodic, believable, financially meaningful; it exercises the governance→public→corp chain end to end.
- **Labor-market cushion:** public hiring is counter-cyclical — hiring in downturns cushions the unemployed pool; austerity layoffs amplify it. One modifier on §2.12's bargaining-power math.
- **Incentives channel:** see §2.17 — pull incentives and pushback obligations, persona-weighted, with lasting commitments.
- **Deferred depth (future):** sovereign-capability modeling, public wage-inflation transmission, incentive-package negotiations.

## 3.7 What the Public Does

The public is not passive; its actions flow through mechanisms that already exist:

- **Voting** — via alignment into elections (§1.14.8, §3.3).
- **Buying** — the retail-crowd archetype is the public's market-facing behavior (§2.13); attention-driven herding connects perception to flows.
- **Striking and protesting** — labor actions on the employee side (§2.12); protests as events in the unified framework (§2.11).
- **Enduring** — the quiet majority is the baseline stability that loud moments only punctuate.

---

# Appendix A: Tier Map (Visual Overview)

How the tiers relate, what each carries, and where the signals flow. Example text is illustrative — the structure is the settled design.

```
        ┌──────────────────────────────────────────────┐
        │  WORLD (§1)                                  │
        │  countries · leaders · relationships · orgs  │
        │  conflict · shocks · monetary plumbing       │
        └───────┬────────────────────────────▲─────────┘
                │ taxes · tariffs · regs     │ perception→policy
        ┌───────▼────────────────────────────┴─────────┐
        │  GOVERNANCE (§1.14)                          │
        │  bill flows · decrees · court composition    │
        │  elections · interest groups · incentives    │
        └───────┬────────────────────────────▲─────────┘
                │ laws · contracts · subsidies│ lobbying · votes
        ┌───────▼────────────────────────────┴─────────┐
        │  CORPORATE (§2)   ~1,000 corps               │
        │  schema A–I · sector packs · personas        │
        │  scandals · lifecycle · backing · IPOs       │
        │  ★ stock market = the hub where money shows  │
        └───────┬────────────────────────────▲─────────┘
                │ wages·layoffs·strikes      │ headcount·benefits
        ┌───────▼─────────┐        ┌─────────┴──────────┐
        │  WORKFORCE      │        │  PUBLIC (§3)       │
        │  ledgers ·      │        │  population core · │
        │  materialized   │        │  voters · align-   │
        │  workers ·      │        │  ment · perception │
        │  labor ladder   │        │  public-sector     │
        └─────────────────┘        └─────────┬──────────┘
                                             │ sentiment · voting
        ┌────────────────────────────────────▼──────────┐
        │  OBSERVATION (cross-cutting)                  │
        │  journalist doors · outlets with lenses       │
        │  reportability filter · signal-in-noise       │
        └────────────────────────────────────┬──────────┘
                                             │ articles — the ONLY
                                             │ agent-visible channel
                                    ┌────────▼─────────┐
                                    │ investor LLM /   │
                                    │ financial arena  │
                                    └──────────────────┘
```

| Tier | Core entities | Key tags / enumerations | Emits (signals) | Consumes |
|------|--------------|------------------------|-----------------|----------|
| **World** (§1) | countries, leaders, intl orgs, conflicts | gov types · diplo flags (ally/rival/sanctioned/tariff-war) · org authority (binding/veto/suasion) · conflict states (peace→frozen) · shock types | shocks · plumbing moves · sanctions · tariffs · alignment shifts | — (root of the chain) |
| **Governance** (§1.14) | bills, regulations, interest groups, court composition, elections | channels (bill flow / decree) · argument types (commerce/takings/due process/1A/equal protection) · severity ladder · sentiment layers · outlet lenses | laws · regulations · enforcement · elections · incentives | perception · lobbying spend · votes |
| **Corporate** (§2) | ~1,000 corps + synthetic participants | sectors · known-for topics · statuses (active→delisted) · exec personas · participant archetypes · report tiers | earnings · scandals · lifecycle events · prices · backing ties | laws · taxes · tariffs · flows · shocks |
| **Workforce** (§2.2-D, §2.12) | per-corp ledgers, materialized workers | satisfaction bands · unionization · escalation-ladder stages | labor actions · hiring/attrition flows | corp events · wage math |
| **Public** (§3) | one aggregate entity | party vote % · engaged-minority share · reportability classes | alignment · perception · voter counts · votes | events · articles · economic conditions |
| **Observation** (cross-cutting) | journalist doors, outlets, platform templates, official sites | outlet lenses (bias/depth/audience) · platform archetypes (X-like/Meta-like) · reliability tiers (facts/spin/chatter) · election-window multipliers | articles · posts · reviews · spec pages — the channels agents see | hidden state · events · public sentiment |

---

# Appendix B: Interaction Interface (Note)

The simulation is not observed directly — it is *interacted with* through a **separate mock stock exchange** exposing a **REST API** the investor-LLM (or human) connects to: reading the observable feed (market data, articles, social channels, product info) and submitting orders and decisions. Everything the simulation knows beyond the observability contract (§2.5) stays behind the exchange boundary.

The simulation is **configured by files injected alongside the Docker containers** (`config/` — world setup, seeds, arena parameters), immutable for the duration of a run: the engine never accepts live configuration changes, which keeps its determinism intact. The exchange UI is a read-only run summary plus the portfolio pages; the engine publishes nothing beyond the observability feed.

This appendix is deliberately a note, not a spec: the full interface design, endpoints, and data contracts live in a separate technical doc.
