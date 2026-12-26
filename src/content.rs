//! Reading `content/`: front matter, dates, slugs.

use crate::diag::{Diag, closest};
use anyhow::{Context, Result};
use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Article,
    Note,
    Page,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostDate {
    pub at: DateTime<FixedOffset>,
    pub has_time: bool,
}

impl PostDate {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if let Ok(at) = DateTime::parse_from_rfc3339(text) {
            return Some(Self { at, has_time: true });
        }
        // `2023-10-30 12:00:00.123 UTC` is what the 2023 CLI wrote.
        let naive = text.trim_end_matches("UTC").trim();
        for format in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M"] {
            if let Ok(at) = NaiveDateTime::parse_from_str(naive, format) {
                return Some(Self { at: at.and_utc().fixed_offset(), has_time: true });
            }
        }
        let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
        Some(Self { at: date.and_time(NaiveTime::MIN).and_utc().fixed_offset(), has_time: false })
    }

    /// A bare date counts as published once that day has begun anywhere on Earth (UTC+14),
    /// so a post dated "today" never goes missing because the build server runs on UTC.
    pub fn is_future(&self, now: DateTime<Utc>) -> bool {
        let slack = if self.has_time { 0 } else { 14 };
        self.at > now + chrono::Duration::hours(slack)
    }
}

/// One Markdown file, before rendering.
#[derive(Debug, Clone)]
pub struct Source {
    pub kind: Kind,
    /// Path relative to the site root, for messages: `content/articles/a.md`.
    pub file: String,
    /// Path relative to `content/`, with forward slashes: `articles/a.md`.
    pub rel: String,
    /// Output path: `articles/a.html`.
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub date: Option<PostDate>,
    pub updated: Option<PostDate>,
    pub tags: Vec<String>,
    pub image: Option<String>,
    pub draft: bool,
    pub body: String,
    /// Lines before `body` in the file.
    pub line_offset: usize,
}

const KEYS: [&str; 8] = ["title", "description", "date", "updated", "tags", "draft", "slug", "image"];

#[derive(Debug, PartialEq)]
enum Value {
    One(String),
    Many(Vec<String>),
}

impl Value {
    fn one(self) -> String {
        match self {
            Value::One(s) => s,
            Value::Many(v) => v.join(", "),
        }
    }

    fn many(self) -> Vec<String> {
        let items = match self {
            Value::One(s) => s.split(',').map(str::to_string).collect(),
            Value::Many(v) => v,
        };
        items.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
    }
}

struct FrontMatter<'a> {
    entries: Vec<(String, Value, usize)>,
    body: &'a str,
    line_offset: usize,
    problems: Vec<(usize, String)>,
}

fn unquote(text: &str) -> String {
    let text = text.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = text.strip_prefix(quote).and_then(|t| t.strip_suffix(quote)) {
            return if quote == '"' {
                inner.replace("\\\"", "\"").replace("\\\\", "\\")
            } else {
                inner.replace("''", "'")
            };
        }
    }
    text.to_string()
}

/// Split `a, "b, c"` on the commas that are outside quotes.
fn split_list(text: &str) -> Vec<String> {
    let (mut items, mut current, mut quote) = (Vec::new(), String::new(), None);
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            None if (c == '"' || c == '\'') && current.trim().is_empty() => quote = Some(c),
            None if c == ',' => {
                items.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    items.push(current);
    items.iter().map(|i| unquote(i)).filter(|i| !i.is_empty()).collect()
}

/// The small, predictable part of YAML that front matter needs: `key: value`, quoted strings,
/// `[a, b]` and `- item` lists, and `#` comment lines. Leading blank lines are fine.
fn parse_front_matter(text: &str) -> FrontMatter<'_> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let none = FrontMatter { entries: vec![], body: text, line_offset: 0, problems: vec![] };

    let mut offset = 0;
    let mut lines = text.split_inclusive('\n').enumerate().map(|(i, line)| {
        offset += line.len();
        (i + 1, line.trim_end(), offset)
    });
    let Some((open, first, _)) = lines.by_ref().find(|(_, line, _)| !line.is_empty()) else {
        return none;
    };
    if first != "---" {
        return none;
    }

    let mut entries: Vec<(String, Value, usize)> = Vec::new();
    let mut problems = Vec::new();
    for (number, line, end) in lines {
        if line == "---" {
            return FrontMatter { entries, body: &text[end..], line_offset: number, problems };
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(item) = trimmed.strip_prefix("- ") {
            match entries.last_mut() {
                Some((_, Value::Many(items), _)) => items.push(unquote(item)),
                Some((_, value @ Value::One(_), _)) if *value == Value::One(String::new()) => {
                    *value = Value::Many(vec![unquote(item)]);
                }
                _ => problems.push((number, "list item without a key above it".to_string())),
            }
            continue;
        }
        match trimmed.split_once(':') {
            Some((key, value)) if !key.contains(' ') => {
                let value = value.trim();
                let value = match value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                    Some(list) => Value::Many(split_list(list)),
                    None => Value::One(unquote(value)),
                };
                entries.push((key.to_string(), value, number));
            }
            _ => problems.push((number, format!("expected `key: value`, found `{trimmed}`"))),
        }
    }
    // Never closed. A lone `---` followed by prose is a thematic break, not front matter.
    if !entries.is_empty() {
        return FrontMatter {
            problems: vec![(open, "front matter is never closed".to_string())],
            ..none
        };
    }
    none
}

