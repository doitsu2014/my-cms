//! Server-rendered OAuth pages: consent (S3), access granted (S4) and errors (S5).
//!
//! One page shell with inline CSS only: no `<link>`, `<script>`, `<img src>` or external
//! URL. Every shell response sends a strict CSP and `X-Frame-Options: DENY`, so no page
//! can be framed (D4). `form-action` is left out on purpose: it can block the browser
//! from following the post-consent redirect to the client's `redirect_uri`.

use axum::{
    http::{header, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Response},
};

use crate::handlers::oauth::authorize::AuthorizationRequest;
use crate::infra::oauth_store::OauthClient;

pub const CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'";

const CSS: &str = "\
*{box-sizing:border-box}\
body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;\
font-family:system-ui,-apple-system,'Segoe UI',Roboto,sans-serif;background:#f2f2f3;color:#1f2937}\
main{width:100%;max-width:28rem;padding:1rem}\
.brand{font-weight:700;margin-bottom:.75rem}\
.steps{display:flex;gap:1rem;list-style:none;padding:0;margin:0 0 1rem;font-size:.85rem;color:#6b7280}\
.steps .done{color:#15803d}.steps .current{color:#1f2937;font-weight:600}\
.card{background:#fff;border-radius:1rem;padding:1.5rem;box-shadow:0 1px 3px rgba(0,0,0,.1)}\
h1{font-size:1.25rem;margin:.5rem 0 1rem}\
.app{display:flex;flex-wrap:wrap;align-items:center;gap:.5rem}\
.badge{display:inline-block;border:1px solid #d97706;color:#b45309;border-radius:999px;\
padding:0 .5rem;font-size:.75rem}\
.badge.ok{border-color:#15803d;color:#15803d}\
.muted{color:#6b7280;font-size:.875rem}\
.perms{list-style:none;padding:0;margin:1rem 0}\
.perms li{padding:.5rem 0;border-top:1px solid #e5e7eb}\
.perms span{display:block;color:#6b7280;font-size:.875rem}\
.actions{display:flex;gap:.5rem;justify-content:flex-end;margin-top:1rem}\
.btn{display:inline-block;border:1px solid #d1d5db;background:#fff;color:#1f2937;border-radius:.5rem;\
padding:.5rem 1rem;font-size:1rem;text-decoration:none;cursor:pointer}\
.btn.primary{background:#4f46e5;border-color:#4f46e5;color:#fff}\
details{margin-top:1rem;font-size:.85rem;color:#4b5563}\
code{word-break:break-all}\
a{color:#4f46e5}\
.ref{margin-top:1rem;font-size:.75rem;color:#9ca3af}";

/// Escape text for HTML element content and double- or single-quoted attributes.
pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Where the browser goes after a decision: the host of an http(s) redirect URI, or the
/// scheme of an app (custom-scheme) redirect URI.
pub fn redirect_host(redirect_uri: &str) -> String {
    match url::Url::parse(redirect_uri) {
        Ok(url) => url
            .host_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("{}: app", url.scheme())),
        Err(_) => redirect_uri.to_string(),
    }
}

/// The page shell: every server-rendered OAuth page goes through here, so none can miss
/// the CSP and anti-framing headers. `body` must already be escaped HTML.
pub fn shell(status: StatusCode, title: &str, body: &str) -> Response {
    page(status, title, "", body)
}

fn page(status: StatusCode, title: &str, head: &str, body: &str) -> Response {
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">{head}<title>{title}</title><style>{CSS}</style></head>
<body><main><div class="brand">My CMS</div>
{body}
</main></body></html>"#,
        title = html_escape(title),
    );
    let mut response = (status, Html(html)).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    response
}

fn steps(review_done: bool) -> String {
    let (review, done) = if review_done {
        ("done", "current")
    } else {
        ("current", "")
    };
    format!(
        r#"<ol class="steps"><li class="done">Sign in</li><li class="{review}">Review</li><li class="{done}">Done</li></ol>"#
    )
}

