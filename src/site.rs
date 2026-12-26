//! The build pipeline. `build` turns a site folder into an in-memory set of files; `write` puts
//! them on disk, `serve` hands them to a browser and `check` only looks at the diagnostics.

use crate::config::{self, Config};
use crate::content::{self, Kind, PostDate, Source, slugify};
use crate::diag::{Diag, closest};
use crate::markdown::{self, Heading, ROOT, Rendered, Resolver, Target, escape, shorten};
use anyhow::{Context as _, Result, bail};
use chrono::Utc;
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use tera::{Context, Tera};

pub const DIST: &str = "dist";
const MANIFEST: &str = ".yachiru-manifest";

/// Built-in templates. A file with the same name in the site's `templates/` replaces one.
pub const TEMPLATES: [(&str, &str); 7] = [
    ("base.html", include_str!("../theme/templates/base.html")),
    ("macros.html", include_str!("../theme/templates/macros.html")),
    ("index.html", include_str!("../theme/templates/index.html")),
    ("page.html", include_str!("../theme/templates/page.html")),
    ("archive.html", include_str!("../theme/templates/archive.html")),
    ("tag.html", include_str!("../theme/templates/tag.html")),
    ("404.html", include_str!("../theme/templates/404.html")),
];
pub const STYLE: &str = include_str!("../theme/style.css");
pub const STYLE_CLASSIC: &str = include_str!("../theme/classic.css");

#[derive(Debug, Clone)]
pub enum Asset {
    Bytes(Vec<u8>),
    Copy(PathBuf),
}

impl Asset {
    pub fn read(&self) -> std::io::Result<Vec<u8>> {
        match self {
            Asset::Bytes(bytes) => Ok(bytes.clone()),
            Asset::Copy(path) => std::fs::read(path),
        }
    }
}

#[derive(Debug, Default)]
pub struct Site {
    pub files: BTreeMap<String, Asset>,
    pub diags: Vec<Diag>,
    pub posts: Vec<Entry>,
    /// Drafts and future posts that were left out.
    pub held_back: Vec<String>,
}

/// What templates and `yachiru list` know about a page.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub kind: Kind,
    pub title: String,
    /// False for notes, whose `title` is made from their first words.
    pub has_title: bool,
    pub url: String,
    pub file: String,
    /// `2026-01-31`, or empty.
    pub date: String,
    pub date_iso: String,
    pub year: String,
    pub updated: String,
    pub description: String,
    pub tags: Vec<Tag>,
    pub image: String,
    pub draft: bool,
    pub words: usize,
    pub minutes: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tag {
    pub name: String,
    pub url: String,
}

struct Page {
    source: Source,
    entry: Entry,
    rendered: Rendered,
}

#[derive(Serialize)]
struct StreamItem<'a> {
    #[serde(flatten)]
    entry: &'a Entry,
    html: Option<String>,
}

struct Links {
    /// Markdown path (`articles/a.md`) to output path.
    sources: HashMap<String, String>,
    held_back: HashSet<String>,
    outputs: HashSet<String>,
}

impl Resolver for Links {
    fn resolve(&self, path: &str) -> Target {
        if let Some(url) = self.sources.get(path) {
            return Target::Found(url.clone());
        }
        if self.held_back.contains(path) {
            return Target::Missing { hint: Some("that page is a draft or dated in the future".into()) };
        }
        let trimmed = path.trim_end_matches('/');
        let index = if trimmed.is_empty() { "index.html".to_string() } else { format!("{trimmed}/index.html") };
        for candidate in [trimmed.to_string(), format!("{trimmed}.html"), index] {
            if self.outputs.contains(&candidate) {
                return Target::Found(candidate);
            }
        }
        let known = self.sources.keys().chain(&self.outputs).map(String::as_str);
        Target::Missing { hint: closest(path, known).map(|c| format!("did you mean `/{c}`?")) }
    }
}

