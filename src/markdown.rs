//! Markdown to HTML: links, headings, highlighting and maths, all at build time.

use crate::content::Source;
use crate::diag::Diag;
use comrak::nodes::{NodeHtmlBlock, NodeValue};
use comrak::{Anchorizer, Arena, Node, Options, format_html, parse_document};
use math_core::{LatexToMathML, MathCoreConfig, MathDisplay};
use serde::Serialize;
use std::sync::LazyLock;
use syntect::html::{ClassStyle, ClassedHTMLGenerator};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

/// Stands in for the path to the site root until we know where the HTML will be shown
/// (`../` inside a page, an absolute URL inside the feed).
pub const ROOT: &str = "yachiru-root-7f3a/";

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
static MATH: LazyLock<LatexToMathML> =
    LazyLock::new(|| LatexToMathML::new(MathCoreConfig::default(), vec![]).expect("no custom macros"));

#[derive(Debug, Clone, Serialize)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    pub id: String,
}

/// A link to a heading on another page; checked once every page is rendered.
#[derive(Debug, Clone)]
pub struct AnchorRef {
    pub url: String,
    pub anchor: String,
    pub line: usize,
}

#[derive(Debug, Default)]
pub struct Rendered {
    pub html: String,
    pub headings: Vec<Heading>,
    pub anchor_refs: Vec<AnchorRef>,
    /// First paragraph as plain text.
    pub summary: String,
    pub words: usize,
    pub first_heading: Option<String>,
    pub diags: Vec<Diag>,
}

/// Where a link points once resolved.
pub enum Target {
    /// Output path of a page or file.
    Found(String),
    Missing { hint: Option<String> },
}

pub trait Resolver: Sync {
    /// `path` is relative to the site root, already normalised.
    fn resolve(&self, path: &str) -> Target;
}

fn options() -> Options<'static> {
    let mut o = Options::default();
    o.extension.table = true;
    o.extension.strikethrough = true;
    o.extension.autolink = true;
    o.extension.tasklist = true;
    o.extension.footnotes = true;
    o.extension.alerts = true;
    o.extension.description_lists = true;
    o.extension.math_dollars = true;
    o.parse.smart = true;
    // The author owns the content, so inline HTML is allowed, as in Jekyll and Hugo's `unsafe`.
    o.render.r#unsafe = true;
    o.render.figure_with_caption = true;
    o
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn highlight(info: &str, code: &str) -> String {
    let lang = info.split([' ', ',', '{']).next().unwrap_or("");
    let label = if lang.is_empty() { String::new() } else { format!(" data-lang=\"{}\"", escape(lang)) };
    let body = SYNTAXES
        .find_syntax_by_token(lang)
        .filter(|_| !lang.is_empty())
        .and_then(|syntax| {
            let style = ClassStyle::SpacedPrefixed { prefix: "hl-" };
            let mut generator = ClassedHTMLGenerator::new_with_class_style(syntax, &SYNTAXES, style);
            for line in LinesWithEndings::from(code) {
                generator.parse_html_for_line_which_includes_newline(line).ok()?;
            }
            Some(generator.finalize())
        })
        .unwrap_or_else(|| escape(code));
    // Focusable so keyboard users can scroll long lines.
    format!("<pre tabindex=\"0\"{label}><code>{body}</code></pre>\n")
}

/// Text a reader would see, ignoring markup.
fn plain_text(node: Node<'_>) -> String {
    text_of(node, true)
}

