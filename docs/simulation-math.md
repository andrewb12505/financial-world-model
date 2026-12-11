# Simulation Math

A living reference for the equations the engine runs and the reasoning behind each one. When a formula, constant or default changes in code, update this page in the same change. Each section names the source file it describes, so you can check this page against the code.

Notation:
- $\mathcal N(\mu,\sigma)$ is a normal draw.
- $U(a,b)$ is a uniform draw.
- $\operatorname{clamp}_{[a,b]}$ bounds a value.
- Every draw comes from a seeded stream `SeedTree::stream(domain, entity)` (docs/technical.md §7.1). The same seed and config always give the same numbers.

Status: the **calibration, initialization and event-emission layers** are built. Event impulses are recorded but **do not move prices yet**: market bars are still a scaffold (§3). Price formation is the next layer and will get its own section here.

---

## 1. Calibration (`engine/src/calibration.rs`)

The baseline is the 2026 Nasdaq history. It is read-only; calibration derives new values from it.

- **Session close:** the close of the last regular-session bar (one ending 10:00–16:00 ET).
- **Returns over gaps:** each pair of consecutive observed closes gives a log return $r$ spanning $k \ge 1$ sessions.
- **Winsorization:** per ticker, the per-session-scaled return $r/\sqrt k$ is clamped to its $[1\%, 99\%]$ quantiles (nearest rank). Then $r' = \sqrt k \cdot \operatorname{clamp}(r/\sqrt k)$.

Drift and variance per session, over $n$ returns:

```math
\mu = \frac{\sum r'}{\sum k}, \qquad
\sigma^2 = \frac{1}{n-1}\sum \frac{(r' - \mu k)^2}{k}
```

Beta against an equal-weighted market factor $m_t$ (the mean of winsorized one-session returns on date $t$):

```math
\beta = \frac{\operatorname{cov}(r, m)}{\operatorname{var}(m)}
```

**Fallback:** a ticker with fewer than `min_returns` (20) returns gets the cross-sectional median $\mu$ and $\sigma$, $\beta = 1$, and is flagged `Fallback`.

Summation order is fixed (symbols, then dates), so results are bit-identical between runs.

## 2. World initialization (`engine/src/world.rs`, `engine/src/corp.rs`)

### 2.1 Company size

A listed company's net worth comes from its trading activity: dollar volume divided by an assumed daily turnover ($\tau = 0.008$, `corporate.public_daily_turnover`):

```math
W_{\text{public}} = \frac{V_{\text{daily}} \cdot P_{\text{last close}}}{\tau}
```

A private firm takes the size of a random public peer in its sector, scaled and perturbed, then clamped to that sector's public range:

```math
W_{\text{private}} = \operatorname{clamp}_{[W_{\min}, W_{\max}]}\!\left( W_{\text{peer}} \cdot s \cdot e^{\varepsilon} \right), \quad \varepsilon \sim \mathcal N(0, \sigma_{\text{size}})
```

### 2.2 Demand, share, revenue, cash

Total quarterly demand $D$ is split between sectors by net worth. A company's market share is its share of its sector's net worth:

```math
D_j = D \cdot \frac{\sum_{i \in j} W_i}{\sum_i W_i}, \qquad
\text{share}_i = \frac{W_i}{\sum_{i' \in j} W_{i'}}, \qquad
R_i = D_j \cdot \text{share}_i
```

Starting cash is a random number of quarters of revenue: $C_i = R_i \cdot U(0.5, 4.0)$.

Per-company traits, drawn in a fixed order:
- operating margin $m \sim \mathcal N(0.10, 0.08)$, clamped to $[-0.5, 0.6]$;
- sentiment and party alignment, clamped to $[-1, 1]$;
- first earnings day $\sim U\{1, \dots, 63\}$ sessions after day 0.

### 2.3 Quarterly income

Tax applies only to positive operating income:

```math
\text{op} = R \cdot m, \qquad
\text{tax} = \max(\text{op}, 0) \cdot t_{\text{corp}}, \qquad
\text{net} = \text{op} - \text{tax}
```

### 2.4 Politics

- Voter lean $\ell \sim \mathcal N(0, \sigma_\ell)$, clamped to $[-1,1]$.
- Turnout $\sim \mathcal N(\mu_T, \sigma_T)$, clamped to $[0.5, 1]$.
- The executive is Party B with probability $\operatorname{clamp}_{[0,1]}(0.5 + \ell/2)$.
- Party B's share of congressional seats is $\operatorname{clamp}_{[0,1]}(0.5 + \ell\,\kappa + \mathcal N(0,\sigma_{\text{seat}}))$, where $\kappa$ is `seat_sensitivity`.
- The opening poll publishes lean and turnout with $\mathcal N(0, \sigma_{\text{poll}})$ noise.

