---
title: Hello
date: DATE
description: What a Yachiru article can hold.
tags: [meta]
---

Articles live in `content/articles/`. This one shows what you can use; delete it when you are ready.

## Links

Link to the Markdown file and Yachiru works out the address: [about this site](../about.md). If the file does not exist, the build tells you.

## Code, tables, maths

```rust
fn main() {
    println!("Hello!");
}
```

| Command | Result |
|---------|--------|
| `yachiru serve --open` | live preview |
| `yachiru note "..."` | a short post |
| `yachiru build` | the finished site in `dist/` |

Maths is written in LaTeX, $e^{i\pi} + 1 = 0$, and needs no script in the browser.

> [!TIP]
> Add `draft: true` to keep a post out of the build. The preview still shows it.
