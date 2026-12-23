//! Refuses the Markdown that `pulldown-cmark` cannot parse in linear time and memory.
//!
//! Version 0.13 takes quadratic time on two constructs, minutes for a text of 2 MB:
//! - Deeply nested quotes and lists: each following line walks all open containers.
//! - A link title that runs over many lines: each line walks the inline text before it.
//!
//!
//! It also fills short table rows with empty cells, up to 262,144 in each table, so many wide
//! tables take gigabytes of memory.
//!
//! All three are looked for before parsing, in time linear in the text. The checks know nothing
//! of code blocks, so they err towards refusing. The limits are far above what an article uses.

/// Quote and list markers at the start of one line, plus half the columns of its indentation.
/// A line cannot be nested deeper than that.
const MAX_NESTING: usize = 100;
const MAX_TITLE_LINES: usize = 20;
/// Columns times rows of all tables together.
const MAX_TABLE_CELLS: usize = 500_000;
/// The parser stops filling one table here.
const MAX_CELLS_PER_TABLE: usize = 1 << 18;

/// The reason, worded to follow "… content", when `markdown` must not be parsed.
pub(super) fn parse_refusal(markdown: &str) -> Option<&'static str> {
    if lines(markdown).any(is_nested_too_deeply) {
        return Some("nests quotes and lists too deeply (or indents a line too far)");
    }
    if has_too_many_table_cells(markdown) {
        return Some("has too many or too large tables");
    }
    if has_long_link_title(markdown.as_bytes()) {
        return Some("has a link title that is not closed or runs over too many lines");
    }
    None
}

/// The lines of `markdown`, ended by `\n`, `\r\n` or `\r`.
fn lines(markdown: &str) -> impl DoubleEndedIterator<Item = &str> {
    markdown
        .split('\n')
        .flat_map(|line| line.strip_suffix('\r').unwrap_or(line).split('\r'))
}

/// An upper bound: every line that could separate a table head from its body counts as one, and
/// the table as going on to the next empty line.
fn has_too_many_table_cells(markdown: &str) -> bool {
    let (mut rows, mut cells) = (1_usize, 0);
    for line in lines(markdown).rev() {
        if line.bytes().all(|b| matches!(b, b' ' | b'\t')) {
            rows = 1;
            continue;
        }
        let separator = line.trim_start_matches([' ', '\t', '\x0b', '\x0c', '>']);
        if separator.contains('-') && separator.bytes().all(|b| b"|-: \t".contains(&b)) {
            // Never fewer than the parser counts, which drops an outer pipe.
            let pipes = separator.bytes().filter(|&b| b == b'|').count();
            let columns = pipes + usize::from(!separator.starts_with('|'));
            // A table of one column has no cells to fill.
            if columns > 1 {
                cells += columns.saturating_mul(rows).min(MAX_CELLS_PER_TABLE);
                if cells > MAX_TABLE_CELLS {
                    return true;
                }
            }
        }
        rows += 1;
    }
    false
}

/// Space and the other blanks that do not end a line.
fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | 0x0b | 0x0c)
}

fn is_nested_too_deeply(line: &str) -> bool {
    let bytes = line.as_bytes();
    // A blank line opens no container.
    if bytes.iter().all(|&b| is_blank(b)) {
        return false;
    }
    let (mut at, mut markers, mut columns) = (0, 0, 0);
    let mut may_be_rule = true;
    while let Some(&byte) = bytes.get(at) {
        let length = match byte {
            _ if is_blank(byte) => {
                columns += if byte == b'\t' { 4 } else { 1 };
                1
            }
            b'>' => {
                markers += 1;
                // One space after `>` belongs to the quote marker.
                1 + usize::from(bytes.get(at + 1) == Some(&b' '))
            }
            b'-' | b'*' if may_be_rule => {
                // `- - - -` is a horizontal rule, not four lists. Looked at once per line.
                may_be_rule = false;
                if is_horizontal_rule(&bytes[at..]) {
                    break;
                }
                continue;
            }
            _ => match marker_length(&bytes[at..]) {
                Some(length) => {
                    markers += 1;
                    length
                }
                None => break,
            },
        };
        at += length;
        if markers + columns / 2 > MAX_NESTING {
            return true;
        }
    }
    false
}

