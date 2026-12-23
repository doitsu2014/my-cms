//! Translation validator.
//!
//! Checks a pushed translation against its source post before `save_post_translation` writes
//! it. The translation is always Markdown; the source may still be HTML.
//! - Coverage: the translation keeps at least half of the source's blocks.
//! - Elements: raw HTML elements in the translation must also be in the source.
//! - Active content: no `on…` attribute and no `javascript:`, `vbscript:` or `data:` address,
//!   even if the source has one.
//! - Readability: text that cannot be read in linear time is refused: raw HTML with many
//!   unclosed tags, and Markdown past the limits of `markdown_limits`.
//!
//! Code blocks and inline code are never read as HTML, so an article about HTML passes. These
//! checks give an AI client an early answer; the sanitiser of `packages/editor-prose` is what
//! protects readers. See `docs/features/ai-translation.md`.

use std::collections::{BTreeSet, HashMap};

use pulldown_cmark::{Event, Options, Parser, Tag as MarkdownTag, TagEnd};

use super::markdown_limits::parse_refusal;
use super::raw_html::{scan_tags, Tag};
use crate::domain::{content_format::ContentFormat, error::AppError};

/// Checks `translated` (Markdown) against the source post's body.
pub fn validate_translation(
    source: &str,
    source_format: ContentFormat,
    translated: &str,
) -> Result<(), AppError> {
    let source = match source_format {
        ContentFormat::Html => Outline::of_html(source),
        ContentFormat::Markdown => Outline::of_markdown(source),
    }
    .map_err(|reason| refusal(format!("source content {reason}")))?;
    let translated = Outline::of_markdown(translated)
        .map_err(|reason| refusal(format!("translated content {reason}")))?;
    check_coverage(&source, &translated)?;
    check_elements(&source, &translated)?;
    check_active_content(&translated)
}

const UNREADABLE_HTML: &str = "has too many unclosed or overlapping HTML tags to be checked";

/// What the checks need to know about one body.
#[derive(Debug, Default)]
struct Outline {
    blocks: BlockCounter,
    raw_elements: BTreeSet<String>,
    event_handlers: BTreeSet<String>,
    has_active_address: bool,
}

impl Outline {
    /// The error says why the text cannot be read.
    fn of_html(html: &str) -> Result<Self, &'static str> {
        let mut outline = Self::default();
        outline.add_raw_html(html)?;
        Ok(outline)
    }

    fn of_markdown(markdown: &str) -> Result<Self, &'static str> {
        if let Some(reason) = parse_refusal(markdown) {
            return Err(reason);
        }
        let mut outline = Self::default();
        // A tag can be split over several events, so neighbouring raw HTML is joined first.
        let mut raw_html = String::new();
        for event in Parser::new_ext(markdown, markdown_options()) {
            if let Event::Html(html) | Event::InlineHtml(html) = &event {
                raw_html.push_str(html);
                continue;
            }
            outline.add_raw_html(&std::mem::take(&mut raw_html))?;
            outline.add_markdown_event(event);
        }
        outline.add_raw_html(&raw_html)?;
        Ok(outline)
    }

    fn add_markdown_event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(MarkdownTag::Paragraph) => self.blocks.open("p"),
            Event::Start(MarkdownTag::List(_)) => self.blocks.open("ul"),
            Event::Start(MarkdownTag::Item) => self.blocks.open("li"),
            Event::Start(MarkdownTag::Table(_)) => self.blocks.open("table"),
            Event::Start(MarkdownTag::TableCell) => self.blocks.open("td"),
            Event::End(TagEnd::List(_)) => self.blocks.close("ul"),
            Event::End(TagEnd::Item) => self.blocks.close("li"),
            Event::End(TagEnd::Table) => self.blocks.close("table"),
            Event::End(TagEnd::TableCell) => self.blocks.close("td"),
            Event::Start(
                MarkdownTag::Link { dest_url, .. } | MarkdownTag::Image { dest_url, .. },
            ) => {
                self.has_active_address |= is_active_address(&dest_url);
            }
            _ => {}
        }
    }

    /// Fails when the tags cannot all be read; see `scan_tags`.
    fn add_raw_html(&mut self, html: &str) -> Result<(), &'static str> {
        scan_tags(html, |tag| self.add_tag(tag)).ok_or(UNREADABLE_HTML)
    }

    fn add_tag(&mut self, tag: Tag) {
        if tag.is_end {
            self.blocks.close(&tag.name);
            return;
        }
        // An empty paragraph is spacing, which Markdown cannot express.
        if !(tag.name == "p" && tag.is_empty) {
            self.blocks.open(&tag.name);
        }
        self.add_attributes(&tag);
        self.raw_elements.insert(tag.name);
    }

    fn add_attributes(&mut self, tag: &Tag) {
        for (name, value) in &tag.attributes {
            if name.starts_with("on") {
                self.event_handlers.insert(name.clone());
            }
            self.has_active_address |=
                ADDRESS_ATTRIBUTES.contains(&name.as_str()) && is_active_address(value);
        }
    }
}

