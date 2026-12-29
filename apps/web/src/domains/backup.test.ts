import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BackupApiError,
  backupInstancesResponseSchema,
  backupJobListResponseSchema,
  backupJobSchema,
  backupJobStatusSchema,
  backupStatusSchema,
  createBackupJob,
  downloadBackupPackage,
  getBackupJob,
  getBackupStatus,
  isTerminalBackupJobStatus,
  listBackupInstances,
  listBackupJobs,
  runBackupPreflight,
  startBackupRestore,
  cancelBackupUpload,
  uploadBackupPackage,
  type BackupUploadOptions,
} from './backup';
import { clearTokens, storeTokens } from '@/auth/admin-oauth';

vi.mock('@/config/runtime-config', () => ({
  config: () => ({ restApiUrl: 'https://api.example.test/', graphqlApiUrl: '', supabaseUrl: '', supabaseAnonKey: '' }),
}));

const JOB_ID = '0b6f0f0e-6a9c-4f51-8f3c-3d2a1c9e7a10';

const queuedJob = {
  id: JOB_ID,
  instance_id: 'local-1',
  instance_label: 'Local development instance',
  operation: 'backup_db_slice',
  status: 'queued',
  reason_code: null,
  step: null,
  package_id: null,
  warnings: 0,
  recovery_point_id: null,
  synthetic: false,
  download_eligible: false,
  components: [],
  progress: null,
  correlation_id: 'c-7f3a9e12',
  created_at: '2026-11-22T10:00:00Z',
  started_at: null,
  finished_at: null,
};

const incompleteJob = {
  ...queuedJob,
  status: 'incomplete',
  reason_code: 'REQUIRED_COMPONENTS_UNAVAILABLE',
  components: [
    { name: 'database', state: 'captured', reason_code: null },
    { name: 'auth', state: 'unavailable', reason_code: 'AUTH_NOT_CAPTURED' },
    { name: 'storage', state: 'unavailable', reason_code: 'STORAGE_NOT_CAPTURED' },
  ],
  progress: { completed: 1, total: 1 },
  started_at: '2026-11-22T10:00:01Z',
  finished_at: '2026-11-22T10:00:02Z',
};

const readyStatus = {
  state: 'ready',
  disabled_reason: null,
  db_healthy: true,
  admissions_open: true,
  reconciliation: { last_completed_at: '2026-11-22T10:15:00Z', last_result: 'ok' },
  cleanup: { pending: 0, exhausted: 0, orphan_discovered: 0, ownership_incidents: 0 },
  escalation: { owner: 'project_owner', visible: false },
};

const disabledStatus = (reason: string | null) => ({
  ...readyStatus,
  state: 'disabled',
  disabled_reason: reason,
  admissions_open: false,
  reconciliation: null,
  cleanup: null,
});

const json = (body: unknown, init: ResponseInit = { status: 200 }) =>
  new Response(JSON.stringify(body), { headers: { 'Content-Type': 'application/json' }, ...init });

const fetchMock = vi.fn();

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});
afterEach(() => {
  vi.unstubAllGlobals();
});

function lastCall() {
  expect(fetchMock).toHaveBeenCalledTimes(1);
  const [url, options] = fetchMock.mock.calls[0] as [string, RequestInit & { headers: Record<string, string> }];
  return { url, options };
}

describe('TS-52 client: status schema', () => {
  it.each(['queued', 'running', 'succeeded', 'failed', 'recovery-required', 'incomplete'])(
    'accepts documented status %s unchanged',
    (status) => {
      expect(backupJobStatusSchema.parse(status)).toBe(status);
    },
  );

  it('maps an unknown status string to unknown instead of failing', () => {
    expect(backupJobStatusSchema.parse('archived')).toBe('unknown');
    expect(backupJobStatusSchema.parse('')).toBe('unknown');
  });

  it('rejects a status that is not a string', () => {
    for (const bad of [undefined, null, 3, {}, ['queued']]) {
      expect(backupJobStatusSchema.safeParse(bad).success).toBe(false);
    }
  });

  it('classifies terminal statuses exhaustively and treats unknown as non-terminal', () => {
    expect(isTerminalBackupJobStatus('queued')).toBe(false);
    expect(isTerminalBackupJobStatus('running')).toBe(false);
    expect(isTerminalBackupJobStatus('unknown')).toBe(false);
    for (const status of ['incomplete', 'failed', 'succeeded', 'recovery-required'] as const) {
      expect(isTerminalBackupJobStatus(status)).toBe(true);
    }
  });
});

