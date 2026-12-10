//! Tera rendering: how every non-market fact leaves the engine.
//!
//! Earnings reports, IPO prospectuses, government notices, poll write-ups,
//! wire stories and social posts are rendered from `.tera` templates into
//! HTML pages, published as [`crate::public::PublishedDocument`]s, and read
//! by the agent the way a person reads websites. The figures inside them
//! (revenue, cash, poll numbers, contract values) are **never** exposed as
//! structured fields: the agent has to read and interpret them.
//!
//! # Determinism and safety
//!
//! - Tera's `preserve_order` feature is on, so a `{% for k, v in map %}`
//!   loop iterates in insertion order. (Its default map is a `HashMap`, whose
//!   order changes every process, so the same seed would render different
//!   documents.)
//! - Autoescaping is on for every template: names must end in `.html`, so
//!   generated text can never inject markup into a page.
//! - Undefined variables are errors, not empty strings.
//! - Templates load from a directory in sorted path order; a template's name
//!   is its path relative to that directory with the `.tera` suffix removed
//!   (`news/earnings.html.tera` → `news/earnings.html`), which is also its
//!   [`TemplateId`].

use crate::events::TemplateId;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tera::{Context, Tera};

/// Template file suffix.
pub const TEMPLATE_SUFFIX: &str = ".tera";

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("template I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("template name {0:?} must end in .html (autoescaping is mandatory)")]
    NotHtml(String),
    #[error("template error: {0}")]
    Tera(#[from] tera::Error),
}

/// A loaded template corpus.
pub struct Renderer {
    tera: Tera,
    names: Vec<String>,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("templates", &self.names)
            .finish()
    }
}

impl Renderer {
    /// Build from in-memory `(name, source)` pairs, e.g. for tests.
    pub fn from_sources<'a>(
        sources: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<Self, RenderError> {
        let mut sources: Vec<(String, String)> = sources
            .into_iter()
            .map(|(n, s)| (n.to_owned(), s.to_owned()))
            .collect();
        sources.sort();
        let mut tera = Tera::new();
        tera.autoescape_on([".html"]);
        if let Some((name, _)) = sources.iter().find(|(n, _)| !n.ends_with(".html")) {
            return Err(RenderError::NotHtml(name.clone()));
        }
        // One batch, so `{% extends %}` resolves regardless of name order.
        tera.add_raw_templates(sources.iter().map(|(n, s)| (n.as_str(), s.as_str())))?;
        let names = sources.into_iter().map(|(n, _)| n).collect();
        Ok(Self { tera, names })
    }

    /// Load every `*.tera` file under `dir`, recursively.
    pub fn load_dir(dir: &Path) -> Result<Self, RenderError> {
        let mut files = vec![];
        collect(dir, dir, &mut files)?;
        let loaded: Vec<(String, String)> = files
            .into_iter()
            .map(|(name, path)| {
                std::fs::read_to_string(&path)
                    .map(|src| (name, src))
                    .map_err(|source| RenderError::Io { path, source })
            })
            .collect::<Result<_, _>>()?;
        Self::from_sources(loaded.iter().map(|(n, s)| (n.as_str(), s.as_str())))
    }

    /// Whether a template with this name is loaded.
    pub fn has(&self, template: &TemplateId) -> bool {
        self.names.binary_search(&template.0).is_ok()
    }

    /// Template names, sorted.
    pub fn templates(&self) -> &[String] {
        &self.names
    }

    /// Render `template` with `context` (any serializable struct or map).
    pub fn render<C: Serialize>(
        &self,
        template: &TemplateId,
        context: &C,
    ) -> Result<String, RenderError> {
        let ctx = Context::from_serialize(context)?;
        Ok(self.tera.render(&template.0, &ctx)?)
    }
}

/// Recursively gather `(template name, path)` for `*.tera` files.
fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), RenderError> {
    let io = |source| RenderError::Io {
        path: dir.to_path_buf(),
        source,
    };
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(io)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<_, _>>()
        .map_err(io)?;
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect(root, &path, out)?;
        } else if let Some(rel) = path
            .strip_prefix(root)
            .ok()
            .and_then(|p| p.to_str())
            .and_then(|p| p.strip_suffix(TEMPLATE_SUFFIX))
        {
            out.push((rel.replace('\\', "/"), path.clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn renderer() -> Renderer {
        Renderer::from_sources([
            (
                "filings/earnings.html",
                "<h1>{{ name }} Q{{ quarter }} results</h1><p>Revenue: ${{ revenue }}</p>",
            ),
            (
                "list.html",
                "{% for k, v in items %}{{ k }}={{ v }};{% endfor %}",
            ),
        ])
        .unwrap()
    }

    #[derive(Serialize)]
    struct Earnings<'a> {
        name: &'a str,
        quarter: u8,
        revenue: f64,
    }

    #[test]
    fn renders_and_escapes() {
        let r = renderer();
        let html = r
            .render(
                &TemplateId("filings/earnings.html".into()),
                &Earnings {
                    name: "<script>x</script>",
                    quarter: 3,
                    revenue: 1.5e9,
                },
            )
            .unwrap();
        assert!(html.contains("Q3 results"));
        assert!(!html.contains("<script>"), "{html}");
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn map_iteration_is_ordered() {
        let r = renderer();
        let mut items = BTreeMap::new();
        for (i, k) in ["delta", "alpha", "charlie", "bravo", "echo"]
            .iter()
            .enumerate()
        {
            items.insert(*k, i);
        }
        let ctx = BTreeMap::from([("items", items)]);
        let first = r.render(&TemplateId("list.html".into()), &ctx).unwrap();
        assert_eq!(first, "alpha=1;bravo=3;charlie=2;delta=0;echo=4;");
        for _ in 0..20 {
            assert_eq!(
                r.render(&TemplateId("list.html".into()), &ctx).unwrap(),
                first
            );
        }
    }

    #[test]
    fn undefined_variables_and_non_html_names_fail() {
        let r = renderer();
        let missing = BTreeMap::from([("name", "ACME")]);
        assert!(
            r.render(&TemplateId("filings/earnings.html".into()), &missing)
                .is_err()
        );
        assert!(matches!(
            Renderer::from_sources([("notes.txt", "x")]),
            Err(RenderError::NotHtml(_))
        ));
    }

    #[test]
    fn loads_directories_in_sorted_order() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("news")).unwrap();
        std::fs::write(dir.path().join("news/wire.html.tera"), "<p>{{ x }}</p>").unwrap();
        std::fs::write(dir.path().join("a.html.tera"), "<p>a</p>").unwrap();
        std::fs::write(dir.path().join("README"), "not a template").unwrap();
        let r = Renderer::load_dir(dir.path()).unwrap();
        assert_eq!(r.templates(), ["a.html", "news/wire.html"]);
    }
}
