import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { toast } from 'sonner';

vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
import RestorePanel from './restore-panel';
import {
  BackupApiError,
  runBackupPreflight,
  startBackupRestore,
  uploadBackupPackage,
  type BackupInstance,
  type BackupJob,
  type BackupPreflight,
} from '@/domains/backup';

vi.mock('@/domains/backup', async () => {
  const actual = await vi.importActual<typeof import('@/domains/backup')>('@/domains/backup');
  return { ...actual, uploadBackupPackage: vi.fn(), runBackupPreflight: vi.fn(), startBackupRestore: vi.fn() };
});
const uploadMock = vi.mocked(uploadBackupPackage);
const preflightMock = vi.mocked(runBackupPreflight);
const startMock = vi.mocked(startBackupRestore);

const caps = { create: true, upload: true, preflight: true, restore: true, download: true };
const local: BackupInstance = { id: 'local-1', label: 'Local instance', environment: 'local', operations: ['backup', 'restore'], capabilities: caps };
const prod: BackupInstance = {
  id: 'prod-1',
  label: 'Production instance',
  environment: 'production',
  operations: ['backup'],
  capabilities: { ...caps, restore: false },
};

const ref = { instance_id: 'local-1', label: 'Local instance', environment: 'local' };
const counts = { tables: { posts: 2 }, auth_users: 3, storage_buckets: 4, storage_objects: 5 };
const passed: BackupPreflight = {
  verdict: 'passed',
  reason_code: null,
  report: {
    source: { instance_id: 'src-9', label: 'Source label', environment: 'staging' },
    target: ref,
    created_at: '2026-12-02T00:00:00Z',
    components: [{ name: 'database', bytes: 12 }],
    current_counts: counts,
    incoming_counts: { ...counts, auth_users: 7 },
    warnings: ['USERS_SIGNED_OUT_MFA_REENROL', 'NOT_POINT_IN_TIME', 'FLAGGED_OBJECTS', 'CMS_BLOCKED_DURING_RESTORE'],
  },
};
const job = { id: 'job-r1', operation: 'restore', status: 'queued' } as unknown as BackupJob;
const pkg = {
  id: 'pkg-1',
  target_instance_id: 'local-1',
  bytes: 1,
  sha256: 'x',
  expires_at: 'e',
  created_at: 'c',
  source: ref,
};

const start = () => screen.getByRole('button', { name: /start restore/i });

async function uploadAndPreflight() {
  fireEvent.click(screen.getByRole('radio', { name: /Local instance/ }));
  fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['z'], 'b.zip')] } });
  fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
  await screen.findByText(/package uploaded/i);
  fireEvent.click(screen.getByRole('button', { name: 'Preflight' }));
}