describe('TS-52 client: job schema', () => {
  it('parses a queued job with empty components and null progress', () => {
    expect(backupJobSchema.parse(queuedJob)).toEqual(queuedJob);
  });

  it('parses an incomplete job with all three components and measured progress', () => {
    const parsed = backupJobSchema.parse(incompleteJob);
    expect(parsed.status).toBe('incomplete');
    expect(parsed.components).toHaveLength(3);
    expect(parsed.progress).toEqual({ completed: 1, total: 1 });
  });

  it('tolerates an unknown status inside a job and still marks it safe', () => {
    const parsed = backupJobSchema.parse({ ...queuedJob, status: 'archived' });
    expect(parsed.status).toBe('unknown');
    expect(parsed.download_eligible).toBe(false);
  });

  it('allows download_eligible only on a succeeded backup job', () => {
    const backupDone = { ...queuedJob, operation: 'backup', status: 'succeeded', download_eligible: true };
    expect(backupJobSchema.parse(backupDone).download_eligible).toBe(true);
    expect(backupJobSchema.safeParse({ ...queuedJob, download_eligible: true }).success).toBe(false);
    expect(backupJobSchema.safeParse({ ...backupDone, operation: 'restore' }).success).toBe(false);
    expect(backupJobSchema.safeParse({ ...backupDone, status: 'failed' }).success).toBe(false);
  });

  it('parses the restore fields and the extended component vocabulary', () => {
    const restoreJob = {
      ...queuedJob,
      operation: 'restore',
      status: 'recovery-required',
      step: 'db_apply',
      package_id: 'pkg-1',
      warnings: 2,
      recovery_point_id: 'rp-1',
      components: [{ name: 'recovery_point', state: 'flagged', reason_code: null, package_id: 'pkg-1', count: 3 }],
    };
    const parsed = backupJobSchema.parse(restoreJob);
    expect(parsed).toMatchObject({ step: 'db_apply', package_id: 'pkg-1', warnings: 2, recovery_point_id: 'rp-1' });
    expect(backupJobSchema.safeParse({ ...restoreJob, operation: 'wipe' }).success).toBe(false);
    expect(backupJobSchema.safeParse({ ...queuedJob, warnings: undefined }).success).toBe(false);
  });

  it('rejects missing or mistyped required fields', () => {
    const withoutId: Record<string, unknown> = { ...queuedJob };
    delete withoutId.id;
    expect(backupJobSchema.safeParse(withoutId).success).toBe(false);
    expect(backupJobSchema.safeParse({ ...queuedJob, created_at: 5 }).success).toBe(false);
    expect(backupJobSchema.safeParse({ ...queuedJob, components: [{ name: 'network', state: 'unavailable', reason_code: null }] }).success).toBe(false);
    expect(backupJobSchema.safeParse({ ...queuedJob, components: [{ name: 'auth', state: 'done', reason_code: null }] }).success).toBe(false);
    expect(backupJobSchema.safeParse({ ...queuedJob, progress: { completed: -1, total: 1 } }).success).toBe(false);
  });

  it('parses list and instance envelopes strictly', () => {
    expect(backupJobListResponseSchema.parse({ jobs: [queuedJob, incompleteJob], next_cursor: null }).jobs).toHaveLength(2);
    expect(backupJobListResponseSchema.safeParse({ jobs: [queuedJob] }).success).toBe(false);
    const instances = {
      instances: [{
        id: 'local-1', label: 'Local development instance', environment: 'local', operations: ['backup', 'restore'],
        capabilities: { create: true, upload: false, preflight: false, restore: false, download: false },
      }],
    };
    expect(backupInstancesResponseSchema.parse(instances)).toEqual(instances);
    expect(backupInstancesResponseSchema.parse({ instances: [] }).instances).toEqual([]);
  });
});

