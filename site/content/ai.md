---
title: Yachiru with AI
description: What an AI agent gets from Yachiru, and what it should leave to you.
---

An agent can write you a website from nothing in a minute. The trouble starts at the fiftieth post, when the layout lives in forty generated files and each change breaks a different one.

Yachiru keeps the parts separate. The agent writes Markdown. The generator does the menus, feed, tags, dates and links the same way each time.

## What is there for agents

`yachiru init` writes an `AGENTS.md` that explains the folders, the commands and the rules, plus a `CLAUDE.md` that points to it. Most coding agents read one or the other on their own.

`yachiru check --json` gives the agent something to work against:

```json
{
  "ok": false,
  "errors": 1,
  "diagnostics": [
    {
      "severity": "error",
      "rule": "broken-link",
      "file": "content/articles/launch.md",
      "line": 12,
      "message": "`pricng.md` does not exist",
      "hint": "did you mean `/articles/pricing.md`?"
    }
  ]
}
```

It edits, checks and fixes until the exit code is 0. The same check warns about placeholder text left behind, such as "[insert name]".

## Try asking

- *Turn the notes I tagged `rust` this month into one article. Leave it as a draft.*
- *Find posts that mention the same subject and link them to each other.*
- *Write a description for every article that has none.*

## llms.txt

Set `llms_txt = true` to publish an `llms.txt` and a Markdown copy of each page. It is off by default because few AI services seem to read it: Ahrefs looked at 137,000 sites and found that [97% of these files had no visits](https://ahrefs.com/blog/llmstxt-study/) in May 2026. The Markdown copies are handy for pasting a page into a chat.

## What to keep for yourself

Generated text is cheap, and readers know it. Let the agent handle links, tags, descriptions and spelling. Write the part only you could have written.
