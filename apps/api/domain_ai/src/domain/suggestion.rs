//! Suggestion request validation and provider output normalization.

use serde::{Deserialize, Serialize};

use crate::domain::error::AiError;

pub const MAX_CONTEXT_BEFORE_CHARS: usize = 2000;
pub const MAX_CONTEXT_AFTER_CHARS: usize = 500;
pub const MAX_SUGGESTION_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionField {
    ArticleBody,
    TranslationBody,
}

impl SuggestionField {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "article_body" => Some(Self::ArticleBody),
            "translation_body" => Some(Self::TranslationBody),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ArticleBody => "article_body",
            Self::TranslationBody => "translation_body",
        }
    }
}

/// Raw request shape. `field` stays a string so consent is checked before field validation.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SuggestionRequest {
    pub field: String,
    #[serde(default)]
    pub context_before: String,
    #[serde(default)]
    pub context_after: String,
    #[serde(default)]
    pub draft_consent: Option<bool>,
}

impl std::fmt::Debug for SuggestionRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SuggestionRequest")
            .field("field", &self.field)
            .field("context_before_chars", &self.context_before.chars().count())
            .field("context_after_chars", &self.context_after.chars().count())
            .field("draft_consent", &self.draft_consent)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ValidatedSuggestionRequest {
    pub field: SuggestionField,
    pub context_before: String,
    pub context_after: String,
}

impl std::fmt::Debug for ValidatedSuggestionRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValidatedSuggestionRequest")
            .field("field", &self.field)
            .field("context_before_chars", &self.context_before.chars().count())
            .field("context_after_chars", &self.context_after.chars().count())
            .finish()
    }
}

pub fn parse_suggestion_request(body: &[u8]) -> Result<SuggestionRequest, AiError> {
    serde_json::from_slice(body)
        .map_err(|_| AiError::Validation("The suggestion request payload is invalid."))
}

impl SuggestionRequest {
    /// Validation order: consent first, then field, context bounds and blank context.
    pub fn validate(&self) -> Result<ValidatedSuggestionRequest, AiError> {
        if self.draft_consent != Some(true) {
            return Err(AiError::DraftConsentRequired);
        }
        let field = SuggestionField::parse(&self.field).ok_or(AiError::Validation(
            "field must be article_body or translation_body.",
        ))?;
        if self.context_before.chars().count() > MAX_CONTEXT_BEFORE_CHARS {
            return Err(AiError::Validation(
                "contextBefore must be at most 2000 characters.",
            ));
        }
        if self.context_after.chars().count() > MAX_CONTEXT_AFTER_CHARS {
            return Err(AiError::Validation(
                "contextAfter must be at most 500 characters.",
            ));
        }
        if self.context_before.trim().is_empty() && self.context_after.trim().is_empty() {
            return Err(AiError::Validation(
                "contextBefore and contextAfter cannot both be blank.",
            ));
        }
        Ok(ValidatedSuggestionRequest {
            field,
            context_before: self.context_before.clone(),
            context_after: self.context_after.clone(),
        })
    }
}

/// Caps a string to at most `max_chars` Unicode characters.
pub fn cap_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn collapse_whitespace_and_strip_controls(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if c.is_whitespace() {
            if !out.ends_with(' ') {
                out.push(' ');
            }
        } else if c.is_control() {
            continue;
        } else {
            out.push(c);
        }
    }
    out
}

fn strip_wrapping_quotes(mut text: &str) -> &str {
    loop {
        let trimmed = text.trim();
        let mut chars = trimmed.chars();
        let Some(first) = chars.next() else {
            return "";
        };
        let Some(last) = chars.next_back() else {
            return trimmed;
        };
        if first == last && trimmed.chars().count() == 1 {
            return trimmed;
        }
        let matches = matches!(
            (first, last),
            ('"', '"') | ('\'', '\'') | ('“', '”') | ('‘', '’')
        );
        if !matches {
            return trimmed;
        }
        let start = first.len_utf8();
        let end = trimmed.len() - last.len_utf8();
        text = &trimmed[start..end];
    }
}

fn first_sentence(text: &str) -> &str {
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        if matches!(c, '.' | '!' | '?' | '。' | '！' | '？') {
            let end = index + c.len_utf8();
            match chars.peek() {
                None => return &text[..end],
                Some((_, next)) if next.is_whitespace() => return &text[..end],
                _ => {}
            }
        }
    }
    text
}

