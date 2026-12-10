//! Minimal world schema — the essential fields of each tier.
//!
//! Pure data types: no RNG, no generation logic (that lives in
//! [`crate::worldgen`]). Field sets are the settled essentials from the
//! design doc:
//!
//! - World tier — [`Country`] / [`Leader`] (design §1.2 / §1.3)
//! - Corporate tier — [`Corporation`] (design §2.2 groups A/B/E essentials)
//! - Public tier — [`PublicEntity`] (design §3.2 / §3.3 / §3.6)
//!
//! [`WorldState`] aggregates the tiers and carries the cross-tier
//! invariants ([`WorldState::validate`]) that the determinism tests and
//! the smoke path check.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Government form — drives succession mechanics later (§1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GovType {
    Democracy,
    Autocracy,
    Monarchy,
    Theocracy,
    PartyState,
    Junta,
}

/// Sovereign credit rating band (coarse; the full Moody's/S&P ladder is
/// not needed for the minimal schema).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SovereignCreditRating {
    Aaa,
    Aa,
    A,
    Bbb,
    Ba,
    B,
    Caa,
    C,
    Default,
}

/// A named leader entity (§1.3). Identity changes via succession mechanics
/// in later branches; here it is a fully populated snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Leader {
    /// Fictional name, drawn from the culture/region people pool (§1.12).
    pub name: String,
    pub age: u8,
    /// Year the leader took office (sim calendar).
    pub tenure_start_year: i32,
    /// −100 … +100 (left ↔ right).
    pub ideology_score: i16,
    /// 0 … 100.
    pub approval_rating: u8,
}

/// A country entity (§1.2) — minimal essentials across the nine field
/// groups: identity, government, treasury, currency/monetary, broad
/// economy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Country {
    /// Stable index-based id (draw order is deterministic from the seed).
    pub id: u32,
    pub name: String,
    pub region: String,
    pub capital: String,
    pub population: u64,
    pub gov_type: GovType,
    /// Ruling faction or party in power.
    pub ruling_party: String,
    /// 0 … 100.
    pub stability: u8,
    /// 0 … 100.
    pub corruption: u8,
    /// Annual government revenue, in nominal USD.
    pub annual_revenue: f64,
    /// Annual government spending, in nominal USD.
    pub annual_spending: f64,
    /// Total government debt, in nominal USD.
    pub total_government_debt: f64,
    /// Debt as a fraction of GDP (e.g. 0.85 = 85 %).
    pub debt_to_gdp: f64,
    pub credit_rating: SovereignCreditRating,
    /// Corporate tax rate as a fraction (e.g. 0.21) — the country-level
    /// lever consumed by the corporate tier (§1.2).
    pub corporate_tax_rate: f64,
    pub currency_name: String,
    /// FX value vs USD.
    pub fx_value_vs_usd: f64,
    /// Central bank policy rate, percent.
    pub policy_rate: f64,
    /// CPI inflation, percent (§1.2 currency/monetary group).
    pub inflation_pct: f64,
    /// Nominal GDP, in USD.
    pub gdp_nominal: f64,
    /// GDP growth, percent.
    pub gdp_growth_pct: f64,
    /// Unemployment rate, percent.
    pub unemployment_rate: f64,
    pub leader: Leader,
}

/// Economic sector — the taxonomy regulations hang on (§1.14.6). Kept
/// coarse for the minimal schema; sector extension packs (§2.4) come later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sector {
    Tech,
    Financial,
    Energy,
    Healthcare,
    Consumer,
    Industrial,
    Agriculture,
    Defense,
}

/// Corporation lifecycle status (§2.2 group A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorpStatus {
    Active,
    UnderInvestigation,
    Restructuring,
    Bankrupt,
    Acquired,
    Delisted,
    IpoPending,
}

/// Size class (§2.2 group A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeClass {
    Mega,
    Large,
    Mid,
    Small,
}

/// Ownership form (§2.2 group A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ownership {
    Public,
    Private,
    StateOwned,
}