describe('TS-52 client: status object', () => {
  it('parses a ready status with null disabled_reason', () => {
    expect(backupStatusSchema.parse(readyStatus)).toEqual(readyStatus);
  });

  it.each(['NOT_CONFIGURED', 'INVALID_CONFIG', 'KEY_UNAVAILABLE'])('accepts disabled_reason %s', (reason) => {
    const parsed = backupStatusSchema.parse(disabledStatus(reason));
    expect(parsed.state).toBe('disabled');
    expect(parsed.disabled_reason).toBe(reason);
    expect(parsed.cleanup).toBeNull();
    expect(parsed.reconciliation).toBeNull();
  });

  it('rejects a disabled_reason outside the closed set and a missing one', () => {
    expect(backupStatusSchema.safeParse(disabledStatus('SOMETHING_NEW')).success).toBe(false);
    expect(backupStatusSchema.safeParse(disabledStatus('NON_LOOPBACK_BIND')).success).toBe(false);
    const withoutReason: Record<string, unknown> = { ...disabledStatus(null) };
    delete withoutReason.disabled_reason;
    expect(backupStatusSchema.safeParse(withoutReason).success).toBe(false);
  });

  it('accepts every documented state and rejects others', () => {
    for (const state of ['ready', 'not_ready', 'degraded', 'disabled']) {
      expect(backupStatusSchema.safeParse({ ...readyStatus, state }).success).toBe(true);
    }
    expect(backupStatusSchema.safeParse({ ...readyStatus, state: 'on_fire' }).success).toBe(false);
  });

  it('requires counters to be non-negative integers', () => {
    expect(backupStatusSchema.safeParse({ ...readyStatus, cleanup: { ...readyStatus.cleanup, exhausted: -1 } }).success).toBe(false);
  });
});

describe('TS-52 client: REST calls', () => {
  it('lists instances with an authorised GET against the backup path', async () => {
    fetchMock.mockResolvedValue(json({ instances: [] }));
    const result = await listBackupInstances('tok');
    const { url, options } = lastCall();
    expect(url).toBe('https://api.example.test/backup/instances');
    expect(options.headers.Authorization).toBe('Bearer tok');
    expect(options.method ?? 'GET').toBe('GET');
    expect(result.instances).toEqual([]);
  });

  it('creates a job with Idempotency-Key, JSON content type and only instance_id in the body', async () => {
    fetchMock.mockResolvedValue(json({ job: queuedJob }, { status: 202 }));
    const key = '6b0c1f52-3d34-4e0b-9a8c-0f1d2c3b4a59';
    const result = await createBackupJob('tok', 'local-1', key);
    const { url, options } = lastCall();
    expect(url).toBe('https://api.example.test/backup/jobs');
    expect(options.method).toBe('POST');
    expect(options.headers['Idempotency-Key']).toBe(key);
    expect(options.headers['Content-Type']).toBe('application/json');
    expect(options.headers.Authorization).toBe('Bearer tok');
    expect(JSON.parse(options.body as string)).toEqual({ instance_id: 'local-1' });
    expect(result.job.id).toBe(JOB_ID);
    expect(result.replayed).toBe(false);
  });

  it('reports an idempotent replay from the Idempotent-Replay header on a 200', async () => {
    fetchMock.mockResolvedValue(json({ job: queuedJob }, { status: 200, headers: { 'Idempotent-Replay': 'true', 'Content-Type': 'application/json' } }));
    const result = await createBackupJob('tok', 'local-1', 'k');
    expect(result.replayed).toBe(true);
    expect(result.job.status).toBe('queued');
  });

  it('lists jobs with limit and cursor query parameters only when supplied', async () => {
    fetchMock.mockResolvedValue(json({ jobs: [incompleteJob], next_cursor: 'abc=' }));
    const page = await listBackupJobs('tok', { limit: 20, cursor: 'a b+c=' });
    const { url } = lastCall();
    const parsed = new URL(url);
    expect(parsed.origin + parsed.pathname).toBe('https://api.example.test/backup/jobs');
    expect(parsed.searchParams.get('limit')).toBe('20');
    expect(parsed.searchParams.get('cursor')).toBe('a b+c=');
    expect(page.next_cursor).toBe('abc=');

    fetchMock.mockClear();
    fetchMock.mockResolvedValue(json({ jobs: [], next_cursor: null }));
    await listBackupJobs('tok');
    expect(lastCall().url).toBe('https://api.example.test/backup/jobs');
  });

  it('gets one job by encoded id and tolerates an unknown status', async () => {
    fetchMock.mockResolvedValue(json({ job: { ...queuedJob, status: 'archived' } }));
    const job = await getBackupJob('tok', 'a/b c');
    expect(lastCall().url).toBe('https://api.example.test/backup/jobs/a%2Fb%20c');
    expect(job.status).toBe('unknown');
  });

  it('gets the status object including a disabled state', async () => {
    fetchMock.mockResolvedValue(json(disabledStatus('INVALID_CONFIG')));
    const status = await getBackupStatus('tok');
    expect(lastCall().url).toBe('https://api.example.test/backup/status');
    expect(status.state).toBe('disabled');
    expect(status.disabled_reason).toBe('INVALID_CONFIG');
  });
});

