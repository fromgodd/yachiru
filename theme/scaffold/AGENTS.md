# Working on this site

This is a static site built by [Yachiru](https://github.com/fromgodd/yachiru). Content is Markdown in `content/`; there is no JavaScript build step and no `package.json`.

## Commands

- `yachiru check --json` lists problems with file, line and a suggested fix. Run it after every edit and fix all errors. Exit code 1 means errors remain.
- `yachiru new "Title" --tag x` creates an article and prints its path. `--note`, `--page` and `--draft` also work.
- `yachiru note "text"` creates a short untitled post.
- `yachiru list --json --drafts` shows every page with its URL, date, tags and word count. Use it to find posts to link to.
- `yachiru build` writes `dist/`. `yachiru serve` runs until stopped, so start it in the background.

## Where things go

| Path | What it is |
|------|------------|
| `yachiru.toml` | Title, address, accent colour, menu |
| `content/index.md` | Intro above the posts on the home page |
| `content/*.md` | Pages |
| `content/articles/*.md` | Articles |
| `content/notes/*.md` | Short posts, title optional |
| `static/` | Files published at `/static/`. `static/custom.css` is loaded after the theme |
| `templates/` | Tera templates that replace the built-in ones. Get a copy with `yachiru eject page.html` |
| `dist/` | Generated. Never edit it |

## Front matter

```
---
title: "Quoted if it contains a colon"
date: 2026-01-31
description: One sentence for search results and the feed.
tags: [one, two]
draft: true
---
```

Also available: `updated`, `slug`, `image`. Other keys are ignored with a warning.

## Rules

- The title is printed by the theme. Start the body with text or a `##` heading, not with `# Title`.
- Link to Markdown files, not to `.html`: `[text](other-post.md)`, `[text](/about.md#section)`. Broken links fail the build.
- Give every image alt text. Images can sit next to the Markdown file.
- Write a literal dollar sign as `\$` when a line has two of them; `$...$` is maths.
- Do not change the URL of a published post. If a file must be renamed, keep the old address with `slug:`.
- Do not invent facts, quotes, numbers or personal experiences for the author. Ask, or leave the post as `draft: true`.
- For looks, change `accent` in `yachiru.toml` or add `static/custom.css` first. Eject a template only when the HTML itself has to change.
