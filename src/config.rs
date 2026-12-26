//! `yachiru.toml`. Every key is optional; a site with no config file still builds.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FILE: &str = "yachiru.toml";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub title: String,
    pub description: String,
    /// Public address, e.g. `https://example.com`. Needed for the feed and sitemap.
    pub base_url: String,
    pub author: String,
    pub language: String,
    /// `yachiru` or `classic`.
    pub style: String,
    /// Hex colour the theme is built from.
    pub accent: String,
    /// How many posts the home page shows.
    pub home_limit: usize,
    /// Also write `llms.txt` and a plain Markdown copy of every page.
    pub llms_txt: bool,
    pub nav: Vec<NavItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavItem {
    pub label: String,
    pub url: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            title: "My site".into(),
            description: String::new(),
            base_url: String::new(),
            author: String::new(),
            language: "en".into(),
            style: "yachiru".into(),
            accent: "#ff6a2b".into(),
            home_limit: 20,
            llms_txt: false,
            nav: Vec::new(),
        }
    }
}

impl Config {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(FILE);
        let mut config: Config = if path.exists() {
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading {FILE}"))?;
            toml::from_str(&text).with_context(|| format!("{FILE} is not valid"))?
        } else {
            Self::default()
        };
        config.base_url = config.base_url.trim_end_matches('/').to_string();
        if !config.base_url.is_empty()
            && !config.base_url.starts_with("https://")
            && !config.base_url.starts_with("http://")
        {
            bail!("{FILE}: base_url must start with https:// (got \"{}\")", config.base_url);
        }
        // The accent goes straight into a <style> element, so accept nothing but a colour.
        let hex = config.accent.strip_prefix('#').unwrap_or("");
        if !matches!(hex.len(), 3 | 6) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            bail!("{FILE}: accent must be a hex colour like \"#ff6a2b\" (got \"{}\")", config.accent);
        }
        if !matches!(config.style.as_str(), "yachiru" | "classic") {
            bail!("{FILE}: style must be \"yachiru\" or \"classic\" (got \"{}\")", config.style);
        }
        Ok(config)
    }

    /// Path part of `base_url` with a trailing slash: `/` or `/repo/`.
    pub fn base_path(&self) -> String {
        let after_scheme = self.base_url.split_once("://").map_or("", |(_, rest)| rest);
        let path = after_scheme.split_once('/').map_or("", |(_, path)| path);
        if path.is_empty() { "/".into() } else { format!("/{path}/") }
    }
}

/// Walk up from `start` to the directory that holds a site.
pub fn find_root(start: &Path) -> Result<PathBuf> {
    let start = start
        .canonicalize()
        .with_context(|| format!("{} does not exist", start.display()))?;
    for dir in start.ancestors() {
        if dir.join(FILE).is_file() {
            return Ok(dir.to_path_buf());
        }
    }
    if start.join("content").is_dir() {
        return Ok(start);
    }
    bail!(
        "no site found in {} (looked for {FILE} or a content/ folder)\nStart one with: yachiru init my-site",
        start.display()
    )
}
