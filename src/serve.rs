//! Local preview. Pages are served from memory, so drafts never touch `dist/`.

use crate::site::{self, Asset, Site};
use crate::{config, content};
use anyhow::{Result, anyhow};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tiny_http::{Header, Request, Response, Server};

const VERSION_URL: &str = "/__yachiru";
const RELOAD: &str = "<script>(()=>{let v;setInterval(async()=>{try{const n=await(await fetch('/__yachiru')).text();\
if(v&&v!==n)location.reload();v=n}catch{}},600)})()</script>";

struct State {
    version: u64,
    site: Result<Site, String>,
}

/// Changes whenever a source file is added, removed or saved. Polling, because file events do
/// not cross Docker mounts and network drives.
fn fingerprint(root: &Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    let mut add = |path: &Path| {
        path.hash(&mut hasher);
        if let Ok(meta) = path.metadata() {
            (meta.len(), meta.modified().ok()).hash(&mut hasher);
        }
    };
    add(&root.join(config::FILE));
    for dir in ["content", "static", "templates"] {
        for (_, path) in content::walk(&root.join(dir)).unwrap_or_default() {
            add(&path);
        }
    }
    hasher.finish()
}

fn rebuild(root: &Path, drafts: bool) -> Result<Site, String> {
    let result = site::build(root, drafts).map_err(|e| format!("{e:#}"));
    match &result {
        Ok(site) => {
            for diag in &site.diags {
                eprintln!("{diag}");
            }
            eprintln!("built {} files", site.files.len());
        }
        Err(message) => eprintln!("error: {message}"),
    }
    result
}

pub fn serve(root: &Path, host: &str, port: u16, drafts: bool, open: bool) -> Result<()> {
    let server = Server::http((host, port))
        .map_err(|e| anyhow!("cannot listen on {host}:{port}: {e}\nTry another port: yachiru serve --port 4000"))?;
    let server = Arc::new(server);
    let version = fingerprint(root);
    let state = Arc::new(RwLock::new(State { version, site: rebuild(root, drafts) }));
    let shown = if host == "0.0.0.0" { "localhost" } else { host };
    let url = format!("http://{shown}:{port}/");
    println!("{url}  (Ctrl+C to stop)");
    if open {
        open_browser(&url);
    }

    for _ in 0..4 {
        let (server, state) = (server.clone(), state.clone());
        std::thread::spawn(move || {
            while let Ok(request) = server.recv() {
                // A browser that hangs up mid-response is not our problem.
                let _ = respond(request, &state);
            }
        });
    }
    let mut seen = version;
    loop {
        std::thread::sleep(Duration::from_millis(400));
        let version = fingerprint(root);
        if version != seen {
            seen = version;
            let site = rebuild(root, drafts);
            *state.write().unwrap() = State { version, site };
        }
    }
}

fn respond(request: Request, state: &RwLock<State>) -> std::io::Result<()> {
    let path = request.url().split(['?', '#']).next().unwrap_or("/").to_string();
    let (status, kind, body) = {
        let state = state.read().unwrap();
        if path == VERSION_URL {
            (200, "text/plain", state.version.to_string().into_bytes())
        } else {
            match &state.site {
                Ok(site) => lookup(site, &path),
                Err(message) => {
                    let page = format!(
                        "<!doctype html><meta charset=utf-8><title>Build failed</title>\
                         <body style=\"font:16px/1.5 ui-monospace,monospace;margin:3rem;white-space:pre-wrap\">\
                         <h1 style=\"font-size:1.2rem\">The site could not be built</h1>{}\
                         {RELOAD}</body>",
                        crate::markdown::escape(message)
                    );
                    (500, "text/html; charset=utf-8", page.into_bytes())
                }
            }
        }
    };
    let header = |name: &str, value: &str| Header::from_bytes(name, value).expect("static header");
    request.respond(
        Response::from_data(body)
            .with_status_code(status)
            .with_header(header("Content-Type", kind))
            .with_header(header("Cache-Control", "no-store")),
    )
}

/// The same lookups GitHub Pages and Cloudflare Pages do: `/a`, `/a.html`, `/a/index.html`.
fn lookup(site: &Site, path: &str) -> (u16, &'static str, Vec<u8>) {
    let name = crate::markdown::percent_decode(path.trim_matches('/'));
    let index = if name.is_empty() { "index.html".into() } else { format!("{name}/index.html") };
    let found = [name.clone(), format!("{name}.html"), index]
        .into_iter()
        .find_map(|n| site.files.get(&n).map(|a| (n, a)))
        .and_then(|(n, asset)| Some((n, asset.read().ok()?)));
    let (status, name, bytes) = match found {
        Some((name, bytes)) => (200, name, bytes),
        None => {
            let bytes = site.files.get("404.html").and_then(|a: &Asset| a.read().ok());
            (404, "404.html".to_string(), bytes.unwrap_or_default())
        }
    };
    let kind = mime(&name);
    if kind.starts_with("text/html") {
        let html = String::from_utf8_lossy(&bytes).replacen("</body>", &format!("{RELOAD}</body>"), 1);
        return (status, kind, html.into_bytes());
    }
    (status, kind, bytes)
}


fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "xml" => "application/xml; charset=utf-8",
        "txt" | "md" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

fn open_browser(url: &str) {
    let mut command = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(target_os = "windows") {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    if command.arg(url).spawn().is_err() {
        eprintln!("could not open a browser; visit {url}");
    }
}