fn is_horizontal_rule(rest: &[u8]) -> bool {
    let mark = rest[0];
    // The parser allows only spaces and tabs here, not the other blanks.
    rest.iter().all(|&b| b == mark || matches!(b, b' ' | b'\t'))
        && rest.iter().filter(|&&b| b == mark).count() >= 3
}

/// The length of the list marker or footnote label at the start of `rest`.
fn marker_length(rest: &[u8]) -> Option<usize> {
    let ends_at = |at: usize| rest.get(at).is_none_or(|&b| is_blank(b));
    match rest {
        [b'-' | b'+' | b'*', ..] => ends_at(1).then_some(1),
        [b'[', b'^', label @ ..] => {
            // A label has no unescaped `[` or `]`.
            let mut at = 0;
            while !matches!(label.get(at)?, b'[' | b']') {
                at += if label[at] == b'\\' { 2 } else { 1 };
            }
            (label[at..].starts_with(b"]:")).then_some(at + 4)
        }
        _ => {
            let digits = rest
                .iter()
                .take(10)
                .take_while(|b| b.is_ascii_digit())
                .count();
            let is_marker = (1..=9).contains(&digits)
                && matches!(rest.get(digits), Some(b'.' | b')'))
                && ends_at(digits + 1);
            is_marker.then_some(digits + 1)
        }
    }
}

/// Looks at every `](`, whether or not it turns out to be a link.
fn has_long_link_title(text: &[u8]) -> bool {
    text.windows(2)
        .enumerate()
        .filter(|(_, pair)| pair == b"](")
        .any(|(at, _)| {
            address_starts(text, at + 2).into_iter().any(|start| {
                // The title follows the address, which may be absent.
                let after = address_end(text, start).map(|end| skip_separator(text, end));
                is_long_title(text, start) || after.is_some_and(|at| is_long_title(text, at))
            })
        })
}

/// Where the address after `](` may start. On a new line, the parser takes `>` as a quote marker
/// or as part of the address, depending on the open quotes, so both readings are kept.
fn address_starts(text: &[u8], at: usize) -> Vec<usize> {
    let mut at = skip_blanks(text, at);
    let Some(length) = line_break_length(text, at) else {
        return vec![at];
    };
    at = skip_blanks(text, at + length);
    let mut starts = vec![at];
    // More markers than this are refused as too deeply nested.
    while text.get(at) == Some(&b'>') && starts.len() <= 2 * MAX_NESTING {
        while text.get(at) == Some(&b'>') {
            at += 1;
        }
        starts.push(at);
        at = skip_blanks(text, at);
        starts.push(at);
    }
    starts
}

fn skip_blanks(text: &[u8], mut at: usize) -> usize {
    while text.get(at).is_some_and(|&b| is_blank(b)) {
        at += 1;
    }
    at
}

fn line_break_length(text: &[u8], at: usize) -> Option<usize> {
    match text.get(at..) {
        Some([b'\r', b'\n', ..]) => Some(2),
        Some([b'\r' | b'\n', ..]) => Some(1),
        _ => None,
    }
}

/// Skips blanks and at most one line break with the quote markers and indentation after it.
fn skip_separator(text: &[u8], at: usize) -> usize {
    let mut at = skip_blanks(text, at);
    let Some(length) = line_break_length(text, at) else {
        return at;
    };
    at += length;
    while text.get(at).is_some_and(|&b| is_blank(b) || b == b'>') {
        at += 1;
    }
    at
}

