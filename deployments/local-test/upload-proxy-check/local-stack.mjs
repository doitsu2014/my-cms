// Starts and removes what the check needs: a database, the CMS API, a proxy and temporary files.
import { spawn, spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { mkdirSync, mkdtempSync, openSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const START_DEADLINE_MS = 60_000;
const STOP_GRACE_MS = 5_000;

/** Undoes everything, in reverse order. */
export class Cleanup {
  #steps = [];

  add(step) { this.#steps.push(step); }

  async run() {
    for (const step of this.#steps.splice(0).reverse()) {
      try {
        await step();
      } catch (error) {
        console.error(`cleanup: ${error.message}`);
        process.exitCode = 1;
      }
    }
  }
}

export const newSecret = () => randomBytes(32).toString('base64');

export async function freePort() {
  const server = net.createServer();
  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve));
  const { port } = server.address();
  await new Promise((resolve) => server.close(resolve));
  return port;
}

export function makeWorkDir(cleanup) {
  const dir = mkdtempSync(path.join(tmpdir(), 'upload-proxy-check-'));
  cleanup.add(() => {
    if (process.env.KEEP_WORK_DIR === '1') console.error(`kept for reading: ${dir}`);
    else rmSync(dir, { recursive: true, force: true });
  });
  return dir;
}

export function writePrivateFile(dir, name, content) {
  const file = path.join(dir, name);
  writeFileSync(file, content, { mode: 0o600 });
  return file;
}

export function renderTemplate(name, dir, values) {
  const template = readFileSync(path.join(import.meta.dirname, `${name}.template`), 'utf8');
  const text = template.replace(/\$\{(\w+)\}/g, (_, key) => {
    if (!(key in values)) throw new Error(`${name}: no value for ${key}`);
    return values[key];
  });
  return writePrivateFile(dir, name, text);
}

/** Runs a program until `stop`. Its output goes to `log`, never to the report. */
export function startProgram(cleanup, { command, args = [], env = {}, cwd, log }) {
  const out = openSync(log, 'a');
  const child = spawn(command, args, { cwd, env, stdio: ['ignore', out, out] });
  const exited = new Promise((resolve) => {
    child.once('exit', resolve);
    child.once('error', resolve);
  });
  const stop = async () => {
    if (child.exitCode !== null || child.signalCode !== null || !child.pid) return;
    child.kill('SIGTERM');
    const forced = setTimeout(() => child.kill('SIGKILL'), STOP_GRACE_MS);
    await exited;
    clearTimeout(forced);
  };
  cleanup.add(stop);
  return { stop, running: () => Boolean(child.pid) && child.exitCode === null && child.signalCode === null };
}

export async function waitForHttp(url, program, name) {
  const deadline = Date.now() + START_DEADLINE_MS;
  while (program.running() && Date.now() < deadline) {
    const response = await fetch(url).catch(() => null);
    if (response?.ok) return;
    await sleep(200);
  }
  throw new Error(`${name} did not start; run with KEEP_WORK_DIR=1 and read its log`);
}

/** Connection settings as variables, so the password is not on a command line. */
function connectionVariables(databaseUrl) {
  const url = new URL(databaseUrl);
  return {
    PGHOST: url.hostname, PGPORT: url.port || '5432', PGDATABASE: url.pathname.slice(1),
    PGUSER: decodeURIComponent(url.username), PGPASSWORD: decodeURIComponent(url.password),
  };
}

export function runSql(psql, databaseUrl, sql) {
  const result = spawnSync(psql, ['-X', '-q', '-v', 'ON_ERROR_STOP=1'], {
    input: sql, encoding: 'utf8', env: { ...process.env, ...connectionVariables(databaseUrl) },
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`psql: ${result.stderr.trim()}`);
}

/** A new database with the empty Supabase tables that a backup reads. */
export function createDatabase(cleanup, psql, serverUrl) {
  const name = `upload_proxy_check_${randomBytes(6).toString('hex')}`;
  const url = new URL(serverUrl);
  url.pathname = '/postgres';
  runSql(psql, url.href, `CREATE DATABASE ${name}`);
  cleanup.add(() => runSql(psql, url.href, `DROP DATABASE ${name} WITH (FORCE)`));
  const database = new URL(serverUrl);
  database.pathname = `/${name}`;
  runSql(psql, database.href, readFileSync(path.join(import.meta.dirname, 'supabase-tables.sql'), 'utf8'));
  return database.href;
}

/** The backup calls `pg_dump` from `PATH`. */
export function folderWithPgDump(workDir, pgDump) {
  const dir = path.join(workDir, 'bin');
  mkdirSync(dir);
  symlinkSync(pgDump, path.join(dir, 'pg_dump'));
  return dir;
}