pub fn slugify(text: &str) -> String {
    let mut slug = String::new();
    for c in deunicode::deunicode(text).chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if c != '\'' && !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(80);
    slug.trim_end_matches('-').to_string()
}

fn is_clean_slug(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('.')
        && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Parse one file. Problems are reported, not fatal: preview should keep working mid-edit.
pub fn parse(rel: &str, text: &str, diags: &mut Vec<Diag>) -> Source {
    let file = format!("content/{rel}");
    let kind = match rel.split_once('/') {
        Some(("articles", _)) => Kind::Article,
        Some(("notes", _)) => Kind::Note,
        _ => Kind::Page,
    };
    let (dir, name) = rel.rsplit_once('/').map_or(("", rel), |(d, n)| (d, n));
    let mut stem = name.strip_suffix(".md").unwrap_or(name);

    let matter = parse_front_matter(text);
    for (line, message) in matter.problems {
        diags.push(
            Diag::error("front-matter", &file, line, message)
                .hint("front matter is `key: value` lines between two `---` lines"),
        );
    }

    // Jekyll-style `2026-01-31-title.md`: the prefix is the date, not part of the slug.
    let mut date = None;
    if let (Some(prefix), Some(rest)) = (stem.get(..10), stem.get(11..))
        && stem.as_bytes()[10] == b'-'
        && !rest.is_empty()
        && kind != Kind::Page
        && let Some(found) = PostDate::parse(prefix)
    {
        date = Some(found);
        stem = rest;
    }

    let mut slug = if is_clean_slug(stem) { stem.to_string() } else { slugify(stem) };
    let mut source = Source {
        kind,
        file: file.clone(),
        rel: rel.to_string(),
        url: String::new(),
        title: None,
        description: None,
        date,
        updated: None,
        tags: vec![],
        image: None,
        draft: false,
        body: matter.body.to_string(),
        line_offset: matter.line_offset,
    };

    for (key, value, line) in matter.entries {
        match key.as_str() {
            "title" => source.title = Some(value.one()).filter(|t| !t.is_empty()),
            "description" => source.description = Some(value.one()).filter(|t| !t.is_empty()),
            "image" => source.image = Some(value.one()).filter(|t| !t.is_empty()),
            "tags" => source.tags = value.many(),
            "date" | "updated" => {
                let text = value.one();
                let parsed = PostDate::parse(&text);
                if parsed.is_none() && !text.is_empty() {
                    diags.push(
                        Diag::error("bad-date", &file, line, format!("cannot read {key} `{text}`"))
                            .hint("use 2026-01-31 or 2026-01-31T18:30:00+05:00"),
                    );
                }
                if parsed.is_some() {
                    if key == "date" { source.date = parsed } else { source.updated = parsed }
                }
            }
            "draft" => match value.one().as_str() {
                "true" => source.draft = true,
                "false" | "" => {}
                other => {
                    // Hold it back: publishing something meant as a draft is the worse mistake.
                    source.draft = true;
                    diags.push(Diag::error(
                        "front-matter",
                        &file,
                        line,
                        format!("draft must be true or false, found `{other}`"),
                    ));
                }
            },
            "slug" => {
                let text = value.one();
                if is_clean_slug(&text) {
                    slug = text;
                } else {
                    diags.push(
                        Diag::error("bad-slug", &file, line, format!("`{text}` cannot be used in a URL"))
                            .hint(format!("try `{}`", slugify(&text))),
                    );
                }
            }
            other => {
                let mut diag =
                    Diag::warning("unknown-key", &file, line, format!("`{other}` is not used by Yachiru"));
                if let Some(key) = closest(other, KEYS) {
                    diag = diag.hint(format!("did you mean `{key}`?"));
                }
                diags.push(diag);
            }
        }
    }

    if slug.is_empty() {
        diags.push(
            Diag::error("bad-slug", &file, 0, "the file name gives an empty URL")
                .hint("rename the file or add `slug:` to its front matter"),
        );
        slug = "untitled".into();
    }
    source.url = if dir.is_empty() { format!("{slug}.html") } else { format!("{dir}/{slug}.html") };
    source
}

/// Every regular file under `dir`, relative with forward slashes, sorted. Hidden files are skipped.
pub fn walk(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    fn visit(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
        for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
            let path = entry?.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            if name.starts_with('.') {
                continue;
            }
            let rel = format!("{prefix}{name}");
            if path.is_dir() {
                visit(&path, &format!("{rel}/"), out)?;
            } else if path.is_file() {
                out.push((rel, path));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if dir.is_dir() {
        visit(dir, "", &mut out)?;
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ok(rel: &str, text: &str) -> Source {
        let mut diags = vec![];
        let source = parse(rel, text, &mut diags);
        assert!(diags.is_empty(), "{diags:?}");
        source
    }

    #[test]
    fn front_matter_values() {
        let s = parse_ok(
            "articles/a.md",
            "---\n# comment\ntitle: \"Rust: a \\\"love\\\" story\"\ntags: [rust, \"a, b\"]\ndate: 2026-01-31\n---\nBody\n",
        );
        assert_eq!(s.title.as_deref(), Some("Rust: a \"love\" story"));
        assert_eq!(s.tags, ["rust", "a, b"]);
        assert_eq!((s.body.as_str(), s.line_offset), ("Body\n", 6));
        assert_eq!(s.url, "articles/a.html");
    }

    #[test]
    fn block_lists_and_crlf() {
        let s = parse_ok("articles/a.md", "---\r\ntags:\r\n  - one\r\n  - two\r\ntitle: T\r\n---\r\nHi\r\n");
        assert_eq!(s.tags, ["one", "two"]);
        assert_eq!(s.title.as_deref(), Some("T"));
    }

    /// article2.md in the 2023 repo starts with a blank line; its title was rendered as text.
    #[test]
    fn blank_line_before_front_matter() {
        assert_eq!(parse_ok("articles/a.md", "\n---\ntitle: T\n---\nHi").title.as_deref(), Some("T"));
    }

    #[test]
    fn thematic_break_is_not_front_matter() {
        let s = parse_ok("a.md", "---\n\nJust prose here\n");
        assert!(s.body.starts_with("---"));
    }

    #[test]
    fn unclosed_front_matter_is_an_error() {
        let mut diags = vec![];
        parse("a.md", "---\ntitle: T\n\nText\n", &mut diags);
        assert_eq!(diags[0].rule, "front-matter");
    }

    #[test]
    fn jekyll_names_and_unicode_slugs() {
        let s = parse_ok("articles/2024-05-06-hello.md", "x");
        assert_eq!(s.url, "articles/hello.html");
        assert_eq!(s.date.unwrap().at.date_naive().to_string(), "2024-05-06");
        assert_eq!(parse_ok("articles/Привет мир.md", "x").url, "articles/privet-mir.html");
        assert_eq!(slugify("Don't panic!  C++ & Rust"), "dont-panic-c-rust");
    }

    #[test]
    fn typo_gets_a_suggestion_and_bad_draft_is_held_back() {
        let mut diags = vec![];
        let s = parse("articles/a.md", "---\ntittle: T\ndraft: yes\n---\n", &mut diags);
        assert_eq!(diags[0].hint.as_deref(), Some("did you mean `title`?"));
        assert!(s.draft);
    }

    #[test]
    fn dates() {
        assert!(PostDate::parse("2023-10-30 12:00:00.123456 UTC").unwrap().has_time);
        assert!(PostDate::parse("30/10/2023").is_none());
        let now = "2026-12-26T20:00:00Z".parse().unwrap();
        // Already the 27th in Tashkent, still the 26th in UTC.
        assert!(!PostDate::parse("2026-12-27").unwrap().is_future(now));
        assert!(PostDate::parse("2026-12-28").unwrap().is_future(now));
        assert!(PostDate::parse("2026-12-26T21:00:00Z").unwrap().is_future(now));
    }
}