/// The six S5 conditions, with the UX "Error copy" table verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    InvalidLink,
    NoAccess,
    PageExpired,
    SignInExpired,
    TooMany,
    ServerError,
}

impl ErrorKind {
    pub fn status(self) -> StatusCode {
        match self {
            Self::InvalidLink => StatusCode::BAD_REQUEST,
            Self::NoAccess | Self::PageExpired => StatusCode::FORBIDDEN,
            Self::SignInExpired => StatusCode::UNAUTHORIZED,
            Self::TooMany => StatusCode::TOO_MANY_REQUESTS,
            Self::ServerError => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::InvalidLink => "This link isn't valid",
            Self::NoAccess => "You don't have access",
            Self::PageExpired => "This page expired",
            Self::SignInExpired => "Your sign-in expired",
            Self::TooMany => "Too many attempts",
            Self::ServerError => "Something went wrong",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::InvalidLink => "The app sent an authorization request this CMS doesn't recognise. Start the connection again from your app.",
            Self::NoAccess => "Your account needs the Writer or Administrator role to connect apps. Ask an administrator.",
            Self::PageExpired => "For your security, reload the request from your app.",
            Self::SignInExpired => "Sign in again to continue.",
            Self::TooMany => "Wait a minute, then try again.",
            Self::ServerError => "Try again in a moment.",
        }
    }

    /// The code on the "Reference" line.
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidLink => "invalid_request",
            Self::NoAccess => "access_denied",
            Self::PageExpired => "page_expired",
            Self::SignInExpired => "invalid_token",
            Self::TooMany => "too_many_requests",
            Self::ServerError => "server_error",
        }
    }
}

/// The single next action on an error page. The href is built server-side from
/// validated values only, and never points at a `redirect_uri` (R11a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub label: &'static str,
    pub href: String,
}

impl Action {
    /// "Sign in again": the login page, returning to a validated `return_to`.
    pub fn sign_in_again(login_url: &str, return_to: &str) -> Self {
        Self {
            label: "Sign in again",
            href: login_href(login_url, return_to, false),
        }
    }

    /// "Use another account": the login page in switch mode for a verified request.
    pub fn use_another_account(login_url: &str, query: &str) -> Self {
        Self {
            label: "Use another account",
            href: login_href(login_url, &format!("/oauth/authorize?{query}"), true),
        }
    }

    /// "Retry": the same authorization request, once its client and redirect are verified.
    pub fn retry(query: &str) -> Self {
        Self {
            label: "Retry",
            href: format!("/oauth/authorize?{query}"),
        }
    }
}

/// `{login_url}?from=<encoded from>[&switch=1]`.
pub fn login_href(login_url: &str, from: &str, switch: bool) -> String {
    let from: String = url::form_urlencoded::byte_serialize(from.as_bytes()).collect();
    let sep = if login_url.contains('?') { '&' } else { '?' };
    let switch = if switch { "&switch=1" } else { "" };
    format!("{login_url}{sep}from={from}{switch}")
}

/// An S5 error page.
pub fn error_page(kind: ErrorKind, action: Option<Action>) -> Response {
    let action = action
        .map(|a| {
            format!(
                r#"<div class="actions"><a class="btn primary" href="{}">{}</a></div>"#,
                html_escape(&a.href),
                html_escape(a.label)
            )
        })
        .unwrap_or_default();
    let body = format!(
        r#"<div class="card"><h1>{title}</h1><p>{message}</p>{action}<p class="ref">Reference: {code} · {status}</p></div>"#,
        title = html_escape(kind.title()),
        message = html_escape(kind.message()),
        code = kind.code(),
        status = kind.status().as_u16(),
    );
    shell(kind.status(), kind.title(), &body)
}

fn hidden(name: &str, value: &str) -> String {
    format!(
        r#"<input type="hidden" name="{name}" value="{}">"#,
        html_escape(value)
    )
}

/// What the consent page shows besides the request itself.
#[derive(Debug, Clone, Copy)]
pub struct ConsentView<'a> {
    pub email: Option<&'a str>,
    pub csrf: &'a str,
    pub mutations_enabled: bool,
    pub login_url: &'a str,
}

