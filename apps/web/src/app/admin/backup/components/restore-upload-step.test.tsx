import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BackupApiError, cancelBackupUpload, uploadBackupPackage, type BackupInstance, type BackupPackage, type BackupUploadOptions } from '@/domains/backup';
import RestorePanel from './restore-panel';

vi.mock('@/domains/backup', async () => {
  const actual = await vi.importActual<typeof import('@/domains/backup')>('@/domains/backup');
  return { ...actual, uploadBackupPackage: vi.fn(), cancelBackupUpload: vi.fn() };
});
const uploadMock = vi.mocked(uploadBackupPackage);

const MB = 1024 * 1024;
const instance: BackupInstance = {
  id: 'local-1',
  label: 'Local instance',
  environment: 'local',
  operations: ['backup', 'restore'],
  capabilities: { create: true, upload: true, preflight: true, restore: true, download: true },
};
const uploaded: BackupPackage = {
  id: 'pkg-1',
  target_instance_id: 'local-1',
  bytes: 100 * MB,
  sha256: 'x',
  expires_at: 'e',
  created_at: 'c',
  source: { instance_id: 'local-1', label: 'Local instance', environment: 'local' },
};
/** A file that says it has 100 MB, without the bytes. */
const file = Object.defineProperty(new File(['z'], 'site-backup-sample.zip'), 'size', { value: 100 * MB });

let client: { options: BackupUploadOptions; succeed: (result: BackupPackage) => void; fail: (error: unknown) => void };

const fileField = () => screen.getByLabelText('Backup package (.zip)');
const button = (name: string) => screen.getByRole('button', { name });
const choose = (chosen: File) => fireEvent.change(fileField(), { target: { files: [chosen] } });
const click = (name: string) => act(async () => { fireEvent.click(button(name)); });
const progress = (sentMegabytes: number, phase: 'uploading' | 'retrying' | 'checking' = 'uploading', attempt = 1) =>
  act(() => client.options.onProgress?.({ phase, sentBytes: sentMegabytes * MB, attempt }));
const openSession = () => act(() => client.options.onSession?.({
  id: 'up-1', target_instance_id: 'local-1', bytes: 100 * MB, received_bytes: 0, part_size: 8 * MB, expires_at: 'e',
}));
const failWith = (error: unknown) => act(async () => client.fail(error));

async function startUpload() {
  await click('Upload');
  openSession();
  progress(40);
}

beforeEach(() => {
  vi.mocked(cancelBackupUpload).mockReset().mockResolvedValue(undefined);
  uploadMock.mockReset().mockImplementation((_token, _target, _file, options = {}) =>
    new Promise((succeed, fail) => { client = { options, succeed, fail }; }));
  render(<RestorePanel token="tok" instances={[instance]} />);
  fireEvent.click(screen.getByRole('radio', { name: /Local instance/ }));
  fireEvent.click(button('Continue'));
  choose(file);
});
afterEach(() => {
  vi.useRealTimers();
});