fn day(date: Option<PostDate>) -> String {
    date.map(|d| d.at.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

fn entry(source: &Source, rendered: &Rendered) -> Entry {
    let title = source.title.clone().or_else(|| rendered.first_heading.clone());
    let fallback = if rendered.summary.is_empty() {
        source.url.trim_end_matches(".html").rsplit('/').next().unwrap_or("").to_string()
    } else {
        shorten(&rendered.summary, 60)
    };
    let tags: BTreeSet<Tag> = source
        .tags
        .iter()
        .map(|name| Tag { name: name.clone(), url: format!("tags/{}.html", slugify(name)) })
        .collect();
    Entry {
        kind: source.kind,
        has_title: title.is_some(),
        title: title.unwrap_or(fallback),
        url: source.url.clone(),
        file: source.file.clone(),
        date: day(source.date),
        date_iso: source.date.map(|d| d.at.to_rfc3339()).unwrap_or_default(),
        year: source.date.map(|d| d.at.format("%Y").to_string()).unwrap_or_default(),
        updated: day(source.updated),
        description: source.description.clone().unwrap_or_else(|| rendered.summary.clone()),
        tags: tags.into_iter().collect(),
        image: String::new(),
        draft: source.draft,
        words: rendered.words,
        minutes: rendered.words.div_ceil(220).max(1),
    }
}

/// `../` once per folder in `url`.
fn root_for(url: &str) -> String {
    "../".repeat(url.matches('/').count())
}

/// The home page headline, split so the theme can overlap letters. Scripts that join or stack
/// their letters are kept whole.
fn headline(title: &str) -> (Vec<Vec<String>>, usize) {
    let separable = title.chars().all(|c| {
        matches!(c as u32, 0x20..=0x2ff | 0x370..=0x52f | 0x1e00..=0x1fff | 0x2010..=0x2027 | 0x3040..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7a3)
    });
    let words: Vec<Vec<String>> = title
        .split_whitespace()
        .map(|w| if separable { w.chars().map(String::from).collect() } else { vec![w.to_string()] })
        .collect();
    let longest = title.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(1);
    // The theme sizes the headline by this number; long titles count as more, to stay near three lines.
    (words, longest.max(title.chars().count() * 2 / 5))
}

fn load_templates(root: &Path) -> Result<Tera> {
    let mut templates: BTreeMap<String, String> =
        TEMPLATES.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect();
    for (rel, path) in content::walk(&root.join("templates"))? {
        if rel.ends_with(".html") {
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading templates/{rel}"))?;
            templates.insert(rel, text);
        }
    }
    let mut tera = Tera::default();
    tera.add_raw_templates(templates).map_err(|e| anyhow::anyhow!("template error: {}", chain(&e)))?;
    tera.set_escape_fn(|text| escape(text).replace('\'', "&#39;"));
    Ok(tera)
}

fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(inner) = source {
        text.push_str(&format!("\n  {inner}"));
        source = inner.source();
    }
    text
}

/// Build everything in memory. `Err` means nothing can be shown at all (bad config or template);
/// problems with individual pages end up in `Site::diags`.
pub fn build(root: &Path, include_drafts: bool) -> Result<Site> {
    let config = Config::load(root)?;
    let mut tera = load_templates(root)?;
    tera.autoescape_on(vec![".html"]);
    let mut site = Site::default();

    // 1. Read.
    let now = Utc::now();
    let mut sources = Vec::new();
    let mut links = Links { sources: HashMap::new(), held_back: HashSet::new(), outputs: HashSet::new() };
    let mut taken: HashMap<String, String> = HashMap::new();
    for (rel, path) in content::walk(&root.join("content"))? {
        let file = format!("content/{rel}");
        if !rel.ends_with(".md") {
            // Images next to the text, CNAME, favicon.ico: published where they are.
            taken.insert(rel.clone(), file);
            site.files.insert(rel, Asset::Copy(path));
            continue;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                site.diags.push(Diag::error("unreadable", &file, 0, format!("cannot read as UTF-8 text: {e}")));
                continue;
            }
        };
        let source = content::parse(&rel, &text, &mut site.diags);
        let future = source.date.is_some_and(|d| d.is_future(now));
        if (source.draft || future) && !include_drafts {
            site.held_back.push(file);
            links.held_back.insert(rel);
            continue;
        }
        if source.kind != Kind::Page && source.date.is_none() {
            site.diags.push(
                Diag::warning("missing-date", &file, 0, "no date, so it sorts last and stays out of the feed")
                    .hint("add `date: 2026-01-31` to the front matter"),
            );
        }
        links.sources.insert(rel, source.url.clone());
        sources.push(source);
    }
    for (rel, path) in content::walk(&root.join("static"))? {
        site.files.insert(format!("static/{rel}"), Asset::Copy(path));
    }
    for source in &sources {
        if let Some(other) = taken.insert(source.url.clone(), source.file.clone()) {
            site.diags.push(
                Diag::error("duplicate-url", &source.file, 0, format!("/{} is already used by {other}", source.url))
                    .hint("rename one of the files or give it a `slug:`"),
            );
        }
    }

    let tag_urls: BTreeSet<String> =
        sources.iter().flat_map(|s| &s.tags).map(|t| format!("tags/{}.html", slugify(t))).collect();
    links.outputs.extend(site.files.keys().cloned());
    links.outputs.extend(sources.iter().map(|s| s.url.clone()));
    links.outputs.extend(tag_urls);
    links.outputs.extend(["index.html", "archive.html", "404.html", "static/style.css"].map(String::from));
    if !config.base_url.is_empty() {
        links.outputs.extend(["feed.xml", "sitemap.xml"].map(String::from));
    }

    // 2. Render Markdown.
    let mut pages: Vec<Page> = sources
        .into_par_iter()
        .map(|source| {
            let mut rendered = markdown::render(&source, &links);
            let mut entry = entry(&source, &rendered);
            if let Some(image) = &source.image {
                let resolved = markdown::resolve_link(&source, image, 1, &links, &mut rendered);
                entry.image = resolved.unwrap_or_else(|| image.clone());
            }
            if source.kind == Kind::Article && !entry.has_title {
                rendered.diags.push(
                    Diag::warning("missing-title", &source.file, 0, "article has no title")
                        .hint("add `title:` to the front matter"),
                );
            }
            Page { source, entry, rendered }
        })
        .collect();
    pages.sort_by(|a, b| {
        let key = |p: &Page| p.source.date.map(|d| d.at);
        key(b).cmp(&key(a)).then_with(|| a.entry.url.cmp(&b.entry.url))
    });

    // 3. Links to headings, now that every heading is known.
    let anchors: HashMap<&str, HashSet<&str>> = pages
        .iter()
        .map(|p| (p.entry.url.as_str(), p.rendered.headings.iter().map(|h| h.id.as_str()).collect()))
        .collect();
    for page in &pages {
        for wanted in &page.rendered.anchor_refs {
            let Some(known) = anchors.get(wanted.url.as_str()) else { continue };
            // Hand-written HTML may define its own ids.
            let target = pages.iter().find(|p| p.entry.url == wanted.url);
            let by_hand = target.is_some_and(|t| t.source.body.contains(&format!("id=\"{}\"", wanted.anchor)));
            if !known.contains(wanted.anchor.as_str()) && !by_hand {
                let mut diag = Diag::error(
                    "broken-anchor",
                    &page.source.file,
                    wanted.line,
                    format!("no heading `#{}` in /{}", wanted.anchor, wanted.url),
                );
                if let Some(near) = closest(&wanted.anchor, known.iter().copied()) {
                    diag = diag.hint(format!("did you mean `#{near}`?"));
                }
                site.diags.push(diag);
            }
        }
        site.diags.extend(page.rendered.diags.iter().cloned());
    }

    // 4. Templates.
    let nav = nav(&config, &pages, &links, &mut site.diags);
    let mut base = Context::new();
    base.insert("config", &config);
    base.insert("nav", &nav);
    base.insert("has_feed", &!config.base_url.is_empty());
    base.insert("has_custom_css", &site.files.contains_key("static/custom.css"));
    base.insert("generator", &format!("Yachiru {}", env!("CARGO_PKG_VERSION")));
    let render = |template: &str, url: &str, title: &str, extra: &dyn Fn(&mut Context)| -> Result<Asset> {
        let root = if url == "404.html" { config.base_path() } else { root_for(url) };
        let mut context = base.clone();
        context.insert("root", &root);
        context.insert("title", title);
        let canonical = if url == "index.html" { "" } else { url };
        context.insert("canonical", &format!("{}/{canonical}", config.base_url));
        extra(&mut context);
        let html = tera
            .render(template, &context)
            .map_err(|e| anyhow::anyhow!("template error in {template}: {}", chain(&e)))?;
        Ok(Asset::Bytes(html.replace(ROOT, &root).into_bytes()))
    };

    let posts: Vec<&Page> = pages.iter().filter(|p| p.source.kind != Kind::Page).collect();
    let neighbours: HashMap<&str, (Option<&Entry>, Option<&Entry>)> = {
        let articles: Vec<&Entry> =
            posts.iter().filter(|p| p.source.kind == Kind::Article).map(|p| &p.entry).collect();
        (0..articles.len())
            .map(|i| {
                let newer = i.checked_sub(1).map(|j| articles[j]);
                (articles[i].url.as_str(), (newer, articles.get(i + 1).copied()))
            })
            .collect()
    };

    let rendered: Vec<(String, Asset)> = pages
        .par_iter()
        .filter(|p| p.entry.url != "index.html")
        .map(|page| {
            let asset = render("page.html", &page.entry.url, &page.entry.title, &|c| {
                let toc: Vec<&Heading> = page.rendered.headings.iter().filter(|h| (2..=3).contains(&h.level)).collect();
                let (newer, older) = neighbours.get(page.entry.url.as_str()).copied().unwrap_or_default();
                c.insert("page", &page.entry);
                c.insert("content", &page.rendered.html);
                c.insert("toc", &toc);
                c.insert("newer", &newer);
                c.insert("older", &older);
            })?;
            Ok((page.entry.url.clone(), asset))
        })
        .collect::<Result<_>>()?;
    site.files.extend(rendered);

    let stream: Vec<StreamItem> = posts
        .iter()
        .take(config.home_limit)
        .map(|p| StreamItem {
            entry: &p.entry,
            html: (p.source.kind == Kind::Note).then(|| p.rendered.html.clone()),
        })
        .collect();
    let home = pages.iter().find(|p| p.entry.url == "index.html");
    let (words, longest) = headline(&config.title);
    let index = render("index.html", "index.html", &config.title, &|c| {
        c.insert("content", &home.map_or("", |p| p.rendered.html.as_str()));
        c.insert("stream", &stream);
        c.insert("more", &(posts.len() > stream.len()));
        c.insert("headline", &words);
        c.insert("headline_longest", &longest);
    })?;
    site.files.insert("index.html".into(), index);

    let entries: Vec<&Entry> = posts.iter().map(|p| &p.entry).collect();
    let mut tags: BTreeMap<String, (String, Vec<&Entry>)> = BTreeMap::new();
    for entry in &entries {
        for tag in &entry.tags {
            tags.entry(tag.url.clone()).or_insert_with(|| (tag.name.clone(), vec![])).1.push(entry);
        }
    }
    for (url, (name, tagged)) in &tags {
        let asset = render("tag.html", url, name, &|c| c.insert("posts", tagged))?;
        site.files.insert(url.clone(), asset);
    }
    let tag_list: Vec<_> = tags
        .iter()
        .map(|(url, (name, tagged))| serde_json::json!({ "url": url, "name": name, "count": tagged.len() }))
        .collect();
    // A page the author wrote wins over a generated one.
    if !site.files.contains_key("archive.html") {
        let asset = render("archive.html", "archive.html", "Archive", &|c| {
            c.insert("posts", &entries);
            c.insert("tags", &tag_list);
        })?;
        site.files.insert("archive.html".into(), asset);
    }
    if !site.files.contains_key("404.html") {
        let asset = render("404.html", "404.html", "Page not found", &|_| {})?;
        site.files.insert("404.html".into(), asset);
    }

    // 5. Everything that is not a page.
    let style = if config.style == "classic" { STYLE_CLASSIC } else { STYLE };
    let mut extras = vec![
        ("static/style.css", style.to_string()),
        ("static/favicon.svg", favicon(&config.accent)),
        ("robots.txt", robots(&config)),
    ];
    if !config.base_url.is_empty() {
        extras.push(("feed.xml", feed(&config, &posts)));
        extras.push(("sitemap.xml", sitemap(&config, &pages)));
    }
    if config.llms_txt {
        extras.push(("llms.txt", llms(&config, &pages)));
        for page in &pages {
            let url = page.entry.url.replace(".html", ".md");
            let text = format!("# {}\n\n{}", page.entry.title, page.source.body.trim_start());
            site.files.entry(url).or_insert(Asset::Bytes(text.into_bytes()));
        }
    }
    for (url, text) in extras {
        site.files.entry(url.into()).or_insert(Asset::Bytes(text.into_bytes()));
    }

    site.posts = pages.into_iter().map(|p| p.entry).collect();
    site.diags.sort_by(|a, b| (a.severity, &a.file, a.line).cmp(&(b.severity, &b.file, b.line)));
    Ok(site)
}

