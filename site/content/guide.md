---
title: Guide
description: Install Yachiru, write, change the look and publish.
---

## Install

On Linux:

```sh
mkdir -p ~/.local/bin
curl -fsSL "https://github.com/fromgodd/yachiru/releases/latest/download/yachiru-linux-$(uname -m | sed s/aarch64/arm64/).tar.gz" | tar -xzof - -C ~/.local/bin yachiru
```

On a Mac:

```sh
sudo mkdir -p /usr/local/bin
curl -fsSL https://github.com/fromgodd/yachiru/releases/latest/download/yachiru-macos.tar.gz | sudo tar -xzof - -C /usr/local/bin yachiru
```

On Windows, download [yachiru-windows-x86_64.zip](https://github.com/fromgodd/yachiru/releases/latest/download/yachiru-windows-x86_64.zip) and put `yachiru.exe` in a folder on your `PATH`. The program is not code-signed, so Windows may warn before the first run.

With [Rust](https://rustup.rs) 1.96 or newer, on any system:

```sh
cargo install --git https://github.com/fromgodd/yachiru
```

## Write

`yachiru init my-site` creates a folder with a config file and a few samples. Everything you write goes in `content/`.

| Folder | What it becomes |
|--------|-----------------|
| `content/articles/` | Articles: a title, a date and a page of their own |
| `content/notes/` | Notes: short posts shown whole on the home page, title optional |
| `content/` | Pages such as *About*, listed in the menu |
| `content/index.md` | The intro on the home page |

The quickest way to post is from the terminal:

```sh
yachiru note "Shipped it." --tag work
yachiru new "What I learned from shipping it" --draft
```

While `yachiru serve` runs, the browser reloads each time you save. Drafts appear in the preview and stay out of the real build.

### Front matter

Settings for one post sit at the top of its file. All of them are optional.

```yaml
---
title: "Quote it if it contains a colon: like this"
date: 2026-12-27
description: One sentence for search results and the feed.
tags: [rust, writing]
draft: true
---
```

| Key | What it does |
|-----|--------------|
| `title` | Falls back to the first `# Heading` |
| `date` | `2026-12-27`, or with a time: `2026-12-27T18:30:00+05:00`. A future date holds the post back until you build after it |
| `updated` | Shown next to the date and used in the feed |
| `slug` | The last part of the address, if the file name will not do |
| `image` | Picture for link previews |

A file named `2026-12-27-hello.md`, as in Jekyll, gets its date from the name.

### Markdown

Tables, footnotes, task lists, strikethrough and callouts all work. So do syntax highlighting and LaTeX maths, both turned into plain HTML while building. The [test page](articles/markdown.md) shows each of them.

Link to other posts by file: `[text](other-post.md)`. If the file or the `#heading` does not exist, the build stops and tells you where. Inline HTML is passed through as you wrote it.

## Change the look

Set `accent` in `yachiru.toml` to any hex colour and the theme follows. `style = "classic"` brings back the plain 2023 design.

For more, put CSS in `static/custom.css`; it loads after the theme. To change the HTML, copy a template and edit it:

```sh
yachiru eject            # lists the files
yachiru eject page.html  # copies one to templates/
```

Templates use [Tera](https://keats.github.io/tera/), which looks like Jinja. An ejected file stops receiving updates, so copy only what you change.

## Check

`yachiru check` looks for broken links, dates it cannot read, misspelled settings, images without alt text and leftovers such as "lorem ipsum". It writes nothing.

## Publish

Set `base_url` first, then run `yachiru build`. Upload `dist/` to any host that serves files. Links are relative, so the site also works in a subfolder or opened straight from disk.

For GitHub Pages, save this as `.github/workflows/pages.yml` and choose *GitHub Actions* under Settings → Pages:

```yaml
on:
  push:
    branches: [main]
permissions:
  contents: read
  pages: write
  id-token: write
jobs:
  deploy:
    runs-on: ubuntu-latest
    environment: github-pages
    steps:
      - uses: actions/checkout@v5
      - run: cargo install --git https://github.com/fromgodd/yachiru
      - run: yachiru build
      - uses: actions/upload-pages-artifact@v3
        with:
          path: dist
      - uses: actions/deploy-pages@v4
```

## Commands

| Command | What it does |
|---------|--------------|
| `yachiru init [folder]` | Start a site, or add the missing files to a folder you have |
| `yachiru new "Title"` | New article; `--note`, `--page`, `--draft`, `--tag` |
| `yachiru note "Text"` | New note; `-` reads standard input |
| `yachiru serve` | Preview with live reload; `--port`, `--open` |
| `yachiru build` | Write `dist/` |
| `yachiru check` | Find problems; `--json`, `--strict` |
| `yachiru list` | List pages; `--json`, `--drafts` |
| `yachiru remove name` | Move a page to `.yachiru/trash/` |
| `yachiru eject [file]` | Copy theme files for editing |
