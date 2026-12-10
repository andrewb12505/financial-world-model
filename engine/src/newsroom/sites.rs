//! Where documents appear: news outlets and official sites, and the page
//! clutter around an article.
//!
//! Every page is rendered in two passes. The **body** template (a filing, a
//! press release, an article) renders first; the **site** template at
//! `sites/<slug>.html` then wraps it in that site's chrome: navigation,
//! banners, consent prompts, ads, sidebars and footers. The site's name and
//! look live in its template; this module holds only what the engine needs
//! to schedule and fill it.
//!
//! # Fluff
//!
//! Real pages bury an article in text that is not the article, and an agent
//! reading the web has to cope with it. Outlet pages carry:
//!
//! - inert chrome and ads (pre-rendered fragments under `fragments/ads/`,
//!   none naming a listed company);
//! - "related" and "most read" rails listing **only that outlet's own
//!   earlier articles, already published when the page is**, so a rail can
//!   be stale or irrelevant but never carries hidden or future information;
//! - paywall counters, comment counts and reading times.
//!
//! All of it is drawn from the event's [`crate::rng::StreamDomain::Media`]
//! stream, so it is deterministic and never shifts the event's own numbers.

use crate::clock::SimTime;
use crate::events::{MediaChannel, MediaItem};
use crate::ids::EventId;
use crate::rng::SimRng;
use rand::RngExt;
use serde::Serialize;

/// How a site's host name is formed (technical_document.md §3.4): every
/// entity that authors documents has one consistent host, under reserved
/// names only (`.example`, `.gov.example`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    /// One host for the whole site (an outlet, a government body).
    Fixed(&'static str),
    /// One host per authoring entity (each company's investor-relations
    /// site, each pollster): `{prefix}{slug(entity)}{suffix}`.
    PerEntity {
        prefix: &'static str,
        suffix: &'static str,
    },
}

impl Host {
    /// The host name, given the authoring entity for per-entity sites.
    /// `None` when a per-entity site has no usable entity.
    pub fn resolve(self, entity: Option<&str>) -> Option<String> {
        match self {
            Host::Fixed(h) => Some(h.to_owned()),
            Host::PerEntity { prefix, suffix } => {
                let s = slug(entity?);
                (!s.is_empty()).then(|| format!("{prefix}{s}{suffix}"))
            }
        }
    }
}

/// The first of `path`, `path-2`, `path-3`, … that is not `taken`.
/// Keeps every URL on a host unique (same headline, same day).
pub fn unique_path(path: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(path) {
        return path.to_owned();
    }
    let mut n = 2u32;
    loop {
        let candidate = format!("{path}-{n}");
        if !taken(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// A news outlet: its template slug and publishing habits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outlet {
    /// Site template stem: `sites/<slug>.html`.
    pub slug: &'static str,
    /// The outlet's host, the same for all its pages.
    pub host: &'static str,
    /// Minutes from the event to publication, inclusive.
    pub lag_minutes: (i64, i64),
    /// Ads per page, inclusive.
    pub ads: (usize, usize),
    /// Recent own headlines in the "related" rail.
    pub related: usize,
    /// Own headlines sampled into the "most read" rail.
    pub most_read: usize,
}

/// The outlet roster. Fictional outlets, each with its own chrome.
pub const OUTLETS: &[Outlet] = &[
    // Wire service: first out, sparse page.
    Outlet {
        slug: "ledgerline_wire",
        host: "www.ledgerlinewire.example",
        lag_minutes: (8, 45),
        ads: (0, 1),
        related: 3,
        most_read: 0,
    },
    // Aggregator: fast, ad-heavy.
    Outlet {
        slug: "tickerbeat",
        host: "tickerbeat.example",
        lag_minutes: (20, 150),
        ads: (3, 5),
        related: 4,
        most_read: 5,
    },
    // Business daily: slower, metered paywall.
    Outlet {
        slug: "market_courier",
        host: "www.marketcourier.example",
        lag_minutes: (60, 300),
        ads: (2, 3),
        related: 3,
        most_read: 5,
    },
    // Business magazine site: slowest, newsletter-driven.
    Outlet {
        slug: "bellwether_business",
        host: "bellwether.example",
        lag_minutes: (180, 720),
        ads: (1, 3),
        related: 4,
        most_read: 4,
    },
];

/// An outlet by slug.
pub fn outlet(slug: &str) -> Option<&'static Outlet> {
    OUTLETS.iter().find(|o| o.slug == slug)
}

/// A link to another page of the same site.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Link {
    /// Headline as rendered on its own page (already HTML-escaped; site
    /// templates print it with `| safe`).
    pub headline: String,
    /// `Dec. 10, 2026`.
    pub date: String,
    pub href: String,
}

/// The clutter of one outlet page.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Fluff {
    /// Pre-rendered ad fragments (trusted HTML from the template corpus).
    pub ads: Vec<String>,
    pub related: Vec<Link>,
    pub most_read: Vec<Link>,
    /// Metered-paywall counter.
    pub free_articles_left: u32,
    pub comment_count: u32,
    pub reading_minutes: u32,
}

