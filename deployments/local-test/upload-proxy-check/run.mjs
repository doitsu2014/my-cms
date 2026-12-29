#!/usr/bin/env node
// Uploads a backup package of 110 to 130 MB through nginx and Traefik, in one request and in the Restore tab.
// See README.md for the settings. Exits with 1 when an expectation is not met.
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { downloadNewBackup, signIn, uploadInOneRequest } from './cms-client.mjs';
import {
  Cleanup, createDatabase, folderWithPgDump, freePort, makeWorkDir, newSecret, renderTemplate, runSql, startProgram,
  waitForHttp, writePrivateFile,
} from './local-stack.mjs';
import { launchBrowser, uploadInRestoreTab } from './restore-tab.mjs';
import { startSlowRelay } from './slow-relay.mjs';
import { startWebAndLoginStub, supabaseLogin } from './web-and-login-stub.mjs';

const REPOSITORY = path.resolve(import.meta.dirname, '../../..');
const INSTANCE = { id: 'local-1', label: 'Local test instance' };
/** Random bytes in the database. The dump writes them as compressed text, which makes the package a little larger. */
const PAYLOAD_BYTES = 104_000_000;
const PACKAGE_MIN_BYTES = 110_000_000;
const PACKAGE_MAX_BYTES = 130_000_000;
const SLOW_BYTES_PER_SECOND = 1_250_000;
const FAST_TIMEOUT_MS = 120_000;
const SLOW_TIMEOUT_MS = 300_000;
const API_LOG_WAIT_MS = 2_000;

function absolutePath(name, fallback) {
  const value = process.env[name] ?? fallback;
  if (!value) throw new Error(`${name} is not set; see README.md`);
  if (value.includes('/')) return path.resolve(value);
  const found = (process.env.PATH ?? '').split(path.delimiter).map((dir) => path.join(dir, value)).find(existsSync);
  if (!found) throw new Error(`${name}: ${value} is not on PATH`);
  return found;
}

function readSettings() {
  if (!process.env.PG_URL) throw new Error('PG_URL is not set; see README.md');
  return {
    pgUrl: process.env.PG_URL,
    api: absolutePath('API_BIN', path.join(REPOSITORY, 'apps/api/target/release/my-cms-api')),
    webApp: absolutePath('WEB_APP', path.join(REPOSITORY, 'apps/web')),
    nginx: absolutePath('NGINX_BIN', 'nginx'),
    traefik: absolutePath('TRAEFIK_BIN', 'traefik'),
    psql: absolutePath('PSQL_BIN', 'psql'),
    pgDump: absolutePath('PG_DUMP_BIN', 'pg_dump'),
    outDir: absolutePath('OUT_DIR', path.join(process.cwd(), 'upload-proxy-check-output')),
    filePrefix: process.env.OUT_PREFIX ?? '',
  };
}

/** Prints and keeps every line. A line with a secret in it is a failure, and is not printed. */
class Report {
  #lines = [];
  #secrets = new Set();
  failures = 0;