describe('RestorePanel', () => {
  beforeEach(() => {
    uploadMock.mockReset().mockResolvedValue(pkg);
    preflightMock.mockReset().mockResolvedValue(passed);
    startMock.mockReset().mockResolvedValue({ job, replayed: false });
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
  });

  it('makes only restore-capable instances selectable and explains production', () => {
    render(<RestorePanel token="tok" instances={[local, prod]} />);
    expect(screen.getByRole('radio', { name: /Local instance/ })).toBeEnabled();
    expect(screen.getByRole('radio', { name: /Production instance/ })).toBeDisabled();
    expect(screen.getByText('Restore is disabled for production.')).toBeInTheDocument();
  });

  it('keeps upload and preflight disabled until a target, file and package exist', async () => {
    render(<RestorePanel token="tok" instances={[local]} />);
    expect(screen.getByRole('button', { name: 'Upload' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Preflight' })).toBeDisabled();
    fireEvent.click(screen.getByRole('radio', { name: /Local instance/ }));
    fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['z'], 'b.zip')] } });
    expect(screen.getByRole('button', { name: 'Upload' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Preflight' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Preflight' })).toBeEnabled());
    expect(uploadMock).toHaveBeenCalledWith('tok', 'local-1', expect.any(File));
  });

  // AC26
  it('ac26_start_is_disabled_until_the_typed_id_matches_and_preflight_passed', async () => {
    render(<RestorePanel token="tok" instances={[local]} />);
    const input = screen.getByLabelText(/type the target id/i);
    fireEvent.change(input, { target: { value: 'local-1' } });
    expect(start()).toBeDisabled(); // typed id matches but no preflight yet

    await uploadAndPreflight();
    await screen.findByText(/preflight passed/i);
    expect(start()).toBeDisabled(); // preflight passed but typed text was cleared by the new upload
    fireEvent.change(input, { target: { value: 'local-' } });
    expect(start()).toBeDisabled();
    fireEvent.change(input, { target: { value: 'LOCAL-1' } });
    expect(start()).toBeDisabled();
    fireEvent.change(input, { target: { value: 'local-1' } });
    expect(start()).toBeEnabled();
  });

  it('enables start only after keyboard instance select and typed confirmation match a passed preflight', async () => {
    const user = userEvent.setup();
    render(<RestorePanel token="tok" instances={[local]} />);
    const radio = screen.getByRole('radio', { name: /Local instance/ });
    radio.focus();
    await user.keyboard(' ');
    fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['z'], 'b.zip')] } });
    fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
    await screen.findByText(/package uploaded/i);
    fireEvent.click(screen.getByRole('button', { name: 'Preflight' }));
    await screen.findByText(/preflight passed/i);
    expect(start()).toBeDisabled();
    await user.type(screen.getByLabelText(/type the target id/i), 'local-1');
    expect(start()).toBeEnabled();
  });

  it('keeps start disabled when the verdict is rejected and shows the reason', async () => {
    preflightMock.mockResolvedValue({ verdict: 'rejected', reason_code: 'INCOMPATIBLE_TARGET', report: null });
    render(<RestorePanel token="tok" instances={[local]} />);
    await uploadAndPreflight();
    expect(await screen.findByText(/preflight rejected/i)).toHaveTextContent('INCOMPATIBLE_TARGET');
    fireEvent.change(screen.getByLabelText(/type the target id/i), { target: { value: 'local-1' } });
    expect(start()).toBeDisabled();
  });

  it('renders the verdict report with ids, counts and english warnings', async () => {
    render(<RestorePanel token="tok" instances={[local]} />);
    await uploadAndPreflight();
    const verdict = await screen.findByLabelText('Preflight verdict');
    expect(verdict).toHaveTextContent('src-9 (Source label)');
    expect(verdict).toHaveTextContent('local-1 (Local instance)');
    expect(verdict).toHaveTextContent('Table posts');
    expect(verdict).toHaveTextContent('Auth users');
    expect(verdict).toHaveTextContent('Storage buckets');
    expect(verdict).toHaveTextContent('Storage objects');
    expect(screen.getByText('All users will be signed out and must re-enrol MFA.')).toBeInTheDocument();
    expect(screen.getByText(/not a point-in-time snapshot/i)).toBeInTheDocument();
    expect(screen.getByText(/flagged during capture/i)).toBeInTheDocument();
    expect(screen.getByText(/cms is blocked/i)).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/synthetic/i);
  });

  it('starts the restore with a fresh Idempotency-Key per attempt and reports the job', async () => {
    const onStarted = vi.fn();
    render(<RestorePanel token="tok" instances={[local]} onStarted={onStarted} />);
    await uploadAndPreflight();
    await screen.findByText(/preflight passed/i);
    fireEvent.change(screen.getByLabelText(/type the target id/i), { target: { value: 'local-1' } });
    fireEvent.click(start());
    await waitFor(() => expect(startMock).toHaveBeenCalledTimes(1));
    const [token, request, key] = startMock.mock.calls[0];
    expect(token).toBe('tok');
    expect(request).toEqual({ package_id: 'pkg-1', target_instance_id: 'local-1', confirm_target: 'local-1' });
    expect(key).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/);
    await waitFor(() => expect(onStarted).toHaveBeenCalledWith(job));
    expect(screen.getByText(/restore started/i)).toHaveTextContent('job-r1');
  });

  it('shows the safe reason code when a request fails', async () => {
    startMock.mockRejectedValue(new BackupApiError(409, 'Conflict', 'INSTANCE_BUSY'));
    render(<RestorePanel token="tok" instances={[local]} />);
    await uploadAndPreflight();
    await screen.findByText(/preflight passed/i);
    fireEvent.change(screen.getByLabelText(/type the target id/i), { target: { value: 'local-1' } });
    fireEvent.click(start());
    expect(await screen.findByRole('alert')).toHaveTextContent('INSTANCE_BUSY');
    expect(toast.error).toHaveBeenCalledWith('The request failed. Reason: INSTANCE_BUSY');
  });

  it('shows the upload rejection reason in a toast without an inline routine alert', async () => {
    uploadMock.mockRejectedValue(new BackupApiError(422, 'Unprocessable', 'ZIP_CORRUPT'));
    render(<RestorePanel token="tok" instances={[local]} />);
    fireEvent.click(screen.getByRole('radio', { name: /Local instance/ }));
    fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['z'], 'b.zip')] } });
    fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('The request failed. Reason: ZIP_CORRUPT'));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});
