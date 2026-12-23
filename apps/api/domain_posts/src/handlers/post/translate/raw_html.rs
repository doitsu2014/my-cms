//! A small scanner for the tags in raw HTML.
//!
//! It reports too much rather than too little. Every `<` followed by a letter starts a tag,
//! even inside a comment or an attribute value, so no quoting trick can hide an element. A tag
//! that is never closed is reported too, because a browser may still act on it.
//!
//! Tags that start inside other tags make the same text be read again and again. Text where
//! that goes too far is refused as a whole, never checked in part.

/// One start or end tag. Names are lower-cased; values have character references decoded.
#[derive(Debug, PartialEq)]
pub(super) struct Tag {
    pub name: String,
    pub is_end: bool,
    pub attributes: Vec<(String, String)>,
    /// True for a start tag that its own end tag follows, with only blanks between.
    pub is_empty: bool,
}

/// Gives each tag of `html` to `visit`, one at a time, so that many tags take no extra memory.
/// `None` when the tags overlap so much that reading all of them would take more than linear
/// time, as many unclosed tags do; what was visited until then is only a part.
pub(super) fn scan_tags(html: &str, mut visit: impl FnMut(Tag)) -> Option<()> {
    // Tags of ordinary HTML do not overlap, so together they are no longer than the text.
    let mut budget = html.len().saturating_mul(4).saturating_add(4096);
    for (at, _) in html.match_indices('<') {
        if let Some((tag, length)) = read_tag(&html[at + 1..]) {
            budget = budget.checked_sub(length)?;
            visit(tag);
        }
    }
    Some(())
}

/// `rest` starts right after `<`. Also returns how much of `rest` was read.
fn read_tag(rest: &str) -> Option<(Tag, usize)> {
    let available = rest.len();
    let is_end = rest.starts_with('/');
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let (name, mut rest) = split_before(rest, |c| c.is_ascii_whitespace() || "/>".contains(c));
    let name = name.to_ascii_lowercase();
    let mut attributes = vec![];
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if rest.is_empty() || rest.starts_with('>') {
            break;
        }
        let (attribute, after) = read_attribute(rest);
        attributes.push(attribute);
        rest = after;
    }
    let content = rest.strip_prefix('>').unwrap_or(rest).trim_start();
    let length = available - content.len();
    let is_empty = !is_end
        && content
            .strip_prefix("</")
            .and_then(|end| end.get(..name.len()))
            .is_some_and(|end| end.eq_ignore_ascii_case(&name));
    let tag = Tag {
        name,
        is_end,
        attributes,
        is_empty,
    };
    Some((tag, length))
}

/// Reads `name`, `name=value`, `name="value"` or `name='value'`; `text` is not empty.
fn read_attribute(text: &str) -> ((String, String), &str) {
    // A leading `=` belongs to the name, as in a browser; it also guarantees progress.
    let first = text.chars().next().map_or(0, char::len_utf8);
    let end = text[first..]
        .find(|c: char| c.is_ascii_whitespace() || "/>=".contains(c))
        .map_or(text.len(), |at| first + at);
    let (name, rest) = text.split_at(end);
    let name = name.to_ascii_lowercase();
    let Some(value) = rest.trim_ascii_start().strip_prefix('=') else {
        return ((name, String::new()), rest);
    };
    let value = value.trim_ascii_start();
    let (value, rest) = match value.chars().next() {
        Some(quote @ ('"' | '\'')) => {
            let (quoted, after) = split_before(&value[1..], |c| c == quote);
            (quoted, after.strip_prefix(quote).unwrap_or(after))
        }
        _ => split_before(value, |c| c.is_ascii_whitespace() || c == '>'),
    };
    ((name, decode_character_references(value)), rest)
}

fn split_before(text: &str, stop: impl Fn(char) -> bool) -> (&str, &str) {
    text.split_at(text.find(stop).unwrap_or(text.len()))
}