describe('TS-52 client: error handling', () => {
  it('parses the crate error body into a typed BackupApiError', async () => {
    fetchMock.mockResolvedValue(json({
      error_code: 'Conflict',
      errors: ['Idempotency key was used for a different request.'],
      reason_code: 'IDEMPOTENCY_KEY_REUSED',
      correlation_id: 'c-2',
    }, { status: 409 }));
    const error = await createBackupJob('tok', 'local-1', 'k').catch((e: unknown) => e);
    expect(error).toBeInstanceOf(BackupApiError);
    expect(error).toEqual(expect.objectContaining({ status: 409, errorCode: 'Conflict', reasonCode: 'IDEMPOTENCY_KEY_REUSED', correlationId: 'c-2' }));
  });

  it('keeps BACKUP_DISABLED and BACKUP_NOT_READY 503 reasons', async () => {
    fetchMock.mockResolvedValue(json({ error_code: 'Unavailable', errors: ['Backup is disabled.'], reason_code: 'BACKUP_DISABLED', correlation_id: 'c-9' }, { status: 503 }));
    await expect(listBackupInstances('tok')).rejects.toEqual(expect.objectContaining({ status: 503, reasonCode: 'BACKUP_DISABLED' }));
  });

  it('falls back to the HTTP status for non-JSON error bodies such as a plain-text 413', async () => {
    fetchMock.mockResolvedValue(new Response('payload too large', { status: 413 }));
    const error = await createBackupJob('tok', 'local-1', 'k').catch((e: unknown) => e);
    expect(error).toBeInstanceOf(BackupApiError);
    expect(error).toEqual(expect.objectContaining({ status: 413 }));
    expect((error as BackupApiError).reasonCode).toBeUndefined();
  });

  it('rejects a success response whose body does not match the contract', async () => {
    fetchMock.mockResolvedValue(json({ job: { ...queuedJob, download_eligible: true } }, { status: 202 }));
    const error = await createBackupJob('tok', 'local-1', 'k').catch((e: unknown) => e);
    expect(error).toBeInstanceOf(BackupApiError);
    expect((error as BackupApiError).reasonCode).toBe('INVALID_RESPONSE');

    fetchMock.mockResolvedValue(new Response('<html>', { status: 200 }));
    await expect(getBackupStatus('tok')).rejects.toEqual(expect.objectContaining({ reasonCode: 'INVALID_RESPONSE' }));
  });

  it('does not copy server error strings into the error message', async () => {
    fetchMock.mockResolvedValue(json({ error_code: 'Forbidden', errors: ['<img src=x onerror=alert(1)>'], reason_code: 'ROLE_REQUIRED', correlation_id: 'c-1' }, { status: 403 }));
    const error = (await getBackupStatus('tok').catch((e: unknown) => e)) as BackupApiError;
    expect(error.message).not.toContain('onerror');
    expect(error.reasonCode).toBe('ROLE_REQUIRED');
  });
});

const REF = { instance_id: 'local-1', label: 'Local development instance', environment: 'local' };
const pkgBody = {
  package: {
    id: 'pkg-1',
    target_instance_id: 'local-1',
    bytes: 10,
    sha256: 'abc',
    expires_at: '2026-12-03T00:00:00Z',
    created_at: '2026-12-02T00:00:00Z',
    source: REF,
  },
};
const counts = { tables: { posts: 2 }, auth_users: 1, storage_buckets: 1, storage_objects: 4 };
const passedPreflight = {
  verdict: 'passed',
  reason_code: null,
  report: {
    source: REF,
    target: REF,
    created_at: '2026-12-02T00:00:00Z',
    components: [{ name: 'database', bytes: 5 }],
    current_counts: counts,
    incoming_counts: counts,
    warnings: ['USERS_SIGNED_OUT_MFA_REENROL'],
  },
};