/// Where the link address at `start` ends, as `pulldown-cmark` reads it. Stops early enough
/// that reading the addresses after all `](` stays linear.
fn address_end(text: &[u8], start: usize) -> Option<usize> {
    let is_escape =
        |at: usize| text[at] == b'\\' && text.get(at + 1).is_some_and(u8::is_ascii_punctuation);
    let mut at = start;
    if text.get(at) == Some(&b'<') {
        at += 1;
        while at < text.len() {
            match text[at] {
                b'\n' | b'\r' | b'<' => return None,
                b'>' => return Some(at + 1),
                _ => at += if is_escape(at) { 2 } else { 1 },
            }
        }
        return None;
    }
    let mut open = 0;
    while at < text.len() {
        match text[at] {
            0..=b' ' => break,
            b'(' if open > 32 => return None,
            b'(' => open += 1,
            b')' if open == 0 => break,
            b')' => open -= 1,
            _ => {}
        }
        at += if is_escape(at) { 2 } else { 1 };
    }
    (open == 0).then_some(at)
}

/// Whether a title opens at `start`, after a blank or `>`, and goes on for too many lines.
fn is_long_title(text: &[u8], start: usize) -> bool {
    let close = match text.get(start) {
        Some(b'"') => b'"',
        Some(b'\'') => b'\'',
        Some(b'(') => b')',
        _ => return false,
    };
    if !matches!(text[start - 1], b' ' | b'\t'..=b'\r' | b'>') {
        return false;
    }
    // Which backslashes escape depends on tables and on the containers of each line, which only
    // the parser knows. So no quote or parenthesis after a backslash ends the title here: the
    // title seen here is then never shorter than the parser's.
    let mut lines = 0;
    for at in start + 1..text.len() {
        let byte = text[at];
        let ends = byte == close || (close == b')' && byte == b'(');
        // In a table, `\\\\|` hides the next byte as well.
        if ends && text[at - 1] != b'\\' && !text[..at].ends_with(br"\\|") {
            return false;
        }
        if byte == b'\n' || (byte == b'\r' && text.get(at + 1) != Some(&b'\n')) {
            lines += 1;
            if lines > MAX_TITLE_LINES {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEEP: &str = "nests";
    const TITLE: &str = "title";

    fn refused_as(markdown: &str, reason: &str) -> bool {
        parse_refusal(markdown).is_some_and(|found| found.contains(reason))
    }

    #[test]
    fn refuses_deep_quotes_lists_and_footnotes_however_they_are_written() {
        let n = 200_000;
        let lines = "b\n".repeat(n);
        for marker in [
            "> ", ">", "- ", "+ ", "* ", "1. ", "12) ", "-\t", "> - ", "[^a]: > ",
        ] {
            for start in ["", "text\n\n", "text\r", "   "] {
                let markdown = format!("{start}{}a\n{lines}", marker.repeat(n));
                assert!(refused_as(&markdown, DEEP), "{marker:?} {start:?}");
            }
        }
        // Lists nested by indentation alone, one level per line.
        let by_indentation: String = (0..200).map(|i| "  ".repeat(i) + "- a\n").collect();
        assert!(refused_as(&by_indentation, DEEP));
        // Markers between blanks, which a horizontal rule would not have.
        assert!(refused_as(&("- ".repeat(200) + "* * *"), DEEP));
    }

    #[test]
    fn refuses_link_titles_over_many_lines() {
        let lines = "b\n".repeat(200_000);
        for open in [
            "[a](b \"",
            "[a](b '",
            "[a](b (",
            "![a](b \"",
            "[a](<b c>\t\"",
            "[a]( \"b\" \"",
            "[a](\nb\n\"",
            "> [a](\n> b\n> \"",
            "> [a](b\n> \"",
            "[a](\n> \"",
            "[a](\n\n\"",
            "[a](\r\n b \"",
            "[a](b(c)d \"",
            "[a](b\\) \"",
            "[a](\\\"b \"",
            "[a](b \"\\\"",
            "|a|\n|-|\n[a](b \"c\\\\|\"",
        ] {
            let markdown = format!("{open}{}{lines}", "*x*".repeat(10_000));
            assert!(refused_as(&markdown, TITLE), "{open:?}");
        }
    }

    #[test]
    fn refuses_titles_that_one_reading_would_hide() {
        let body = "*x*".repeat(10_000) + "\n" + &"b\n".repeat(200_000);
        for open in [
            // Outside a table `\\|\"` closes nothing.
            r#"[a](b "\\|\""#,
            // In a table `\\|"` closes nothing either.
            "|a|\n|-|\n[a](b \"c\\\\|\"",
            // Indented by four, `>` is text and part of the address.
            "[a](\n    >< \"",
            "> [a](\n>     >< \"",
            "> [a](\n> >x \"",
            "[a](\n> > \"",
            // On a new line the parser starts at the second backslash, and `\"` closes nothing.
            "[a](b \"\n\\\\\"",
            "[a](b '\n> \\\\'",
            "[a](b (\n\\\\)",
        ] {
            assert!(refused_as(&format!("{open}{body}"), TITLE), "{open:?}");
        }
    }

    #[test]
    fn a_line_with_a_form_feed_is_not_a_horizontal_rule() {
        assert!(refused_as(&("- ".repeat(1_000) + "\x0c\nb"), DEEP));
    }

    #[test]
    fn limits_the_cells_that_tables_would_fill() {
        let head = "|a".repeat(295) + "|\n" + &"|-".repeat(295) + "|\n";
        let wide = head + &"a\n".repeat(888) + "\n";
        for line_end in ["\n", "\r\n", "\r"] {
            let many = wide.repeat(3).replace('\n', line_end);
            assert!(refused_as(&many, "tables"), "{line_end:?}");
        }
        let quoted: String = wide.repeat(3).lines().map(|l| format!("> {l}\n")).collect();
        assert!(refused_as(&quoted, "tables"));
        let row = "| a | b | c | d | e | f |\n";
        let table = format!("{row}|---|:--|--:|:-:|---|---|\n{}\n", row.repeat(200));
        assert_eq!(parse_refusal(&table.repeat(20)), None);
        assert_eq!(
            parse_refusal(&"Title\n---\n\ntext\n\n---\n".repeat(20_000)),
            None
        );
    }

    #[test]
    fn accepts_ordinary_articles() {
        let quoted_code = "> ".repeat(10) + "```\n> >>> print(1)\n> ```";
        let rules = "- - - - ".repeat(100) + "\n\n" + &"* ".repeat(200) + "\n\n" + &"-".repeat(500);
        let indented = format!(
            "```json\n{}{{}}\n{}\n```",
            " ".repeat(150),
            " ".repeat(5_000)
        );
        let nested_list: String = (0..12).map(|i| "    ".repeat(i) + "- a\n").collect();
        let prose = "[a](https://example.org/a_(b) \"A title\"), [b](<c d> 'e'), [f](g (h))\n"
            .to_string()
            + "[i](j) isn't (k) \"l\n"
            + &"m\n".repeat(100)
            + "[n](\n  o\n  \"p\"\n) `q[0](r, 's')` 中文[t](u)中文[v](w)\n"
            + &"x\n".repeat(100);
        let linked = "[中](https://example.org/)".repeat(20_000);
        for markdown in [
            &quoted_code,
            &rules,
            &indented,
            &nested_list,
            &prose,
            &linked,
        ] {
            assert_eq!(parse_refusal(markdown), None, "{markdown:.200}");
        }
    }

    #[test]
    fn checks_large_adversarial_text_quickly() {
        let n = 500_000;
        for part in [
            "](",
            "](<",
            "](a ",
            "](a \"",
            "](a (",
            "](((",
            "](\n> > > > ",
            "|-|\n",
            "[^",
            "[^\\",
            "> ",
            "- ",
            "1. ",
            "\\",
        ] {
            let _ = parse_refusal(&part.repeat(n));
        }
    }
}
