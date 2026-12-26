---
title: Markdown test
date: 2023-10-29
updated: 2026-12-27
description: Every kind of formatting Yachiru supports, on one page.
tags: [yachiru]
---

## The table that would not render

In 2023 the README said, in capitals, that tables won't convert to HTML. This is the table that was used to test it.

| Header 1 | Header 2 | Header 3 | Header 4 | Header 5 |
|----------|----------|----------|----------|----------|
| Data 1   | Data 2   | Data 3   | Data 4   | Data 5   |
| Data 6   | Data 7   | Data 8   | Data 9   | Data 10  |
| Data 11  | Data 12  | Data 13  | Data 14  | Data 15  |
| Data 16  | Data 17  | Data 18  | Data 19  | Data 20  |
| Data 21  | Data 22  | Data 23  | Data 24  | Data 25  |
| Data 26  | Data 27  | Data 28  | Data 29  | Data 30  |
| Data 31  | Data 32  | Data 33  | Data 34  | Data 35  |
| Data 36  | Data 37  | Data 38  | Data 39  | Data 40  |
| Data 41  | Data 42  | Data 43  | Data 44  | Data 45  |
| Data 46  | Data 47  | Data 48  | Data 49  | Data 50  |

## Text

*Emphasis*, **strong**, ~~struck out~~, `inline code` and a [link to another post](article3.md). Quotes and dashes are "curled" -- like this.[^1]

[^1]: A footnote, with a way back up.

> A quotation, for when someone else said it better.

- [x] Tables
- [x] Syntax highlighting
- [x] LaTeX
- [ ] World domination

## Callouts

> [!NOTE]
> Write `> [!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` or `[!CAUTION]` on the first line of a quotation.

> [!WARNING]
> This one asks for more attention.

## Code

```rust
/// Greets whoever is there.
fn greet(name: Option<&str>) -> String {
    let name = name.unwrap_or("stranger"); // nobody is left out
    format!("Hello, {name}! You are visitor {}", 42)
}
```

```toml
title = "Yachiru"
home_limit = 20
```

## Maths

The area under a bell curve, set by the browser itself with no script:

$$\int_{-\infty}^{\infty} e^{-x^2}\,dx = \sqrt{\pi}$$

It also works inside a sentence: $a^2 + b^2 = c^2$. A single price such as $5 is left alone.