/// The S3 consent body. The client name is self-declared at registration, so it is
/// labelled "not verified" unless an administrator approved the client; the redirect
/// host is shown next to it either way.
pub fn consent_html(req: &AuthorizationRequest, client: &OauthClient, view: ConsentView) -> String {
    let fields = [
        hidden("client_id", &req.client_id),
        hidden("redirect_uri", &req.redirect_uri),
        hidden("scope", &req.scope),
        hidden("resource", &req.resource),
        hidden("code_challenge", &req.code_challenge),
        hidden("code_challenge_method", &req.code_challenge_method),
        hidden("state", req.state.as_deref().unwrap_or_default()),
        hidden("csrf", view.csrf),
    ]
    .join("\n");
    let drafts = if view.mutations_enabled {
        "<li><strong>Create and edit drafts</strong><span>Posts, categories, tags. Publishing follows your role.</span></li>"
    } else {
        ""
    };
    let not_you = Action::use_another_account(view.login_url, &req.to_query()).href;
    format!(
        r#"{steps}
<div class="card">
<div class="app"><strong>{name}</strong>{badge}</div>
<p class="muted">will return to {host}</p>
<h1>Allow this app to access your CMS?</h1>
<p>Signed in as <strong>{email}</strong> · <a href="{not_you}">Not you?</a></p>
<ul class="perms"><li><strong>Read content</strong><span>Posts, categories and tags</span></li>{drafts}</ul>
<p class="muted">Access lasts up to 8 hours. You can revoke it any time in Admin › Authorization.</p>
<form method="post" action="/oauth/authorize">
{fields}
<div class="actions"><button class="btn" type="submit" name="decision" value="deny">Deny</button><button class="btn primary" type="submit" name="decision" value="allow">Allow</button></div>
</form>
<details><summary>Technical details</summary><p>Scope <code>{scope}</code></p><p>Resource <code>{resource}</code></p><p>Redirect <code>{redirect}</code></p></details>
</div>"#,
        steps = steps(false),
        name = html_escape(&client.name),
        badge = if client.verified {
            r#"<span class="badge ok">verified by your admin</span>"#
        } else {
            r#"<span class="badge">not verified</span>"#
        },
        host = html_escape(&redirect_host(&req.redirect_uri)),
        email = html_escape(view.email.unwrap_or("your account")),
        not_you = html_escape(&not_you),
        scope = html_escape(&req.scope),
        resource = html_escape(&req.resource),
        redirect = html_escape(&req.redirect_uri),
    )
}