describe('restore client calls', () => {
  it('runs preflight with package_id and target_instance_id and parses a passed report', async () => {
    fetchMock.mockResolvedValue(json(passedPreflight));
    const result = await runBackupPreflight('tok', 'pkg-1', 'local-1');
    const { url, options } = lastCall();
    expect(url).toBe('https://api.example.test/backup/preflight');
    expect(JSON.parse(options.body as string)).toEqual({ package_id: 'pkg-1', target_instance_id: 'local-1' });
    expect(result.verdict).toBe('passed');
    expect(result.report?.warnings).toEqual(['USERS_SIGNED_OUT_MFA_REENROL']);
  });

  it('treats a rejected verdict with a null report as a successful response', async () => {
    fetchMock.mockResolvedValue(json({ verdict: 'rejected', reason_code: 'INCOMPATIBLE_TARGET', report: null }));
    expect(await runBackupPreflight('tok', 'pkg-1', 'local-1')).toEqual({ verdict: 'rejected', reason_code: 'INCOMPATIBLE_TARGET', report: null });
  });

  it('starts a restore with Idempotency-Key and reports a replay', async () => {
    fetchMock.mockResolvedValue(json({ job: { ...queuedJob, operation: 'restore' } }, { status: 200, headers: { 'Idempotent-Replay': 'true', 'Content-Type': 'application/json' } }));
    const request = { package_id: 'pkg-1', target_instance_id: 'local-1', confirm_target: 'local-1' };
    const result = await startBackupRestore('tok', request, 'key-1');
    const { url, options } = lastCall();
    expect(url).toBe('https://api.example.test/backup/restore');
    expect(options.method).toBe('POST');
    expect(options.headers['Idempotency-Key']).toBe('key-1');
    expect(JSON.parse(options.body as string)).toEqual(request);
    expect(result.replayed).toBe(true);
  });

  it.each([
    [400, 'CONFIRMATION_REQUIRED'],
    [409, 'PREFLIGHT_REQUIRED'],
    [409, 'INSTANCE_BUSY'],
    [403, 'PRODUCTION_RESTORE_DISABLED'],
    [404, 'PACKAGE_NOT_FOUND'],
  ])('maps restore error %i %s to reasonCode', async (status, reason) => {
    fetchMock.mockResolvedValue(json({ error_code: 'E', errors: [], reason_code: reason, correlation_id: 'c' }, { status }));
    await expect(startBackupRestore('tok', { package_id: 'p', target_instance_id: 't', confirm_target: 't' }, 'k')).rejects.toEqual(
      expect.objectContaining({ status, reasonCode: reason }),
    );
  });
});

