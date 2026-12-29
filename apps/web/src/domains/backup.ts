import { z } from 'zod';
import { authenticatedFetch, getBackupApiUrl } from '@/config/api.config';

/**
 * REST client for the backup surface (F-41, D-13). The wire contract is
 * interfaces-and-contracts IF-01..IF-04 and IF-11: snake_case fields, bare success bodies and the
 * crate-local `{error_code, errors, reason_code, correlation_id}` error body (D-11). It deliberately does
 * not reuse the `{message, data}` / `{errorCode, errors}` parsers of the other domains.
 */

/** Every documented status value (D-10): the existing five plus `incomplete`. */
export const KNOWN_BACKUP_JOB_STATUSES = [
  'queued',
  'running',
  'succeeded',
  'failed',
  'recovery-required',
  'incomplete',
] as const;
export type BackupJobStatus = (typeof KNOWN_BACKUP_JOB_STATUSES)[number];
/** What the client hands to the UI: a documented value, or `unknown` for any value it does not recognise. */
export type BackupJobStatusOrUnknown = BackupJobStatus | 'unknown';

/** Closed `disabled_reason` vocabulary (IF-11). `null` is expressed by the nullable schema, not a member. */
export const BACKUP_DISABLED_REASONS = ['NOT_CONFIGURED', 'INVALID_CONFIG', 'KEY_UNAVAILABLE'] as const;
export type BackupDisabledReason = (typeof BACKUP_DISABLED_REASONS)[number];

export const BACKUP_STATUS_STATES = ['ready', 'not_ready', 'degraded', 'disabled'] as const;

/**
 * A documented status passes through; any other string maps to `unknown` (forward-compatible, never
 * downloadable and never terminal success). A non-string still fails: that is a contract violation.
 */
export const backupJobStatusSchema = z.union([
  z.enum(KNOWN_BACKUP_JOB_STATUSES),
  z.string().transform((): 'unknown' => 'unknown'),
]);

const backupComponentSchema = z.object({
  name: z.enum(['database', 'auth', 'storage', 'recovery_point']),
  state: z.enum(['synthetic_captured', 'unavailable', 'captured', 'flagged', 'restored', 'failed']),
  reason_code: z.string().nullable(),
});

const counter = z.number().int().nonnegative();

export const backupJobSchema = z
  .object({
    id: z.string().min(1),
    instance_id: z.string(),
    instance_label: z.string(),
    operation: z.enum(['backup_db_slice', 'backup', 'restore']),
    status: backupJobStatusSchema,
    reason_code: z.string().nullable(),
    step: z.string().nullable(),
    package_id: z.string().nullable(),
    warnings: counter,
    recovery_point_id: z.string().nullable(),
    synthetic: z.boolean(),
    download_eligible: z.boolean(),
    components: z.array(backupComponentSchema),
    progress: z.object({ completed: counter, total: counter }).nullable(),
    correlation_id: z.string(),
    created_at: z.string().min(1),
    started_at: z.string().nullable(),
    finished_at: z.string().nullable(),
  })
  // Fail closed: only a succeeded backup job may claim to be downloadable.
  .refine((job) => !job.download_eligible || (job.operation === 'backup' && job.status === 'succeeded'));

export const backupInstanceSchema = z.object({
  id: z.string().min(1),
  label: z.string(),
  environment: z.string(),
  operations: z.array(z.string()),
  capabilities: z.object({
    create: z.boolean(),
    upload: z.boolean(),
    preflight: z.boolean(),
    restore: z.boolean(),
    download: z.boolean(),
  }),
});

export const backupInstancesResponseSchema = z.object({
  instances: z.array(backupInstanceSchema),
});

export const backupJobListResponseSchema = z.object({
  jobs: z.array(backupJobSchema),
  next_cursor: z.string().nullable(),
});