/// Text between the first `<h1 …>` and its `</h1>`, tags stripped and
/// whitespace collapsed; still HTML-escaped.
pub fn headline(html: &str) -> Option<String> {
    let open = html.find("<h1")?;
    let start = open + html[open..].find('>')? + 1;
    let end = start + html[start..].find("</h1>")?;
    let mut text = String::new();
    let mut in_tag = false;
    for c in html[start..end].chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// A URL slug from an (escaped) headline: lowercase words joined by `-`.
pub fn slug(headline: &str) -> String {
    let unescaped = headline
        .replace("&amp;", "and")
        .replace("&#x27;", "")
        .replace("&quot;", "");
    unescaped
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(10)
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("-")
}

/// Rough reading time of an HTML fragment at 230 words a minute, ≥ 1.
pub fn reading_minutes(html: &str) -> u32 {
    let mut words = 0u32;
    let mut in_tag = false;
    let mut in_word = false;
    for c in html.chars() {
        match c {
            '<' => {
                in_tag = true;
                in_word = false;
            }
            '>' => in_tag = false,
            _ if in_tag => {}
            c if c.is_whitespace() => in_word = false,
            _ => {
                if !in_word {
                    words += 1;
                }
                in_word = true;
            }
        }
    }
    words.div_ceil(230).max(1)
}

/// The path an outlet page is served at.
pub fn article_path(section: &str, date_path: &str, headline: &str) -> String {
    format!("/{section}/{date_path}/{}", slug(headline))
}

/// Fill an outlet page's clutter.
///
/// `published` are the media items already in the world; only this
/// outlet's journalism about *other* events, published at or before
/// `at`, may appear in its rails.
#[allow(clippy::too_many_arguments)]
pub fn fluff(
    rng: &mut SimRng,
    outlet: &Outlet,
    event: EventId,
    at: SimTime,
    published: &[MediaItem],
    ad_pool: &[String],
    body: &str,
) -> Fluff {
    // Ads: distinct, uniform.
    let n_ads = rng
        .random_range(outlet.ads.0..=outlet.ads.1)
        .min(ad_pool.len());
    let ads = sample(rng, ad_pool.len(), n_ads)
        .into_iter()
        .map(|i| ad_pool[i].clone())
        .collect();

    let mut own: Vec<&MediaItem> = published
        .iter()
        .filter(|m| {
            m.channel == MediaChannel::WireJournalism
                && m.outlet == outlet.slug
                && m.event_id != event
                && m.published_at <= at
        })
        .collect();
    own.sort_by_key(|m| std::cmp::Reverse((m.published_at, m.media_id)));
    let link = |m: &MediaItem| {
        let headline = headline(&m.html).unwrap_or_default();
        let d = super::format::dateline(m.published_at);
        Link {
            href: article_path("news", &d.path, &headline),
            headline,
            date: d.et_short,
        }
    };
    let related = own.iter().take(outlet.related).map(|m| link(m)).collect();
    let most_read = sample(rng, own.len(), outlet.most_read.min(own.len()))
        .into_iter()
        .map(|i| link(own[i]))
        .collect();

    Fluff {
        ads,
        related,
        most_read,
        free_articles_left: rng.random_range(1..=4),
        // Most stories draw a handful of comments; a few draw hundreds.
        comment_count: {
            let u: f64 = rng.random();
            (4.0 * (1.0 / (1.0 - u).max(1e-3) - 1.0)).min(900.0) as u32
        },
        reading_minutes: reading_minutes(body),
    }
}

/// `k` distinct indices from `0..n`, in draw order (partial Fisher–Yates).
pub fn sample(rng: &mut SimRng, n: usize, k: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..n).collect();
    let k = k.min(n);
    for i in 0..k {
        let j = rng.random_range(i..n);
        order.swap(i, j);
    }
    order.truncate(k);
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headlines_and_slugs() {
        let html = "<p>x</p><h1 class=\"hed\">ACME &amp; Co <em>reports</em>\n results</h1>";
        let h = headline(html).unwrap();
        assert_eq!(h, "ACME &amp; Co reports results");
        assert_eq!(slug(&h), "acme-and-co-reports-results");
        assert_eq!(headline("<h1></h1>"), None);
        assert_eq!(headline("<p>none</p>"), None);
    }

    #[test]
    fn reading_time() {
        let body = format!("<p>{}</p>", "word ".repeat(461));
        assert_eq!(reading_minutes(&body), 3);
        assert_eq!(reading_minutes("<p></p>"), 1);
    }

    #[test]
    fn outlets_are_distinct_and_sane() {
        for (i, o) in OUTLETS.iter().enumerate() {
            assert!(o.lag_minutes.0 > 0 && o.lag_minutes.0 <= o.lag_minutes.1);
            assert!(o.ads.0 <= o.ads.1);
            assert!(OUTLETS[i + 1..].iter().all(|p| p.slug != o.slug));
        }
    }
}