describe('uploadBackupPackage', () => {
  const UPLOADS = 'https://api.example.test/backup/uploads';
  const session = {
    id: 'up-1', target_instance_id: 'local-1', bytes: 10, received_bytes: 0, part_size: 4, expires_at: '2026-12-02T02:00:00Z',
  };
  const file = new File(['0123456789'], 'b.zip', { type: 'application/zip' });
  type Step = Response | Error;
  const upload = (receivedBytes: number, over: Partial<typeof session> = {}) =>
    json({ upload: { ...session, ...over, received_bytes: receivedBytes } });
  const begun = () => json({ upload: session }, { status: 201 });
  const completed = (status = 201) => json(pkgBody, { status });
  const refused = (status: number, reason: string) =>
    json({ error_code: 'E', errors: ['x'], reason_code: reason, correlation_id: 'c-9' }, { status });
  const offline = () => new TypeError('Failed to fetch');

  /** Answers the requests in order, honouring an abort like the browser does. */
  const answerWith = (...steps: Step[]) => {
    fetchMock.mockImplementation(async (_url: string, options: RequestInit) => {
      options.signal?.throwIfAborted();
      const step = steps.shift();
      if (!step) throw new Error('unexpected request');
      if (step instanceof Error) throw step;
      return step;
    });
  };
  const requests = () => fetchMock.mock.calls.map(([url, options]) => {
    const { method = 'GET' } = options as RequestInit;
    return `${method} ${String(url).replace(UPLOADS, '').replace(/\?.*/, '')}`;
  });
  const start = (options?: BackupUploadOptions) => {
    const result = uploadBackupPackage('tok', 'local-1', file, options);
    result.catch(() => {});
    return result;
  };
  /** Moves the clock on until the upload ends. Hashing is real work, so one big jump would be too early. */
  const finish = async (result: Promise<unknown>) => {
    let ended = false;
    const end = () => { ended = true; };
    result.then(end, end);
    while (!ended) await vi.advanceTimersByTimeAsync(100);
  };

  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
  });
  afterEach(() => {
    clearTokens();
    vi.useRealTimers();
  });

  it('begins, sends each slice with its SHA-256 and completes', async () => {
    answerWith(begun(), upload(4), upload(8), upload(10), completed());
    await expect(start()).resolves.toEqual(pkgBody.package);

    expect(requests()).toEqual(['POST ', 'PUT /up-1/parts/0', 'PUT /up-1/parts/1', 'PUT /up-1/parts/2', 'POST /up-1/complete']);
    const [, beginOptions] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(JSON.parse(String(beginOptions.body))).toEqual({ target_instance_id: 'local-1', bytes: 10 });
    const parts = fetchMock.mock.calls.slice(1, 4) as [string, RequestInit & { headers: Record<string, string> }][];
    expect(parts.map(([, options]) => new TextDecoder().decode(options.body as ArrayBuffer))).toEqual(['0123', '4567', '89']);
    expect(parts[0][1].headers).toEqual({ 'Content-Type': 'application/octet-stream', Authorization: 'Bearer tok' });
    // sha256sum of the texts "0123" and "89", computed outside this code.
    expect(parts[0][0]).toContain('sha256=1be2e452b46d7a0d9656bbb1f768e8248eba1b75baed65f5d99eafa948899a6a');
    expect(parts[2][0]).toContain('sha256=cd70bea023f752a0564abb6ed08d42c1440f2e33e29914e55e0be1595e24f45a');
  });

  it('reports the session and the bytes after each part', async () => {
    answerWith(begun(), upload(4), upload(8), upload(10), completed());
    const onProgress = vi.fn();
    const onSession = vi.fn();
    await start({ onProgress, onSession });
    expect(onSession.mock.calls).toEqual([[session]]);
    expect(onProgress.mock.calls.map(([progress]) => progress)).toEqual([
      ...[0, 4, 8, 10].map((sentBytes) => ({ phase: 'uploading', sentBytes, attempt: 1 })),
      { phase: 'checking', sentBytes: 10, attempt: 1 },
    ]);
  });

  it('uses the renewed login token for the next part', async () => {
    const pair = (access_token: string) => ({ access_token, refresh_token: 'r', expires_in: 3600, token_type: 'Bearer' });
    storeTokens(pair('first'));
    answerWith(begun(), upload(4), upload(8), upload(10), completed());
    await start({ onProgress: ({ sentBytes }) => { if (sentBytes === 4) storeTokens(pair('second')); } });
    const bearers = fetchMock.mock.calls.map(([, options]) => (options as { headers: Record<string, string> }).headers.Authorization);
    expect(bearers).toEqual(['Bearer first', 'Bearer first', 'Bearer second', 'Bearer second', 'Bearer second']);
  });

  it.each([
    ['a network error', offline],
    ['a 408 with a reason', () => refused(408, 'REQUEST_TIMEOUT')],
    ['a 429', () => new Response('', { status: 429 })],
    ['a 5xx without a reason', () => new Response('<html>', { status: 502 })],
  ])('tries a part again after %s', async (_name, problem) => {
    answerWith(begun(), problem(), problem(), problem(), upload(4), upload(8), upload(10), completed());
    const onProgress = vi.fn();
    const result = start({ onProgress });
    await finish(result);
    await expect(result).resolves.toEqual(pkgBody.package);
    expect(requests().filter((request) => request === 'PUT /up-1/parts/0')).toHaveLength(4);
    expect(onProgress.mock.calls.map(([progress]) => progress).filter(({ phase }) => phase === 'retrying')).toEqual(
      [2, 3, 4].map((attempt) => ({ phase: 'retrying', sentBytes: 0, attempt })),
    );
  });

  it('waits 1, 2 and 4 seconds, then gives up with NETWORK_ERROR', async () => {
    answerWith(begun(), offline(), offline(), offline(), offline());
    const triedAt: number[] = [];
    const answer = fetchMock.getMockImplementation() as (url: string, options: RequestInit) => Promise<Response>;
    fetchMock.mockImplementation((url: string, options: RequestInit) => {
      if (options.method === 'PUT') triedAt.push(Date.now());
      return answer(url, options);
    });
    const result = start();
    await finish(result);
    await expect(result).rejects.toEqual(expect.objectContaining({ reasonCode: 'NETWORK_ERROR' }));
    expect(triedAt.map((time) => time - triedAt[0])).toEqual([0, 1000, 3000, 7000]);
  });

  it.each([
    ['a 4xx with a reason', () => refused(409, 'PART_CONFLICT'), { status: 409, reasonCode: 'PART_CONFLICT', correlationId: 'c-9' }],
    ['a 5xx with a reason', () => refused(503, 'ALLOCATION_LIMIT'), { status: 503, reasonCode: 'ALLOCATION_LIMIT' }],
    ['a 413 HTML page of a proxy', () => new Response('<html>Too large</html>', { status: 413 }), { status: 413, reasonCode: undefined }],
  ])('does not try a part again after %s', async (_name, problem, expected) => {
    answerWith(begun(), problem());
    await expect(start()).rejects.toEqual(expect.objectContaining(expected));
    expect(requests()).toEqual(['POST ', 'PUT /up-1/parts/0']);
  });

  it('does not try begin again', async () => {
    answerWith(offline());
    await expect(start()).rejects.toEqual(expect.objectContaining({ reasonCode: 'NETWORK_ERROR' }));
    expect(requests()).toEqual(['POST ']);
  });

  it('completes again after a 408', async () => {
    answerWith(begun(), upload(4), upload(8), upload(10), refused(408, 'REQUEST_TIMEOUT'), completed(200));
    const result = start();
    await finish(result);
    await expect(result).resolves.toEqual(pkgBody.package);
    expect(requests().slice(-2)).toEqual(['POST /up-1/complete', 'POST /up-1/complete']);
  });

  it('stops without a retry when complete reports a reason', async () => {
    answerWith(begun(), upload(4), upload(8), upload(10), refused(503, 'AUDIT_UNAVAILABLE'));
    await expect(start()).rejects.toEqual(expect.objectContaining({ reasonCode: 'AUDIT_UNAVAILABLE' }));
    expect(requests().filter((request) => request.endsWith('/complete'))).toHaveLength(1);
  });

  it('resumes from the bytes the server has', async () => {
    answerWith(upload(8), upload(10), completed());
    await start({ resume: 'up-1' });
    expect(requests()).toEqual(['GET /up-1', 'PUT /up-1/parts/2', 'POST /up-1/complete']);
  });

  it.each([200, 201])('gets the package on resume when every answer to complete was lost (%i)', async (status) => {
    answerWith(begun(), upload(4), upload(8), upload(10), offline(), offline(), offline(), offline());
    const first = start();
    await finish(first);
    await expect(first).rejects.toEqual(expect.objectContaining({ reasonCode: 'NETWORK_ERROR' }));

    fetchMock.mockClear();
    answerWith(upload(10), completed(status));
    await expect(start({ resume: 'up-1' })).resolves.toEqual(pkgBody.package);
    expect(requests()).toEqual(['GET /up-1', 'POST /up-1/complete']);
  });

  it('starts again from 0 when the session to resume is gone', async () => {
    const next = { ...session, id: 'up-2' };
    answerWith(refused(404, 'UPLOAD_NOT_FOUND'), json({ upload: next }, { status: 201 }), upload(4), upload(8), upload(10), completed());
    const onSession = vi.fn();
    await start({ resume: 'up-1', onSession });
    expect(requests()).toEqual(['GET /up-1', 'POST ', 'PUT /up-2/parts/0', 'PUT /up-2/parts/1', 'PUT /up-2/parts/2', 'POST /up-2/complete']);
    expect(onSession.mock.calls).toEqual([[null], [next]]);
  });

  it('stops after an abort, also while it waits for the next try', async () => {
    answerWith(begun(), offline());
    const controller = new AbortController();
    const result = start({
      signal: controller.signal,
      onProgress: ({ phase }) => { if (phase === 'retrying') setTimeout(() => controller.abort(), 500); },
    });
    await finish(result);
    await expect(result).rejects.toEqual(expect.objectContaining({ name: 'AbortError' }));
    await vi.advanceTimersByTimeAsync(10_000);
    expect(requests()).toEqual(['POST ', 'PUT /up-1/parts/0']);
  });

  it('still reports a session that was opened during the abort', async () => {
    answerWith(begun());
    const controller = new AbortController();
    const onSession = vi.fn();
    fetchMock.mockImplementationOnce(async () => { controller.abort(); return begun(); });
    await expect(start({ signal: controller.signal, onSession })).rejects.toEqual(expect.objectContaining({ name: 'AbortError' }));
    expect(onSession).toHaveBeenCalledWith(session);
    expect(requests()).toEqual(['POST ']);
  });

  it('reports a file that can no longer be read', async () => {
    answerWith(begun());
    const changed = new File(['0123456789'], 'b.zip');
    vi.spyOn(changed, 'slice').mockReturnValue({ arrayBuffer: () => Promise.reject(new DOMException('gone', 'NotReadableError')) } as unknown as Blob);
    await expect(uploadBackupPackage('tok', 'local-1', changed)).rejects.toEqual(expect.objectContaining({ reasonCode: 'FILE_UNREADABLE' }));
  });

  it('cancels a session with DELETE', async () => {
    fetchMock.mockResolvedValue(new Response(null, { status: 204 }));
    await cancelBackupUpload('tok', 'up 1');
    const { url, options } = lastCall();
    expect(url).toBe(`${UPLOADS}/up%201`);
    expect(options.method).toBe('DELETE');

    fetchMock.mockResolvedValue(refused(409, 'UPLOAD_BUSY'));
    await expect(cancelBackupUpload('tok', 'up-1')).rejects.toEqual(expect.objectContaining({ reasonCode: 'UPLOAD_BUSY' }));
  });
});

