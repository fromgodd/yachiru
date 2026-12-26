//! Runs the real binary against real folders.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("yachiru-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }
    fn has(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_yachiru")).current_dir(dir).args(args).output().unwrap()
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let out = run(dir, args);
    assert!(out.status.success(), "{args:?}: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn fails(dir: &Path, args: &[&str]) -> String {
    let out = run(dir, args);
    assert!(!out.status.success(), "{args:?} should fail");
    String::from_utf8(out.stderr).unwrap() + &String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_new_site_is_clean_and_complete() {
    let d = Dir::new("init");
    ok(&d.0, &["init", "blog"]);
    let blog = d.0.join("blog");
    ok(&blog, &["check", "--strict"]);
    ok(&blog, &["build"]);
    let html = d.read("blog/dist/articles/hello.html");
    assert!(html.contains("<table>") && html.contains("<math") && html.contains("href=\"../about.html\""));
    assert!(!html.contains("<script"), "the output has no JavaScript");
    assert!(!html.contains("yachiru-root"), "placeholder must be replaced");
    for file in ["index.html", "404.html", "archive.html", "tags/meta.html", "static/style.css", "robots.txt"] {
        assert!(d.has(&format!("blog/dist/{file}")), "{file}");
    }
    assert!(d.read("blog/CLAUDE.md").contains("@AGENTS.md"));
}

#[test]
fn init_never_overwrites() {
    let d = Dir::new("keep");
    d.write("content/articles/mine.md", "# Mine\n");
    d.write("AGENTS.md", "my rules\n");
    ok(&d.0, &["init"]);
    assert_eq!(d.read("AGENTS.md"), "my rules\n");
    assert!(!d.has("content/articles/hello.md"));
}

#[test]
fn posting_and_removing() {
    let d = Dir::new("post");
    d.write("yachiru.toml", "");
    let path = ok(&d.0, &["new", "Say \"hi\": a guide", "--tag", "a, b", "--draft"]);
    assert_eq!(path.trim(), "content/articles/say-hi-a-guide.md");
    assert!(fails(&d.0, &["new", "Say hi a guide"]).contains("cannot create"));
    ok(&d.0, &["note", "Quick thought"]);
    let list = ok(&d.0, &["list", "--drafts"]);
    assert!(list.contains("Say \"hi\": a guide [draft]") && list.contains("Quick thought"), "{list}");
    assert!(!ok(&d.0, &["list"]).contains("Say"));
    ok(&d.0, &["remove", "say-hi-a-guide"]);
    assert!(!d.has("content/articles/say-hi-a-guide.md"));
    assert_eq!(std::fs::read_dir(d.0.join(".yachiru/trash")).unwrap().count(), 1);
}

#[test]
fn drafts_and_future_posts_stay_out() {
    let d = Dir::new("drafts");
    d.write("yachiru.toml", "base_url = \"https://x.dev\"\nllms_txt = true");
    d.write("content/articles/a.md", "---\ntitle: Secret\ndate: 2020-01-01\ndraft: true\n---\nx\n");
    d.write("content/articles/b.md", "---\ntitle: Tomorrowland\ndate: 2999-01-01\n---\nx\n");
    let out = ok(&d.0, &["build"]);
    assert!(out.contains("Held back"));
    assert!(!d.has("dist/articles/a.html") && !d.has("dist/articles/a.md") && !d.has("dist/articles/b.html"));
    for file in ["index.html", "archive.html", "feed.xml", "sitemap.xml", "llms.txt"] {
        let text = d.read(&format!("dist/{file}"));
        assert!(!text.contains("Secret") && !text.contains("Tomorrowland"), "{file}");
    }
    // Linking to a draft is an error, because readers would get a 404.
    d.write("content/articles/c.md", "---\ntitle: C\ndate: 2020-01-01\n---\n[x](a.md)\n");
    assert!(fails(&d.0, &["check"]).contains("draft"));
}

#[test]
fn check_reports_json() {
    let d = Dir::new("check");
    d.write("content/articles/pricing.md", "---\ntitle: P\ndate: 2020-01-01\n---\n## Plans\n");
    d.write("content/articles/a.md", "---\ntitle: A\ndate: soon\n---\n\n[x](pricng.md) [y](pricing.md#plan)\n");
    let out = run(&d.0, &["check", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let find = |rule: &str| {
        report["diagnostics"].as_array().unwrap().iter().find(|d| d["rule"] == rule).unwrap_or_else(|| panic!("{rule}: {report}")).clone()
    };
    assert_eq!(find("broken-link")["line"], 6);
    assert_eq!(find("broken-link")["hint"], "did you mean `/articles/pricing.md`?");
    assert_eq!(find("broken-anchor")["hint"], "did you mean `#plans`?");
    assert_eq!(find("bad-date")["line"], 3);
    assert!(fails(&d.0, &["build"]).contains("not touched"));
    assert!(!d.has("dist"));
}

#[test]
fn rebuild_cleans_up_only_its_own_files() {
    let d = Dir::new("clean");
    d.write("content/articles/a.md", "---\ntitle: A\ndate: 2020-01-01\ntags: [t]\n---\nx\n");
    d.write("content/articles/b.md", "---\ntitle: B\ndate: 2020-01-01\n---\nx\n");
    ok(&d.0, &["build"]);
    d.write("dist/mine.txt", "hands off");
    d.write("important.txt", "outside");
    std::fs::remove_file(d.0.join("content/articles/a.md")).unwrap();
    // A tampered manifest must not reach outside dist/.
    let manifest = d.read("dist/.yachiru-manifest") + "../important.txt\n/etc/hostname\n";
    d.write("dist/.yachiru-manifest", &manifest);
    ok(&d.0, &["build"]);
    assert!(!d.has("dist/articles/a.html") && !d.has("dist/tags"));
    assert!(d.has("dist/articles/b.html") && d.has("dist/mine.txt") && d.has("important.txt"));
    assert!(ok(&d.0, &["build"]).contains("0 changed, 0 removed"));
}

#[test]
fn feed_has_absolute_links_and_escaped_text() {
    let d = Dir::new("feed");
    d.write("yachiru.toml", "title = \"Q & A\"\nbase_url = \"https://x.dev/blog/\"");
    d.write("content/articles/a.md", "---\ntitle: A < B\ndate: 2020-01-01\n---\n[b](b.md)\n");
    d.write("content/articles/b.md", "---\ntitle: B\ndate: 2020-01-02\n---\nx\n");
    ok(&d.0, &["build"]);
    let feed = d.read("dist/feed.xml");
    assert!(feed.contains("<title>Q &amp; A</title>") && feed.contains("<title>A &lt; B</title>"));
    assert!(feed.contains("https://x.dev/blog/articles/b.html"), "{feed}");
    assert!(d.read("dist/404.html").contains("href=\"/blog/static/style.css\""));
}

#[test]
fn templates_styles_and_config_errors() {
    let d = Dir::new("theme");
    d.write("yachiru.toml", "style = \"classic\"");
    d.write("content/a.md", "# A\n");
    d.write("static/custom.css", "body{}");
    ok(&d.0, &["eject", "page.html"]);
    let page = d.read("templates/page.html").replace("<article", "<!-- mine --><article");
    d.write("templates/page.html", &page);
    ok(&d.0, &["build"]);
    let html = d.read("dist/a.html");
    assert!(html.contains("<!-- mine -->") && html.contains("static/custom.css"));
    assert!(d.read("dist/static/style.css").contains("2023"));

    d.write("templates/page.html", "{{ nope }}");
    assert!(fails(&d.0, &["build"]).contains("nope"));
    d.write("yachiru.toml", "acent = \"#fff\"");
    assert!(fails(&d.0, &["build"]).contains("acent"));
    d.write("yachiru.toml", "accent = \"red}</style>\"");
    assert!(fails(&d.0, &["build"]).contains("hex"));
}

#[test]
fn duplicate_urls_are_an_error() {
    let d = Dir::new("dup");
    d.write("content/articles/a.md", "---\ntitle: A\ndate: 2020-01-01\n---\n");
    d.write("content/articles/2020-01-01-a.md", "---\ntitle: A\n---\n");
    assert!(fails(&d.0, &["check"]).contains("duplicate-url"));
}

#[test]
fn preview_serves_drafts_and_reloads() {
    let d = Dir::new("serve");
    d.write("content/articles/a.md", "---\ntitle: First\ndraft: true\ndate: 2020-01-01\n---\nx\n");
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut child = Command::new(env!("CARGO_BIN_EXE_yachiru"))
        .current_dir(&d.0)
        .args(["serve", "--port", &port.to_string()])
        .stderr(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let get = |path: &str| -> Option<String> {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
        write!(stream, "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").ok()?;
        let mut text = Vec::new();
        stream.read_to_end(&mut text).ok()?;
        Some(String::from_utf8_lossy(&text).into_owned())
    };
    let wait = |path: &str, needle: &str| {
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end {
            if get(path).is_some_and(|t| t.contains(needle)) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    };
    let first = wait("/articles/a", "First");
    let version = get("/__yachiru");
    d.write("content/articles/a.md", "---\ntitle: Second\ndraft: true\ndate: 2020-01-01\n---\nx\n");
    let second = wait("/articles/a.html", "Second");
    let reload = get("/__yachiru") != version;
    let missing = get("/nope").unwrap_or_default();
    let traversal = get("/../../etc/passwd").unwrap_or_default();
    let _ = child.kill();
    let _ = child.wait();
    assert!(first && second && reload);
    assert!(missing.starts_with("HTTP/1.1 404") && traversal.starts_with("HTTP/1.1 404"));
    assert!(!d.has("dist"), "preview must not write");
}
