# Working on Yachiru

A static site generator in Rust: one binary, no runtime dependencies, no JavaScript in the output.

## Commands

- `cargo test` runs unit tests and `tests/cli.rs`, which drives the real binary.
- `cargo clippy --all-targets -- -D warnings` must pass. The code is not formatted with `cargo fmt`.
- `cargo run -- -C site check --strict` checks the project's own site, which is also the documentation.

## Layout

| File | Job |
|------|-----|
| `src/main.rs` | Command line |
| `src/site.rs` | `build()` makes the whole site in memory; `write()` puts it in `dist/` |
| `src/content.rs` | Front matter, dates, slugs |
| `src/markdown.rs` | Markdown to HTML, link resolution, highlighting, maths |
| `src/diag.rs` | Diagnostics shared by every command |
| `src/serve.rs` | Preview server |
| `src/scaffold.rs` | `init`, `new`, `note`, `remove`, `eject` |
| `theme/` | Templates, style sheets and the files `init` writes, compiled into the binary |

## Rules that are easy to break

- `serve` and `check` never write to disk. Only `build` calls `write()`.
- `write()` deletes only files listed in its own manifest.
- Links in rendered HTML start with `markdown::ROOT` until the final step replaces it, with `../` in pages and with the full address in the feed.
- A problem in one page is a `Diag`, not an `Err`, so the preview keeps working while someone types. `Err` is for a broken config or template.
- `rule` names in diagnostics are public. Do not rename them.
- Published addresses must not change between versions: `content/articles/a.md` is `/articles/a.html`.
- Changing a command, config key or front matter key also means changing `site/content/guide.md` and `theme/scaffold/AGENTS.md`.
