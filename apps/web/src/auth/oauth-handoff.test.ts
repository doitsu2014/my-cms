import { afterEach, describe, expect, it, vi } from 'vitest';
import { isOAuthAuthorizeReturn, submitOAuthHandoff } from './oauth-handoff';

describe('isOAuthAuthorizeReturn', () => {
  it('accepts only a relative /oauth/authorize? path', () => {
    expect(isOAuthAuthorizeReturn('/oauth/authorize?x=1')).toBe(true);
    expect(isOAuthAuthorizeReturn('//evil.example/oauth/authorize?')).toBe(false);
    expect(isOAuthAuthorizeReturn('https://evil.example/oauth/authorize?')).toBe(false);
    expect(isOAuthAuthorizeReturn('/admin')).toBe(false);
    expect(isOAuthAuthorizeReturn('/oauth/authorize')).toBe(false);
    expect(isOAuthAuthorizeReturn(null)).toBe(false);
  });
});

describe('submitOAuthHandoff', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    document.body.innerHTML = '';
  });

  it('submits a POST form to <base>/oauth/session with the token and return path', () => {
    const submit = vi.spyOn(HTMLFormElement.prototype, 'submit').mockImplementation(() => {});
    const form = submitOAuthHandoff('https://cms.example/', 'jwt-value', '/oauth/authorize?x=1');

    expect(submit).toHaveBeenCalledTimes(1);
    expect(form.method.toLowerCase()).toBe('post');
    expect(form.action).toBe('https://cms.example/oauth/session');
    expect(document.body.contains(form)).toBe(true);
    const fields = Object.fromEntries(
      Array.from(form.querySelectorAll('input')).map((i) => [i.name, i.value]),
    );
    expect(fields).toEqual({ access_token: 'jwt-value', return_to: '/oauth/authorize?x=1' });
  });
});
