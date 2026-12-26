mod config;
mod content;
mod diag;
mod markdown;
mod scaffold;
mod serve;
mod site;

use anyhow::Result;
use clap::{Parser, Subcommand};
use content::Kind;
use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

/// A small static site generator for people who mostly write.
#[derive(Parser)]
#[command(version, arg_required_else_help = true)]
struct Cli {
    /// Site folder (default: the current one, or the nearest parent with a yachiru.toml)
    #[arg(short = 'C', long, global = true, default_value = ".")]
    dir: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Start a new site, or add what is missing to an existing folder
    Init {
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Create an article (or a page, or a titled note) and print its path
    New {
        title: String,
        /// The default
        #[arg(long, conflicts_with_all = ["note", "page"])]
        article: bool,
        #[arg(long, conflicts_with = "page")]
        note: bool,
        #[arg(long)]
        page: bool,
        #[arg(long)]
        draft: bool,
        /// Repeat for several tags
        #[arg(short, long = "tag")]
        tags: Vec<String>,
    },
    /// Post a short note straight from the terminal ("-" reads standard input)
    Note {
        text: String,
        #[arg(short, long = "tag")]
        tags: Vec<String>,
    },
    /// Preview with live reload; drafts included
    #[command(alias = "dev")]
    Serve {
        #[arg(short, long, default_value_t = 3000)]
        port: u16,
        /// Use 0.0.0.0 to reach it from other devices
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Hide drafts and future posts, as a real build does
        #[arg(long)]
        no_drafts: bool,
        /// Open the browser
        #[arg(short, long)]
        open: bool,
    },
    /// Write the finished site to dist/
    #[command(alias = "make")]
    Build {
        /// Include drafts and future posts
        #[arg(long)]
        drafts: bool,
    },
    /// Look for broken links, bad front matter and leftovers without writing anything
    Check {
        /// Machine-readable output
        #[arg(long)]
        json: bool,
        /// Fail on warnings too
        #[arg(long)]
        strict: bool,
        /// Check drafts and future posts as well
        #[arg(long)]
        drafts: bool,
    },
    /// List what is on the site
    List {
        #[arg(long)]
        json: bool,
        #[arg(long)]
        drafts: bool,
    },
    /// Move a page to .yachiru/trash
    #[command(alias = "rm")]
    Remove {
        /// Slug, URL or file path
        name: String,
    },
    /// Copy theme files into the site so you can edit them (no names: list them)
    Eject { files: Vec<String> },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// `Ok(false)` means the command worked but found errors.
fn run(cli: Cli) -> Result<bool> {
    if let Command::Init { path } = &cli.command {
        scaffold::init(&cli.dir.join(path).components().collect::<PathBuf>())?;
        return Ok(true);
    }
    let root = config::find_root(&cli.dir)?;
    // Forward slashes everywhere, so output can be pasted into links and back into commands.
    let show = |path: PathBuf| path.strip_prefix(&root).unwrap_or(&path).display().to_string().replace(std::path::MAIN_SEPARATOR, "/");

    match cli.command {
        Command::Init { .. } => unreachable!("handled above"),
        Command::New { title, article: _, note, page, draft, tags } => {
            let kind = match (note, page) {
                (true, _) => Kind::Note,
                (_, true) => Kind::Page,
                _ => Kind::Article,
            };
            println!("{}", show(scaffold::new(&root, &title, kind, &tags, draft)?));
        }
        Command::Note { mut text, tags } => {
            if text == "-" {
                text.clear();
                std::io::stdin().read_to_string(&mut text)?;
            }
            println!("{}", show(scaffold::note(&root, &text, &tags)?));
        }
        Command::Serve { port, host, no_drafts, open } => serve::serve(&root, &host, port, !no_drafts, open)?,
        Command::Build { drafts } => {
            let start = Instant::now();
            let site = site::build(&root, drafts)?;
            for diag in &site.diags {
                eprintln!("{diag}");
            }
            let errors = site.diags.iter().filter(|d| d.is_error()).count();
            if errors > 0 {
                eprintln!("\n{} found, dist/ was not touched", plural(errors, "error"));
                return Ok(false);
            }
            let written = site::write(&root, &site)?;
            println!(
                "Built {} in {} ms ({} changed, {} removed) -> {}",
                plural(site.files.len(), "file"),
                start.elapsed().as_millis(),
                written.changed,
                written.removed,
                root.join(site::DIST).display()
            );
            if !site.held_back.is_empty() {
                println!("Held back (draft or future date): {}", site.held_back.join(", "));
            }
            if !site.files.contains_key("feed.xml") {
                println!("No feed or sitemap: set base_url in yachiru.toml to get them");
            }
        }
        Command::Check { json, strict, drafts } => {
            let site = site::build(&root, drafts)?;
            let errors = site.diags.iter().filter(|d| d.is_error()).count();
            let warnings = site.diags.len() - errors;
            let ok = errors == 0 && (warnings == 0 || !strict);
            if json {
                let report = serde_json::json!({
                    "ok": ok, "errors": errors, "warnings": warnings,
                    "held_back": site.held_back, "diagnostics": site.diags,
                });
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                for diag in &site.diags {
                    println!("{diag}");
                }
                println!("{}, {}", plural(errors, "error"), plural(warnings, "warning"));
            }
            return Ok(ok);
        }
        Command::List { json, drafts } => {
            let site = site::build(&root, drafts)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&site.posts)?);
            } else {
                for post in &site.posts {
                    let draft = if post.draft { " [draft]" } else { "" };
                    println!("{:10}  {}  {}{draft}", post.date, post.file, post.title);
                }
            }
        }
        Command::Remove { name } => {
            let (file, trash) = scaffold::remove(&root, &name)?;
            println!("{file} -> {}", show(trash));
        }
        Command::Eject { files } => {
            for file in scaffold::eject(&root, &files)? {
                println!("{file}");
            }
        }
    }
    Ok(true)
}
