//! Seeded world generation — the "reasonable numbers" fallback generator
//! (design §1.12).
//!
//! Produces a fully populated minimal-schema [`WorldState`] from an
//! [`EngineConfig`]. All draws flow from the single seeded stream
//! ([`crate::rng::world_rng`]) in a fixed order, so the same seed + config
//! always yields a byte-identical world.
//!
//! The public-tier partition is constructed honestly rather than patched
//! after the fact (§3.2): corp headcounts are allocated an exact budget
//! inside [`gen_public`], and `public_employment` is the residual that
//! keeps `employed` honest (§3.6).

use rand::RngExt;
use rand_chacha::ChaCha20Rng;

use crate::config::EngineConfig;
use crate::rng::world_rng;
use crate::schema::{
    Ceo, CorpStatus, Corporation, Country, GovType, Leader, Ownership, PublicEntity, Sector,
    SizeClass, SovereignCreditRating, VoterAlignment, WorldState,
};

/// Fictional naming pools (§1.12) — minimal English-style word lists;
/// culture/region-matched pools are a later refinement.
mod names {
    pub const REGIONS: [&str; 8] = [
        "North America",
        "South America",
        "Europe",
        "Africa",
        "East Asia",
        "South Asia",
        "Oceania",
        "Middle East",
    ];

    pub const COUNTRY_PREFIXES: [&str; 16] = [
        "Val", "Mor", "Tar", "Bel", "Ost", "Nor", "Zan", "Kel", "Aur", "Sil", "Mar", "Dor", "Rin",
        "Tor", "Eld", "Fen",
    ];

    pub const COUNTRY_SUFFIXES: [&str; 12] = [
        "ia", "land", "mark", "stan", "burg", "nia", "via", "dos", "tia", "gard", "ora", "heim",
    ];

    pub const CAPITALS: [&str; 24] = [
        "Aldbourne",
        "Corvel",
        "Dunmore",
        "Eastford",
        "Fallowmere",
        "Grisholm",
        "Harrowgate",
        "Iverson",
        "Jarnheim",
        "Keston",
        "Larvik",
        "Monroth",
        "Norvick",
        "Ostrava Point",
        "Pennstead",
        "Quarr",
        "Ravensmoor",
        "Selby",
        "Thornbury",
        "Underhall",
        "Vantworth",
        "Westmarch",
        "Yarnwick",
        "Zephyrgrad",
    ];

    pub const PARTIES: [&str; 10] = [
        "Federalist Union",
        "Civic League",
        "Progress Alliance",
        "National Front",
        "Liberal Commons",
        "People's Party",
        "Conservative Bloc",
        "Green Coalition",
        "Labor Front",
        "Freedom Party",
    ];

    pub const FIRST_NAMES: [&str; 16] = [
        "Aldo", "Brenna", "Cass", "Dorian", "Elena", "Farid", "Greta", "Hugo", "Ines", "Jonas",
        "Kira", "Lars", "Mila", "Nikolai", "Orla", "Pavel",
    ];

    pub const LAST_NAMES: [&str; 16] = [
        "Ashford",
        "Blackwood",
        "Castellanos",
        "Duran",
        "Eriksen",
        "Fontaine",
        "Grimaldi",
        "Halvorsen",
        "Ishikawa",
        "Johansson",
        "Kowalski",
        "Lindqvist",
        "Moreau",
        "Novak",
        "Okafor",
        "Petrov",
    ];

    pub const CURRENCIES: [&str; 12] = [
        "Crown", "Mark", "Dinar", "Peso", "Yuan", "Rupee", "Frank", "Krone", "Rand", "Real",
        "Guilder", "Shilling",
    ];

    pub const CORP_PREFIXES: [&str; 20] = [
        "Apex", "Nova", "Summit", "Vertex", "Zenith", "Orion", "Polaris", "Aurora", "Titan",
        "Cascade", "Iron", "Silver", "Golden", "Crimson", "Azure", "Emerald", "Obsidian",
        "Crystal", "Vanguard", "Meridian",
    ];

