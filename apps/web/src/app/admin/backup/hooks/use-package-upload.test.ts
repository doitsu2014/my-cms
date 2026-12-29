import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BackupApiError,
  cancelBackupUpload,
  uploadBackupPackage,
  type BackupPackage,
  type BackupUploadOptions,
  type BackupUploadSession,
} from '@/domains/backup';
import { usePackageUpload } from './use-package-upload';

vi.mock('@/domains/backup', async () => {
  const actual = await vi.importActual<typeof import('@/domains/backup')>('@/domains/backup');
  return { ...actual, uploadBackupPackage: vi.fn(), cancelBackupUpload: vi.fn() };
});
const uploadMock = vi.mocked(uploadBackupPackage);
const cancelMock = vi.mocked(cancelBackupUpload);

const file = new File(['0123456789'], 'site-backup-sample.zip');
const session: BackupUploadSession = {
  id: 'up-1', target_instance_id: 'local-1', bytes: 10, received_bytes: 0, part_size: 4, expires_at: 'e',
};
const pkg = { id: 'pkg-1', bytes: 10 } as BackupPackage;

/** One started upload, driven by the test like the client would drive it. */
interface Run {
  options: BackupUploadOptions;
  succeed: (uploaded: BackupPackage) => void;
  fail: (error: unknown) => void;
}
let runs: Run[];

beforeEach(() => {
  runs = [];
  cancelMock.mockReset().mockResolvedValue(undefined);
  uploadMock.mockReset().mockImplementation((_token, _target, _file, options = {}) =>
    new Promise((succeed, fail) => {
      runs.push({ options, succeed, fail });
      options.signal?.addEventListener('abort', () => fail(options.signal?.reason));
    }));
});

function setup() {
  const view = renderHook(({ token, target }) => usePackageUpload(token, target), {
    initialProps: { token: 'tok', target: 'local-1' },
  });
  act(() => view.result.current.selectFile(file));
  return view;
}
type View = ReturnType<typeof setup>;

async function startRun({ result }: View): Promise<Run> {
  const before = runs.length;
  act(() => result.current.start());
  await waitFor(() => expect(runs).toHaveLength(before + 1));
  return runs[before];
}
/** A run with an open session and 4 of 10 bytes sent. */
async function startedRun(view: View): Promise<Run> {
  const run = await startRun(view);
  act(() => {
    run.options.onSession?.(session);
    run.options.onProgress?.({ phase: 'uploading', sentBytes: 4, attempt: 1 });
  });
  return run;
}
const failWith = (run: Run, error: unknown) => act(async () => run.fail(error));