/// Named fictional CEO (§2.2 group E).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ceo {
    pub name: String,
    pub age: u8,
    /// Annual compensation, in USD.
    pub salary: f64,
}

/// A corporation (§2.2 groups A/B/E essentials).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Corporation {
    pub id: u32,
    /// Fictional name (§1.12 / §2.1).
    pub name: String,
    /// Fictional ticker; may coincidentally match real tickers (§2.1).
    pub ticker: String,
    /// References [`Country::id`].
    pub hq_country_id: u32,
    pub founded_year: i32,
    pub sector: Sector,
    /// Primary reputational label from the controlled topic vocabulary
    /// (§2.3) — distinct from [`Sector`].
    pub known_for: String,
    pub status: CorpStatus,
    pub size_class: SizeClass,
    pub ownership: Ownership,
    // — Financial core (§2.2 group B) —
    /// Trailing-twelve-month revenue, in USD.
    pub revenue_ttm: f64,
    /// YoY revenue growth, fraction (e.g. 0.07 = +7 %).
    pub revenue_growth_yoy: f64,
    /// Gross margin, percent (0 … 100).
    pub gross_margin: f64,
    /// Net margin, percent (0 … 100).
    pub net_margin: f64,
    /// Net income, in USD.
    pub net_income: f64,
    /// Cash and equivalents, in USD.
    pub cash: f64,
    /// Total debt, in USD.
    pub total_debt: f64,
    /// Shareholders' equity, in USD.
    pub equity: f64,
    // — Workforce interface essentials (§2.2 group D) —
    pub headcount: u64,
    /// Annual attrition rate, percent.
    pub attrition_rate: f64,
    // — Exec persona essentials (§2.2 group E) —
    /// 0 … 100.
    pub greed_index: u8,
    /// 0 … 100.
    pub risk_appetite: u8,
    pub ceo: Ceo,
}

/// A per-party vote share in the voter-alignment map (§3.3).
pub type VoterAlignment = std::collections::BTreeMap<String, f64>;

/// The aggregate public entity (§3.1) — a set of numbers, never a crowd.
///
/// Invariants (enforced by [`WorldState::validate`]):
///
/// ```text
/// total_population = employed + unemployed + not_in_labor_force   (§3.2)
/// employed         = Σ corp headcounts + public_employment        (§3.2/§3.6)
/// voters           ≤ total_population                              (§3.2)
/// voter alignment  shares sum to 100                               (§3.3)
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicEntity {
    pub total_population: u64,
    pub employed: u64,
    pub unemployed: u64,
    pub not_in_labor_force: u64,
    /// Seed-drawn percentage of the population; not part of the labor-force
    /// partition, capped at [`Self::total_population`].
    pub voters: u64,
    /// Residual count keeping the employed partition honest (§3.6).
    pub public_employment: u64,
    /// Per-party vote percentages (§3.3); values sum to 100.
    pub voter_alignment: VoterAlignment,
}

/// The full hidden world state: all tiers in memory, never on the wire
/// (technical_document.md §4.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldState {
    /// The seed this state was generated from (reproducibility fingerprint,
    /// technical_document.md §4.4).
    pub seed: u64,
    /// Config-version label the state was generated under (§3.3).
    pub config_version: u32,
    pub countries: Vec<Country>,
    pub corporations: Vec<Corporation>,
    pub public: PublicEntity,
}

/// A broken cross-tier or within-tier invariant.
#[derive(Debug, Clone, PartialEq, Error)]
#[error("{field}: {message}")]
pub struct SchemaViolation {
    pub field: &'static str,
    pub message: String,
}

