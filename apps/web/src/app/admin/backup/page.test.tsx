import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { toast } from 'sonner';

vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
import AdminBackupPage from './page';
import { BackupApiError, createBackupJob, getBackupStatus, listBackupInstances, listBackupJobs, type BackupInstance, type BackupJob } from '@/domains/backup';

vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: 'tok', userInfo: { name: 'Admin', email: 'admin@example.com' } }) }));
vi.mock('@/domains/backup', async () => {
  const actual = await vi.importActual<typeof import('@/domains/backup')>('@/domains/backup');
  // WU-14 test-support: the page now also loads the job list and IF-11 status through these two calls.
  return {
    ...actual,
    listBackupInstances: vi.fn(),
    createBackupJob: vi.fn(),
    listBackupJobs: vi.fn(async () => ({ jobs: [], next_cursor: null })),
    getBackupStatus: vi.fn(async () => ({
      state: 'ready',
      disabled_reason: null,
      db_healthy: true,
      admissions_open: true,
      reconciliation: null,
      cleanup: null,
      escalation: { owner: 'project_owner', visible: false },
    })),
  };
});

const listMock = vi.mocked(listBackupInstances);
const createMock = vi.mocked(createBackupJob);

const instance: BackupInstance = {
  id: 'inst-1',
  label: 'Local development instance',
  environment: 'development',
  operations: ['create'],
  capabilities: { create: true, upload: false, preflight: false, restore: false, download: false },
};
const job: BackupJob = {
  id: 'job-1',
  instance_id: 'inst-1',
  instance_label: 'Local development instance',
  operation: 'backup',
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
  correlation_id: 'corr-1',
  created_at: '2026-11-28T00:00:00Z',
  started_at: null,
  finished_at: null,
};

const renderPage = () => render(<MemoryRouter><AdminBackupPage /></MemoryRouter>);
/** Opens the Create backup dialog from the header button and scopes queries to it. */
const openCreate = async () => {
  fireEvent.click(await screen.findByRole('button', { name: /create backup/i }));
  return within(screen.getByRole('dialog', { name: /create a backup/i }));
};
const submitIn = (dialog: ReturnType<typeof within>) => dialog.getByRole('button', { name: /create backup/i });

