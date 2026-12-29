import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import AdminBackupPage from './page';
import {
  BackupApiError,
  cancelBackupUpload,
  createBackupJob,
  getBackupStatus,
  listBackupInstances,
  listBackupJobs,
  runBackupPreflight,
  startBackupRestore,
  uploadBackupPackage,
  type BackupInstance,
  type BackupJob,
  type BackupStatus,
} from '@/domains/backup';

const auth = vi.hoisted(() => ({ token: 'tok' }));
vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: auth.token, userInfo: { name: 'Admin', email: 'admin@example.com' } }) }));
vi.mock('@/domains/backup', async () => {
  const actual = await vi.importActual<typeof import('@/domains/backup')>('@/domains/backup');
  return {
    ...actual,
    listBackupInstances: vi.fn(),
    createBackupJob: vi.fn(),
    listBackupJobs: vi.fn(),
    getBackupStatus: vi.fn(),
    uploadBackupPackage: vi.fn(),
    cancelBackupUpload: vi.fn(async () => {}),
    runBackupPreflight: vi.fn(),
    startBackupRestore: vi.fn(),
  };
});

const instancesMock = vi.mocked(listBackupInstances);
const createMock = vi.mocked(createBackupJob);
const jobsMock = vi.mocked(listBackupJobs);
const statusMock = vi.mocked(getBackupStatus);

const instance: BackupInstance = {
  id: 'local-1',
  label: 'Local development instance',
  environment: 'local',
  operations: ['backup_db_slice'],
  capabilities: { create: true, upload: false, preflight: true, restore: false, download: false },
};
const job = (id: string, over: Partial<BackupJob> = {}): BackupJob => ({
  id,
  instance_id: 'local-1',
  instance_label: 'Local development instance',
  operation: 'backup_db_slice',
  status: 'incomplete',
  reason_code: 'REQUIRED_COMPONENTS_UNAVAILABLE',
  step: null,
  package_id: null,
  warnings: 0,
  recovery_point_id: null,
  synthetic: false,
  download_eligible: false,
  components: [],
  progress: null,
  correlation_id: `c-${id}`,
  created_at: '2026-11-22T10:00:00Z',
  started_at: null,
  finished_at: null,
  ...over,
});
const ready: BackupStatus = {
  state: 'ready',
  disabled_reason: null,
  db_healthy: true,
  admissions_open: true,
  reconciliation: null,
  cleanup: null,
  escalation: { owner: 'project_owner', visible: false },
};

const renderPage = () => render(<MemoryRouter><AdminBackupPage /></MemoryRouter>);

