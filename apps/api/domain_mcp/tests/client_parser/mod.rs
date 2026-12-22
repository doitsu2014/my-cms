//! Test-only reader of a `tools/call` response, as a careful MCP client could write it.
//! It is our reading of the MCP specification, not a copy of ChatGPT's parser: a passing test
//! here does not show what ChatGPT displays.

use serde_json::Value;

/// Why a response holds no result object.
#[derive(Debug, PartialEq)]
pub enum ClientError {
    /// A JSON-RPC `error` member.
    Rpc { code: i64, message: String },
    /// A tool error: `isError: true` with `CODE: message` as its text.
    Tool { code: String, message: String },
    /// Neither a result nor an error can be read from the response.
    Unreadable,
}

/// Reads one full JSON-RPC response. The first rule that applies wins: JSON-RPC error, tool
/// error, `structuredContent`, JSON text, unreadable. It never returns an empty object.
pub fn read_tool_result(response: &Value) -> Result<Value, ClientError> {
    if let Some(error) = response.get("error") {
        return Err(rpc_error(error));
    }
    let result = response.get("result").ok_or(ClientError::Unreadable)?;
    let text = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if result["isError"] == true {
        return Err(tool_error(text));
    }
    if let Some(structured) = result.get("structuredContent").filter(|v| has_members(v)) {
        return Ok(structured.clone());
    }
    serde_json::from_str(text)
        .ok()
        .filter(has_members)
        .ok_or(ClientError::Unreadable)
}

fn rpc_error(error: &Value) -> ClientError {
    match (error["code"].as_i64(), error["message"].as_str()) {
        (Some(code), Some(message)) => ClientError::Rpc {
            code,
            message: message.to_string(),
        },
        _ => ClientError::Unreadable,
    }
}

fn tool_error(text: &str) -> ClientError {
    match text.split_once(": ") {
        Some((code, message)) => ClientError::Tool {
            code: code.to_string(),
            message: message.to_string(),
        },
        None => ClientError::Unreadable,
    }
}

fn has_members(value: &Value) -> bool {
    value.as_object().is_some_and(|members| !members.is_empty())
}

mod tests {
    use super::*;
    use serde_json::json;

    fn text_result(text: &str) -> Value {
        json!({"result": {"content": [{"type": "text", "text": text}], "isError": false}})
    }

    #[test]
    fn prefers_structured_content() {
        let mut response = text_result(r#"{"from":"text"}"#);
        response["result"]["structuredContent"] = json!({"from": "structured"});
        assert_eq!(
            read_tool_result(&response),
            Ok(json!({"from": "structured"}))
        );
    }

    #[test]
    fn keeps_json_rpc_error_code() {
        let response = json!({"id": 1, "error": {"code": -32000, "message": "unknown method"}});
        assert_eq!(
            read_tool_result(&response),
            Err(ClientError::Rpc {
                code: -32000,
                message: "unknown method".into()
            })
        );
    }

    #[test]
    fn unreadable_response_is_an_error() {
        let mut empty_in_both_forms = text_result("{}");
        empty_in_both_forms["result"]["structuredContent"] = json!({});
        let cases = [
            ("missing result", json!({"jsonrpc": "2.0", "id": 1})),
            (
                "empty content",
                json!({"result": {"content": [], "isError": false}}),
            ),
            ("text is not JSON", text_result("not json")),
            ("empty object as text", text_result("{}")),
            ("empty object in both forms", empty_in_both_forms),
        ];
        for (label, response) in cases {
            assert_eq!(
                read_tool_result(&response),
                Err(ClientError::Unreadable),
                "{label}"
            );
        }
    }
}