export const backupStatusSchema = z.object({
  state: z.enum(BACKUP_STATUS_STATES),
  disabled_reason: z.enum(BACKUP_DISABLED_REASONS).nullable(),
  db_healthy: z.boolean(),
  admissions_open: z.boolean(),
  reconciliation: z
    .object({ last_completed_at: z.string().nullable(), last_result: z.string().nullable() })
    .nullable(),
  cleanup: z
    .object({ pending: counter, exhausted: counter, orphan_discovered: counter, ownership_incidents: counter })
    .nullable(),
  escalation: z.object({ owner: z.string(), visible: z.boolean() }),
});

export type BackupComponent = z.infer<typeof backupComponentSchema>;
export type BackupJob = z.infer<typeof backupJobSchema>;
export type BackupInstance = z.infer<typeof backupInstanceSchema>;
export type BackupInstancesResponse = z.infer<typeof backupInstancesResponseSchema>;
export type BackupJobListResponse = z.infer<typeof backupJobListResponseSchema>;
export type BackupStatus = z.infer<typeof backupStatusSchema>;

const errorBodySchema = z.object({
  error_code: z.string().optional(),
  reason_code: z.string().optional(),
  correlation_id: z.string().optional(),
});

/** Reason code used when a 2xx body does not match the contract. */
export const INVALID_RESPONSE = 'INVALID_RESPONSE';

/**
 * Failure of a backup request. The message is fixed text: server `errors` strings are never copied in, so
 * the UI branches on `reasonCode` and renders its own copy.
 */
export class BackupApiError extends Error {
  constructor(
    public readonly status: number,
    public readonly errorCode?: string,
    public readonly reasonCode?: string,
    public readonly correlationId?: string,
  ) {
    super(`Backup request failed (HTTP ${status})`);
    this.name = 'BackupApiError';
  }
}

async function readJson(response: Response): Promise<unknown> {
  try {
    return await response.json();
  } catch {
    return undefined;
  }
}

async function failure(response: Response): Promise<BackupApiError> {
  const parsed = errorBodySchema.safeParse(await readJson(response));
  const body = parsed.success ? parsed.data : {};
  return new BackupApiError(response.status, body.error_code, body.reason_code, body.correlation_id);
}

async function parseResponse<S extends z.ZodType>(response: Response, schema: S): Promise<z.output<S>> {
  if (!response.ok) throw await failure(response);
  const parsed = schema.safeParse(await readJson(response));
  if (!parsed.success) throw new BackupApiError(response.status, undefined, INVALID_RESPONSE);
  return parsed.data;
}

const jobEnvelopeSchema = z.object({ job: backupJobSchema });

/**
 * `incomplete`, `failed` and the retained `succeeded` / `recovery-required` need no further polling. `unknown`
 * is non-terminal (IFC 3.2: polled a bounded number of times by the caller).
 */
export function isTerminalBackupJobStatus(status: BackupJobStatusOrUnknown): boolean {
  switch (status) {
    case 'queued':
    case 'running':
    case 'unknown':
      return false;
    case 'incomplete':
    case 'failed':
    case 'succeeded':
    case 'recovery-required':
      return true;
    default: {
      const unreachable: never = status;
      return unreachable;
    }
  }
}

export async function listBackupInstances(token: string | null): Promise<BackupInstancesResponse> {
  const response = await authenticatedFetch(getBackupApiUrl('/instances'), token, { cache: 'no-store' });
  return parseResponse(response, backupInstancesResponseSchema);
}

export async function createBackupJob(
  token: string | null,
  instanceId: string,
  idempotencyKey: string,
): Promise<{ job: BackupJob; replayed: boolean }> {
  const response = await authenticatedFetch(getBackupApiUrl('/jobs'), token, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'Idempotency-Key': idempotencyKey },
    body: JSON.stringify({ instance_id: instanceId }),
  });
  const { job } = await parseResponse(response, jobEnvelopeSchema);
  return { job, replayed: response.headers.get('Idempotent-Replay') === 'true' };
}