#[derive(Serialize)]
struct NavLink {
    label: String,
    href: String,
}

fn nav(config: &Config, pages: &[Page], links: &Links, diags: &mut Vec<Diag>) -> Vec<NavLink> {
    if config.nav.is_empty() {
        let mut own: Vec<NavLink> = pages
            .iter()
            .filter(|p| p.source.kind == Kind::Page && !p.entry.url.contains('/') && p.entry.url != "index.html")
            .map(|p| NavLink { label: p.entry.title.clone(), href: format!("{ROOT}{}", p.entry.url) })
            .collect();
        own.sort_by(|a, b| a.label.cmp(&b.label));
        own.push(NavLink { label: "Archive".into(), href: format!("{ROOT}archive.html") });
        return own;
    }
    let mut out = Rendered::default();
    let mut source = content::parse("index.md", "", &mut vec![]);
    source.file = config::FILE.into();
    let nav = config
        .nav
        .iter()
        .map(|item| NavLink {
            label: item.label.clone(),
            href: markdown::resolve_link(&source, &item.url, 0, links, &mut out).unwrap_or_else(|| item.url.clone()),
        })
        .collect();
    diags.extend(out.diags);
    nav
}

fn favicon(accent: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 32 32\"><g transform=\"rotate(-28 16 16)\">\
         <circle cx=\"10.5\" cy=\"16\" r=\"9.5\" fill=\"#2a2626\"/><circle cx=\"21.5\" cy=\"16\" r=\"9.5\" fill=\"#2a2626\"/>\
         <path d=\"M16 8.25a9.5 9.5 0 0 1 0 15.5 9.5 9.5 0 0 1 0-15.5z\" fill=\"{accent}\"/></g></svg>\n"
    )
}

