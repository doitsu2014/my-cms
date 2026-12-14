use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use domain_interface::DomainContext;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{rate_limit, store};

#[derive(Debug, Deserialize)]
pub struct RegisterBody {
    pub redirect_uris: Option<Vec<String>>,
    pub client_name: Option<String>,
    pub token_endpoint_auth_method: Option<String>,
}

pub async fn register_client(
    State(ctx): State<DomainContext>,
    headers: HeaderMap,
    Json(body): Json<RegisterBody>,
) -> (StatusCode, Json<Value>) {
    if !rate_limit::allow(&headers, "register") {
        return (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error":"too_many_requests"})));
    }
    let uris = body.redirect_uris.unwrap_or_default();
    if uris.is_empty() || uris.iter().any(|u| u.is_empty()) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"invalid_redirect_uri"})),
        );
    }
    if let Some(method) = body.token_endpoint_auth_method.as_deref() {
        if method != "none" {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error":"invalid_client_metadata"})),
            );
        }
    }
    let client_id = Uuid::new_v4().to_string();
    let name = body
        .client_name
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "MCP client".to_string());
    if store::insert_client(ctx.conn.as_ref(), &client_id, &name, &uris)
        .await
        .is_err()
    {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"server_error"})),
        );
    }
    (
        StatusCode::CREATED,
        Json(json!({
            "client_id": client_id,
            "token_endpoint_auth_method": "none",
            "redirect_uris": uris,
            "client_name": name,
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
        })),
    )
}