export async function listBackupJobs(
  token: string | null,
  options: { limit?: number; cursor?: string } = {},
): Promise<BackupJobListResponse> {
  const query = new URLSearchParams();
  if (options.limit !== undefined) query.set('limit', String(options.limit));
  if (options.cursor !== undefined) query.set('cursor', options.cursor);
  const suffix = query.size > 0 ? `?${query.toString()}` : '';
  const response = await authenticatedFetch(getBackupApiUrl(`/jobs${suffix}`), token, { cache: 'no-store' });
  return parseResponse(response, backupJobListResponseSchema);
}

export async function getBackupJob(token: string | null, jobId: string): Promise<BackupJob> {
  const response = await authenticatedFetch(getBackupApiUrl(`/jobs/${encodeURIComponent(jobId)}`), token, {
    cache: 'no-store',
  });
  return (await parseResponse(response, jobEnvelopeSchema)).job;
}

export async function getBackupStatus(token: string | null): Promise<BackupStatus> {
  const response = await authenticatedFetch(getBackupApiUrl('/status'), token, { cache: 'no-store' });
  return parseResponse(response, backupStatusSchema);
}

const packageSchema = z.object({
  id: z.string().min(1),
  target_instance_id: z.string(),
  bytes: counter,
  sha256: z.string(),
  expires_at: z.string(),
  created_at: z.string(),
  source: z.object({ instance_id: z.string(), label: z.string(), environment: z.string() }),
});

const countsSchema = z.object({
  tables: z.record(z.string(), counter),
  auth_users: counter,
  storage_buckets: counter,
  storage_objects: counter,
});

const instanceRefSchema = z.object({ instance_id: z.string(), label: z.string(), environment: z.string() });

export const backupPreflightSchema = z.object({
  verdict: z.enum(['passed', 'rejected']),
  reason_code: z.string().nullable(),
  report: z
    .object({
      source: instanceRefSchema,
      target: instanceRefSchema,
      created_at: z.string(),
      components: z.array(z.object({ name: z.enum(['database', 'auth', 'storage']), bytes: counter })),
      current_counts: countsSchema,
      incoming_counts: countsSchema,
      warnings: z.array(z.string()),
    })
    .nullable(),
});

export type BackupPackage = z.infer<typeof packageSchema>;
export type BackupPreflight = z.infer<typeof backupPreflightSchema>;
export type BackupCounts = z.infer<typeof countsSchema>;

const uploadSessionSchema = z.object({
  id: z.string().min(1),
  target_instance_id: z.string(),
  bytes: counter,
  received_bytes: counter,
  part_size: z.number().int().positive(),
  expires_at: z.string(),
});
const uploadEnvelopeSchema = z.object({ upload: uploadSessionSchema });
const packageEnvelopeSchema = z.object({ package: packageSchema });

export type BackupUploadSession = z.infer<typeof uploadSessionSchema>;

/** Reason code when no answer from the server arrived. Only the upload uses it. */
export const NETWORK_ERROR = 'NETWORK_ERROR';
/** Reason code when the browser can no longer read the chosen file, for example because it changed on disk. */
export const FILE_UNREADABLE = 'FILE_UNREADABLE';

/** Waits before the second, third and fourth try. */
const RETRY_WAITS_MS = [1000, 2000, 4000];
export const UPLOAD_TRIES = RETRY_WAITS_MS.length + 1;

export interface BackupUploadProgress {
  phase: 'uploading' | 'retrying' | 'checking';
  /** Absent while a resumed upload is still asking the server how much it has. */
  sentBytes?: number;
  /** The try that is running or about to run, from 1 to `UPLOAD_TRIES`. */
  attempt: number;
}

export interface BackupUploadOptions {
  signal?: AbortSignal;
  onProgress?: (progress: BackupUploadProgress) => void;
  /** Gets each session the server opens, and null when the session to resume no longer exists. */
  onSession?: (session: BackupUploadSession | null) => void;
  /** Id of the session to continue with the same file. */
  resume?: string;
}

