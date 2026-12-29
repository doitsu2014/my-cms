// Serves the built web app and stands in for Supabase: password login, role lookup and an empty Storage.
// The CMS itself is not stubbed: it checks the login token and issues its own session.
import { createHmac } from 'node:crypto';
import { createReadStream, statSync } from 'node:fs';
import http from 'node:http';
import path from 'node:path';

const CONTENT_TYPES = {
  '.css': 'text/css', '.html': 'text/html', '.js': 'text/javascript', '.svg': 'image/svg+xml', '.woff2': 'font/woff2',
};
const LOGIN_SECONDS = 3600;

const base64url = (value) => Buffer.from(JSON.stringify(value)).toString('base64url');

/** What Supabase Auth answers to a correct password. */
export function supabaseLogin(user, jwtSecret) {
  const now = Math.floor(Date.now() / 1000);
  const claims = {
    sub: user.id, email: user.email, aud: 'authenticated', role: 'authenticated',
    iat: now, exp: now + LOGIN_SECONDS, app_metadata: user.app_metadata, user_metadata: {},
  };
  const signed = `${base64url({ alg: 'HS256', typ: 'JWT' })}.${base64url(claims)}`;
  const signature = createHmac('sha256', jwtSecret).update(signed).digest('base64url');
  return {
    access_token: `${signed}.${signature}`, token_type: 'bearer', expires_in: LOGIN_SECONDS,
    expires_at: claims.exp, refresh_token: 'not-used', user,
  };
}

export function startWebAndLoginStub({ port, webDist, user, password, jwtSecret, serviceKey }) {
  // Set for each run: the browser reaches everything through the proxy of that run.
  let origin = '';

  const sendJson = (response, status, body) => {
    response.writeHead(status, { 'Content-Type': 'application/json' });
    response.end(JSON.stringify(body));
  };

  const sendFile = (response, pathname) => {
    const wanted = path.join(webDist, path.normalize(decodeURIComponent(pathname)));
    const exists = statSync(wanted, { throwIfNoEntry: false })?.isFile();
    const file = exists ? wanted : path.join(webDist, 'index.html');
    response.writeHead(200, { 'Content-Type': CONTENT_TYPES[path.extname(file)] ?? 'application/octet-stream' });
    createReadStream(file).pipe(response);
  };

  const answer = async (request, response) => {
    const { pathname } = new URL(request.url, 'http://stub');
    if (pathname === '/auth/v1/token' && request.method === 'POST') {
      const login = JSON.parse(Buffer.concat(await request.toArray()).toString());
      const accepted = login.email === user.email && login.password === password;
      return accepted
        ? sendJson(response, 200, supabaseLogin(user, jwtSecret))
        : sendJson(response, 400, { error_code: 'invalid_credentials', msg: 'Invalid login credentials' });
    }
    const fromTheCms = request.headers.authorization === `Bearer ${serviceKey}`;
    if (pathname === `/auth/v1/admin/users/${user.id}`) {
      return fromTheCms ? sendJson(response, 200, user) : sendJson(response, 401, {});
    }
    if (pathname === '/storage/v1/bucket') {
      return fromTheCms ? sendJson(response, 200, []) : sendJson(response, 401, {});
    }
    if (pathname === '/config.js') {
      const config = {
        supabaseUrl: origin, supabaseAnonKey: 'test-anon-key', restApiUrl: origin,
        graphqlApiUrl: `${origin}/posts/graphql/mutable`,
      };
      response.writeHead(200, { 'Content-Type': 'text/javascript' });
      return response.end(`window.__APP_CONFIG__ = ${JSON.stringify(config)};`);
    }
    return sendFile(response, pathname);
  };

  const server = http.createServer((request, response) => {
    answer(request, response).catch(() => response.destroy());
  });
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', () => resolve({
      server,
      serveOrigin: (value) => { origin = value; },
    }));
  });
}