impl WorldState {
    /// Checks every cross-tier invariant of the minimal schema. Returns the
    /// first violation found; `Ok(())` means the state is internally
    /// consistent.
    pub fn validate(&self) -> Result<(), SchemaViolation> {
        fn bad(field: &'static str, message: impl Into<String>) -> SchemaViolation {
            SchemaViolation {
                field,
                message: message.into(),
            }
        }

        // — countries —
        if self.countries.is_empty() {
            return Err(bad("countries", "world has no countries"));
        }
        let mut ids: Vec<u32> = self.countries.iter().map(|c| c.id).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() != n {
            return Err(bad("countries.id", "country ids are not unique"));
        }

        for country in &self.countries {
            if country.name.is_empty() {
                return Err(bad("countries.name", "country name is empty"));
            }
            if country.stability > 100 || country.corruption > 100 {
                return Err(bad(
                    "countries.stability",
                    "stability/corruption must be 0..=100",
                ));
            }
            if country.leader.approval_rating > 100 {
                return Err(bad(
                    "countries.leader.approval_rating",
                    "approval rating must be 0..=100",
                ));
            }
            if !(10.0..=500.0).contains(&country.debt_to_gdp) {
                return Err(bad(
                    "countries.debt_to_gdp",
                    format!(
                        "debt-to-GDP {} % out of plausible band 10..=500 %",
                        country.debt_to_gdp
                    ),
                ));
            }
            if !(0.0..=1.0).contains(&country.corporate_tax_rate) {
                return Err(bad(
                    "countries.corporate_tax_rate",
                    "corporate tax rate must be a 0..=1 fraction",
                ));
            }
            if country.fx_value_vs_usd <= 0.0 || !country.fx_value_vs_usd.is_finite() {
                return Err(bad(
                    "countries.fx_value_vs_usd",
                    "FX value must be a positive finite number",
                ));
            }
        }

        // — corporations —
        let country_ids: std::collections::BTreeSet<u32> =
            self.countries.iter().map(|c| c.id).collect();
        for corp in &self.corporations {
            if corp.name.is_empty() || corp.ticker.is_empty() || corp.known_for.is_empty() {
                return Err(bad(
                    "corporations.name",
                    "corp name/ticker/known_for must be populated",
                ));
            }
            if !country_ids.contains(&corp.hq_country_id) {
                return Err(bad(
                    "corporations.hq_country_id",
                    format!(
                        "corp {} HQ references unknown country {}",
                        corp.id, corp.hq_country_id
                    ),
                ));
            }
            if !(0.0..=100.0).contains(&corp.gross_margin) {
                return Err(bad(
                    "corporations.gross_margin",
                    "gross margin must be 0..=100 %",
                ));
            }
            if !(0.0..=100.0).contains(&corp.net_margin) || corp.net_margin > corp.gross_margin {
                return Err(bad(
                    "corporations.net_margin",
                    "net margin must be 0..=100 % and ≤ gross margin",
                ));
            }
            if corp.greed_index > 100 || corp.risk_appetite > 100 {
                return Err(bad(
                    "corporations.greed_index",
                    "greed/risk must be 0..=100",
                ));
            }
            if !(0.0..=50.0).contains(&corp.attrition_rate) {
                return Err(bad(
                    "corporations.attrition_rate",
                    "attrition rate must be 0..=50 %",
                ));
            }
        }

        // — public tier partition (§3.2) —
        let public = &self.public;
        let partition_sum = public
            .employed
            .checked_add(public.unemployed)
            .and_then(|s| s.checked_add(public.not_in_labor_force))
            .ok_or_else(|| bad("public", "population partition overflows u64"))?;
        if partition_sum != public.total_population {
            return Err(bad(
                "public.total_population",
                format!(
                    "partition mismatch: {} ≠ {} + {} + {}",
                    public.total_population,
                    public.employed,
                    public.unemployed,
                    public.not_in_labor_force
                ),
            ));
        }
        if public.voters > public.total_population {
            return Err(bad("public.voters", "voters exceed total population"));
        }

        // — employed = Σ corp headcounts + public_employment (§3.2/§3.6) —
        let corp_headcount: u64 = self
            .corporations
            .iter()
            .map(|c| c.headcount)
            .try_fold(0u64, |acc, x| acc.checked_add(x))
            .ok_or_else(|| bad("corporations.headcount", "corp headcount sum overflows u64"))?;
        let employed = corp_headcount
            .checked_add(public.public_employment)
            .ok_or_else(|| bad("public.employed", "employed sum overflows u64"))?;
        if employed != public.employed {
            return Err(bad(
                "public.employed",
                format!(
                    "employed mismatch: {} ≠ Σ headcounts ({}) + public_employment ({})",
                    public.employed, corp_headcount, public.public_employment
                ),
            ));
        }

        // — voter alignment sums to 100 (§3.3) —
        if public.voter_alignment.is_empty() {
            return Err(bad("public.voter_alignment", "voter alignment is empty"));
        }
        let alignment_sum: f64 = public.voter_alignment.values().sum();
        if (alignment_sum - 100.0).abs() > 1e-6 || public.voter_alignment.values().any(|&s| s < 0.0)
        {
            return Err(bad(
                "public.voter_alignment",
                format!("vote shares sum to {alignment_sum}, expected 100"),
            ));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal valid state for validate() unit tests.
    fn sample_state() -> WorldState {
        WorldState {
            seed: 42,
            config_version: 1,
            countries: vec![Country {
                id: 0,
                name: "Testland".into(),
                region: "Europe".into(),
                capital: "Testburg".into(),
                population: 1_000_000,
                gov_type: GovType::Democracy,
                ruling_party: "Test Party".into(),
                stability: 70,
                corruption: 30,
                annual_revenue: 400e9,
                annual_spending: 450e9,
                total_government_debt: 1_200e9,
                debt_to_gdp: 120.0,
                credit_rating: SovereignCreditRating::Aa,
                corporate_tax_rate: 0.21,
                currency_name: "Test".into(),
                fx_value_vs_usd: 1.0,
                policy_rate: 3.0,
                inflation_pct: 2.5,
                gdp_nominal: 1_000e9,
                gdp_growth_pct: 2.0,
                unemployment_rate: 5.0,
                leader: Leader {
                    name: "Test Leader".into(),
                    age: 55,
                    tenure_start_year: 2020,
                    ideology_score: 10,
                    approval_rating: 48,
                },
            }],
            corporations: vec![Corporation {
                id: 0,
                name: "TestCorp".into(),
                ticker: "TST".into(),
                hq_country_id: 0,
                founded_year: 1990,
                sector: Sector::Tech,
                known_for: "AI".into(),
                status: CorpStatus::Active,
                size_class: SizeClass::Mid,
                ownership: Ownership::Public,
                revenue_ttm: 10e9,
                revenue_growth_yoy: 0.05,
                gross_margin: 40.0,
                net_margin: 15.0,
                net_income: 1.5e9,
                cash: 2e9,
                total_debt: 1e9,
                equity: 5e9,
                headcount: 5_000,
                attrition_rate: 10.0,
                greed_index: 50,
                risk_appetite: 50,
                ceo: Ceo {
                    name: "Test CEO".into(),
                    age: 45,
                    salary: 5e6,
                },
            }],
            public: PublicEntity {
                total_population: 1_000_000,
                employed: 60_000,
                unemployed: 40_000,
                not_in_labor_force: 900_000,
                voters: 750_000,
                public_employment: 55_000,
                voter_alignment: {
                    let mut m = VoterAlignment::new();
                    m.insert("Party A".into(), 52.0);
                    m.insert("Party B".into(), 48.0);
                    m
                },
            },
        }
    }

    #[test]
    fn validate_accepts_consistent_state() {
        assert_eq!(sample_state().validate(), Ok(()));
    }

    #[test]
    fn validate_rejects_partition_mismatch() {
        let mut state = sample_state();
        state.public.unemployed += 1;
        assert!(state.validate().is_err());
    }

    #[test]
    fn validate_rejects_employed_mismatch() {
        let mut state = sample_state();
        state.public.public_employment += 1;
        assert!(state.validate().is_err());
    }

    #[test]
    fn validate_rejects_dangling_hq_reference() {
        let mut state = sample_state();
        state.corporations[0].hq_country_id = 99;
        assert!(state.validate().is_err());
    }

    #[test]
    fn validate_rejects_alignment_not_summing_to_100() {
        let mut state = sample_state();
        state.public.voter_alignment.insert("Party A".into(), 60.0);
        assert!(state.validate().is_err());
    }
}
