// A small CMS client for what the browser does not do in this check: the old upload route, and making a package.
import { createHash, randomBytes, randomUUID } from 'node:crypto';
import { createReadStream, createWriteStream, statSync } from 'node:fs';
import http from 'node:http';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { setTimeout as sleep } from 'node:timers/promises';

const BACKUP_DEADLINE_MS = 180_000;

async function expectStatus(response, status, what) {
  if (response.status === status) return response;
  const { reason_code: reason = 'no reason code' } = await response.json().catch(() => ({}));
  throw new Error(`${what}: expected HTTP ${status}, got ${response.status} (${reason})`);
}

/** Signs in as the web admin does: Supabase token, CMS session cookie, authorization code with PKCE, CMS token. */
export async function signIn({ apiUrl, origin, supabaseToken }) {
  const verifier = randomBytes(32).toString('base64url');
  const redirectUri = `${origin}/admin/auth/callback`;
  const query = new URLSearchParams({
    response_type: 'code', client_id: 'cms-admin', redirect_uri: redirectUri, state: randomUUID(),
    code_challenge: createHash('sha256').update(verifier).digest('base64url'), code_challenge_method: 'S256',
  });
  const session = await expectStatus(await fetch(`${apiUrl}/oauth/session`, {
    method: 'POST', redirect: 'manual', headers: { Origin: origin },
    body: new URLSearchParams({ access_token: supabaseToken, return_to: `/oauth/authorize?${query}` }),
  }), 303, 'open a session');
  const cookie = session.headers.get('set-cookie').split(';')[0];
  const authorized = await expectStatus(await fetch(`${apiUrl}${session.headers.get('location')}`, {
    redirect: 'manual', headers: { Cookie: cookie },
  }), 307, 'authorize');
  const code = new URL(authorized.headers.get('location')).searchParams.get('code');
  const token = await expectStatus(await fetch(`${apiUrl}/oauth/token`, {
    method: 'POST',
    body: new URLSearchParams({
      grant_type: 'authorization_code', client_id: 'cms-admin', redirect_uri: redirectUri, code, code_verifier: verifier,
    }),
  }), 200, 'get a token');
  return (await token.json()).access_token;
}

/** Lets the CMS make a backup and saves its package. */
export async function downloadNewBackup({ apiUrl, token, instanceId, file }) {
  const headers = { Authorization: `Bearer ${token}` };
  const created = await expectStatus(await fetch(`${apiUrl}/backup/jobs`, {
    method: 'POST',
    headers: { ...headers, 'Content-Type': 'application/json', 'Idempotency-Key': randomUUID() },
    body: JSON.stringify({ instance_id: instanceId }),
  }), 202, 'start a backup');
  let { job } = await created.json();
  const deadline = Date.now() + BACKUP_DEADLINE_MS;
  while (['queued', 'running'].includes(job.status) && Date.now() < deadline) {
    await sleep(500);
    const read = await expectStatus(await fetch(`${apiUrl}/backup/jobs/${job.id}`, { headers }), 200, 'read the backup');
    ({ job } = await read.json());
  }
  if (job.status !== 'succeeded') throw new Error(`the backup ended as ${job.status}, reason ${job.reason_code}`);
  const zip = await expectStatus(await fetch(`${apiUrl}/backup/jobs/${job.id}/download`, { headers }), 200, 'download');
  await pipeline(Readable.fromWeb(zip.body), createWriteStream(file));
}

/** `POST /backup/packages`: the whole file in one request. Says what happened; never throws for a refusal. */
export function uploadInOneRequest({ url, token, instanceId, file }) {
  const startedAt = Date.now();
  let sentBytes = 0;
  return new Promise((resolve) => {
    const finish = (outcome) => {
      resolve({ ...outcome, sentBytes, seconds: (Date.now() - startedAt) / 1000 });
      body.destroy();
      request.destroy();
    };
    const request = http.request(`${url}/backup/packages?target=${instanceId}`, {
      method: 'POST',
      agent: false,
      headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/zip', 'Content-Length': statSync(file).size },
    }, async (response) => {
      const text = await response.toArray().then((chunks) => Buffer.concat(chunks).toString(), () => '');
      finish({ status: response.statusCode, server: response.headers.server, body: text });
    });
    const body = createReadStream(file);
    body.on('data', (chunk) => { sentBytes += chunk.length; });
    // An early refusal can break the sending before the answer is read, so give the answer a moment.
    request.on('error', (error) => setTimeout(() => finish({ status: null, error: error.code }), 1000));
    body.pipe(request);
  });
}