describe('usePackageUpload', () => {
  it('goes from empty to chosen and back', () => {
    const { result } = renderHook(() => usePackageUpload('tok', 'local-1'));
    expect(result.current.phase).toBe('empty');
    act(() => result.current.start());
    expect(uploadMock).not.toHaveBeenCalled();
    act(() => result.current.selectFile(file));
    expect(result.current).toMatchObject({ phase: 'chosen', file, busy: false });
    act(() => result.current.selectFile(null));
    expect(result.current.phase).toBe('empty');
  });

  it('follows the client through uploading, retrying, checking and done', async () => {
    const view = setup();
    const { result } = view;
    const run = await startedRun(view);
    expect(uploadMock).toHaveBeenCalledWith('tok', 'local-1', file, expect.objectContaining({ resume: undefined }));
    expect(result.current).toMatchObject({ phase: 'uploading', busy: true, percent: 40, sentBytes: 4 });
    act(() => run.options.onProgress?.({ phase: 'retrying', sentBytes: 4, attempt: 2 }));
    expect(result.current).toMatchObject({ phase: 'retrying', busy: true, percent: 40, attempt: 2 });
    act(() => run.options.onProgress?.({ phase: 'checking', sentBytes: 10, attempt: 1 }));
    expect(result.current).toMatchObject({ phase: 'checking', busy: true, percent: 100 });
    await act(async () => run.succeed(pkg));
    expect(result.current).toMatchObject({ phase: 'done', busy: false, uploaded: pkg, failure: null });
  });

  it('starts one upload when start is called twice at once', async () => {
    const view = setup();
    act(() => {
      view.result.current.start();
      view.result.current.start();
    });
    await waitFor(() => expect(runs).toHaveLength(1));
    await act(async () => { await Promise.resolve(); });
    act(() => view.result.current.start());
    await act(async () => { await Promise.resolve(); });
    expect(uploadMock).toHaveBeenCalledTimes(1);
  });

  it.each([
    [new BackupApiError(0, undefined, 'NETWORK_ERROR'), 'The server could not be reached after 4 tries. The uploaded part is kept for up to 2 hours.', 'NETWORK_ERROR'],
    [new BackupApiError(413), 'A proxy in front of the CMS refused the upload.', 'HTTP 413'],
    [new BackupApiError(503, 'E', 'ALLOCATION_LIMIT'), 'The backup storage is full. Old packages are removed when they expire, or the operator can raise the limit.', 'ALLOCATION_LIMIT (HTTP 503)'],
    [new BackupApiError(409, 'E', 'UPLOAD_BUSY'), 'The previous upload is still being checked. Try again in a moment.', 'UPLOAD_BUSY (HTTP 409)'],
    [new BackupApiError(503, 'E', 'AUDIT_UNAVAILABLE'), 'The upload failed.', 'AUDIT_UNAVAILABLE (HTTP 503)'],
    [new BackupApiError(502), 'The upload failed.', 'HTTP 502'],
    [new TypeError('surprise'), 'The upload failed.', 'UNEXPECTED_ERROR'],
  ])('offers to resume after %s', async (error, text, reason) => {
    const view = setup();
    await failWith(await startedRun(view), error);
    expect(view.result.current).toMatchObject({ phase: 'failed', busy: false, resumable: true, percent: 40, failure: { text, reason } });

    const next = await startRun(view);
    expect(next.options.resume).toBe('up-1');
    expect(view.result.current).toMatchObject({ phase: 'uploading', percent: 40, failure: null });
  });

  const notAPackage = 'It is not a complete my-cms backup package. Choose another file.';
  it.each([
    ['ZIP_CORRUPT', 422, notAPackage],
    ['MANIFEST_MISSING', 422, notAPackage],
    ['UPLOAD_EMPTY', 400, notAPackage],
    ['UNSAFE_PATH', 422, 'The package contains a file path that is not allowed. Choose another file.'],
    ['LIMIT_EXCEEDED', 422, 'The package contains more data or files than this server allows. Choose another file.'],
    ['UNSUPPORTED_FORMAT', 422, 'The package was made in a format this CMS does not support. Choose another file.'],
    ['PAYLOAD_TOO_LARGE', 413, 'The file is larger than this server allows.'],
  ])('rejects the file on %s', async (code, status, text) => {
    const view = setup();
    await failWith(await startedRun(view), new BackupApiError(status, 'E', code, 'c-9'));
    expect(view.result.current).toMatchObject({
      phase: 'rejected', resumable: false, failure: { text, reason: `${code} (HTTP ${status})`, correlationId: 'c-9' },
    });
  });

  it('starts from 0 after the session was replaced', async () => {
    const view = setup();
    await failWith(await startedRun(view), new BackupApiError(404, 'E', 'UPLOAD_NOT_FOUND'));
    expect(view.result.current).toMatchObject({
      phase: 'failed', resumable: false, failure: { text: 'The upload expired or was replaced by a newer one. Start again.' },
    });
    const next = await startRun(view);
    expect(next.options.resume).toBeUndefined();
    expect(view.result.current.percent).toBe(0);
  });

  it('forgets a session that is gone while it resumes', async () => {
    const view = setup();
    await failWith(await startedRun(view), new BackupApiError(502));
    const next = await startRun(view);
    act(() => next.options.onSession?.(null));
    await failWith(next, new BackupApiError(0, undefined, 'NETWORK_ERROR'));
    expect(view.result.current).toMatchObject({ phase: 'failed', resumable: false, percent: 0 });
  });

  it.each([
    [new BackupApiError(404), 'The API is older than this page. Update the API.', 'HTTP 404'],
    [new BackupApiError(0, undefined, 'NETWORK_ERROR'), 'The server could not be reached. Nothing was uploaded.', 'NETWORK_ERROR'],
  ])('explains a failed begin: %s', async (error, text, reason) => {
    const view = setup();
    await failWith(await startRun(view), error);
    expect(view.result.current).toMatchObject({ phase: 'failed', resumable: false, failure: { text, reason } });
  });

  it('cancel ends the session, keeps the file and shows no error', async () => {
    const view = setup();
    const run = await startedRun(view);
    await act(async () => view.result.current.cancel());
    expect(run.options.signal?.aborted).toBe(true);
    expect(cancelMock).toHaveBeenCalledExactlyOnceWith('tok', 'up-1');
    expect(view.result.current).toMatchObject({ phase: 'chosen', file, failure: null, cancelled: true, percent: 0 });
  });

  it('cancel during begin waits for that session and ends it before the next upload', async () => {
    const view = setup();
    let answerBegin = () => {};
    uploadMock.mockImplementationOnce((_token, _target, _file, options) => new Promise((_resolve, reject) => {
      answerBegin = () => { options?.onSession?.(session); reject(options?.signal?.reason); };
    }));
    act(() => view.result.current.start());
    await waitFor(() => expect(uploadMock).toHaveBeenCalledTimes(1));
    await act(async () => view.result.current.cancel());
    expect(cancelMock).not.toHaveBeenCalled();
    act(() => view.result.current.start());
    await act(async () => { await Promise.resolve(); });
    expect(uploadMock).toHaveBeenCalledTimes(1);

    await act(async () => answerBegin());
    expect(cancelMock).toHaveBeenCalledExactlyOnceWith('tok', 'up-1');
    await waitFor(() => expect(uploadMock).toHaveBeenCalledTimes(2));
    expect(view.result.current).toMatchObject({ phase: 'uploading', failure: null });
  });

  it.each([
    ['unmount', (view: View) => view.unmount()],
    ['another file', (view: View) => view.result.current.selectFile(new File(['x'], 'other.zip'))],
    ['another target', (view: View) => view.rerender({ token: 'tok', target: 'local-2' })],
  ])('%s ends an upload that failed or still runs', async (_name, leave) => {
    const running = setup();
    const run = await startedRun(running);
    await act(async () => leave(running));
    expect(run.options.signal?.aborted).toBe(true);
    expect(cancelMock).toHaveBeenCalledExactlyOnceWith('tok', 'up-1');

    const failed = setup();
    await failWith(await startedRun(failed), new BackupApiError(502));
    cancelMock.mockClear();
    await act(async () => leave(failed));
    expect(cancelMock).toHaveBeenCalledExactlyOnceWith('tok', 'up-1');
  });

  it('a renewed token does not stop the upload, and a finished package is not cancelled', async () => {
    const view = setup();
    const run = await startedRun(view);
    view.rerender({ token: 'renewed', target: 'local-1' });
    expect(run.options.signal?.aborted).toBe(false);
    await act(async () => run.succeed(pkg));
    view.unmount();
    expect(cancelMock).not.toHaveBeenCalled();
  });
});