describe('downloadBackupPackage', () => {
  const click = vi.fn();
  let anchor: HTMLAnchorElement | undefined;

  beforeEach(() => {
    click.mockReset();
    anchor = undefined;
    URL.createObjectURL = vi.fn(() => 'blob:x');
    URL.revokeObjectURL = vi.fn();
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
      // eslint-disable-next-line @typescript-eslint/no-this-alias -- capture the download anchor for assertions
      anchor = this;
      click();
    });
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('saves the blob through an object URL named from Content-Disposition, then revokes it', async () => {
    fetchMock.mockResolvedValue(new Response('zipbytes', { headers: { 'Content-Disposition': 'attachment; filename="backup-local-1-job.zip"' } }));
    await downloadBackupPackage('tok', 'job/1');
    const { url, options } = lastCall();
    expect(url).toBe('https://api.example.test/backup/jobs/job%2F1/download');
    expect(options.headers.Authorization).toBe('Bearer tok');
    expect(click).toHaveBeenCalledTimes(1);
    expect(anchor?.download).toBe('backup-local-1-job.zip');
    expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:x');
  });

  it('falls back to backup-<jobId>.zip when the header is missing or unsafe', async () => {
    fetchMock.mockResolvedValue(new Response('z', { headers: { 'Content-Disposition': 'attachment; filename="../evil.zip"' } }));
    await downloadBackupPackage('tok', 'job-9');
    expect(anchor?.download).toBe('backup-job-9.zip');
  });

  it.each(['DOWNLOAD_DENIED', 'PACKAGE_EXPIRED', 'CHECKSUM_MISMATCH'])('throws a typed error for 403 %s without saving', async (reason) => {
    fetchMock.mockResolvedValue(json({ error_code: 'Forbidden', errors: [], reason_code: reason, correlation_id: 'c' }, { status: 403 }));
    await expect(downloadBackupPackage('tok', 'job-9')).rejects.toEqual(expect.objectContaining({ status: 403, reasonCode: reason }));
    expect(click).not.toHaveBeenCalled();
  });
});