describe('AdminBackupPage status wiring (WU-14)', () => {
  beforeEach(() => {
    auth.token = 'tok';
    instancesMock.mockReset().mockResolvedValue({ instances: [instance] });
    createMock.mockReset();
    jobsMock.mockReset().mockResolvedValue({ jobs: [job('job-a'), job('job-b', { status: 'failed' })], next_cursor: null });
    statusMock.mockReset().mockResolvedValue(ready);
  });

  it('renders the status banner, the job list and the restore panel', async () => {
    renderPage();
    expect(await screen.findByRole('table', { name: /backup jobs/i })).toBeInTheDocument();
    expect(await screen.findByText(/backup is ready/i)).toBeInTheDocument();
    expect(statusMock).toHaveBeenCalledWith('tok');
    expect(jobsMock).toHaveBeenCalledWith('tok');
    fireEvent.click(screen.getByRole('tab', { name: 'Restore' }));
    expect(screen.getByRole('heading', { name: /restore from a backup package/i })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /download/i })).not.toBeInTheDocument();
  });

  it('shows the escalation banner with the project owner when IF-11 says so', async () => {
    statusMock.mockResolvedValue({
      ...ready,
      state: 'degraded',
      cleanup: { pending: 0, exhausted: 1, orphan_discovered: 0, ownership_incidents: 0 },
      escalation: { owner: 'project_owner', visible: true },
    });
    renderPage();
    expect(await screen.findByText(/escalate to the project owner/i)).toBeInTheDocument();
  });

  it('selecting a job shows its detail with status text and no download control', async () => {
    renderPage();
    const table = await screen.findByRole('table', { name: /backup jobs/i });
    fireEvent.click(within(table).getByRole('button', { name: /job-b/ }));
    const detail = await screen.findByRole('region', { name: /backup job details/i });
    expect(within(detail).getByText('Failed')).toBeInTheDocument();
    expect(within(detail).getByText('c-job-b')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /download/i })).not.toBeInTheDocument();
  });

  it('refreshes the job list and status after a job is created', async () => {
    const created = job('job-new', { status: 'queued', reason_code: null });
    createMock.mockResolvedValue({ job: created, replayed: false });
    renderPage();
    await screen.findByRole('table', { name: /backup jobs/i });
    const before = jobsMock.mock.calls.length;
    const statusBefore = statusMock.mock.calls.length;
    jobsMock.mockResolvedValue({ jobs: [created, job('job-a')], next_cursor: null });
    fireEvent.click(screen.getByRole('button', { name: /create backup/i }));
    const dialog = within(screen.getByRole('dialog', { name: /create a backup/i }));
    await waitFor(() => expect(dialog.getByRole('button', { name: /create backup/i })).toBeEnabled());
    fireEvent.click(dialog.getByRole('button', { name: /create backup/i }));
    await waitFor(() => expect(jobsMock.mock.calls.length).toBeGreaterThan(before));
    expect(statusMock.mock.calls.length).toBeGreaterThan(statusBefore);
    expect(await screen.findByRole('button', { name: /job-new/ })).toBeInTheDocument();
  });

  it('keeps the page usable when the jobs and status requests fail', async () => {
    jobsMock.mockRejectedValue(new Error('boom'));
    statusMock.mockRejectedValue(new Error('boom'));
    renderPage();
    expect(await screen.findByText(/backup status is unavailable/i)).toBeInTheDocument();
    expect(await screen.findByText(/unable to refresh backup jobs/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /create backup/i })).toBeInTheDocument();
  });

  // AC-19
  it('ac19_backups_tab_is_default_and_only_the_active_panel_is_in_the_dom', async () => {
    renderPage();
    const backupsTab = screen.getByRole('tab', { name: 'Backups' });
    const restoreTab = screen.getByRole('tab', { name: 'Restore' });
    expect(backupsTab).toHaveAttribute('aria-selected', 'true');
    expect(await screen.findByRole('table', { name: /backup jobs/i })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: /restore from a backup package/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('radio')).not.toBeInTheDocument();

    fireEvent.click(restoreTab);
    expect(restoreTab).toHaveAttribute('aria-selected', 'true');
    expect(screen.queryByRole('table', { name: /backup jobs/i })).not.toBeInTheDocument();
    expect(screen.getByRole('tabpanel')).toHaveAttribute('aria-labelledby', 'backup-tab-restore');

    // Leaving Restore discards its progress: coming back starts at step 1.
    fireEvent.click(screen.getByRole('radio', { name: /Local development instance/ }));
    fireEvent.keyDown(restoreTab, { key: 'ArrowLeft' });
    expect(backupsTab).toHaveAttribute('aria-selected', 'true');
    expect(backupsTab).toHaveFocus();
    fireEvent.keyDown(backupsTab, { key: 'ArrowRight' });
    expect(screen.getByRole('tab', { name: 'Restore' })).toHaveAttribute('aria-selected', 'true');
    expect(document.querySelector('[aria-current="step"]')).toHaveTextContent('Choose target');
    expect(screen.getByRole('radio', { name: /Local development instance/ })).not.toBeChecked();
  });

  // AC-21
  it('ac21_a_job_opens_in_a_drawer_with_download_only_for_an_eligible_succeeded_backup', async () => {
    jobsMock.mockResolvedValue({
      jobs: [
        job('job-ok', { operation: 'backup', status: 'succeeded', reason_code: null, download_eligible: true }),
        job('job-b', { status: 'failed' }),
      ],
      next_cursor: null,
    });
    renderPage();
    const table = await screen.findByRole('table', { name: /backup jobs/i });
    fireEvent.click(within(table).getByRole('button', { name: /job-ok/ }));
    let drawer = await screen.findByRole('dialog', { name: /backup job details/i });
    expect(within(drawer).getByRole('region', { name: /backup job details/i })).toBeInTheDocument();
    expect(within(drawer).getByRole('button', { name: /download/i })).toBeInTheDocument();

    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    fireEvent.click(within(table).getByRole('button', { name: /job-b/ }));
    drawer = await screen.findByRole('dialog', { name: /backup job details/i });
    expect(within(drawer).queryByRole('button', { name: /download/i })).not.toBeInTheDocument();
  });

  // Reviewer note 2 / 6: the job drawer also opens after a restore starts.
  it('opens the job drawer after a restore is started from the Restore tab', async () => {
    const restorable: BackupInstance = { ...instance, capabilities: { ...instance.capabilities, restore: true } };
    instancesMock.mockResolvedValue({ instances: [restorable] });
    vi.mocked(uploadBackupPackage).mockResolvedValue({
      id: 'pkg-1',
      target_instance_id: 'local-1',
      bytes: 1,
      sha256: 'x',
      expires_at: 'e',
      created_at: 'c',
      source: { instance_id: 'local-1', label: 'Local', environment: 'local' },
    });
    vi.mocked(runBackupPreflight).mockResolvedValue({ verdict: 'passed', reason_code: null, report: null });
    const restoreJob = job('job-restore', { operation: 'restore', status: 'queued', reason_code: null });
    vi.mocked(startBackupRestore).mockResolvedValue({ job: restoreJob, replayed: false });
    renderPage();
    await screen.findByRole('table', { name: /backup jobs/i });
    fireEvent.click(screen.getByRole('tab', { name: 'Restore' }));
    fireEvent.click(await screen.findByRole('radio', { name: /Local development instance/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
    fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['z'], 'b.zip')] } });
    fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
    await screen.findByText('Reference: pkg-1');
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
    fireEvent.click(screen.getByRole('button', { name: 'Preflight' }));
    await screen.findByText(/preflight passed/i);
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
    fireEvent.change(screen.getByLabelText(/type the target id/i), { target: { value: 'local-1' } });
    jobsMock.mockResolvedValue({ jobs: [restoreJob, job('job-a')], next_cursor: null });
    fireEvent.click(screen.getByRole('button', { name: /start restore/i }));
    const drawer = await screen.findByRole('dialog', { name: /backup job details/i });
    expect(within(drawer).getByRole('region', { name: /backup job details/i })).toHaveTextContent('job-restore');
    expect(screen.getByText(/restore started/i)).toHaveTextContent('job-restore');
  });

  describe('while the instance list reloads after a token renewal', () => {
    const restorable: BackupInstance = { ...instance, capabilities: { ...instance.capabilities, restore: true } };
    const page = () => <MemoryRouter><AdminBackupPage /></MemoryRouter>;

    /** Starts an upload with an open session, then renews the token while the instance list cannot load. */
    async function uploadThenLoseTheList() {
      let fail: ((error: unknown) => void) | undefined;
      const signals: (AbortSignal | undefined)[] = [];
      vi.mocked(uploadBackupPackage).mockReset().mockImplementation((_token, _target, _file, options) => {
        signals.push(options?.signal);
        options?.onSession?.({ id: 'up-1', target_instance_id: 'local-1', bytes: 1, received_bytes: 0, part_size: 1, expires_at: 'e' });
        return new Promise((_resolve, reject) => { fail = reject; });
      });
      instancesMock.mockReset().mockResolvedValueOnce({ instances: [restorable] }).mockRejectedValue(new Error('offline'));
      const view = render(page());
      fireEvent.click(screen.getByRole('tab', { name: 'Restore' }));
      fireEvent.click(await screen.findByRole('radio', { name: /Local development instance/ }));
      fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
      fireEvent.change(screen.getByLabelText('Backup package (.zip)'), { target: { files: [new File(['z'], 'b.zip')] } });
      fireEvent.click(screen.getByRole('button', { name: 'Upload' }));
      await waitFor(() => expect(signals).toHaveLength(1));

      auth.token = 'renewed';
      view.rerender(page());
      await waitFor(() => expect(instancesMock).toHaveBeenCalledTimes(2));
      expect(await screen.findByText('Unavailable')).toBeInTheDocument();
      return { view, signal: signals[0], fail: (error: unknown) => fail?.(error) };
    }

    it('keeps the running upload and its step on screen', async () => {
      const { signal } = await uploadThenLoseTheList();
      expect(screen.getByRole('progressbar', { name: 'Package upload' })).toBeInTheDocument();
      expect(document.querySelector('[aria-current="step"]')).toHaveTextContent('Upload package');
      expect(signal?.aborted).toBe(false);
      expect(cancelBackupUpload).not.toHaveBeenCalled();
    });

    it('still shows an upload error and Resume afterwards', async () => {
      const { fail } = await uploadThenLoseTheList();
      fail(new BackupApiError(502));
      expect(await screen.findByRole('button', { name: 'Resume upload' })).toBeEnabled();
      expect(screen.getByText('Reason: HTTP 502')).toBeInTheDocument();
    });

    it('leaving the Restore tab cancels the upload', async () => {
      const { signal } = await uploadThenLoseTheList();
      fireEvent.click(screen.getByRole('tab', { name: 'Backups' }));
      expect(signal?.aborted).toBe(true);
      expect(cancelBackupUpload).toHaveBeenCalledWith('renewed', 'up-1');
    });
  });
});
