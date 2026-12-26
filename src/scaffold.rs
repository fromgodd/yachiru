//! Commands that create or move files: `init`, `new`, `note`, `remove`, `eject`.

use crate::content::{Kind, slugify};
use crate::site;
use anyhow::{Context, Result, bail};
use chrono::Local;
use std::path::{Path, PathBuf};

const AGENTS: &str = include_str!("../theme/scaffold/AGENTS.md");
const CONFIG: &str = include_str!("../theme/scaffold/yachiru.toml");
const INDEX: &str = include_str!("../theme/scaffold/index.md");
const ABOUT: &str = include_str!("../theme/scaffold/about.md");
const HELLO: &str = include_str!("../theme/scaffold/hello.md");
const NOTE: &str = include_str!("../theme/scaffold/note.md");

/// Create `path`, failing if it is already there.
fn create(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create_new(path).with_context(|| format!("cannot create {}", path.display()))?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

/// Quote for front matter.
fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Add whatever is missing to `dir`; existing files are never touched.
pub fn init(dir: &Path) -> Result<()> {
    let has_content = dir.join("content").is_dir();
    let name = std::path::absolute(dir)?.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let config = CONFIG.replace("\"My site\"", &toml::Value::String(name).to_string());
    let today = Local::now().format("%Y-%m-%d").to_string();
    let mut files = vec![
        ("yachiru.toml", config),
        ("AGENTS.md", AGENTS.to_string()),
        ("CLAUDE.md", "@AGENTS.md\n".to_string()),
        (".gitignore", "/dist\n/.yachiru\n".to_string()),
    ];
    // Someone bringing their own content does not want our samples mixed in.
    if !has_content {
        files.push(("content/index.md", INDEX.to_string()));
        files.push(("content/about.md", ABOUT.to_string()));
        files.push(("content/articles/hello.md", HELLO.replace("DATE", &today)));
        files.push(("content/notes/first-note.md", NOTE.replace("DATE", &today)));
    }
    for (name, text) in files {
        if dir.join(name).exists() {
            println!("  kept     {name}");
        } else {
            create(&dir.join(name), &text)?;
            println!("  created  {name}");
        }
    }
    println!("\nNext:");
    if dir != Path::new(".") {
        println!("  cd {}", dir.display());
    }
    println!("  yachiru serve --open");
    Ok(())
}

pub fn new(root: &Path, title: &str, kind: Kind, tags: &[String], draft: bool) -> Result<PathBuf> {
    let slug = slugify(title);
    if slug.is_empty() {
        bail!("\"{title}\" has no letters or digits to make a file name from");
    }
    let folder = match kind {
        Kind::Article => "content/articles",
        Kind::Note => "content/notes",
        Kind::Page => "content",
    };
    let path = root.join(folder).join(format!("{slug}.md"));
    let mut text = format!("---\ntitle: {}\n", quote(title));
    if kind != Kind::Page {
        text.push_str(&format!("date: {}\n", Local::now().format("%Y-%m-%d")));
    }
    text.push_str("description: \"\"\n");
    push_tags(&mut text, tags);
    if draft {
        text.push_str("draft: true\n");
    }
    text.push_str("---\n\n");
    create(&path, &text)?;
    Ok(path)
}

pub fn note(root: &Path, body: &str, tags: &[String]) -> Result<PathBuf> {
    if body.trim().is_empty() {
        bail!("the note is empty");
    }
    let now = Local::now();
    let path = root.join("content/notes").join(format!("{}.md", now.format("%Y%m%d-%H%M%S")));
    let mut text = format!("---\ndate: {}\n", now.format("%Y-%m-%dT%H:%M:%S%:z"));
    push_tags(&mut text, tags);
    text.push_str(&format!("---\n\n{}\n", body.trim()));
    create(&path, &text)?;
    Ok(path)
}

fn push_tags(text: &mut String, tags: &[String]) {
    if !tags.is_empty() {
        let tags: Vec<String> = tags.iter().map(|t| quote(t)).collect();
        text.push_str(&format!("tags: [{}]\n", tags.join(", ")));
    }
}

/// Move a page to `.yachiru/trash/` so a slip can be undone.
pub fn remove(root: &Path, name: &str) -> Result<(String, PathBuf)> {
    let name = name.replace(std::path::MAIN_SEPARATOR, "/");
    let wanted = name.trim_start_matches("./").trim_start_matches('/');
    // Drafts count too, hence `true`.
    let site = site::build(root, true)?;
    let matches: Vec<&site::Entry> = site
        .posts
        .iter()
        .filter(|p| {
            let slug = p.url.trim_end_matches(".html");
            wanted == p.file || wanted == p.url || wanted == slug || slug.rsplit('/').next() == Some(wanted)
        })
        .collect();
    let file = match matches.as_slice() {
        [] => bail!("nothing called \"{name}\"; see `yachiru list --drafts`"),
        [one] => one.file.clone(),
        many => {
            let files: Vec<&str> = many.iter().map(|m| m.file.as_str()).collect();
            bail!("\"{name}\" matches several files, give the full path:\n  {}", files.join("\n  "))
        }
    };
    let trash = root.join(".yachiru/trash");
    std::fs::create_dir_all(&trash)?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S%3f");
    let target = trash.join(format!("{stamp}-{}", file.replace('/', "-")));
    std::fs::rename(root.join(&file), &target)?;
    Ok((file, target))
}

/// Copy built-in theme files into the site for editing.
pub fn eject(root: &Path, names: &[String]) -> Result<Vec<String>> {
    let mut available: Vec<(String, &str)> =
        site::TEMPLATES.iter().map(|(n, t)| (format!("templates/{n}"), *t)).collect();
    available.push(("static/style.css".into(), site::STYLE));
    if names.is_empty() {
        println!("Files you can eject:");
        for (name, _) in &available {
            println!("  {name}");
        }
        return Ok(vec![]);
    }
    let classic = crate::config::Config::load(root)?.style == "classic";
    let mut done = Vec::new();
    for name in names {
        let found = available.iter().find(|(n, _)| n == name || n.rsplit('/').next() == Some(name.as_str()));
        let Some((path, text)) = found else {
            bail!("no theme file called \"{name}\"; run `yachiru eject` to list them");
        };
        let text = if classic && path == "static/style.css" { site::STYLE_CLASSIC } else { text };
        create(&root.join(path), text)?;
        done.push(path.clone());
    }
    Ok(done)
}