fn robots(config: &Config) -> String {
    let mut text = "User-agent: *\nAllow: /\n".to_string();
    if !config.base_url.is_empty() {
        text.push_str(&format!("\nSitemap: {}/sitemap.xml\n", config.base_url));
    }
    text
}

fn feed(config: &Config, posts: &[&Page]) -> String {
    let base = &config.base_url;
    let dated: Vec<_> = posts.iter().filter(|p| p.source.date.is_some()).take(30).collect();
    let stamp = |p: &Page| p.source.updated.max_by_date(p.source.date).map(|d| d.at.to_rfc3339()).unwrap_or_default();
    // With no posts yet, a fixed date keeps the output reproducible.
    let updated = dated.iter().map(|p| stamp(p)).max().unwrap_or_else(|| "1970-01-01T00:00:00+00:00".into());
    let author = if config.author.is_empty() { &config.title } else { &config.author };
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<feed xmlns=\"http://www.w3.org/2005/Atom\" xml:lang=\"{}\">\n\
         <title>{}</title>\n<subtitle>{}</subtitle>\n<id>{base}/</id>\n<link href=\"{base}/\"/>\n\
         <link rel=\"self\" href=\"{base}/feed.xml\"/>\n<updated>{updated}</updated>\n<author><name>{}</name></author>\n",
        escape(&config.language),
        escape(&config.title),
        escape(&config.description),
        escape(author)
    );
    for page in dated {
        let url = format!("{base}/{}", page.entry.url);
        let html = page.rendered.html.replace(ROOT, &format!("{base}/"));
        xml.push_str(&format!(
            "<entry>\n<title>{}</title>\n<id>{url}</id>\n<link href=\"{url}\"/>\n<published>{}</published>\n\
             <updated>{}</updated>\n<summary>{}</summary>\n<content type=\"html\">{}</content>\n</entry>\n",
            escape(&page.entry.title),
            page.entry.date_iso,
            stamp(page),
            escape(&page.entry.description),
            escape(&html)
        ));
    }
    xml + "</feed>\n"
}

