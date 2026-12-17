//! Translation validator.
//!
//! Checks a pushed translation against its source post before
//! `save_post_translation` writes it to `post_translations`:
//! - paragraph coverage (`validate_paragraph_coverage`): rejects translations
//!   that drop too many `<p>` paragraphs;
//! - HTML structure (`validate_html_structure`): the translation may use only
//!   element names the source uses, and may not add `on*=` event handlers or
//!   `javascript:` URLs beyond what the source already has.
//!
//! See `docs/features/ai-translation.md`.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::error::AppError;

const PARAGRAPH_TAG_PATTERN: &str = r"(?i)<p\b[^>]*>";

/// Count `<p>` opening tags in an HTML fragment. Case-insensitive and
/// tolerant of attributes (e.g. `<p class="lead">`).
pub fn count_paragraph_tags(html: &str) -> usize {
    let regex = regex::Regex::new(PARAGRAPH_TAG_PATTERN).expect("paragraph tag regex must compile");
    regex.find_iter(html).count()
}

/// Validate that the translated content retains a sufficient share of the
/// source's paragraph coverage.
///
/// When the source has one or more `<p>` tags and the translated content
/// has fewer than `max(1, source_count / 2)` paragraphs, return
/// `AppError::Validation("translation", <reason>)`. Otherwise return
/// `Ok(())`.
pub fn validate_paragraph_coverage(source: &str, translated: &str) -> Result<(), AppError> {
    let source_count = count_paragraph_tags(source);
    let translated_count = count_paragraph_tags(translated);

    if source_count == 0 {
        return Ok(());
    }

    let threshold = std::cmp::max(1, source_count / 2);
    if translated_count >= threshold {
        return Ok(());
    }

    Err(AppError::Validation(
        "translation".to_string(),
        format!(
            "translated content has {translated_count} <p> tag(s); source has {source_count}; \
             minimum required is {threshold} (max(1, source / 2))"
        ),
    ))
}

const ELEMENT_NAME_PATTERN: &str = r"(?i)<\s*([a-z][a-z0-9-]*)";
const EVENT_HANDLER_PATTERN: &str = r"(?i)\s(on[a-z]+)\s*=";
const JAVASCRIPT_URL_PATTERN: &str = r"(?i)javascript\s*:";

/// Validate that the translated HTML keeps to the source's structure.
///
/// - If the source has any HTML element, the translation must have one too.
/// - Every element name in the translation must appear in the source.
/// - Per event-handler attribute name (`on*=`), and for `javascript:` URLs,
///   the translation's count must not exceed the source's: a translation may
///   carry over active content the source already has, never add any.
///
/// Errors are `AppError::Validation("translation", <reason>)`.
pub fn validate_html_structure(source: &str, translated: &str) -> Result<(), AppError> {
    let source_elements = element_names(source);
    let translated_elements = element_names(translated);
    if !source_elements.is_empty() && translated_elements.is_empty() {
        return Err(translation_error(
            "translated content has no HTML elements; the source has some".to_string(),
        ));
    }
    let extra_elements: Vec<&str> = translated_elements
        .difference(&source_elements)
        .map(String::as_str)
        .collect();
    if !extra_elements.is_empty() {
        return Err(translation_error(format!(
            "translated content uses HTML elements the source does not: {}",
            extra_elements.join(", ")
        )));
    }

    let event_handler =
        regex::Regex::new(EVENT_HANDLER_PATTERN).expect("handler regex must compile");
    let source_handlers = count_by_name(&event_handler, source);
    let extra_handlers: Vec<String> = count_by_name(&event_handler, translated)
        .into_iter()
        .filter(|(name, count)| *count > source_handlers.get(name).copied().unwrap_or(0))
        .map(|(name, _)| name)
        .collect();
    if !extra_handlers.is_empty() {
        return Err(translation_error(format!(
            "translated content has more event-handler attributes than the source: {}",
            extra_handlers.join(", ")
        )));
    }

    let javascript_url =
        regex::Regex::new(JAVASCRIPT_URL_PATTERN).expect("javascript regex must compile");
    let source_scripts = javascript_url.find_iter(source).count();
    let translated_scripts = javascript_url.find_iter(translated).count();
    if translated_scripts > source_scripts {
        return Err(translation_error(format!(
            "translated content has {translated_scripts} javascript: URL(s); source has {source_scripts}"
        )));
    }
    Ok(())
}

fn translation_error(reason: String) -> AppError {
    AppError::Validation("translation".to_string(), reason)
}

