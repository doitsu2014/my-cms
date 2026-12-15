/**
 * Browser sign-in handoff to the CMS OAuth server (MCP authorization).
 *
 * When an MCP client sends a signed-out user to `/oauth/authorize`, the server
 * redirects to `/admin/login?from=/oauth/authorize?...`. After sign-in the login
 * page posts the GoTrue access token to `POST <issuer>/oauth/session`, which sets
 * a short-lived HttpOnly cookie scoped to `/oauth` and redirects back to the
 * authorization request (consent page).
 */

import { config } from '@/config/runtime-config';

const AUTHORIZE_RETURN_PREFIX = '/oauth/authorize?';

/** True only for a relative `/oauth/authorize?...` path (never another origin). */
export function isOAuthAuthorizeReturn(from: string | null | undefined): from is string {
  return typeof from === 'string' && from.startsWith(AUTHORIZE_RETURN_PREFIX);
}

/** OAuth server origin: `PUBLIC_OAUTH_ISSUER_URL`, else the REST API URL, else same origin. */
export function oauthHandoffBase(): string {
  const cfg = config();
  return (cfg.oauthIssuerUrl || cfg.restApiUrl || '').replace(/\/+$/, '');
}

/**
 * Create and submit a hidden POST form to `<base>/oauth/session`. A top-level form
 * navigation (not `fetch`) so the server's `Set-Cookie` and 303 apply to the browser.
 */
export function submitOAuthHandoff(
  base: string,
  accessToken: string,
  from: string,
): HTMLFormElement {
  const form = document.createElement('form');
  form.method = 'POST';
  form.action = `${base.replace(/\/+$/, '')}/oauth/session`;
  form.hidden = true;
  for (const [name, value] of [
    ['access_token', accessToken],
    ['return_to', from],
  ]) {
    const input = document.createElement('input');
    input.type = 'hidden';
    input.name = name;
    input.value = value;
    form.appendChild(input);
  }
  document.body.appendChild(form);
  form.submit();
  return form;
}