/// Decodes the references that can hide an address: numeric ones, with or without `;`, and
/// the named forms of `:`, tab and newline.
fn decode_character_references(value: &str) -> String {
    let mut decoded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        let (character, length) = read_reference(rest).unwrap_or(('&', 1));
        decoded.push(character);
        rest = &rest[length..];
    }
    decoded + rest
}

/// The character at the start of `text`, and the length of its reference.
fn read_reference(text: &str) -> Option<(char, usize)> {
    for (name, character) in [("&colon;", ':'), ("&Tab;", '\t'), ("&NewLine;", '\n')] {
        if text.starts_with(name) {
            return Some((character, name.len()));
        }
    }
    let number = text.strip_prefix("&#")?;
    let (digits, radix) = match number.strip_prefix(['x', 'X']) {
        Some(hex) => (hex, 16),
        None => (number, 10),
    };
    let (digits, after) = split_before(digits, |c| !c.is_digit(radix));
    let character = char::from_u32(u32::from_str_radix(digits, radix).ok()?)?;
    let semicolon = usize::from(after.starts_with(';'));
    Some((character, text.len() - after.len() + semicolon))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(html: &str) -> Option<Vec<Tag>> {
        let mut tags = vec![];
        scan_tags(html, |tag| tags.push(tag))?;
        Some(tags)
    }

    fn attributes(html: &str) -> Vec<(String, String)> {
        tags(html).unwrap().remove(0).attributes
    }

    #[test]
    fn reads_every_attribute_form() {
        let cases = [
            ("<img/onerror=x>", ("onerror", "x")),
            ("<a\nhref = 'b c'>", ("href", "b c")),
            ("<A HREF=\"b>c\">", ("href", "b>c")),
            ("<a =x>", ("=x", "")),
            ("<input disabled", ("disabled", "")),
            ("<a href=\"unclosed", ("href", "unclosed")),
            ("<a href=j&#97;v&#x61;&colon;&amp;>", ("href", "java:&amp;")),
            (
                "<a href=\"&#99999999999;&#;&\">",
                ("href", "&#99999999999;&#;&"),
            ),
        ];
        for (html, (name, value)) in cases {
            assert_eq!(
                attributes(html),
                [(name.to_string(), value.to_string())],
                "{html}"
            );
        }
        let glued = attributes(r#"<a href="x"onclick="y">"#);
        assert_eq!(glued[1], ("onclick".to_string(), "y".to_string()));
    }

    #[test]
    fn finds_tags_that_comments_and_quotes_try_to_hide() {
        let html = r#"<!-- <a title=" --><script>x</script><!-- " -->"#;
        let names: Vec<String> = tags(html).unwrap().into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["a", "script", "script"]);
        assert_eq!(tags("a < b, 1 <2, <> and <!doctype>"), Some(vec![]));
    }

    #[test]
    fn knows_empty_elements() {
        let empty: Vec<bool> = tags("<p> </P><p>é</p><p>")
            .unwrap()
            .into_iter()
            .map(|t| t.is_empty)
            .collect();
        assert_eq!(empty, [true, false, false, false, false]);
    }

    #[test]
    fn refuses_large_text_of_unclosed_tags() {
        // Each of these took quadratic time and memory: every tag read all that followed it.
        for unclosed in ["<a ", "<a x=", "<a x='", "<a\n"] {
            assert_eq!(tags(&unclosed.repeat(200_000)), None, "{unclosed:?}");
        }
        let blanks = "<a ".repeat(1_000) + ">" + &" ".repeat(1_000_000);
        assert_eq!(tags(&blanks), None);
    }

    #[test]
    fn reads_large_text_whose_tags_do_not_overlap() {
        let closed = "<a href=\"/x\">y</a>".repeat(50_000);
        assert_eq!(tags(&closed).map(|found| found.len()), Some(100_000));
        let one_long_tag = format!("<a {}", "b ".repeat(200_000));
        assert_eq!(tags(&one_long_tag).map(|found| found.len()), Some(1));
    }
}