describe('RestoreUploadStep', () => {
  it('shows the chosen file, and the limits of an upload as help text', () => {
    expect(screen.getByText('Selected: site-backup-sample.zip (100.0 MB)')).toBeInTheDocument();
    expect(fileField()).toHaveAccessibleDescription(/kept on the server for 24 hours/);
    expect(button('Upload')).toBeEnabled();
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();
  });

  it('shows progress and blocks the other controls while it runs', async () => {
    await startUpload();
    const bar = screen.getByRole('progressbar', { name: 'Package upload' });
    expect(bar).toHaveValue(40);
    expect(bar).toHaveAttribute('aria-valuetext', '40 percent');
    expect(screen.getByText('40%')).toBeInTheDocument();
    expect(screen.getByText('40.0 MB of 100.0 MB')).toBeInTheDocument();
    expect(screen.getByText('Uploading')).toHaveFocus();
    for (const control of [button('Uploading…'), button('Back'), button('Continue'), fileField()]) expect(control).toBeDisabled();
    expect(button('Cancel upload')).toBeEnabled();
  });

  it('shows a retry, and no Cancel while the server checks the package', async () => {
    await startUpload();
    progress(40, 'retrying', 2);
    expect(screen.getByText('Connection problem. Retrying (2 of 4)')).toBeInTheDocument();
    expect(button('Cancel upload')).toBeEnabled();
    progress(100, 'checking');
    expect(button('Checking…')).toBeDisabled();
    expect(button('Back')).toBeDisabled();
    expect(screen.queryByRole('button', { name: 'Cancel upload' })).not.toBeInTheDocument();
  });

  it('announces start, quarters, checking and success, but not every part', async () => {
    const heard: string[] = [];
    const listen = () => {
      const text = screen.getByRole('status').textContent ?? '';
      if (heard[heard.length - 1] !== text) heard.push(text);
    };
    await click('Upload');
    openSession();
    for (const megabytes of [0, 8, 16, 24, 32, 48, 56, 80, 96]) { progress(megabytes); listen(); }
    progress(100, 'checking');
    listen();
    await act(async () => client.succeed(uploaded));
    listen();
    expect(heard).toEqual([
      'Upload started', 'Uploading, 25 percent', 'Uploading, 50 percent', 'Uploading, 75 percent', 'Checking the package', 'Package uploaded',
    ]);
  });

  it('shows name, size and reference after success and enables Continue', async () => {
    await startUpload();
    await act(async () => client.succeed(uploaded));
    expect(screen.getByText('site-backup-sample.zip, 100.0 MB')).toBeInTheDocument();
    expect(screen.getByText('Reference: pkg-1')).toBeInTheDocument();
    expect(button('Continue')).toBeEnabled();
    expect(fileField()).toBeEnabled();
    expect(screen.queryByRole('button', { name: 'Upload' })).not.toBeInTheDocument();
  });

  it('keeps the file and shows no error after Cancel', async () => {
    await startUpload();
    await click('Cancel upload');
    expect(cancelBackupUpload).toHaveBeenCalledWith('tok', 'up-1');
    expect(screen.getByText('Selected: site-backup-sample.zip (100.0 MB)')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();
    expect(screen.getByRole('status')).toHaveTextContent('Upload cancelled');
    expect(button('Upload')).toBeEnabled();
  });

  // AC20
  it.each([
    ['a network error', new BackupApiError(0, undefined, 'NETWORK_ERROR'), 'The server could not be reached after 4 tries. The uploaded part is kept for up to 2 hours.', 'Reason: NETWORK_ERROR'],
    ['a 413 HTML page', new BackupApiError(413), 'A proxy in front of the CMS refused the upload.', 'Reason: HTTP 413'],
    ['ALLOCATION_LIMIT', new BackupApiError(503, 'E', 'ALLOCATION_LIMIT', 'c-9'), 'The backup storage is full.', 'Reason: ALLOCATION_LIMIT (HTTP 503). Support reference: c-9'],
  ])('keeps the error of %s until the upload is resumed', async (_name, error, text, reason) => {
    vi.useFakeTimers();
    await startUpload();
    await failWith(error);
    act(() => vi.advanceTimersByTime(30_000));
    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('The upload stopped at 40%');
    expect(alert).toHaveTextContent(text);
    expect(alert).toHaveTextContent(reason);
    expect(screen.getByText('Upload stopped')).toBeInTheDocument();
    expect(button('Back')).toBeEnabled();

    await click('Resume upload');
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(client.options.resume).toBe('up-1');
  });

  it('keeps the error of ZIP_CORRUPT until another file is chosen', async () => {
    vi.useFakeTimers();
    await startUpload();
    await failWith(new BackupApiError(422, 'E', 'ZIP_CORRUPT', 'c-9'));
    act(() => vi.advanceTimersByTime(30_000));
    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('This file cannot be used');
    expect(alert).toHaveTextContent('It is not a complete my-cms backup package. Choose another file.');
    expect(alert).toHaveTextContent('Reason: ZIP_CORRUPT (HTTP 422). Support reference: c-9');
    expect(button('Upload')).toBeDisabled();
    expect(fileField()).toHaveFocus();

    choose(new File(['y'], 'other.zip'));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(button('Upload')).toBeEnabled();
  });

  it('says that the upload did not start when begin fails, and starts again from the button', async () => {
    await click('Upload');
    await failWith(new BackupApiError(404));
    expect(screen.getByRole('alert')).toHaveTextContent('The upload did not startThe API is older than this page. Update the API.Reason: HTTP 404');
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();
    await click('Upload');
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(uploadMock).toHaveBeenCalledTimes(2);
  });

  it('starts one upload for two quick clicks', async () => {
    const upload = button('Upload');
    await act(async () => { fireEvent.click(upload); fireEvent.click(upload); });
    expect(uploadMock).toHaveBeenCalledTimes(1);
  });
});
