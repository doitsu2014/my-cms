//! The one write rule for article bodies.
//!
//! Every new or changed body must be declared as Markdown; a body that is sent
//! back unchanged keeps its bytes and its format. Every write path (REST and MCP)
//! calls [`decide_body_write`], so no caller can store new HTML or convert an old
//! article by accident.

use crate::domain::error::AppError;

const NEW_CONTENT_MUST_BE_MARKDOWN: &str =
    "New or changed content must be Markdown. Send contentFormat \"markdown\".";

/// Format of a stored article body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentFormat {
    /// Written before Markdown was introduced.
    Html,
    Markdown,
}

impl ContentFormat {
    /// The value stored in `content_format` and used in API payloads.
    pub fn as_str(self) -> &'static str {
        match self {
            ContentFormat::Html => "html",
            ContentFormat::Markdown => "markdown",
        }
    }

    /// Reads a stored value. The database allows only the two names.
    pub fn from_stored(value: &str) -> Self {
        if value == ContentFormat::Html.as_str() {
            ContentFormat::Html
        } else {
            ContentFormat::Markdown
        }
    }
}

/// A body as it is stored now.
#[derive(Debug, Clone, Copy)]
pub struct StoredBody<'a> {
    pub content: &'a str,
    pub content_format: &'a str,
}

/// What a save does to one body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyWrite {
    /// Do not touch the content, the format or the backup.
    Keep,
    /// Store the text as Markdown. `backup` asks to copy the current HTML to
    /// `original_html` first.
    Write { backup: bool },
}

/// Decides what saving `new_content` does, or refuses it.
///
/// The format is never guessed: HTML read as Markdown is safe but can come out
/// mangled, so a caller that changes the text must say that it is Markdown.
pub fn decide_body_write(
    stored: Option<StoredBody<'_>>,
    new_content: &str,
    declared_format: Option<&str>,
) -> Result<BodyWrite, AppError> {
    if let Some(stored) = stored {
        let same_format = declared_format.is_none_or(|format| format == stored.content_format);
        if stored.content == new_content && same_format {
            return Ok(BodyWrite::Keep);
        }
    }
    if declared_format != Some(ContentFormat::Markdown.as_str()) {
        return Err(AppError::Validation(
            "contentFormat".to_string(),
            NEW_CONTENT_MUST_BE_MARKDOWN.to_string(),
        ));
    }
    let backup = stored.is_some_and(|s| s.content_format == ContentFormat::Html.as_str());
    Ok(BodyWrite::Write { backup })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTML: Option<StoredBody<'static>> = Some(StoredBody {
        content: "<p>a</p>\r\n",
        content_format: "html",
    });
    const MARKDOWN: Option<StoredBody<'static>> = Some(StoredBody {
        content: "# a\r\n",
        content_format: "markdown",
    });

    #[test]
    fn accepted_writes_follow_the_table() {
        let keep = BodyWrite::Keep;
        let write = BodyWrite::Write { backup: false };
        let convert = BodyWrite::Write { backup: true };
        let cases = [
            ("same html, no format", HTML, "<p>a</p>\r\n", None, keep),
            ("same html", HTML, "<p>a</p>\r\n", Some("html"), keep),
            (
                "same text declared markdown converts",
                HTML,
                "<p>a</p>\r\n",
                Some("markdown"),
                convert,
            ),
            ("html to markdown", HTML, "a", Some("markdown"), convert),
            ("same markdown, no format", MARKDOWN, "# a\r\n", None, keep),
            ("same markdown", MARKDOWN, "# a\r\n", Some("markdown"), keep),
            ("edited markdown", MARKDOWN, "# b", Some("markdown"), write),
            ("new body", None, "# a", Some("markdown"), write),
        ];
        for (case, stored, new, declared, expected) in cases {
            let decided = decide_body_write(stored, new, declared);
            assert_eq!(decided.ok(), Some(expected), "{case}");
        }
    }

    #[test]
    fn new_or_changed_text_is_refused_unless_declared_markdown() {
        let cases = [
            ("new, no format", None, "a", None),
            ("new html", None, "<p>a</p>", Some("html")),
            ("changed html, no format", HTML, "<p>b</p>", None),
            ("changed html", HTML, "<p>b</p>", Some("html")),
            ("line endings changed", HTML, "<p>a</p>\n", Some("html")),
            ("trimmed", HTML, "<p>a</p>", None),
            ("changed markdown, no format", MARKDOWN, "# b", None),
            ("markdown to html", MARKDOWN, "# a\r\n", Some("html")),
            ("unknown format", HTML, "<p>a</p>\r\n", Some("rtf")),
            ("other letter case", None, "a", Some("Markdown")),
        ];
        for (case, stored, new, declared) in cases {
            match decide_body_write(stored, new, declared) {
                Err(AppError::Validation(field, message)) => {
                    assert_eq!(field, "contentFormat", "{case}");
                    assert_eq!(message, NEW_CONTENT_MUST_BE_MARKDOWN, "{case}");
                }
                other => panic!("{case}: expected a refusal, got {other:?}"),
            }
        }
    }
}