fn markdown_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
}

/// Counts the same blocks in both formats: paragraphs outside list items and table cells, plus
/// the list items and table cells themselves (`<li><p>a</p></li>` and `- a` are both one).
#[derive(Debug, Default)]
struct BlockCounter {
    count: usize,
    /// Open lists, tables, items and cells, outermost first.
    open: Vec<String>,
    /// How often each name is in `open`, and how many of them are items. Many unclosed tags
    /// make `open` long, so no tag may search all of it.
    open_names: HashMap<String, usize>,
    open_items: usize,
}

impl BlockCounter {
    fn open(&mut self, name: &str) {
        match name {
            "p" if self.open_items == 0 => self.count += 1,
            "ul" | "ol" | "table" => self.push(name),
            _ if is_item(name) => {
                // End tags of items are optional in HTML: a new item ends the one before.
                let parent = self.open.iter().rposition(|e| !is_item(e));
                self.truncate(parent.map_or(0, |at| at + 1));
                self.count += 1;
                self.push(name);
            }
            _ => {}
        }
    }

    fn close(&mut self, name: &str) {
        if self.open_names.get(name).is_none_or(|&count| count == 0) {
            return;
        }
        if let Some(at) = self.open.iter().rposition(|e| e == name) {
            self.truncate(at);
        }
    }

    fn push(&mut self, name: &str) {
        *self.open_names.entry(name.to_string()).or_default() += 1;
        self.open_items += usize::from(is_item(name));
        self.open.push(name.to_string());
    }

    fn truncate(&mut self, length: usize) {
        for name in self.open.drain(length..) {
            if let Some(count) = self.open_names.get_mut(&name) {
                *count -= 1;
            }
            self.open_items -= usize::from(is_item(&name));
        }
    }
}

fn is_item(name: &str) -> bool {
    matches!(name, "li" | "td" | "th")
}

const ADDRESS_ATTRIBUTES: &[&str] = &[
    "href",
    "src",
    "srcset",
    "xlink:href",
    "action",
    "formaction",
    "poster",
    "data",
    "background",
];

/// Browsers ignore letter case, control characters and blanks in a scheme.
fn is_active_address(address: &str) -> bool {
    let address: String = address
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect::<String>()
        .to_lowercase();
    ["javascript:", "vbscript:", "data:"]
        .iter()
        .any(|scheme| address.starts_with(scheme))
}

fn check_coverage(source: &Outline, translated: &Outline) -> Result<(), AppError> {
    let source_count = source.blocks.count;
    let translated_count = translated.blocks.count;
    if source_count == 0 {
        return Ok(());
    }
    let threshold = std::cmp::max(1, source_count / 2);
    if translated_count >= threshold {
        return Ok(());
    }
    Err(refusal(format!(
        "translated content has {translated_count} block(s) (paragraphs, list items and table \
         cells); source has {source_count}; minimum required is {threshold} (max(1, source / 2))"
    )))
}

fn check_elements(source: &Outline, translated: &Outline) -> Result<(), AppError> {
    let extra = join(translated.raw_elements.difference(&source.raw_elements));
    if extra.is_empty() {
        return Ok(());
    }
    Err(refusal(format!(
        "translated content uses HTML elements the source does not: {extra}"
    )))
}