    pub const CORP_SUFFIXES: [&str; 20] = [
        "Labs",
        "Systems",
        "Industries",
        "Holdings",
        "Dynamics",
        "Solutions",
        "Global",
        "Group",
        "Enterprises",
        "Technologies",
        "Resources",
        "Partners",
        "Corp",
        "Works",
        "Energy",
        "Health",
        "Foods",
        "Logistics",
        "Financial",
        "Motors",
    ];

    /// Controlled known-for topic vocabulary (§2.3).
    pub const KNOWN_FOR: [&str; 12] = [
        "AI",
        "social media",
        "electric vehicles",
        "crypto",
        "streaming",
        "gaming",
        "cloud computing",
        "renewables",
        "biotech",
        "fintech",
        "logistics",
        "defense",
    ];
}

/// Relative workforce weight per size class — drives the headcount budget
/// split across corporations (§2.2 group D).
fn size_weight(size: SizeClass) -> u32 {
    match size {
        SizeClass::Mega => 5_000,
        SizeClass::Large => 800,
        SizeClass::Mid => 120,
        SizeClass::Small => 8,
    }
}

/// TTM revenue band per size class, in USD (§2.2 group B magnitudes).
fn revenue_band(size: SizeClass) -> (f64, f64) {
    match size {
        SizeClass::Mega => (50e9, 500e9),
        SizeClass::Large => (5e9, 50e9),
        SizeClass::Mid => (0.5e9, 5e9),
        SizeClass::Small => (5e6, 0.5e9),
    }
}

/// Annual CEO salary band per size class, in USD (§2.2 group E).
fn salary_band(size: SizeClass) -> (f64, f64) {
    match size {
        SizeClass::Mega => (30e6, 100e6),
        SizeClass::Large => (8e6, 30e6),
        SizeClass::Mid => (2e6, 8e6),
        SizeClass::Small => (0.5e6, 2e6),
    }
}

/// Generates a fully populated world from the config. The draw order is
/// fixed: countries (by id), then corporations (by id), then the public
/// tier (which stamps the corp headcounts) — so the stream position of
/// every field is reproducible.
pub fn generate(config: &EngineConfig) -> WorldState {
    let mut rng = world_rng(config.seed);
    let countries = gen_countries(&mut rng, config.country_count);
    let mut corporations = gen_corporations(&mut rng, config.corporation_count, &countries);
    let public = gen_public(&mut rng, &countries, &mut corporations);
    WorldState {
        seed: config.seed,
        config_version: config.config_version,
        countries,
        corporations,
        public,
    }
}

fn gen_countries(rng: &mut ChaCha20Rng, count: usize) -> Vec<Country> {
    let mut countries = Vec::with_capacity(count);
    let mut used_names: Vec<String> = Vec::new();
    for id in 0..count {
        // Unique fictional country name (deterministic retry on collision).
        let name = loop {
            let candidate = format!(
                "{}{}",
                names::COUNTRY_PREFIXES[rng.random_range(0..names::COUNTRY_PREFIXES.len())],
                names::COUNTRY_SUFFIXES[rng.random_range(0..names::COUNTRY_SUFFIXES.len())],
            );
            if !used_names.contains(&candidate) {
                used_names.push(candidate.clone());
                break candidate;
            }
        };

        let gdp_nominal = rng.random_range(50e9..8e12);
        let debt_to_gdp = rng.random_range(20.0..280.0);
        countries.push(Country {
            id: id as u32,
            name,
            region: names::REGIONS[id % names::REGIONS.len()].to_string(),
            capital: names::CAPITALS[rng.random_range(0..names::CAPITALS.len())].to_string(),
            population: rng.random_range(1e6..1.4e9) as u64,
            gov_type: random_gov_type(rng),
            ruling_party: names::PARTIES[rng.random_range(0..names::PARTIES.len())].to_string(),
            stability: rng.random_range(20u8..95),
            corruption: rng.random_range(5u8..70),
            annual_revenue: gdp_nominal * rng.random_range(0.15..0.45),
            annual_spending: gdp_nominal * rng.random_range(0.12..0.5),
            total_government_debt: gdp_nominal * debt_to_gdp / 100.0,
            debt_to_gdp,
            credit_rating: random_credit_rating(rng),
            corporate_tax_rate: rng.random_range(0.05..0.35),
            currency_name: names::CURRENCIES[rng.random_range(0..names::CURRENCIES.len())]
                .to_string(),
            fx_value_vs_usd: rng.random_range(0.05..3.0),
            policy_rate: rng.random_range(0.0..15.0),
            inflation_pct: rng.random_range(-2.0..12.0),
            gdp_nominal,
            gdp_growth_pct: rng.random_range(-5.0..8.0),
            unemployment_rate: rng.random_range(2.0..25.0),
            leader: gen_leader(rng),
        });
    }
    countries
}