trait MaxByDate {
    fn max_by_date(self, other: Self) -> Self;
}

impl MaxByDate for Option<PostDate> {
    fn max_by_date(self, other: Self) -> Self {
        [self, other].into_iter().flatten().max_by_key(|d| d.at)
    }
}

fn sitemap(config: &Config, pages: &[Page]) -> String {
    let mut xml = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
                   <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n"
        .to_string();
    if !pages.iter().any(|p| p.entry.url == "index.html") {
        xml.push_str(&format!("<url><loc>{}/</loc></url>\n", config.base_url));
    }
    for page in pages {
        let url = if page.entry.url == "index.html" { "" } else { &page.entry.url };
        let changed = if page.entry.updated.is_empty() { &page.entry.date } else { &page.entry.updated };
        let lastmod = if changed.is_empty() { String::new() } else { format!("<lastmod>{changed}</lastmod>") };
        xml.push_str(&format!("<url><loc>{}/{url}</loc>{lastmod}</url>\n", config.base_url));
    }
    xml + "</urlset>\n"
}

fn llms(config: &Config, pages: &[Page]) -> String {
    let mut text = format!("# {}\n", config.title);
    if !config.description.is_empty() {
        text.push_str(&format!("\n> {}\n", config.description));
    }
    for (heading, kind) in [("Pages", Kind::Page), ("Articles", Kind::Article), ("Notes", Kind::Note)] {
        let group: Vec<_> = pages.iter().filter(|p| p.source.kind == kind).collect();
        if group.is_empty() {
            continue;
        }
        text.push_str(&format!("\n## {heading}\n\n"));
        for page in group {
            let url = page.entry.url.replace(".html", ".md");
            text.push_str(&format!("- [{}]({}/{url}): {}\n", page.entry.title, config.base_url, page.entry.description));
        }
    }
    text
}