function isRetryable(error: BackupApiError): boolean {
  if (error.reasonCode === NETWORK_ERROR || error.status === 408 || error.status === 429) return true;
  return error.status >= 500 && !error.reasonCode;
}

async function wait(milliseconds: number, signal?: AbortSignal): Promise<void> {
  signal?.throwIfAborted();
  await new Promise<void>((resolve, reject) => {
    const stop = () => {
      clearTimeout(timer);
      reject(signal?.reason);
    };
    const timer = setTimeout(() => {
      signal?.removeEventListener('abort', stop);
      resolve();
    }, milliseconds);
    signal?.addEventListener('abort', stop, { once: true });
  });
}

/** One upload request. No answer at all becomes `NETWORK_ERROR`; an abort stays an abort. */
async function uploadRequest<S extends z.ZodType>(
  path: string,
  token: string | null,
  schema: S,
  options: RequestInit,
): Promise<z.output<S>> {
  let response: Response;
  try {
    response = await authenticatedFetch(getBackupApiUrl(`/uploads${path}`), token, options);
  } catch {
    options.signal?.throwIfAborted();
    throw new BackupApiError(0, undefined, NETWORK_ERROR);
  }
  return parseResponse(response, schema);
}

/** Only for requests the server accepts twice: get, part and complete. */
async function withRetries<T>(
  send: () => Promise<T>,
  signal: AbortSignal | undefined,
  onRetry: (attempt: number) => void,
): Promise<T> {
  for (let attempt = 1; ; attempt += 1) {
    try {
      return await send();
    } catch (error) {
      signal?.throwIfAborted();
      if (attempt >= UPLOAD_TRIES || !(error instanceof BackupApiError) || !isRetryable(error)) throw error;
      onRetry(attempt + 1);
      await wait(RETRY_WAITS_MS[attempt - 1], signal);
    }
  }
}

async function readPart(file: File, start: number, size: number): Promise<{ bytes: ArrayBuffer; sha256: string }> {
  let bytes: ArrayBuffer;
  try {
    bytes = await file.slice(start, start + size).arrayBuffer();
  } catch {
    throw new BackupApiError(0, undefined, FILE_UNREADABLE);
  }
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  return { bytes, sha256: Array.from(digest, (byte) => byte.toString(16).padStart(2, '0')).join('') };
}

interface UploadRequest extends BackupUploadOptions {
  token: string | null;
  targetId: string;
  file: File;
}

async function beginUpload({ token, targetId, file, signal, onSession }: UploadRequest): Promise<BackupUploadSession> {
  // Not aborted on purpose: an aborted begin could leave a session whose id nobody knows.
  const { upload } = await uploadRequest('', token, uploadEnvelopeSchema, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ target_instance_id: targetId, bytes: file.size }),
  });
  onSession?.(upload);
  signal?.throwIfAborted();
  return upload;
}

/** Continues the session, or starts again from 0 when the server no longer has it. */
async function resumeUpload(request: UploadRequest, sessionId: string): Promise<BackupUploadSession> {
  const { token, signal, onProgress, onSession } = request;
  try {
    const { upload } = await withRetries(
      () => uploadRequest(`/${encodeURIComponent(sessionId)}`, token, uploadEnvelopeSchema, { cache: 'no-store', signal }),
      signal,
      (attempt) => onProgress?.({ phase: 'retrying', attempt }),
    );
    return upload;
  } catch (error) {
    if (!(error instanceof BackupApiError) || error.status !== 404) throw error;
    onSession?.(null);
    return beginUpload(request);
  }
}

