---
title: Yachiru is back
date: 2026-12-27
description: The 2023 project gets the features on its to-do list, a command line and a new look.
tags: [yachiru]
---

The last commit was in December 2023. The to-do list in the README has been waiting since then, and version 0.2 finishes it.

- **Tables** render. The [table that proved they didn't](markdown.md#the-table-that-would-not-render) is still here.
- **LaTeX** becomes MathML while building, so browsers draw it without a script.
- **Syntax highlighting** also happens while building.
- **The command line** can start a site, add and remove posts, preview, check and build.
- **The design** is new, and the original style sheet is still there as `style = "classic"`.
- **Documentation** exists: see the [guide](../guide.md).

## Changes to know about

`cargo run` inside the repository no longer builds a site. Install the `yachiru` command and run it in a folder of your own. Addresses such as `/articles/article1.html` stay as they were.

A broken link now stops the build. The old home page linked to a post that was never written, and nothing noticed for three years.
