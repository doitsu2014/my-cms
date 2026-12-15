//! Server-rendered consent and error pages (minimal HTML, no external assets).

use super::authorize::AuthorizationRequest;
use super::store::OauthClient;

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

fn hidden(name: &str, value: &str) -> String {
    format!(
        r#"<input type="hidden" name="{name}" value="{}">"#,
        html_escape(value)
    )
}

/// The consent form. The client name is self-declared at registration, so it is
/// labelled as such and the redirect host is shown next to it.
pub fn consent_html(req: &AuthorizationRequest, client: &OauthClient, csrf: &str) -> String {
    let fields = [
        hidden("client_id", &req.client_id),
        hidden("redirect_uri", &req.redirect_uri),
        hidden("scope", &req.scope),
        hidden("resource", &req.resource),
        hidden("code_challenge", &req.code_challenge),
        hidden("code_challenge_method", &req.code_challenge_method),
        hidden("state", req.state.as_deref().unwrap_or_default()),
        hidden("csrf", csrf),
    ]
    .join("\n");
    format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><title>Allow MCP access</title></head>
<body>
<h1>Allow MCP access</h1>
<p>Client <strong>{name}</strong> (name declared by the client, not verified) wants <code>{scope}</code> on <code>{resource}</code>.</p>
<p>After your decision you are sent back to <strong>{host}</strong>.</p>
<form method="post" action="/oauth/authorize">
{fields}
<button type="submit" name="decision" value="allow">Allow</button>
<button type="submit" name="decision" value="deny">Deny</button>
</form>
</body></html>"#,
        name = html_escape(&client.name),
        scope = html_escape(&req.scope),
        resource = html_escape(&req.resource),
        host = html_escape(&redirect_host(&req.redirect_uri)),
    )
}

/// A plain error page (no redirect).
pub fn error_html(title: &str, detail: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><title>{title}</title></head>
<body><h1>{title}</h1><p>{detail}</p></body></html>"#,
        title = html_escape(title),
        detail = html_escape(detail),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