fn random_gov_type(rng: &mut ChaCha20Rng) -> GovType {
    // Democracies are the modal form; the rest share the remainder.
    match rng.random_range(0u8..100) {
        0..=49 => GovType::Democracy,
        50..=69 => GovType::Autocracy,
        70..=79 => GovType::Monarchy,
        80..=87 => GovType::PartyState,
        88..=94 => GovType::Theocracy,
        _ => GovType::Junta,
    }
}

fn random_credit_rating(rng: &mut ChaCha20Rng) -> SovereignCreditRating {
    match rng.random_range(0u8..100) {
        0..=9 => SovereignCreditRating::Aaa,
        10..=24 => SovereignCreditRating::Aa,
        25..=44 => SovereignCreditRating::A,
        45..=64 => SovereignCreditRating::Bbb,
        65..=79 => SovereignCreditRating::Ba,
        80..=90 => SovereignCreditRating::B,
        91..=96 => SovereignCreditRating::Caa,
        _ => SovereignCreditRating::C,
    }
}

fn gen_leader(rng: &mut ChaCha20Rng) -> Leader {
    Leader {
        name: format!(
            "{} {}",
            names::FIRST_NAMES[rng.random_range(0..names::FIRST_NAMES.len())],
            names::LAST_NAMES[rng.random_range(0..names::LAST_NAMES.len())],
        ),
        age: rng.random_range(40u8..85),
        tenure_start_year: rng.random_range(2015i32..2025),
        ideology_score: rng.random_range(-100i16..=100),
        approval_rating: rng.random_range(25u8..80),
    }
}

fn gen_corporations(
    rng: &mut ChaCha20Rng,
    count: usize,
    countries: &[Country],
) -> Vec<Corporation> {
    let mut corps = Vec::with_capacity(count);
    let mut used_names: Vec<String> = Vec::new();
    let mut used_tickers: Vec<String> = Vec::new();
    for id in 0..count {
        let name = loop {
            let candidate = format!(
                "{} {}",
                names::CORP_PREFIXES[rng.random_range(0..names::CORP_PREFIXES.len())],
                names::CORP_SUFFIXES[rng.random_range(0..names::CORP_SUFFIXES.len())],
            );
            if !used_names.contains(&candidate) {
                used_names.push(candidate.clone());
                break candidate;
            }
        };
        // Unique 4-letter fictional ticker (deterministic retry).
        let ticker = loop {
            let candidate: String = (0..4)
                .map(|_| char::from(b'A' + rng.random_range(0u8..26)))
                .collect();
            if !used_tickers.contains(&candidate) {
                used_tickers.push(candidate.clone());
                break candidate;
            }
        };

        let size_class = random_size_class(rng);
        let (rev_lo, rev_hi) = revenue_band(size_class);
        let revenue_ttm = rng.random_range(rev_lo..rev_hi);
        let gross_margin = rng.random_range(5.0..80.0);
        let net_margin = gross_margin * rng.random_range(0.0..0.6);
        let (sal_lo, sal_hi) = salary_band(size_class);
        let hq = &countries[rng.random_range(0..countries.len())];

        corps.push(Corporation {
            id: id as u32,
            name,
            ticker,
            hq_country_id: hq.id,
            founded_year: rng.random_range(1900i32..2025),
            sector: random_sector(rng),
            known_for: names::KNOWN_FOR[rng.random_range(0..names::KNOWN_FOR.len())].to_string(),
            status: random_status(rng),
            size_class,
            ownership: random_ownership(rng),
            revenue_ttm,
            revenue_growth_yoy: rng.random_range(-0.2..0.4),
            gross_margin,
            net_margin,
            net_income: revenue_ttm * net_margin / 100.0,
            cash: revenue_ttm * rng.random_range(0.05..0.5),
            total_debt: revenue_ttm * rng.random_range(0.0..1.5),
            equity: revenue_ttm * rng.random_range(0.2..3.0),
            // Headcount is stamped by gen_public so the public-tier
            // partition stays exact.
            headcount: 0,
            attrition_rate: rng.random_range(1.0..30.0),
            greed_index: rng.random_range(0u8..100),
            risk_appetite: rng.random_range(0u8..100),
            ceo: Ceo {
                name: format!(
                    "{} {}",
                    names::FIRST_NAMES[rng.random_range(0..names::FIRST_NAMES.len())],
                    names::LAST_NAMES[rng.random_range(0..names::LAST_NAMES.len())],
                ),
                age: rng.random_range(35u8..75),
                salary: rng.random_range(sal_lo..sal_hi),
            },
        });
    }
    corps
}