async function sendMissingParts({ token, file, signal, onProgress }: UploadRequest, session: BackupUploadSession): Promise<void> {
  let sentBytes = session.received_bytes;
  onProgress?.({ phase: 'uploading', sentBytes, attempt: 1 });
  while (sentBytes < file.size) {
    const partNumber = Math.floor(sentBytes / session.part_size);
    const start = partNumber * session.part_size;
    const { bytes, sha256 } = await readPart(file, start, session.part_size);
    await withRetries(
      () => uploadRequest(`/${encodeURIComponent(session.id)}/parts/${partNumber}?sha256=${sha256}`, token, uploadEnvelopeSchema, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/octet-stream' },
        body: bytes,
        signal,
      }),
      signal,
      (attempt) => onProgress?.({ phase: 'retrying', sentBytes, attempt }),
    );
    sentBytes = start + bytes.byteLength;
    onProgress?.({ phase: 'uploading', sentBytes, attempt: 1 });
  }
}

/**
 * Uploads a package in parts, because proxies in front of the API limit the size of one request: begin, one
 * PUT per part in order, then complete. The server chooses the part size.
 */
export async function uploadBackupPackage(
  token: string | null,
  targetId: string,
  file: File,
  options: BackupUploadOptions = {},
): Promise<BackupPackage> {
  const { signal, onProgress, resume } = options;
  const request = { ...options, token, targetId, file };
  const session = resume ? await resumeUpload(request, resume) : await beginUpload(request);
  await sendMissingParts(request, session);

  const checking = (attempt: number) => onProgress?.({ phase: 'checking', sentBytes: file.size, attempt });
  checking(1);
  const completed = await withRetries(
    () => uploadRequest(`/${encodeURIComponent(session.id)}/complete`, token, packageEnvelopeSchema, { method: 'POST', signal }),
    signal,
    checking,
  );
  return completed.package;
}

/** DELETE /backup/uploads/{id}: removes the parts and frees their reserved space at once. */
export async function cancelBackupUpload(token: string | null, uploadId: string): Promise<void> {
  const response = await authenticatedFetch(getBackupApiUrl(`/uploads/${encodeURIComponent(uploadId)}`), token, {
    method: 'DELETE',
  });
  if (!response.ok) throw await failure(response);
}

/** POST /backup/preflight. A rejected verdict is a 200 body, not an error. */
export async function runBackupPreflight(token: string | null, packageId: string, targetId: string): Promise<BackupPreflight> {
  const response = await authenticatedFetch(getBackupApiUrl('/preflight'), token, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ package_id: packageId, target_instance_id: targetId }),
  });
  return parseResponse(response, backupPreflightSchema);
}

export async function startBackupRestore(
  token: string | null,
  request: { package_id: string; target_instance_id: string; confirm_target: string },
  idempotencyKey: string,
): Promise<{ job: BackupJob; replayed: boolean }> {
  const response = await authenticatedFetch(getBackupApiUrl('/restore'), token, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'Idempotency-Key': idempotencyKey },
    body: JSON.stringify(request),
  });
  const { job } = await parseResponse(response, jobEnvelopeSchema);
  return { job, replayed: response.headers.get('Idempotent-Replay') === 'true' };
}

/** GET /backup/jobs/{id}/download, saved through an object URL. Failure reasons: DOWNLOAD_DENIED, PACKAGE_EXPIRED, CHECKSUM_MISMATCH. */
export async function downloadBackupPackage(token: string | null, jobId: string): Promise<void> {
  const response = await authenticatedFetch(getBackupApiUrl(`/jobs/${encodeURIComponent(jobId)}/download`), token, {
    cache: 'no-store',
  });
  if (!response.ok) throw await failure(response);
  // ponytail: the whole file (up to 256 MiB) is held in browser memory; move to a short-lived download token if packages grow.
  const blob = await response.blob();
  const named = /filename="([\w.-]+)"/.exec(response.headers.get('Content-Disposition') ?? '');
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = named?.[1] ?? `backup-${jobId}.zip`;
  link.click();
  URL.revokeObjectURL(url);
}