fn check_active_content(translated: &Outline) -> Result<(), AppError> {
    if !translated.event_handlers.is_empty() {
        let names = join(translated.event_handlers.iter());
        return Err(refusal(format!(
            "translated content has event-handler attributes: {names}"
        )));
    }
    if translated.has_active_address {
        return Err(refusal(
            "translated content has a javascript:, vbscript: or data: address".to_string(),
        ));
    }
    Ok(())
}

fn join<'a>(names: impl Iterator<Item = &'a String>) -> String {
    names.map(String::as_str).collect::<Vec<_>>().join(", ")
}

fn refusal(reason: String) -> AppError {
    AppError::Validation("translation".to_string(), reason)
}

#[cfg(test)]
mod tests {
    use super::ContentFormat::{Html, Markdown};
    use super::*;

    fn refusal_text(source: &str, format: ContentFormat, translated: &str) -> String {
        match validate_translation(source, format, translated) {
            Err(AppError::Validation(field, message)) => {
                assert_eq!(field, "translation");
                message
            }
            other => panic!("expected a refusal of {translated:?}, got {other:?}"),
        }
    }

    #[test]
    fn refuses_large_unclosed_tags_instead_of_skipping_the_checks() {
        let unclosed = "<a ".repeat(200_000);
        // A handler behind the flood must not get through because the scan stopped early.
        let hidden = format!("<div {unclosed}<img onerror=x>");
        let message = refusal_text("<p>a</p>", Html, &hidden);
        assert!(
            message.contains("translated content has too many"),
            "{message}"
        );
        // In a paragraph the same characters are text, which the Markdown parser reads.
        let text = format!("text {unclosed}");
        assert!(validate_translation("<p>a</p>", Html, &text).is_ok());
        let message = refusal_text(&unclosed, Html, "a");
        assert!(message.contains("source content has too many"), "{message}");
    }

    #[test]
    fn many_unclosed_lists_and_stray_end_tags_are_counted_in_linear_time() {
        let html = "<ul>".repeat(100_000) + &"<p></span>".repeat(100_000);
        assert!(validate_translation(&html, Html, &"a\n\n".repeat(50_000)).is_ok());
    }

    #[test]
    fn refuses_markdown_that_takes_quadratic_time_to_parse() {
        let lines = "b\n".repeat(200_000);
        for (open, reason) in [("> ", "nests quotes and lists"), ("[a](b \"", "link title")] {
            let count = if open == "> " { 100_000 } else { 1 };
            let markdown = format!("{}a\n{lines}", open.repeat(count));
            let message = refusal_text("<p>a</p>", Html, &markdown);
            assert!(message.starts_with("translated content"), "{message}");
            assert!(message.contains(reason), "{message}");
            let message = refusal_text(&markdown, Markdown, "a");
            assert!(message.starts_with("source content"), "{message}");
        }
    }

    #[test]
    fn both_formats_count_the_same_blocks() {
        let cases = [
            ("<p>a</p><P class=\"x\">b</P>", "a\n\nb", 2),
            (
                "<h2>a</h2><pre><code>b</code></pre>",
                "## a\n\n```\nb\n```",
                0,
            ),
            (
                "<ul><li><p>a</p></li><li>b</li></ul><p>c</p>",
                "- a\n- b\n\nc",
                3,
            ),
            (
                "<ul><li><p>a</p><ul><li><p>b</p></li></ul></li></ul><p>c</p>",
                "- a\n  - b\n\nc",
                3,
            ),
            (
                "<ol><li>a<li>b</ol><p>c</p>",
                "1. a\n\n   more\n2. b\n\nc",
                3,
            ),
            (
                "<table><tr><th><p>a</p></th><th>b</th></tr><tr><td>c</td><td>d</td></tr></table>",
                "| a | b |\n|---|---|\n| c | d |",
                4,
            ),
            ("<blockquote><p>a</p></blockquote>", "> a", 1),
            ("<p>a</p><p></p><p> </p>", "a", 1),
            ("<ul data-type=\"taskList\"><li>a</li></ul>", "- [x] a", 1),
            ("<p>a</p>", "<p>a</p>", 1),
            ("", "", 0),
        ];
        for (html, markdown, expected) in cases {
            assert_eq!(
                Outline::of_html(html).unwrap().blocks.count,
                expected,
                "{html}"
            );
            assert_eq!(
                Outline::of_markdown(markdown).unwrap().blocks.count,
                expected,
                "{markdown}"
            );
        }
    }