fn random_size_class(rng: &mut ChaCha20Rng) -> SizeClass {
    match rng.random_range(0u8..100) {
        0..=4 => SizeClass::Mega,
        5..=24 => SizeClass::Large,
        25..=59 => SizeClass::Mid,
        _ => SizeClass::Small,
    }
}

fn random_sector(rng: &mut ChaCha20Rng) -> Sector {
    match rng.random_range(0u8..8) {
        0 => Sector::Tech,
        1 => Sector::Financial,
        2 => Sector::Energy,
        3 => Sector::Healthcare,
        4 => Sector::Consumer,
        5 => Sector::Industrial,
        6 => Sector::Agriculture,
        _ => Sector::Defense,
    }
}

fn random_status(rng: &mut ChaCha20Rng) -> CorpStatus {
    match rng.random_range(0u8..100) {
        0..=84 => CorpStatus::Active,
        85..=89 => CorpStatus::UnderInvestigation,
        90..=92 => CorpStatus::Restructuring,
        93..=94 => CorpStatus::Bankrupt,
        95..=97 => CorpStatus::Acquired,
        98..=99 => CorpStatus::Delisted,
        _ => CorpStatus::IpoPending,
    }
}

fn random_ownership(rng: &mut ChaCha20Rng) -> Ownership {
    match rng.random_range(0u8..100) {
        0..=59 => Ownership::Public,
        60..=94 => Ownership::Private,
        _ => Ownership::StateOwned,
    }
}

