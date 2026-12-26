<p align="center"><img src="https://github.com/fromgodd/yachiru/assets/97128346/94df95e7-aa67-4363-9592-f4acd3b0915a" alt="Yachiru: the letters SSG, overlapping and on fire" width="55%"></p>

# Yachiru

A small static site generator for people who mostly write. Put Markdown in a folder, run one command, and get articles, short notes, an archive, tags and a feed as plain HTML with no JavaScript.

## Quick start

You need [Rust](https://rustup.rs) 1.96 or newer.

```sh
cargo install --git https://github.com/fromgodd/yachiru
yachiru init my-site
cd my-site
yachiru serve --open
```

Post something, then build the site into `dist/`:

```sh
yachiru note "Hello from the terminal."
yachiru new "My first article"
yachiru build
```

Without Rust, use Docker:

```sh
docker build -t yachiru https://github.com/fromgodd/yachiru.git
docker run --rm -u "$(id -u):$(id -g)" -v "$PWD:/site" yachiru build
```

## What you get

- **Articles and notes together.** Articles get a title and a page of their own. Notes are short posts shown whole on the home page.
- **Markdown with the usual extras.** Tables, footnotes, task lists, callouts, syntax highlighting and LaTeX maths, all turned into HTML while building.
- **A build that catches mistakes.** Broken links and headings, bad dates and duplicate addresses stop it, with the file and line.
- **A theme that follows one colour.** Light and dark, no web fonts, nothing loaded from elsewhere. `style = "classic"` brings back the 2023 look.
- **Support for AI agents.** New sites come with an `AGENTS.md`, and `yachiru check --json` tells an agent what to fix.

The [guide](site/content/guide.md) covers writing, theming and publishing. The project's own site is in [`site/`](site/).

## What it does not do

There are no plugins, image resizing, search or multi-language sites, and only one theme layout. For those, use [Hugo](https://gohugo.io), [Zola](https://www.getzola.org) or [Astro](https://astro.build).

## Working on Yachiru

```sh
cargo test
cargo run -- -C site serve
```

[AGENTS.md](AGENTS.md) describes how the code is laid out.

## License

[MIT](LICENSE)