describe('AdminBackupPage', () => {
  beforeEach(() => {
    listMock.mockReset();
    createMock.mockReset();
    vi.mocked(listBackupJobs).mockResolvedValue({ jobs: [], next_cursor: null });
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
  });

  it('lists instances with the caller token and renders label and environment', async () => {
    listMock.mockResolvedValue({ instances: [instance] });
    renderPage();
    await waitFor(() => expect(listMock).toHaveBeenCalled());
    const dialog = await openCreate();
    expect((await dialog.findAllByText('Local development instance')).length).toBeGreaterThan(0);
    expect(dialog.getAllByText('development').length).toBeGreaterThan(0);
    expect(listMock).toHaveBeenCalledWith('tok');
    expect(screen.getByRole('heading', { level: 1, name: /backup/i })).toBeInTheDocument();
  });

  // TS-38
  it('ts38_empty_instance_list_disables_submission', async () => {
    listMock.mockResolvedValue({ instances: [] });
    renderPage();
    const dialog = await openCreate();
    expect(await dialog.findByText(/no backup instance is available/i)).toBeInTheDocument();
    expect(submitIn(dialog)).toBeDisabled();
    fireEvent.click(submitIn(dialog));
    expect(createMock).not.toHaveBeenCalled();
  });

  it('ts38_unavailable_instance_list_disables_submission_and_can_be_retried', async () => {
    listMock.mockRejectedValueOnce(new BackupApiError(503, 'BACKUP_DISABLED', 'NOT_CONFIGURED'));
    renderPage();
    const dialog = await openCreate();
    expect(await dialog.findByRole('alert')).toHaveTextContent(/unable to load/i);
    expect(submitIn(dialog)).toBeDisabled();

    listMock.mockResolvedValueOnce({ instances: [instance] });
    fireEvent.click(dialog.getByRole('button', { name: /retry/i }));
    await waitFor(() => expect(submitIn(dialog)).toBeEnabled());
    expect(listMock).toHaveBeenCalledTimes(2);
  });

  it('ts38_submission_is_disabled_while_the_list_is_loading', async () => {
    listMock.mockReturnValue(new Promise(() => {}));
    renderPage();
    const dialog = await openCreate();
    expect(submitIn(dialog)).toBeDisabled();
  });

  it('selects the single listed instance and creates a job for it with a fresh key', async () => {
    listMock.mockResolvedValue({ instances: [instance] });
    createMock.mockResolvedValue({ job, replayed: false });
    renderPage();
    const dialog = await openCreate();
    await waitFor(() => expect(submitIn(dialog)).toBeEnabled());
    fireEvent.click(submitIn(dialog));
    await waitFor(() => expect(createMock).toHaveBeenCalledTimes(1));
    const [token, instanceId, key] = createMock.mock.calls[0];
    expect(token).toBe('tok');
    expect(instanceId).toBe('inst-1');
    expect(key).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/);
    await waitFor(() => expect(toast.success).toHaveBeenCalledWith('Backup job created. Reference: job-1'));
  });

  // AC5: the create control is not rendered while backup is disabled
  it('ac5_create_button_is_not_rendered_when_status_is_disabled', async () => {
    vi.mocked(getBackupStatus).mockResolvedValueOnce({
      state: 'disabled',
      disabled_reason: 'NOT_CONFIGURED',
      db_healthy: true,
      admissions_open: false,
      reconciliation: null,
      cleanup: null,
      escalation: { owner: 'project_owner', visible: true },
    });
    listMock.mockResolvedValue({ instances: [instance] });
    renderPage();
    expect(await screen.findByText(/backup is disabled/i)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /create backup/i })).not.toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/synthetic/i);
  });

  // AC-20
  it('ac20_create_backup_opens_a_dialog_that_closes_on_create_and_opens_the_job_drawer', async () => {
    const succeeded: BackupJob = { ...job, status: 'succeeded' };
    listMock.mockResolvedValue({ instances: [instance] });
    createMock.mockResolvedValue({ job, replayed: false });
    renderPage();
    const dialog = await openCreate();
    expect(dialog.getByRole('radio', { name: /Local development instance/ })).toBeInTheDocument();
    await waitFor(() => expect(submitIn(dialog)).toBeEnabled());
    vi.mocked(listBackupJobs).mockResolvedValue({ jobs: [succeeded], next_cursor: null });
    fireEvent.click(submitIn(dialog));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: /create a backup/i })).not.toBeInTheDocument());
    const drawer = await screen.findByRole('dialog', { name: /backup job details/i });
    expect(within(drawer).getByRole('region', { name: /backup job details/i })).toHaveTextContent('job-1');
  });

  it('keeps the job drawer open with the last known job when it drops out of the polled list, and updates when it returns', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      listMock.mockResolvedValue({ instances: [instance] });
      vi.mocked(listBackupJobs)
        .mockResolvedValueOnce({ jobs: [{ ...job, status: 'running' }], next_cursor: null })
        .mockResolvedValueOnce({ jobs: [{ ...job, id: 'job-2', status: 'running' }], next_cursor: null })
        .mockResolvedValue({ jobs: [{ ...job, status: 'succeeded' }], next_cursor: null });
      renderPage();
      fireEvent.click(await screen.findByRole('button', { name: 'job-1' }));
      const details = () => within(screen.getByRole('dialog', { name: /backup job details/i })).getByRole('region', { name: /backup job details/i });
      expect(details()).toHaveTextContent('job-1');
      expect(within(screen.getByRole('dialog', { name: /backup job details/i })).getByRole('button', { name: 'Close' })).toHaveClass('min-h-11');

      await vi.advanceTimersByTimeAsync(2000);
      await screen.findByRole('button', { name: 'job-2' });
      expect(screen.queryByRole('button', { name: 'job-1' })).not.toBeInTheDocument();
      expect(details()).toHaveTextContent('job-1');

      await vi.advanceTimersByTimeAsync(2000);
      await waitFor(() => expect(details()).toHaveTextContent(/succeeded/i));
    } finally {
      vi.useRealTimers();
    }
  });

  // Reviewer note 1: Retry stays reachable from the Restore tab while backup is disabled.
  it('offers Retry in restore step 1 when backup is disabled and instances fail to load', async () => {
    vi.mocked(getBackupStatus).mockResolvedValueOnce({
      state: 'disabled',
      disabled_reason: 'NOT_CONFIGURED',
      db_healthy: true,
      admissions_open: false,
      reconciliation: null,
      cleanup: null,
      escalation: { owner: 'project_owner', visible: true },
    });
    listMock.mockRejectedValueOnce(new BackupApiError(503, 'BACKUP_DISABLED', 'NOT_CONFIGURED'));
    renderPage();
    expect(await screen.findByText(/backup is disabled/i)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /create backup/i })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('tab', { name: 'Restore' }));
    const panel = screen.getByRole('tabpanel');
    expect(await within(panel).findByText('Unable to load backup instances.')).toBeInTheDocument();
    listMock.mockResolvedValueOnce({ instances: [instance] });
    fireEvent.click(within(panel).getByRole('button', { name: /retry/i }));
    await waitFor(() => expect(listMock).toHaveBeenCalledTimes(2));
  });
});