  hide(...secrets) { for (const secret of secrets) this.#secrets.add(secret); }

  line(text = '') {
    const leaks = [...this.#secrets].some((secret) => text.includes(secret));
    if (leaks) this.failures += 1;
    const shown = leaks ? '[line with a secret removed] FAIL' : text;
    this.#lines.push(shown);
    console.log(shown);
  }

  expect(passed, text) {
    if (!passed) this.failures += 1;
    this.line(`${passed ? 'PASS' : 'FAIL'}  ${text}`);
  }

  save(file) { writeFileSync(file, `${this.#lines.join('\n')}\n`); }
}

const megabytes = (bytes) => `${(bytes / 1e6).toFixed(2)} MB`;

function describeOutcome({ status, server, error, sentBytes, seconds }) {
  const answer = status ? `HTTP ${status}, Server header "${server ?? 'none'}"` : `no HTTP answer, connection error ${error}`;
  return `${answer}, after ${seconds.toFixed(1)} s, ${megabytes(sentBytes)} given to the connection`;
}

function firstLine(command, args) {
  const { stdout, stderr } = spawnSync(command, args, { encoding: 'utf8' });
  return `${stdout}${stderr}`.trim().split('\n')[0];
}

class Check {
  constructor(settings, report, cleanup) {
    Object.assign(this, { settings, report, cleanup });
    this.workDir = makeWorkDir(cleanup);
    this.user = {
      id: randomUUID(), email: 'admin@example.com', aud: 'authenticated', role: 'authenticated',
      app_metadata: { roles: ['my-headless-cms-administrator'] }, user_metadata: {},
    };
    this.login = { email: this.user.email, password: newSecret() };
    this.keys = { encryption: newSecret(), oauth: newSecret(), mcp: newSecret(), jwt: newSecret(), service: newSecret() };
    report.hide(this.login.password, ...Object.values(this.keys));
    this.packageFile = path.join(this.workDir, 'package.zip');
  }

  async prepare() {
    const { settings, cleanup, workDir, keys } = this;
    this.databaseUrl = createDatabase(cleanup, settings.psql, settings.pgUrl);
    this.searchPath = folderWithPgDump(workDir, settings.pgDump);
    this.webPort = await freePort();
    this.stub = await startWebAndLoginStub({
      port: this.webPort, webDist: path.join(settings.webApp, 'dist'), user: this.user,
      password: this.login.password, jwtSecret: keys.jwt, serviceKey: keys.service,
    });
    cleanup.add(() => { this.stub.server.close(); this.stub.server.closeAllConnections(); });
    this.browser = await launchBrowser(settings.webApp);
    cleanup.add(() => this.browser.close());
  }

  /** The release API, reachable for a browser at `origin`. */
  async startApi(origin) {
    const { workDir, keys, webPort, databaseUrl } = this;
    const port = await freePort();
    const stubUrl = `http://127.0.0.1:${webPort}`;
    const instances = [{
      ...INSTANCE, environment: 'local', db_url: databaseUrl, storage_url: `${stubUrl}/storage/v1`,
      service_role_key: keys.service, app_schemas: ['public'],
    }];
    // Only these variables, and outside the repository: no developer setting or .env file is used.
    const env = {
      PATH: `${this.searchPath}${path.delimiter}${process.env.PATH}`,
      DATABASE_URL: databaseUrl,
      SUPABASE_URL: stubUrl, SUPABASE_INTERNAL_URL: stubUrl, SUPABASE_SERVICE_ROLE_KEY: keys.service,
      SUPABASE_JWT_SECRET: keys.jwt, AUTHORIZATION_AUDIENCE: 'authenticated',
      MEDIA_BUCKET: 'media', MEDIA_BASE_URL: `${origin}/media`,
      MCP_CREDENTIAL_HMAC_KEY: keys.mcp, OAUTH_SECRET_KEY: keys.oauth,
      OAUTH_ISSUER: origin, MCP_RESOURCE_URL: `${origin}/mcp`,
      HOST: '127.0.0.1', PORT: String(port), RUST_LOG: 'info',
      CMS_ENCRYPTION_KEY_FILE: writePrivateFile(workDir, 'cms.key', keys.encryption),
      BACKUP_ENABLED: 'true', BACKUP_STORAGE_ROOT: path.join(workDir, 'storage'),
      BACKUP_INSTANCES_FILE: writePrivateFile(workDir, 'instances.json', JSON.stringify(instances)),
      BACKUP_ALLOWED_ORIGINS: origin,
      // The deployed values. The part route must not be cut by the first one.
      BACKUP_REQUEST_TIMEOUT_SECS: '30', BACKUP_MAX_HEADER_BYTES: '16384',
    };
    const program = startProgram(this.cleanup, {
      command: this.settings.api, env, cwd: workDir, log: path.join(workDir, 'api.log'),
    });
    const url = `http://127.0.0.1:${port}`;
    await waitForHttp(`${url}/health`, program, 'the API');
    this.stub.serveOrigin(origin);
    const supabaseToken = supabaseLogin(this.user, this.keys.jwt).access_token;
    const token = await signIn({ apiUrl: url, origin, supabaseToken });
    this.report.hide(supabaseToken, token);
    return { url, port, token, stop: program.stop };
  }

  async startProxy(command, args, port) {
    const program = startProgram(this.cleanup, {
      command, args, env: { PATH: process.env.PATH }, cwd: this.workDir, log: path.join(this.workDir, 'proxy.log'),
    });
    await waitForHttp(`http://127.0.0.1:${port}/config.js`, program, 'the proxy');
    return program;
  }

  /** A real package: the CMS backs up a database filled with random test bytes. (`jit` needs LLVM, which not every server has.) */
  async makePackage(api) {
    runSql(this.settings.psql, this.databaseUrl, `
      SET jit = off;
      CREATE TABLE public.upload_proxy_check_payload AS
      SELECT row_number, (SELECT string_agg(sha256(convert_to(random()::text || row_number || n, 'UTF8')), ''::bytea)
                          FROM generate_series(1, 32768) n) AS payload
      FROM generate_series(1, ${Math.ceil(PAYLOAD_BYTES / (32768 * 32))}) row_number;`);
    await downloadNewBackup({ apiUrl: api.url, token: api.token, instanceId: INSTANCE.id, file: this.packageFile });
    this.packageBytes = statSync(this.packageFile).size;
    this.report.expect(
      this.packageBytes >= PACKAGE_MIN_BYTES && this.packageBytes <= PACKAGE_MAX_BYTES,
      `the CMS made a backup package of ${this.packageBytes} bytes (110 to 130 MB wanted)`,
    );
  }

  oldRoute(url, token) {
    return uploadInOneRequest({ url, token, instanceId: INSTANCE.id, file: this.packageFile });
  }

  async restoreTab(run, origin, timeout) {
    const { settings, report } = this;
    const result = await uploadInRestoreTab({
      browser: this.browser, origin, login: this.login, instanceLabel: INSTANCE.label, file: this.packageFile, timeout,
      picture: (name) => path.join(settings.outDir, `${settings.filePrefix}${run}-${name}.png`),
    });
    report.expect(/^[0-9a-f-]{36}$/.test(result.reference), `Restore tab: package reference ${result.reference} after ${result.seconds.toFixed(1)} s`);
    report.expect(result.preflight.endsWith('Preflight passed'), `Restore tab, next step: ${result.preflight}`);
    return result;
  }

  accessLog() { return readFileSync(path.join(this.workDir, 'proxy-access.log'), 'utf8').trim().split('\n'); }

  /** The reason and size the API logs for each failed upload. It can log a moment after the proxy answered. */
  async failedUploadsInApiLog() {
    await sleep(API_LOG_WAIT_MS);
    return readFileSync(path.join(this.workDir, 'api.log'), 'utf8').split('\n')
      .filter((line) => line.includes('"bytes_received"'))
      .map((line) => JSON.parse(line).fields);
  }

  async runNginx() {
    const { settings, report, workDir, webPort } = this;
    const port = await freePort();
    const origin = `http://localhost:${port}`;
    const api = await this.startApi(origin);
    await this.makePackage(api);

    report.line();
    report.line(`Run 1: ${firstLine(settings.nginx, ['-v'])}, client_max_body_size 100m`);
    const config = renderTemplate('nginx.conf', workDir, { WORK_DIR: workDir, PROXY_PORT: port, API_PORT: api.port, WEB_PORT: webPort });
    const proxy = await this.startProxy(settings.nginx, ['-p', workDir, '-e', path.join(workDir, 'nginx-error.log'), '-c', config], port);

    const old = await this.oldRoute(origin, api.token);
    report.expect(old.status === 413, `old route, one request: ${describeOutcome(old)}`);
    report.expect(!old.body?.includes('reason_code'), 'the 413 comes from nginx: its body has no CMS reason code');
    await this.restoreTab('nginx', origin, FAST_TIMEOUT_MS);

    const parts = this.accessLog().map((line) => line.split(' ')).filter(([, method]) => method === 'PUT');
    const largest = Math.max(...parts.map(([, , , bytes]) => Number(bytes)));
    report.expect(
      parts.length > 1 && parts.every(([status]) => status === '200'),
      `nginx log: ${parts.length} part requests, all 200, the largest ${largest} bytes`,
    );
    await proxy.stop();
    await api.stop();
  }

  async runTraefik() {
    const { settings, report, workDir, webPort } = this;
    const [proxyPort, slowPort] = [await freePort(), await freePort()];
    const origin = `http://localhost:${slowPort}`;
    const api = await this.startApi(origin);

    report.line();
    const version = firstLine(settings.traefik, ['version']);
    report.line(`Run 2: Traefik, ${version.replace(/\s+/g, ' ')}, default time limits, client slowed to ${megabytes(SLOW_BYTES_PER_SECOND)}/s`);
    report.expect(/^Version:\s+3\.3\./.test(version), 'Traefik is a 3.3 release');
    writeFileSync(path.join(workDir, 'proxy-access.log'), '');
    const values = { WORK_DIR: workDir, PROXY_PORT: proxyPort, API_PORT: api.port, WEB_PORT: webPort };
    renderTemplate('traefik-routes.yaml', workDir, values);
    const config = renderTemplate('traefik.yaml', workDir, values);
    const proxy = await this.startProxy(settings.traefik, [`--configFile=${config}`], proxyPort);
    const relay = await startSlowRelay({ port: slowPort, targetPort: proxyPort, bytesPerSecond: SLOW_BYTES_PER_SECOND });
    this.cleanup.add(() => relay.close());

    const old = await this.oldRoute(origin, api.token);
    report.line(`RECORD  old route, one request (would need ${(this.packageBytes / SLOW_BYTES_PER_SECOND).toFixed(0)} s): ${describeOutcome(old)}`);
    if (old.body) report.line(`RECORD  answer body: ${old.body.trim().slice(0, 300)}`);
    for (const line of this.accessLog().filter((entry) => entry.includes('/backup/packages'))) {
      const { DownstreamStatus, OriginStatus, Duration, RequestContentSize } = JSON.parse(line);
      report.line(`RECORD  Traefik log: status ${DownstreamStatus}, API status ${OriginStatus}, ${(Duration / 1e9).toFixed(1)} s, ${RequestContentSize} bytes read`);
    }
    for (const { message, reason, bytes_received: received } of await this.failedUploadsInApiLog()) {
      report.line(`RECORD  API log: ${message}, reason ${reason}, ${received} bytes received`);
    }

    const { seconds } = await this.restoreTab('traefik-slow', origin, SLOW_TIMEOUT_MS);
    report.expect(seconds > 60, 'the slow upload in parts took longer than 60 s in total');
    const parts = this.accessLog().map((line) => JSON.parse(line)).filter(({ RequestMethod }) => RequestMethod === 'PUT');
    const slowest = Math.max(...parts.map(({ Duration }) => Duration)) / 1e9;
    report.expect(
      parts.length > 1 && parts.every(({ DownstreamStatus }) => DownstreamStatus === 200),
      `Traefik log: ${parts.length} part requests, all 200, the slowest ${slowest.toFixed(1)} s`,
    );
    await proxy.stop();
    await api.stop();
  }
}

const cleanup = new Cleanup();
for (const signal of ['SIGINT', 'SIGTERM']) {
  process.once(signal, () => cleanup.run().finally(() => process.exit(1)));
}

const report = new Report();
let settings;
try {
  settings = readSettings();
  mkdirSync(settings.outDir, { recursive: true });
  const check = new Check(settings, report, cleanup);
  report.line('Upload of a backup package through real proxies (AC10). Generated test data only.');
  await check.prepare();
  await check.runNginx();
  await check.runTraefik();
} catch (error) {
  report.expect(false, `stopped: ${error.message}`);
} finally {
  await cleanup.run();
}
report.line();
report.line(report.failures === 0 ? 'Result: all expectations met' : `Result: ${report.failures} expectation(s) not met`);
if (settings) report.save(path.join(settings.outDir, `${settings.filePrefix}output.txt`));
if (report.failures > 0) process.exitCode = 1;
