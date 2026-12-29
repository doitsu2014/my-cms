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
const continueBtn = () => screen.getByRole('button', { name: 'Continue' });
const next = () => fireEvent.click(continueBtn());
const back = () => fireEvent.click(screen.getByRole('button', { name: 'Back' }));
const currentStep = () => document.querySelector('[aria-current="step"]')?.textContent;

async function uploadAndPreflight() {
  fireEvent.click(screen.getByRole('radio', { name: /Local instance/ }));
  next();
  fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['z'], 'b.zip')] } });
  fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
  await screen.findByText('Reference: pkg-1');
  next();
  fireEvent.click(screen.getByRole('button', { name: 'Preflight' }));
}

/** After a passed preflight, move on to the Confirm step. */
async function toConfirm() {
  await uploadAndPreflight();
  await screen.findByText(/preflight passed/i);
  next();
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
    expect(screen.queryByRole('button', { name: 'Upload' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Preflight' })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('radio', { name: /Local instance/ }));
    next();
    expect(screen.getByRole('button', { name: 'Upload' })).toBeDisabled();
    fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['z'], 'b.zip')] } });
    expect(screen.getByRole('button', { name: 'Upload' })).toBeEnabled();
    expect(continueBtn()).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
    await waitFor(() => expect(continueBtn()).toBeEnabled());
    next();
    expect(screen.getByRole('button', { name: 'Preflight' })).toBeEnabled();
    expect(uploadMock).toHaveBeenCalledWith('tok', 'local-1', expect.any(File), expect.any(Object));
  });

  // AC26
  it('ac26_start_is_disabled_until_the_typed_id_matches_and_preflight_passed', async () => {
    render(<RestorePanel token="tok" instances={[local]} />);
    // The confirmation cannot be typed before preflight passed: it only exists in step 4.
    expect(screen.queryByLabelText(/type the target id/i)).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /start restore/i })).not.toBeInTheDocument();

    await toConfirm();
    const input = screen.getByLabelText(/type the target id/i);
    expect(start()).toBeDisabled(); // preflight passed but nothing typed yet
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
    next();
    fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['z'], 'b.zip')] } });
    fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
    await screen.findByText('Reference: pkg-1');
    next();
    fireEvent.click(screen.getByRole('button', { name: 'Preflight' }));
    await screen.findByText(/preflight passed/i);
    next();
    expect(start()).toBeDisabled();
    await user.type(screen.getByLabelText(/type the target id/i), 'local-1');
    expect(start()).toBeEnabled();
  });

  it('keeps start disabled when the verdict is rejected and shows the reason', async () => {
    preflightMock.mockResolvedValue({ verdict: 'rejected', reason_code: 'INCOMPATIBLE_TARGET', report: null });
    render(<RestorePanel token="tok" instances={[local]} />);
    await uploadAndPreflight();
    expect(await screen.findByText(/preflight rejected/i)).toHaveTextContent('INCOMPATIBLE_TARGET');
    // Step 4 stays locked, so neither the confirmation nor Start can be reached.
    expect(continueBtn()).toBeDisabled();
    expect(screen.queryByLabelText(/type the target id/i)).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /start restore/i })).not.toBeInTheDocument();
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
    await toConfirm();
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
    await toConfirm();
    fireEvent.change(screen.getByLabelText(/type the target id/i), { target: { value: 'local-1' } });
    fireEvent.click(start());
    expect(await screen.findByRole('alert')).toHaveTextContent('INSTANCE_BUSY');
    expect(toast.error).toHaveBeenCalledWith('The request failed. Reason: INSTANCE_BUSY');
  });

  it('shows an upload rejection inside the step instead of a toast', async () => {
    uploadMock.mockRejectedValue(new BackupApiError(422, 'Unprocessable', 'ZIP_CORRUPT'));
    render(<RestorePanel token="tok" instances={[local]} />);
    fireEvent.click(screen.getByRole('radio', { name: /Local instance/ }));
    next();
    fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['z'], 'b.zip')] } });
    fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Reason: ZIP_CORRUPT (HTTP 422)');
    expect(toast.error).not.toHaveBeenCalled();
  });

  // AC22
  const sources = import.meta.glob<string>(['./restore-panel.tsx', './restore-upload-step.tsx'], { query: '?raw', import: 'default', eager: true });
  it('removed_classes_are_gone', () => {
    expect(Object.keys(sources)).toHaveLength(2);
    for (const source of Object.values(sources)) {
      expect(source).not.toMatch(/form-control|label-text|label-text-alt|input-bordered|file-input-bordered/);
    }
  });

  it('every_spinner_has_loading', () => {
    const spinners = Object.values(sources).flatMap((source) => source.match(/"[^"]*loading-spinner[^"]*"/g) ?? []);
    expect(spinners).toHaveLength(2);
    for (const classes of spinners) expect(classes).toMatch(/^"loading /);
  });

  it('shows a spinner while preflight runs', async () => {
    preflightMock.mockReturnValue(new Promise(() => {}));
    render(<RestorePanel token="tok" instances={[local]} />);
    await uploadAndPreflight();
    const button = screen.getByRole('button', { name: 'Preflight' });
    expect(button).toBeDisabled();
    expect(button.querySelector('.loading.loading-spinner')).not.toBeNull();
  });

  describe('stepper', () => {
    const local2: BackupInstance = { ...local, id: 'local-2', label: 'Second local' };

    // AC-22
    it('unlocks each step only when the previous one is satisfied', async () => {
      preflightMock.mockResolvedValueOnce({ verdict: 'rejected', reason_code: 'INCOMPATIBLE_TARGET', report: null });
      render(<RestorePanel token="tok" instances={[local]} />);
      expect(currentStep()).toBe('Choose target');
      expect(continueBtn()).toBeDisabled();
      fireEvent.click(screen.getByRole('radio', { name: /Local instance/ }));
      expect(continueBtn()).toBeEnabled();
      next();
      expect(currentStep()).toBe('Upload package');
      expect(continueBtn()).toBeDisabled();
      fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['z'], 'b.zip')] } });
      fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
      await screen.findByText('Reference: pkg-1');
      next();
      expect(currentStep()).toBe('Preflight review');
      fireEvent.click(screen.getByRole('button', { name: 'Preflight' }));
      await screen.findByText(/preflight rejected/i);
      expect(continueBtn()).toBeDisabled();
      fireEvent.click(screen.getByRole('button', { name: 'Preflight' }));
      await screen.findByText(/preflight passed/i);
      next();
      expect(currentStep()).toBe('Confirm');
      expect(screen.getByLabelText('Restore summary')).toHaveTextContent('pkg-1');
    });

    // AC-23
    it('needs the exact target id in step 4, and a new target clears package, verdict and confirmation', async () => {
      render(<RestorePanel token="tok" instances={[local, local2]} />);
      await toConfirm();
      const input = screen.getByLabelText(/type the target id/i);
      expect(input.closest('.border-error')).not.toBeNull();
      fireEvent.change(input, { target: { value: 'local-' } });
      expect(start()).toBeDisabled();
      fireEvent.change(input, { target: { value: 'LOCAL-1' } });
      expect(start()).toBeDisabled();
      fireEvent.change(input, { target: { value: 'local-1' } });
      expect(start()).toBeEnabled();

      back();
      back();
      back();
      expect(currentStep()).toBe('Choose target');
      fireEvent.click(screen.getByRole('radio', { name: /Second local/ }));
      next();
      expect(currentStep()).toBe('Upload package');
      expect(screen.queryByText(/package uploaded/i)).not.toBeInTheDocument();
      expect(continueBtn()).toBeDisabled();
      expect(screen.queryByLabelText('Preflight verdict')).not.toBeInTheDocument();
      expect(screen.queryByRole('button', { name: /start restore/i })).not.toBeInTheDocument();
      expect(startMock).not.toHaveBeenCalled();
    });

    it('starts with confirm_target equal to the typed id', async () => {
      render(<RestorePanel token="tok" instances={[local]} />);
      await toConfirm();
      fireEvent.change(screen.getByLabelText(/type the target id/i), { target: { value: 'local-1' } });
      fireEvent.click(start());
      await waitFor(() => expect(startMock).toHaveBeenCalledTimes(1));
      expect(startMock.mock.calls[0][1]).toEqual({ package_id: 'pkg-1', target_instance_id: 'local-1', confirm_target: 'local-1' });
    });

    it('cannot leave step 1 with only a production target', () => {
      render(<RestorePanel token="tok" instances={[prod]} />);
      expect(screen.getByText('Restore is disabled for production.')).toBeInTheDocument();
      expect(continueBtn()).toBeDisabled();
      fireEvent.click(continueBtn());
      expect(screen.queryByLabelText('Backup package (.zip)')).not.toBeInTheDocument();
    });

    // Reviewer note 5
    it('a new file from step 4 locks the later steps, and uploading again does not jump ahead', async () => {
      render(<RestorePanel token="tok" instances={[local]} />);
      await toConfirm();
      back();
      back();
      expect(currentStep()).toBe('Upload package');
      fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['y'], 'c.zip')] } });
      expect(currentStep()).toBe('Upload package');
      expect(continueBtn()).toBeDisabled();
      fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
      await waitFor(() => expect(uploadMock).toHaveBeenCalledTimes(2));
      await waitFor(() => expect(continueBtn()).toBeEnabled());
      expect(currentStep()).toBe('Upload package');
    });

    // Reviewer note 1
    it('shows a failed instance load with Retry in step 1', () => {
      const onRetry = vi.fn();
      render(<RestorePanel token="tok" instances={[]} instancesState="error" onRetry={onRetry} />);
      expect(screen.getByText('Unable to load backup instances.')).toBeInTheDocument();
      fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
      expect(onRetry).toHaveBeenCalledTimes(1);
    });

    it('shows loading in step 1 and cannot continue before instances arrive', () => {
      const { rerender } = render(<RestorePanel token="tok" instances={[]} instancesState="loading" />);
      expect(screen.getByRole('status', { name: 'Loading backup instances' })).toBeInTheDocument();
      expect(currentStep()).toBe('Choose target');
      expect(continueBtn()).toBeDisabled();
      rerender(<RestorePanel token="tok" instances={[local]} instancesState="ready" />);
      expect(continueBtn()).toBeDisabled();
      fireEvent.click(screen.getByRole('radio', { name: /Local instance/ }));
      expect(continueBtn()).toBeEnabled();
    });
  });
});