fn text_of(node: Node<'_>, with_code: bool) -> String {
    let mut out = String::new();
    for child in node.descendants() {
        match &child.data.borrow().value {
            NodeValue::Text(t) => out.push_str(t),
            NodeValue::Code(c) if with_code => out.push_str(&c.literal),
            NodeValue::Math(m) => out.push_str(&m.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => out.push(' '),
            _ => {}
        }
    }
    out
}

/// Words, counting two CJK characters as one so reading time stays sensible.
fn count_words(text: &str) -> usize {
    let cjk = text.chars().filter(|c| matches!(*c as u32, 0x3040..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7af)).count();
    text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count() + cjk / 2
}

/// Join `path` onto the directory of `from` and squash `.` and `..`. `None` if it leaves the site.
fn normalise(from: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    if !path.starts_with('/') {
        parts.extend(from.split('/'));
        parts.pop();
    }
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while i < bytes.len() {
        let hex = text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

pub fn is_external(url: &str) -> bool {
    url.starts_with("//")
        || url.split_once(':').is_some_and(|(scheme, _)| {
            !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        })
}

/// Rewrite an internal link to `ROOT + output path`. Returns `None` for links left as written.
pub fn resolve_link(
    source: &Source,
    url: &str,
    line: usize,
    resolver: &dyn Resolver,
    out: &mut Rendered,
) -> Option<String> {
    if url.is_empty() || is_external(url) {
        return None;
    }
    let (rest, anchor) = url.split_once('#').map_or((url, None), |(r, a)| (r, Some(a)));
    let anchor = anchor.filter(|a| !a.is_empty());
    let (path, query) = rest.split_once('?').map_or((rest, None), |(p, q)| (p, Some(q)));

    let target = if path.is_empty() {
        source.url.clone()
    } else {
        let found = match normalise(&source.rel, &percent_decode(path)) {
            Some(p) => resolver.resolve(&p),
            None => Target::Missing { hint: Some("the path climbs out of the site".into()) },
        };
        match found {
            Target::Found(t) => t,
            Target::Missing { hint } => {
                let mut diag = Diag::error("broken-link", &source.file, line, format!("`{url}` does not exist"));
                diag.hint = hint;
                out.diags.push(diag);
                return None;
            }
        }
    };
    if let Some(anchor) = anchor {
        out.anchor_refs.push(AnchorRef { url: target.clone(), anchor: percent_decode(anchor), line });
    }
    if path.is_empty() {
        return None;
    }
    let mut link = format!("{ROOT}{}", target.replace('%', "%25").replace(' ', "%20"));
    if let Some(query) = query {
        link.push_str(&format!("?{query}"));
    }
    if let Some(anchor) = anchor {
        link.push_str(&format!("#{anchor}"));
    }
    Some(link)
}

/// Things that get left behind when text is generated or drafted in a hurry.
const LEFTOVERS: [&str; 8] = [
    "lorem ipsum",
    "as an ai language model",
    "as a large language model",
    "[insert ",
    "[your name",
    "[your company",
    "todo:",
    "tktk",
];

/// Whether `text` contains `phrase` for real, not in quotation marks because it is discussed.
fn left_over(text: &str, phrase: &str) -> bool {
    text.match_indices(phrase).any(|(at, _)| !text[..at].ends_with(['"', '\'', '“', '‘', '«']))
}

pub fn render(source: &Source, resolver: &dyn Resolver) -> Rendered {
    let arena = Arena::new();
    let options = options();
    let root = parse_document(&arena, &source.body, &options);
    let mut out = Rendered::default();
    let mut anchors = Anchorizer::new();
    let line_of = |node: Node<'_>| node.data.borrow().sourcepos.start.line + source.line_offset;

    // The theme prints the title, so drop a leading `# Title` that repeats it.
    if let Some(first) = root.first_child() {
        let is_h1 = matches!(&first.data.borrow().value, NodeValue::Heading(h) if h.level == 1);
        if is_h1 {
            let text = plain_text(first);
            if source.title.as_deref().is_none_or(|t| t.trim() == text.trim()) {
                first.detach();
                out.first_heading = Some(text);
            }
        }
    }

    out.summary = root
        .children()
        .find(|n| matches!(n.data.borrow().value, NodeValue::Paragraph) && !plain_text(n).trim().is_empty())
        .map(|n| shorten(&plain_text(n), 200))
        .unwrap_or_default();

    let nodes: Vec<Node<'_>> = root.descendants().collect();
    for node in nodes {
        let line = line_of(node);
        let text = match &node.data.borrow().value {
            NodeValue::Heading(_) | NodeValue::Paragraph | NodeValue::Image(_) | NodeValue::TableCell => plain_text(node),
            _ => String::new(),
        };
        let prose = match &node.data.borrow().value {
            NodeValue::Paragraph | NodeValue::TableCell => text_of(node, false),
            _ => String::new(),
        };
        let mut append = None;
        let mut data = node.data.borrow_mut();
        match &mut data.value {
            NodeValue::Heading(h) => {
                let id = anchors.anchorize(&text);
                append = Some(format!(
                    " <a class=\"anchor\" id=\"{0}\" href=\"#{0}\" aria-label=\"Link to this section\">#</a>",
                    escape(&id)
                ));
                out.words += count_words(&text);
                out.headings.push(Heading { level: h.level, text, id });
            }
            NodeValue::Paragraph | NodeValue::TableCell => {
                out.words += count_words(&text);
                let lower = prose.to_lowercase();
                if let Some(found) = LEFTOVERS.iter().find(|l| left_over(&lower, l)) {
                    out.diags.push(
                        Diag::warning("leftover-text", &source.file, line, format!("contains \"{}\"", found.trim()))
                            .hint("replace the placeholder before publishing"),
                    );
                }
            }
            NodeValue::Link(link) => {
                if let Some(url) = resolve_link(source, &link.url, line, resolver, &mut out) {
                    link.url = url;
                }
            }
            NodeValue::Image(link) => {
                if text.trim().is_empty() {
                    out.diags.push(
                        Diag::warning("missing-alt", &source.file, line, format!("image `{}` has no alt text", link.url))
                            .hint("describe the image: ![a red bicycle](bike.jpg)"),
                    );
                }
                if let Some(url) = resolve_link(source, &link.url, line, resolver, &mut out) {
                    link.url = url;
                }
            }
            NodeValue::CodeBlock(block) => {
                let mut html = NodeHtmlBlock::default();
                html.literal = highlight(&block.info, &block.literal);
                data.value = NodeValue::HtmlBlock(html);
            }
            NodeValue::Math(math) => {
                let display = if math.display_math { MathDisplay::Block } else { MathDisplay::Inline };
                let html = match MATH.convert_with_local_state(&math.literal, display) {
                    Ok(result) => result.mathml,
                    Err(error) => {
                        out.diags.push(
                            Diag::error("bad-math", &source.file, line, format!("cannot read `{}`: {error}", math.literal.trim()))
                                .hint("for a literal dollar sign write \\$"),
                        );
                        format!("<code>{}</code>", escape(&math.literal))
                    }
                };
                data.value = NodeValue::HtmlInline(html);
            }
            _ => {}
        }
        drop(data);
        if let Some(html) = append {
            let child = arena.alloc(NodeValue::HtmlInline(html).into());
            node.append(child);
        }
    }

    format_html(root, &options, &mut out.html).expect("writing to a String cannot fail");
    // Wide tables scroll on their own instead of stretching the page.
    out.html = out
        .html
        .replace("<table>", "<div class=\"table\" tabindex=\"0\"><table>")
        .replace("</table>", "</table></div>");
    out
}

pub fn shorten(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= max {
        return text;
    }
    let cut: String = text.chars().take(max).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
    format!("{}…", cut.trim_end_matches([',', '.', ';', ':', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;
    impl Resolver for Fake {
        fn resolve(&self, path: &str) -> Target {
            match path {
                "articles/b.md" => Target::Found("articles/b.html".into()),
                "static/a b.png" => Target::Found("static/a b.png".into()),
                _ => Target::Missing { hint: None },
            }
        }
    }

    fn run(body: &str) -> Rendered {
        let source = crate::content::parse("articles/a.md", body, &mut vec![]);
        render(&source, &Fake)
    }

    #[test]
    fn tables_render() {
        let r = run("| a | b |\n|---|---|\n| 1 | 2 |\n");
        assert!(r.html.contains("<div class=\"table\" tabindex=\"0\"><table>"), "{}", r.html);
        assert!(r.html.contains("<td>1</td>"));
    }

    #[test]
    fn code_is_highlighted_and_escaped() {
        let r = run("```rust\nfn a() -> Vec<u8> {}\n```\n\n```nope\n<b>\n```\n");
        assert!(r.html.contains("hl-rust") && r.html.contains("data-lang=\"rust\""), "{}", r.html);
        assert!(r.html.contains("&lt;b&gt;") && !r.html.contains("<b>"));
    }

    #[test]
    fn md_links_in_code_stay_untouched() {
        // The 2023 version replaced ".md)" everywhere, code samples included.
        let r = run("[b](b.md) and `[b](b.md)`\n");
        assert!(r.html.contains(&format!("href=\"{ROOT}articles/b.html\"")), "{}", r.html);
        assert!(r.html.contains("<code>[b](b.md)</code>"));
    }

    #[test]
    fn broken_links_report_the_right_line() {
        let r = run("---\ntitle: T\n---\n\nok\n\n[x](nope.md)\n");
        assert_eq!((r.diags[0].rule, r.diags[0].line), ("broken-link", Some(7)));
    }

    #[test]
    fn external_links_and_spaces() {
        let r = run("[a](https://x.dev) [m](mailto:a@b.c) ![pic](/static/a%20b.png)\n");
        assert!(r.diags.is_empty(), "{:?}", r.diags);
        assert!(r.html.contains("static/a%20b.png"));
    }

    #[test]
    fn math_becomes_mathml() {
        let r = run("Inline $x^2$ and\n\n$$\\frac{a}{b}$$\n");
        assert!(r.html.contains("<msup>") && r.html.contains("<mfrac>"), "{}", r.html);
        let bad = run("$\\frac{a$\n");
        assert_eq!(bad.diags[0].rule, "bad-math");
        assert!(run("It costs $5 and then $10.\n").html.contains("$5 and then $10"));
    }

    #[test]
    fn leftovers_are_found_unless_quoted() {
        assert_eq!(run("Lorem ipsum dolor\n").diags[0].rule, "leftover-text");
        assert!(run("Avoid \"lorem ipsum\" and `TODO: x`.\n").diags.is_empty());
    }

    #[test]
    fn repeated_title_is_dropped_once() {
        let r = run("---\ntitle: Hello\n---\n# Hello\n\n# Other\n");
        assert!(!r.html.contains("Hello") && r.html.contains("Other"));
    }

    #[test]
    fn headings_get_unique_ids() {
        let ids: Vec<_> = run("## A\n\n## A\n").headings.into_iter().map(|h| h.id).collect();
        assert_eq!(ids, ["a", "a-1"]);
    }

    #[test]
    fn paths_cannot_leave_the_site() {
        assert_eq!(normalise("articles/a.md", "../x.png").as_deref(), Some("x.png"));
        assert_eq!(normalise("articles/a.md", "../../x"), None);
    }
}