/// Generates the public tier, keeping the §3.2 partition exact: each corp
/// is stamped with a jittered share of the corporate slice of `employed`,
/// and `public_employment` is the residual (§3.6).
fn gen_public(
    rng: &mut ChaCha20Rng,
    countries: &[Country],
    corporations: &mut [Corporation],
) -> PublicEntity {
    // The public aggregate links to the home country's population (§1.2 —
    // country 0 is the home country here).
    let total_population = countries[0].population;
    let employed = (total_population as f64 * rng.random_range(0.45..0.55)) as u64;
    let unemployed = (total_population as f64 * rng.random_range(0.03..0.08)) as u64;
    let not_in_labor_force = total_population - employed - unemployed;
    let voters = (total_population as f64 * rng.random_range(0.70..0.85)) as u64;

    // Exact headcount allocation: integer shares of the corporate budget,
    // with rounding drift folded into the largest corp so the sum is exact
    // (shares floor, so drift is non-negative and no share goes negative).
    let corp_budget = (employed as f64 * rng.random_range(0.70..0.85)) as i64;
    let weights: Vec<i64> = corporations
        .iter()
        .map(|c| (size_weight(c.size_class) as f64 * rng.random_range(0.7..1.3)) as i64)
        .collect();
    let total_weight: i64 = weights.iter().sum();
    let mut headcounts: Vec<i64> = if total_weight > 0 {
        weights
            .iter()
            .map(|w| corp_budget * w / total_weight)
            .collect()
    } else {
        Vec::new()
    };
    if let Some(largest) = headcounts
        .iter()
        .enumerate()
        .max_by_key(|&(_, &hc)| hc)
        .map(|(i, _)| i)
    {
        let assigned: i64 = headcounts.iter().sum();
        headcounts[largest] += corp_budget - assigned;
    }
    let corp_headcount_sum: u64 = headcounts.iter().map(|&hc| hc as u64).sum();
    for (corp, &hc) in corporations.iter_mut().zip(&headcounts) {
        corp.headcount = hc as u64;
    }

    // Two-party alignment (§3.3): distinct fictional parties, shares sum
    // to exactly 100.
    let a = rng.random_range(0..names::PARTIES.len());
    let mut b = rng.random_range(0..names::PARTIES.len());
    while b == a {
        b = rng.random_range(0..names::PARTIES.len());
    }
    let share_a = rng.random_range(35.0..65.0);
    let mut voter_alignment = VoterAlignment::new();
    voter_alignment.insert(names::PARTIES[a].to_string(), share_a);
    voter_alignment.insert(names::PARTIES[b].to_string(), 100.0 - share_a);

    PublicEntity {
        total_population,
        employed,
        unemployed,
        not_in_labor_force,
        voters,
        public_employment: employed - corp_headcount_sum,
        voter_alignment,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_state_satisfies_all_invariants() {
        for seed in [0u64, 1, 42, 12_345] {
            let config = EngineConfig {
                seed,
                ..EngineConfig::default()
            };
            let state = generate(&config);
            assert_eq!(
                state.validate(),
                Ok(()),
                "seed {seed} produced an invalid world"
            );
        }
    }

    #[test]
    fn same_seed_same_world() {
        let config = EngineConfig {
            seed: 7,
            ..EngineConfig::default()
        };
        assert_eq!(generate(&config), generate(&config));
    }

    #[test]
    fn different_seed_different_world() {
        let a = EngineConfig {
            seed: 42,
            ..EngineConfig::default()
        };
        let b = EngineConfig {
            seed: 43,
            ..EngineConfig::default()
        };
        assert_ne!(generate(&a), generate(&b));
    }

    #[test]
    fn counts_and_identity_match_config() {
        let config = EngineConfig {
            seed: 3,
            country_count: 5,
            corporation_count: 37,
            config_version: 9,
        };
        let state = generate(&config);
        assert_eq!(state.countries.len(), 5);
        assert_eq!(state.corporations.len(), 37);
        assert_eq!(state.seed, 3);
        assert_eq!(state.config_version, 9);
    }

    #[test]
    fn minimal_counts_stay_valid() {
        // Smallest legal world: 1 country, 1 corporation.
        let config = EngineConfig {
            seed: 11,
            country_count: 1,
            corporation_count: 1,
            config_version: 1,
        };
        let state = generate(&config);
        assert_eq!(state.validate(), Ok(()));
    }

    #[test]
    fn every_field_is_populated() {
        let state = generate(&EngineConfig::default());
        for country in &state.countries {
            assert!(!country.name.is_empty());
            assert!(!country.capital.is_empty());
            assert!(!country.ruling_party.is_empty());
            assert!(!country.currency_name.is_empty());
            assert!(!country.leader.name.is_empty());
            assert!(country.gdp_nominal > 0.0);
            assert!(country.population > 0);
        }
        for corp in &state.corporations {
            assert!(!corp.name.is_empty());
            assert_eq!(corp.ticker.len(), 4);
            assert!(!corp.known_for.is_empty());
            assert!(!corp.ceo.name.is_empty());
            assert!(corp.revenue_ttm > 0.0);
        }
        // Unique names and tickers across the world.
        let mut names: Vec<&str> = state.corporations.iter().map(|c| c.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), state.corporations.len());
        let mut tickers: Vec<&str> = state
            .corporations
            .iter()
            .map(|c| c.ticker.as_str())
            .collect();
        tickers.sort_unstable();
        tickers.dedup();
        assert_eq!(tickers.len(), state.corporations.len());
    }
}