/// Normalizes provider output to one plain-text sentence of at most 200 Unicode characters.
///
/// Trims, strips matching wrapping quotes, collapses whitespace/newlines/tabs, removes control
/// characters, keeps only the first sentence and truncates at a character boundary.
pub fn normalize_suggestion(raw: &str) -> Result<String, AiError> {
    let cleaned = collapse_whitespace_and_strip_controls(raw);
    let unquoted = strip_wrapping_quotes(cleaned.trim());
    let collapsed = collapse_whitespace_and_strip_controls(unquoted);
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        return Err(AiError::ProviderError);
    }
    let sentence = first_sentence(trimmed);
    let truncated: String = sentence.chars().take(MAX_SUGGESTION_CHARS).collect();
    let result = truncated.trim_end().to_owned();
    if result.is_empty() {
        Err(AiError::ProviderError)
    } else {
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(json: serde_json::Value) -> SuggestionRequest {
        parse_suggestion_request(json.to_string().as_bytes()).expect("parse")
    }

    #[test]
    fn request_validation_rejects_unknown_fields_and_malformed_json_first() {
        assert!(matches!(
            parse_suggestion_request(
                b"{\"field\":\"article_body\",\"draftConsent\":true,\"extra\":1}"
            ),
            Err(AiError::Validation(_))
        ));
        assert!(matches!(
            parse_suggestion_request(b"not json"),
            Err(AiError::Validation(_))
        ));
    }

    #[test]
    fn missing_or_false_consent_is_rejected_before_field_and_bounds() {
        for json in [
            serde_json::json!({"field":"article_body","contextBefore":"a","contextAfter":"","draftConsent":false}),
            serde_json::json!({"field":"article_body","contextBefore":"a","contextAfter":""}),
            serde_json::json!({"field":"not-a-field","contextBefore":"a","contextAfter":""}),
        ] {
            assert_eq!(request(json).validate(), Err(AiError::DraftConsentRequired));
        }
    }

    #[test]
    fn consent_true_then_field_bounds_and_blank_are_validated() {
        let base = |field: &str, before: String, after: String| SuggestionRequest {
            field: field.to_owned(),
            context_before: before,
            context_after: after,
            draft_consent: Some(true),
        };
        assert!(matches!(
            base("unknown", "a".into(), String::new()).validate(),
            Err(AiError::Validation(_))
        ));
        assert!(matches!(
            base(
                "article_body",
                "a".repeat(MAX_CONTEXT_BEFORE_CHARS + 1),
                String::new()
            )
            .validate(),
            Err(AiError::Validation(_))
        ));
        assert!(matches!(
            base(
                "article_body",
                "a".into(),
                "b".repeat(MAX_CONTEXT_AFTER_CHARS + 1)
            )
            .validate(),
            Err(AiError::Validation(_))
        ));
        assert!(matches!(
            base("article_body", "   \n\t".into(), "  ".into()).validate(),
            Err(AiError::Validation(_))
        ));
        let ok = base(
            "translation_body",
            "a".repeat(MAX_CONTEXT_BEFORE_CHARS),
            "b".repeat(MAX_CONTEXT_AFTER_CHARS),
        )
        .validate()
        .expect("valid");
        assert_eq!(ok.field, SuggestionField::TranslationBody);
    }

    #[test]
    fn normalization_keeps_one_short_sentence() {
        assert_eq!(
            normalize_suggestion("  Hello   world. Second sentence!  ").unwrap(),
            "Hello world."
        );
        assert_eq!(
            normalize_suggestion("Line one\nline two\tends?").unwrap(),
            "Line one line two ends?"
        );
        assert_eq!(
            normalize_suggestion("\"Quoted sentence.\"").unwrap(),
            "Quoted sentence."
        );
        assert_eq!(
            normalize_suggestion("“Curly quoted.”").unwrap(),
            "Curly quoted."
        );
        assert_eq!(
            normalize_suggestion("no terminator").unwrap(),
            "no terminator"
        );
        assert_eq!(
            normalize_suggestion("value 3.14 stays whole. Next").unwrap(),
            "value 3.14 stays whole."
        );
        assert_eq!(
            normalize_suggestion("Xin chào。 Câu hai.").unwrap(),
            "Xin chào。"
        );
    }

    #[test]
    fn normalization_truncates_overlong_sentence_at_unicode_boundary() {
        let long = format!("{} {}", "a".repeat(199), "tail");
        let result = normalize_suggestion(&long).unwrap();
        assert_eq!(result.chars().count(), 199);
        assert!(!result.contains("tail"));

        let emoji = format!("{}😀tail", "a".repeat(199));
        let result = normalize_suggestion(&emoji).unwrap();
        assert_eq!(result.chars().count(), 200);
        assert!(result.ends_with('😀'));
        assert!(!result.contains("tail"));

        let exactly_200 = "é".repeat(200);
        assert_eq!(
            normalize_suggestion(&exactly_200).unwrap().chars().count(),
            200
        );
        let over_200 = "é".repeat(205);
        let result = normalize_suggestion(&over_200).unwrap();
        assert_eq!(result.chars().count(), 200);
    }

    #[test]
    fn normalization_strips_controls_and_rejects_empty_outputs() {
        assert_eq!(
            normalize_suggestion("Hello\u{0000} world\u{0007}.").unwrap(),
            "Hello world."
        );
        for empty in ["", "   ", "\n\t", "\"\"", "''", "“”"] {
            assert_eq!(
                normalize_suggestion(empty),
                Err(AiError::ProviderError),
                "{empty:?}"
            );
        }
    }

    #[test]
    fn debug_never_contains_draft_context_text() {
        let req = request(serde_json::json!({
            "field": "article_body",
            "contextBefore": "private draft words",
            "contextAfter": "more private draft",
            "draftConsent": true
        }));
        let debug = format!("{req:?}");
        assert!(!debug.contains("private draft"));
        let validated = req.validate().expect("valid");
        let debug = format!("{validated:?}");
        assert!(!debug.contains("private draft"));
    }
}