/// The S4 page (200): a 1 s meta refresh to the registered, validated forward URL plus
/// a "Return to app now" link to the same URL. The code is in the body, so the page is
/// never cached and never sent as a referrer.
pub fn granted_html(client_name: &str, forward_url: &str) -> Response {
    let url = html_escape(forward_url);
    let head = format!(r#"<meta http-equiv="refresh" content="1;url={url}">"#);
    let body = format!(
        r#"{steps}
<div class="card"><h1>Access granted</h1>
<p>Returning you to <strong>{name}</strong>…</p>
<p class="muted">You can close this tab once the app says it's connected.</p>
<div class="actions"><a class="btn primary" href="{url}">Return to app now</a></div></div>"#,
        steps = steps(true),
        name = html_escape(client_name),
    );
    let mut response = page(StatusCode::OK, "Access granted", &head, &body);
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(response: &Response, name: header::HeaderName) -> String {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string()
    }

    async fn body(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn request() -> AuthorizationRequest {
        AuthorizationRequest {
            response_type: "code".into(),
            client_id: "client-1".into(),
            redirect_uri: "http://127.0.0.1:5000/cb".into(),
            scope: "mcp:read".into(),
            resource: "https://cms.example/mcp".into(),
            code_challenge: "challenge".into(),
            code_challenge_method: "S256".into(),
            state: Some("st".into()),
        }
    }

    #[test]
    fn escapes_single_quotes_and_markup() {
        assert_eq!(
            html_escape(r#"<a href="x">'&"#),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;"
        );
    }

    #[test]
    fn redirect_host_for_web_and_app_uris() {
        assert_eq!(redirect_host("http://127.0.0.1:5000/cb?x=1"), "127.0.0.1");
        assert_eq!(redirect_host("com.example.app:/cb"), "com.example.app: app");
    }

    #[test]
    fn shell_sets_csp_and_anti_framing_headers_without_form_action() {
        let response = shell(StatusCode::OK, "t", "<p>x</p>");
        let csp = header(&response, header::CONTENT_SECURITY_POLICY);
        for part in [
            "default-src 'none'",
            "style-src 'unsafe-inline'",
            "frame-ancestors 'none'",
            "base-uri 'none'",
        ] {
            assert!(csp.contains(part), "{csp}");
        }
        assert!(!csp.contains("form-action"));
        assert_eq!(header(&response, header::X_FRAME_OPTIONS), "DENY");
        assert!(header(&response, header::CONTENT_TYPE).starts_with("text/html"));
    }

    #[tokio::test]
    async fn script_in_client_name_is_escaped() {
        let client = OauthClient {
            name: "<script>x</script>".into(),
            redirect_uris: vec![],
            first_party: false,
            verified: false,
        };
        let view = ConsentView {
            email: Some("w@example.com"),
            csrf: "c",
            mutations_enabled: false,
            login_url: "/admin/login",
        };
        let html = consent_html(&request(), &client, view);
        assert!(html.contains("Admin › Authorization."));
        assert!(!html.contains("MCP connect"));
        assert!(html.contains(">not verified<"));
        let verified = OauthClient {
            verified: true,
            ..client.clone()
        };
        let verified_html = consent_html(&request(), &verified, view);
        assert!(verified_html.contains(">verified by your admin<"));
        assert!(!verified_html.contains("not verified"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;x&lt;/script&gt;"));
        let granted = granted_html("<script>y</script>", "http://127.0.0.1/cb?code=a&state=\"b");
        assert_eq!(header(&granted, header::CACHE_CONTROL), "no-store");
        assert_eq!(header(&granted, header::REFERRER_POLICY), "no-referrer");
        let granted = body(granted).await;
        assert!(!granted.contains("<script>y"));
        assert!(granted.contains("code=a&amp;state=&quot;b"));
    }

    #[tokio::test]
    async fn each_error_kind_has_its_status_and_title() {
        for (kind, status) in [
            (ErrorKind::InvalidLink, 400),
            (ErrorKind::NoAccess, 403),
            (ErrorKind::PageExpired, 403),
            (ErrorKind::SignInExpired, 401),
            (ErrorKind::TooMany, 429),
            (ErrorKind::ServerError, 500),
        ] {
            let response = error_page(kind, None);
            assert_eq!(response.status().as_u16(), status);
            assert_eq!(header(&response, header::X_FRAME_OPTIONS), "DENY");
            let html = body(response).await;
            assert!(html.contains(&html_escape(kind.title())), "{html}");
            assert!(html.contains(&format!("Reference: {} · {status}", kind.code())));
        }
    }

    #[test]
    fn action_hrefs_never_target_the_redirect_uri() {
        let req = request();
        let query = req.to_query();
        for action in [
            Action::sign_in_again("/admin/login", &format!("/oauth/authorize?{query}")),
            Action::use_another_account("/admin/login", &query),
            Action::retry(&query),
        ] {
            assert!(
                !action.href.starts_with(&req.redirect_uri),
                "{}",
                action.href
            );
            assert!(
                action
                    .href
                    .starts_with("/admin/login?from=%2Foauth%2Fauthorize%3F")
                    || action.href.starts_with("/oauth/authorize?"),
                "{}",
                action.href
            );
            assert!(!action.href.contains("http://"), "{}", action.href);
        }
        assert!(Action::use_another_account("/admin/login", &query)
            .href
            .ends_with("&switch=1"));
    }
}
