//! A corporation's disclosure profile: the presentation details its
//! documents repeat every quarter (address, filer numbers, officers, how
//! its costs split across statement lines).
//!
//! The profile is drawn from the corporation's own
//! [`StreamDomain::Disclosure`] stream, starting fresh at every call, so
//! the same company prints the same profile in every report without the
//! profile being stored. It carries no hidden state: the cost split only
//! divides costs the filing already discloses in total.

use crate::ids::CorpId;
use crate::rng::{SimRng, StreamDomain};
use crate::world::World;
use rand::RngExt;
use serde::Serialize;

const FIRST_NAMES: &[&str] = &[
    "Adriana", "Bernard", "Celia", "Dmitri", "Elaine", "Farid", "Gwen", "Harold", "Imani", "Jonas",
    "Keiko", "Lorenzo", "Marisol", "Nathan", "Odette", "Priya", "Quentin", "Rosalind", "Samuel",
    "Tamsin", "Ulrich", "Valeria", "Wesley", "Ximena", "Yusuf", "Zelda", "Corinne", "Desmond",
    "Ingrid", "Marcus", "Noor", "Rafael",
];

const LAST_NAMES: &[&str] = &[
    "Abernathy",
    "Baptiste",
    "Castellanos",
    "Delacroix",
    "Eckhart",
    "Fairweather",
    "Galloway",
    "Hollis",
    "Iwasaki",
    "Jablonski",
    "Kowalczyk",
    "Lindqvist",
    "Mbeki",
    "Navarro",
    "Okonkwo",
    "Pemberton",
    "Quintero",
    "Rasmussen",
    "Sorensen",
    "Thackeray",
    "Underwood",
    "Vasquez",
    "Whitcombe",
    "Yamamoto",
    "Zielinski",
    "Ashworth",
    "Brennan",
    "Calloway",
    "Draper",
    "Ferreira",
    "Greenleaf",
    "Halvorsen",
];

/// `(city, state, ZIP prefix)`.
const CITIES: &[(&str, &str, u32)] = &[
    ("Austin", "TX", 787),
    ("Columbus", "OH", 432),
    ("Raleigh", "NC", 276),
    ("Denver", "CO", 802),
    ("Minneapolis", "MN", 554),
    ("Pittsburgh", "PA", 152),
    ("Salt Lake City", "UT", 841),
    ("Nashville", "TN", 372),
    ("Sacramento", "CA", 958),
    ("Hartford", "CT", 61),
    ("Madison", "WI", 537),
    ("Tampa", "FL", 336),
    ("Boise", "ID", 837),
    ("Omaha", "NE", 681),
    ("Richmond", "VA", 232),
    ("Portland", "OR", 972),
];

const STREETS: &[&str] = &[
    "Commerce Parkway",
    "Innovation Drive",
    "Market Street",
    "Corporate Center Boulevard",
    "Riverside Plaza",
    "Technology Way",
    "Harbor Point Road",
    "Lakeview Avenue",
    "Meridian Street",
    "Summit Ridge Drive",
];

/// Incorporation states, Delaware-heavy as in practice.
const INCORPORATION: &[&str] = &[
    "Delaware",
    "Delaware",
    "Delaware",
    "Delaware",
    "Delaware",
    "Nevada",
    "Maryland",
    "New York",
    "Washington",
    "Ohio",
];

/// A fictional person's name.
pub fn person_name(rng: &mut SimRng) -> String {
    let first = FIRST_NAMES[rng.random_range(0..FIRST_NAMES.len())];
    let last = LAST_NAMES[rng.random_range(0..LAST_NAMES.len())];
    format!("{first} {last}")
}

/// What a corporation's documents print about it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Profile {
    pub state_of_incorporation: &'static str,
    pub street: String,
    pub city: &'static str,
    pub state: &'static str,
    pub zip: String,
    pub phone: String,
    /// Registry file number, `001-38412`.
    pub file_number: String,
    /// Employer identification number, `84-1234567`.
    pub ein: String,
    pub ceo: String,
    pub cfo: String,
    pub ir_contact: String,
    /// Share of total costs reported as cost of revenue, `[0.45, 0.80)`.
    #[serde(skip)]
    pub cost_of_revenue_share: f64,
    /// Share of operating expenses reported as research and development,
    /// `[0.05, 0.45)`; the rest is selling, general and administrative.
    #[serde(skip)]
    pub research_share: f64,
}

/// The disclosure profile of `corp`.
pub fn profile(world: &World, corp: CorpId) -> Profile {
    let rng = &mut world.seeds().stream(StreamDomain::Disclosure, corp.0);
    // Fixed draw order: append new draws at the end.
    let (city, state, zip3) = CITIES[rng.random_range(0..CITIES.len())];
    let street = format!(
        "{} {}",
        rng.random_range(100..9_900u32),
        STREETS[rng.random_range(0..STREETS.len())]
    );
    let zip = format!("{zip3:03}{:02}", rng.random_range(1..99u32));
    let phone = format!(
        "({}) {}-{:04}",
        rng.random_range(201..990u32),
        rng.random_range(200..990u32),
        rng.random_range(0..10_000u32)
    );
    let file_number = format!("001-{:05}", rng.random_range(10_000..99_999u32));
    let ein = format!(
        "{:02}-{:07}",
        rng.random_range(10..99u32),
        rng.random_range(0..10_000_000u32)
    );
    let state_of_incorporation = INCORPORATION[rng.random_range(0..INCORPORATION.len())];
    let ceo = person_name(rng);
    let cfo = person_name(rng);
    let ir_contact = person_name(rng);
    Profile {
        state_of_incorporation,
        street,
        city,
        state,
        zip,
        phone,
        file_number,
        ein,
        ceo,
        cfo,
        ir_contact,
        cost_of_revenue_share: rng.random_range(0.45..0.80),
        research_share: rng.random_range(0.05..0.45),
    }
}
