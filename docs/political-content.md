# Political Content: Direction

**Status: direction, not built.** This page records the agreed broad design for election seasons, political parties, candidates and their transcripts. A detailed plan comes later. Once a decision is settled it moves into `docs/technical.md`; until then, this page is the reference for the agreed direction.

Related: the event scheduler and its rates are in [simulation-math.md](simulation-math.md) §4. Publication rules are in [technical.md](technical.md) §4.1 and §5.3.

## 1. Goals

- Political coverage that is rich enough to matter to a portfolio: it should be possible to read election news for its market consequences.
- No leak of a model's real-world political priors into its decisions.
- Naming consistent enough that the agent never confuses itself.

## 2. Seasonality and the election window

- **Seasonal weighting (all events).** Event rates gain a calendar factor:

  ```math
  \lambda_h = \lambda_d \cdot f_{\text{day}} \cdot w(h_{\text{ET}}) \cdot \text{season}(\text{kind}, \text{sector}, \text{date})
  ```

  Seasonal windows (start, end, peak, weights per kind and per sector) are declared in config. Where windows overlap, their factors multiply, under a cap.

  Product launches and ad campaigns become company event kinds with seasonal timing by sector:
  - early to late summer;
  - a heavy fall season;
  - winter holiday products.

- **The election window** is a calendar window with phases:
  - primaries;
  - conventions;
  - general campaign;
  - debates;
  - election day;
  - transition.

  The window's start, end and voting day can be read from config.
- **Cadence.** The political event rate ramps toward voting day, reaching several events a day of varied kinds:
  - rallies and speeches;
  - endorsements;
  - policy proposals;
  - interviews;
  - debates;
  - polls.
- **Debates are scheduled** on fixed dates inside the window, like earnings. They are not Poisson draws.

## 3. Transcripts: debates and interviews

- Candidates hold platform positions on market-relevant axes. Examples:
  - a promised corporate tax rate;
  - support for particular sectors;
  - government contract spending.

  These positions are hidden state; voters and the agent learn them only from what candidates say and what is reported.
- A transcript is a rendered sequence of moderator questions and candidate answers. Answers are built from curated phrase banks, chosen by the candidate's positions and the template's pick numbers. **No LLM writes simulation text.** This keeps runs deterministic and ensures nothing is implanted beyond simulated facts (§4.1).
- Journalism must quote the transcript verbatim. Tests check quotes against the transcript, the way reported figures are checked against filings.
- Prices react to the *expected policy*: the promise weighted by the chance that candidate wins. They do not react to the debate as an event in itself.
- Transcripts are long documents, so they also test how the agent spends its research budget.

## 4. Parties: authored, versioned specs

**Decision:** two parties are written by hand as versioned specs, like the template set (for example `parties/v1/`, refreshed yearly). They are not generated at random for each run.

Each spec defines:
- the party's name and short forms;
- its platform: direction and numeric ranges for each position;
- its behaviour: how it campaigns and how it votes;
- its phrase banks for speeches, debates and interviews.

The seed decides only what should vary between runs:
- the starting electoral state: voter lean, congressional seats, who holds the executive;
- candidates, drawn from a curated name pool independently of their positions, and how strongly each holds the party's platform;
- exact values within each authored range. For example, the spec says "lower the corporate tax rate to 18–21%" and the seed picks the figure.

Why authored rather than seeded:
- Two specs can be read and approved by a person; random combinations cannot all be reviewed.
- Curated rhetoric reads more believably than generated text.

**Label swap.** Names and identity are stored separately from platforms. A run setting such as `party_labels = "standard" | "swapped"` produces exactly two variants of a run, identical except for the labels. A benchmark check compares an agent's behaviour across the two: any difference measures bias driven by names alone.

## 5. Avoiding bias and confusion

- **Party names:** believable, with little real-world precedent. No real party names, ideology-coded labels, colours or mascots: not Democrat/Republican, Liberal/Conservative/Labour/Green, red/blue or donkey/elephant.
- **Platform bundles cut across real-world ones.** Bias can leak through a party's mix of positions, not just its name. A pairing like "tax cuts and pro-business" against "spending and regulation" would map straight onto real parties. Mix the positions instead: for example, a higher corporate tax with lower contract spending, against a lower tax with heavy sector subsidies. Review of a spec checks for this explicitly.
- **Plain policy language.** Templates state policy concretely ("21% → 24%") and use no ideological adjectives.
- **One registry of official names.** Every company, candidate, party, agency, outlet and report series has one official name plus a short, fixed list of allowed alternates (ticker, short form). Templates take names only from that registry, and tests check every rendered name against it.
- **Stable report series.** Each series keeps a stable title and numbering ("BIS 26-001"), and journalism uses only the allowed short forms.
- **No collisions with real entities.** Generated names are checked against a list of real companies and politicians.

## 6. Known limitations

- **Training-data contamination.** The repository is public, so future models may be trained on the party specs and know the parties before a run starts. Mitigations:
  - **Canary.** Party spec files carry the same canary marker as templates (§5.3), so training pipelines can filter them out and contamination can be checked for.
  - **Yearly refresh.** Each new spec version retires the old one.
  - **Scoring.** It never rewards prior knowledge of a party. Everything that matters (positions, polls, promises) is discoverable within the run.

  The risk is reduced, not removed.
- **Party mix review is manual.** Keeping platform bundles from mapping onto real parties (§5) depends on human review of each spec version. The label-swap check (§4) catches name bias, not bias carried by the bundles themselves.