## 3. Scaffold market bars (`engine/src/market.rs`)

Until price formation exists, each session bar copies OHLC from the last baseline row. Volume is seeded:

```math
V_{\text{bar}} = V_{\text{daily}} \cdot w_{\text{slot}} \cdot \exp\!\left(\sigma z - \tfrac{\sigma^2}{2}\right), \quad z \sim \mathcal N(0,1),\ \sigma = 0.3
```

$w_{\text{slot}}$ is the calibrated U-shaped intraday volume profile. The $-\sigma^2/2$ term keeps the expected volume at $V_{\text{daily}} \cdot w_{\text{slot}}$.

## 4. Event scheduler (`engine/src/schedule.rs`)

The clock advances in 1-hour ticks. On each tick the scheduler decides **which events are due**, and the newsroom writes them. Events have two kinds of trigger:
- scheduled (earnings and their notices);
- random (Poisson).

Calendar windows (election seasons, holidays) are designed but not built yet.

### 4.1 Earnings schedule

Each public company reports every `QUARTER_SESSIONS` = 63 trading sessions. It starts on its first earnings day (§2.2), which spreads reports evenly across the quarter.

Each company also has a habit, drawn once (stream `EarningsHabit`):
- **report hour:** premarket 07:00 ET with probability `premarket_share` = 0.5, otherwise after the close at 17:00 ET;
- **notice lead:** $L \sim U\{10, \dots, 20\}$ sessions.

The date notice (a press release) goes out at 08:00 ET on

```math
\text{notice\_day} = \max(\text{due} - L,\ 0)
```

It is published once per cycle (the `earnings_announced` flag). The report clears the flag.

**Backlog.** A company due within its lead time at day 0 would otherwise flood day 1 with notices. Those notices are published at day 0's close instead (1,054 on the real baseline), so notices run at a steady rate from the first session.

**Which session counts as today:** `session_today` returns the current trading day if it is a session day. From 16:00 ET onward it returns the session that just closed, because after-close reports belong to the session that ended.

### 4.2 Random events: a Poisson process

Each random kind has a daily rate $\lambda_d$ (`per_day`), a factor for weekends and holidays (`off_day_factor`) and an ET hour profile $w(h)$ with $\sum_h w(h) = 1$. The rate per hour is

```math
\lambda_h = \lambda_d \cdot f_{\text{day}} \cdot w(h_{\text{ET}}), \qquad
f_{\text{day}} = \begin{cases} 1 & \text{session day} \\ \texttt{off\_day\_factor} & \text{otherwise} \end{cases}
```

The number of events in the hour, $N \sim \text{Poisson}(\lambda_h)$, is drawn by Knuth's method (multiply uniforms until the product falls below $e^{-\lambda}$), capped at 64. Each (tick, kind) pair has its own stream (domain `EventSchedule`), so changing one kind's rate never shifts another kind's draws.

| Kind | $\lambda_d$ | Off-day factor | Hours (ET) | Tier |
|---|---|---|---|---|
| Corporate tax change | 0.012 | 0 | 11–18, flat | Major |
| Government contract award | 1.0 | 0 | 9–17, flat | Notable |
| Poll release | 0.4 | 0.3 | 6–11 (weight 2), 17–19 (weight 1) | Notable |
| Sector demand shift | 0.6 | 0 | 08:00 and 10:00 | Notable |

The 0.012/day tax rate is about 3 changes a year (≈ 252 sessions × 0.012).

### 4.3 Tiers and coverage

| Tier | Outlets covering it | Used for |
|---|---|---|
| Routine | 0 (official document only) | notices; reports from smaller companies |
| Notable | 1–2 | contracts, polls, sector shifts; reports ranked in the top 15% by size |
| Major | 2–4 | tax law; reports ranked in the top 2% by size |

An earnings report's tier depends on the company's rank among public companies by $(W, \text{reverse id})$: `major_fraction` = 0.02 and `notable_fraction` = 0.15. Every company still files; size decides only how much journalism a report gets.

### 4.4 Cadence

Expected reports per session: $N_{\text{public}} / 63 \approx 4675/63 \approx 74$, with the same number of notices. Measured on a 60-day real run:

| Measure | Per session day |
|---|---|
| Earnings reports | ~74 |
| Earnings notices | ~74 |
| Random events | ~1.5–2 |
| Notable (all kinds) | ~11 |
| Major | ~1.5 |

Most of the volume is Routine filings. Journalism, the part an agent reads as news, runs at about a dozen stories a day across the whole market. Reports cluster at 07:00 and 17:00 ET, and polls and sector releases fall mostly in the morning, so the agent's 15:00 ET turn mostly sees overnight and early-day news.

### 4.5 How often a portfolio is quiet

For a holder of $k$ companies (assume each in a different sector), the relevant random events form a Poisson process with daily rate

```math
\lambda_{\text{rel}} = \underbrace{0.012}_{\text{tax}} + \underbrace{0.4}_{\text{polls}} + k\left(\underbrace{0.6/12}_{\text{own sector}} + \underbrace{1/63}_{\text{own report}}\right) + \text{contracts won}
```

The chance that 10 days pass with none of them is

```math
P(\text{quiet}) = e^{-10\,\lambda_{\text{rel}}}
```

| Holdings $k$ | Counting polls | Without polls |
|---|---|---|
| 1 | 0.5% | 46% |
| 3 | 0.1% | 12% |
| 10 | < 0.01% | 0.1% |

**Tuning note:** market-wide polls do most of the work toward the "rarely quiet" target. A single-company portfolio sees company- or sector-specific news only about once every two weeks. If later tuning moves the target to *company-specific* news, the lever is the sector shift rate or a new corporate event kind, not the poll rate. The test `ten_session_spans_are_rarely_quiet_for_any_company` (in `engine/tests/run.rs`) checks under 5% quiet spans for every company over a 250-day seeded run.

## 5. Event impulses (`engine/src/newsroom/kinds.rs`, `engine/src/events.rs`)

Every event records an impulse $I$ (a log-return shock), a volatility multiplier and a decay half-life $h$. **These are recorded only: price formation does not use them yet.** The impact remaining after $t$ hours is

```math
I(t) = I_0 \cdot 0.5^{\,t/h}
```

| Kind | Impulse $I_0$ | Cap | Vol × | $h$ (hours) |
|---|---|---|---|---|
| Earnings report | $0.5 \ln g$, with $g = R_{\text{new}}/R_{\text{prior}}$ | ±0.15 | 1.5 | 48 |
| Tax change | $-0.6\,\Delta t_{\text{corp}}$ | none | 1.2 | 72 |
| Contract award | $0.5 \cdot \text{value} / W$ | 0.10 | 1.2 | 48 |
| Sector demand shift | $0.8 \ln(1+\delta)$ | none | 1.2 | 96 |
| Poll release | 0 | none | 1.0 | 24 |
| Earnings notice | 0 | none | 1.0 | 1 |

The inputs:
- **Earnings revenue:** $R_{\text{new}} = R \cdot e^{\mathcal N(0, 0.05)}$. Income follows §2.3, and cash is $\max(C + \text{net}, 0)$.
- **Tax step:** $\pm 0.005 \cdot U\{1,\dots,6\}$, with the rate clamped to $[0.10, 0.40]$. If the rate is already at a bound, the bill goes the other way.
- **Contract value:** positions × \$150k × years.
  - Positions = round(shortfall × $U(0.05, 0.25)$).
  - Years $\sim U\{1,2,3\}$.
  - The winner is drawn with weight $W\,(1 + 0.5\,a\,e)$, where $a$ is the company's party alignment and $e = \pm 1$ for the executive's party.
- **Sector shift:** $\delta = \operatorname{clamp}_{[-0.15, 0.15]}(\mathcal N(0, 0.04))$, applied to the sector's quarterly demand.

## 6. Run deadline (`engine/src/run.rs`)

A run lasts `[run] days` calendar days and ends at the 16:00 ET close:

```math
T_{\text{end}} = \text{close}_{16{:}00\,\text{ET}}(\text{day}_0 + \text{days})
```

With day 0 = 2026-12-09 and `days = 365`, the run ends at the 2027-12-09 close. Ticks are 1 hour, so a 10-year run is about 87,700 ticks.

---

## Changelog of this page

- **2026-12-11:** first version: calibration, initialization, scaffold volume, event scheduler (earnings schedule, Poisson rates, tiers, cadence, quiet-window analysis), impulses, deadline.