    #[test]
    fn coverage_limit_is_half_the_source_and_at_least_one() {
        let six_html = "<p>1</p><p>2</p><p>3</p><p>4</p><p>5</p><p>6</p>";
        let six_markdown = "1\n\n2\n\n3\n\n- 4\n- 5\n- 6";
        for (source, format) in [(six_html, Html), (six_markdown, Markdown)] {
            assert!(validate_translation(source, format, "a\n\nb\n\nc").is_ok());
            let message = refusal_text(source, format, "a\n\nb");
            for part in [
                "translated content has 2",
                "source has 6",
                "minimum required is 3",
            ] {
                assert!(message.contains(part), "{message}");
            }
        }
        refusal_text("<p>only</p>", Html, "# only a heading");
        assert!(validate_translation("<h2>head</h2>", Html, "nur Text").is_ok());
        assert!(validate_translation("# head", Markdown, "").is_ok());
    }

    #[test]
    fn raw_elements_must_come_from_the_source() {
        let cases = [
            ("<p>a</p>", Html, "a <u>b</u>", "u"),
            ("a", Markdown, "a <kbd>b</kbd>", "kbd"),
            ("a", Markdown, "<script>x</script>\n\na", "script"),
            // Written with Markdown marks, so the source holds no raw <strong>.
            ("**a**", Markdown, "<strong>a</strong>\n\nb", "strong"),
            ("a", Markdown, "a\n\n<iframe src=\"x\"", "iframe"),
            (
                "a",
                Markdown,
                "a\n\n<div title=\"\n>\"><svg>\n</div>",
                "svg",
            ),
        ];
        for (source, format, translated, element) in cases {
            let message = refusal_text(source, format, translated);
            assert!(message.contains(element), "{message}");
        }
        for (source, format, translated) in [
            ("<p>a <u>b</u></p>", Html, "a <u>b</u>"),
            ("a <kbd>b</kbd>", Markdown, "a <KBD>b</KBD>"),
            ("<p>a</p>", Html, "**a**\n\n## b\n\n| c |\n|---|\n| d |"),
        ] {
            assert!(
                validate_translation(source, format, translated).is_ok(),
                "{translated}"
            );
        }
    }

    #[test]
    fn active_content_is_refused_even_when_the_source_has_it() {
        let source =
            r#"<p onclick="a">x</p><a href="javascript:x">y</a><img src="data:x" onerror="x">"#;
        let cases = [
            ("<p onclick=\"a\">x</p>", "onclick"),
            ("<p>a <img/ONERROR=x></p>", "onerror"),
            ("a <img\nsrc=\"x\"\nonerror=\"x\">", "onerror"),
            ("<p>a</p>\n<img src=x\n  onerror=x\n", "onerror"),
            ("[a](javascript:x)", "javascript:"),
            ("[a](<java&#115;cript:x>)", "javascript:"),
            ("[a](JavaScript&colon;x)", "javascript:"),
            ("![a](data:image/png;base64,x)", "data:"),
            ("[a][b]\n\n[b]: vbscript:x", "vbscript:"),
            ("<javascript:x>", "javascript:"),
            ("a <a href=\"java\tscript:x\">b</a>", "javascript:"),
            ("a <a href=\" &#x6A;avascript&#58;x\">b</a>", "javascript:"),
            ("a <a href=j&#97vascript:x>b</a>", "javascript:"),
            ("a <img src='DATA:text/html,x'>", "data:"),
        ];
        for (translated, reason) in cases {
            let message = refusal_text(source, Html, translated);
            assert!(message.contains(reason), "{translated}: {message}");
        }
    }

    #[test]
    fn code_and_plain_text_are_not_html() {
        for translated in [
            "a\n\n```html\n<script onload=\"x\">javascript:x</script>\n```",
            "a\n\n    <script>x</script>",
            "Nutze `<script>` und `onclick=` nie, auch nicht `[x](javascript:y)`.",
            "javascript: ist eine Adresse, onclick=x ein Attribut, 1 <2",
            "a \\<script>",
            "[data: 2024](https://example.com/?q=javascript:x \"data: x\")",
        ] {
            assert!(
                validate_translation("<p>a</p>", Html, translated).is_ok(),
                "{translated}"
            );
        }
    }
}