#[derive(Debug, Default)]
pub struct Written {
    pub changed: usize,
    pub removed: usize,
}

/// Write the site to `dist/`. Files from an earlier build that no longer exist are removed;
/// anything Yachiru did not put there itself is left alone.
pub fn write(root: &Path, site: &Site) -> Result<Written> {
    let dist = root.join(DIST);
    if dist.is_symlink() {
        bail!("{DIST}/ is a symlink; refusing to write through it");
    }
    std::fs::create_dir_all(&dist)?;
    let old = std::fs::read_to_string(dist.join(MANIFEST)).unwrap_or_default();
    let mut result = Written::default();

    for name in old.lines().filter(|n| !site.files.contains_key(*n)) {
        let safe = Path::new(name).components().all(|c| matches!(c, std::path::Component::Normal(_)));
        if safe && std::fs::remove_file(dist.join(name)).is_ok() {
            result.removed += 1;
            // Fails, as it should, unless the folder is now empty.
            let _ = dist.join(name).parent().filter(|p| *p != dist).map(std::fs::remove_dir);
        }
    }
    for (name, asset) in &site.files {
        let path = dist.join(name);
        let bytes = asset.read().with_context(|| format!("reading {name}"))?;
        // Untouched files keep their timestamps, which keeps rsync-style deploys small.
        if std::fs::read(&path).is_ok_and(|existing| existing == bytes) {
            continue;
        }
        std::fs::create_dir_all(path.parent().expect("files live inside dist"))?;
        std::fs::write(&path, bytes).with_context(|| format!("writing {DIST}/{name}"))?;
        result.changed += 1;
    }
    let manifest: Vec<&str> = site.files.keys().map(String::as_str).collect();
    std::fs::write(dist.join(MANIFEST), manifest.join("\n") + "\n")?;
    Ok(result)
}
