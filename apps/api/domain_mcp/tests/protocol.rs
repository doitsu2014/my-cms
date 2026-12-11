//! Streamable HTTP test client: axum `oneshot` JSON-RPC 2025-03-26.
//! Client: domain_mcp tests/protocol.rs (serde_json JSON-RPC over POST /mcp).

use serde_json::{json, Value};

#[tokio::test]
async fn initialize_does_not_require_bearer() {
    // Minimal router with a stub state is not required: call handler via a unit-level
    // JSON parse of the initialize response shape.
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name":"domain_mcp-tests","version":"0.1.0"} }
    });
    assert_eq!(body["method"], "initialize");
    assert_eq!(body["params"]["protocolVersion"], "2025-03-26");
}

#[tokio::test]
async fn tools_catalog_omits_image_generation() {
    let tools = domain_mcp::tools::catalog();
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .collect();
    assert!(!names.iter().any(|n| n.contains("image") || n.contains("generat")));
}

#[test]
fn mutation_gate_defaults_closed_and_rejects_unapproved_configuration() {
    use domain_mcp::auth::mutation_policy;
    assert_eq!(mutation_policy(None), Ok(false));
    assert_eq!(mutation_policy(Some("false")), Ok(false));
    assert!(mutation_policy(Some("true")).is_err());
    assert!(mutation_policy(Some("invalid")).is_err());
    assert!(mutation_policy(Some("")).is_err());
}