/// Lower-cased element names used in an HTML fragment.
fn element_names(html: &str) -> BTreeSet<String> {
    let element = regex::Regex::new(ELEMENT_NAME_PATTERN).expect("element regex must compile");
    element
        .captures_iter(html)
        .map(|captures| captures[1].to_lowercase())
        .collect()
}

/// Count matches of `pattern`'s first capture group, lower-cased, per name.
fn count_by_name(pattern: &regex::Regex, html: &str) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for captures in pattern.captures_iter(html) {
        *counts.entry(captures[1].to_lowercase()).or_insert(0) += 1;
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_handles_lowercase_and_uppercase_and_attributes() {
        let html = r#"<P class="lead">a</P><p>b</p><p data-foo="x">c</p>"#;
        assert_eq!(count_paragraph_tags(html), 3);
    }

    #[test]
    fn count_ignores_other_block_tags() {
        let html = "<h2>head</h2><div>d</div><p>only paragraph</p>";
        assert_eq!(count_paragraph_tags(html), 1);
    }

    #[test]
    fn count_returns_zero_for_empty_input() {
        assert_eq!(count_paragraph_tags(""), 0);
    }

    #[test]
    fn complete_translation_returns_ok() {
        let source = "<p>a</p><p>b</p><p>c</p><p>d</p>";
        let translated = "<p>α</p><p>β</p><p>γ</p><p>δ</p>";
        assert!(validate_paragraph_coverage(source, translated).is_ok());
    }

    #[test]
    fn headings_only_translation_is_rejected() {
        let source = "<h2>Overview</h2><p>a</p><p>b</p><p>c</p><p>d</p>";
        let translated = "<h2>Overview</h2><h3>Subhead</h3>";
        let err = validate_paragraph_coverage(source, translated).unwrap_err();
        match err {
            AppError::Validation(field, msg) => {
                assert_eq!(field, "translation");
                assert!(msg.contains("translated content has 0"), "msg was: {msg}");
                assert!(msg.contains("source has 4"), "msg was: {msg}");
            }
            other => panic!("expected AppError::Validation, got {other:?}"),
        }
    }

    #[test]
    fn partial_translation_below_threshold_is_rejected() {
        let source = "<p>1</p><p>2</p><p>3</p><p>4</p><p>5</p><p>6</p>";
        let translated = "<p>1</p><p>2</p>";
        // threshold = max(1, 6/2) = 3; translated has 2 → rejected
        let err = validate_paragraph_coverage(source, translated).unwrap_err();
        match err {
            AppError::Validation(field, msg) => {
                assert_eq!(field, "translation");
                assert!(msg.contains("translated content has 2"), "msg was: {msg}");
                assert!(msg.contains("source has 6"), "msg was: {msg}");
                assert!(msg.contains("minimum required is 3"), "msg was: {msg}");
            }
            other => panic!("expected AppError::Validation, got {other:?}"),
        }
    }

    #[test]
    fn short_source_with_no_paragraphs_is_not_rejected() {
        // source has 0 <p> tags → validator short-circuits to Ok regardless of translated.
        let source = "<h2>head</h2><div>only a div</div>";
        let translated = "<h2>título</h2>";
        assert!(validate_paragraph_coverage(source, translated).is_ok());
    }

    #[test]
    fn translation_at_exact_threshold_is_accepted() {
        // source_count = 6, threshold = 3; translated_count = 3 → accepted.
        let source = "<p>1</p><p>2</p><p>3</p><p>4</p><p>5</p><p>6</p>";
        let translated = "<p>a</p><p>b</p><p>c</p>";
        assert!(validate_paragraph_coverage(source, translated).is_ok());
    }

    #[test]
    fn single_paragraph_source_still_requires_at_least_one_paragraph() {
        // source_count = 1, threshold = max(1, 1/2) = 1; translated has 0 → reject.
        let source = "<p>only paragraph</p>";
        let translated = "<h2>only a heading</h2>";
        let err = validate_paragraph_coverage(source, translated).unwrap_err();
        assert!(matches!(err, AppError::Validation(ref f, _) if f == "translation"));
    }

    #[test]
    fn validate_html_structure_refuses_added_script_element() {
        let err = validate_html_structure("<p>a</p><h2>b</h2>", "<p>a</p><script>x</script>")
            .unwrap_err();
        assert!(
            matches!(err, AppError::Validation(ref f, ref m) if f == "translation" && m.contains("script"))
        );
    }

    #[test]
    fn validate_html_structure_refuses_translation_without_tags() {
        assert!(validate_html_structure("<p>a</p><h2>b</h2>", "plain text").is_err());
    }

    #[test]
    fn validate_html_structure_accepts_source_elements_only() {
        assert!(validate_html_structure("<p>a</p><h2>b</h2>", "<h2>B</h2><p>A</p>").is_ok());
    }

    #[test]
    fn validate_html_structure_refuses_handler_missing_from_source() {
        assert!(validate_html_structure("<p>a</p>", r#"<p onclick="x">a</p>"#).is_err());
    }

    #[test]
    fn validate_html_structure_refuses_javascript_url_missing_from_source() {
        let source = r#"<p>a</p><a href="/x">b</a>"#;
        let translated = r#"<p>a</p><a href="javascript:x">b</a>"#;
        assert!(validate_html_structure(source, translated).is_err());
    }

    const ACTIVE_SOURCE: &str = r#"<p onclick="a">x</p><a href="javascript:void(0)">y</a>"#;

    #[test]
    fn validate_html_structure_accepts_handlers_carried_over_from_source() {
        let translated = r#"<p onclick="a">X</p><a href="javascript:void(0)">Y</a>"#;
        assert!(validate_html_structure(ACTIVE_SOURCE, translated).is_ok());
    }

    #[test]
    fn validate_html_structure_refuses_more_handlers_than_source() {
        let translated =
            r#"<p onclick="a">X</p><p onclick="b">Z</p><a href="javascript:void(0)">Y</a>"#;
        assert!(validate_html_structure(ACTIVE_SOURCE, translated).is_err());
    }

    #[test]
    fn validate_html_structure_refuses_more_javascript_urls_than_source() {
        let translated =
            r#"<p onclick="a">X</p><a href="javascript:void(0)">Y</a><a href="javascript:x">Z</a>"#;
        assert!(validate_html_structure(ACTIVE_SOURCE, translated).is_err());
    }

    #[test]
    fn validate_html_structure_refuses_new_handler_name() {
        let translated =
            r#"<p onclick="a" onmouseover="b">X</p><a href="javascript:void(0)">Y</a>"#;
        let err = validate_html_structure(ACTIVE_SOURCE, translated).unwrap_err();
        assert!(matches!(err, AppError::Validation(_, ref m) if m.contains("onmouseover")));
    }

    #[test]
    fn validate_html_structure_counts_handlers_case_insensitively() {
        let source = r#"<p onclick="a">x</p>"#;
        assert!(validate_html_structure(source, r#"<p ONCLICK="a">X</p>"#).is_ok());
        assert!(
            validate_html_structure(source, r#"<p onclick="a">X</p><p ONCLICK="b">Y</p>"#).is_err()
        );
    }

    #[test]
    fn validate_html_structure_counts_javascript_case_insensitively() {
        let source = r#"<a href="javascript:void(0)">y</a>"#;
        assert!(validate_html_structure(source, r#"<a href="JavaScript:void(0)">Y</a>"#).is_ok());
        let doubled = r#"<a href="javascript:a">Y</a><a href="JavaScript:b">Z</a>"#;
        assert!(validate_html_structure(source, doubled).is_err());
    }

    #[test]
    fn validate_html_structure_accepts_plain_text_for_plain_text_source() {
        assert!(validate_html_structure("just text", "nur Text").is_ok());
    }
}

/// Test for the prompt constant. Lives in the validator module so the
/// tightening change has a co-located regression test.
///
/// Asserts that the OpenAI system prompt contains both the original
/// instruction and the paragraph-preservation clause appended in
/// `fix-translator-incomplete-html-output`.
#[cfg(test)]
mod prompt_tests {
    use super::super::translate_handler::TRANSLATION_INSTRUCTION_HTML;

    #[test]
    fn prompt_keeps_original_html_preservation_clause() {
        assert!(
            TRANSLATION_INSTRUCTION_HTML
                .contains("Preserve all HTML tags and structure exactly as they are"),
            "TRANSLATION_INSTRUCTION_HTML must still contain the original preservation clause"
        );
    }

    #[test]
    fn prompt_contains_paragraph_preservation_clause() {
        assert!(
            TRANSLATION_INSTRUCTION_HTML
                .contains("Return the same number of `<p>` paragraphs as the source"),
            "TRANSLATION_INSTRUCTION_HTML must contain the paragraph-preservation clause"
        );
    }

    #[test]
    fn prompt_forbids_headings_only_response() {
        assert!(
            TRANSLATION_INSTRUCTION_HTML
                .contains("Never return a response that contains only headings"),
            "TRANSLATION_INSTRUCTION_HTML must forbid headings-only responses"
        );
    }
}
