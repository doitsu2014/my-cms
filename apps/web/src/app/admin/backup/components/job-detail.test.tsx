import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { toast } from 'sonner';

vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
import JobDetail from './job-detail';
import { BackupApiError, backupJobSchema, downloadBackupPackage, KNOWN_BACKUP_JOB_STATUSES, type BackupJob } from '@/domains/backup';

vi.mock('@/domains/backup', async () => {
  const actual = await vi.importActual<typeof import('@/domains/backup')>('@/domains/backup');
  return { ...actual, downloadBackupPackage: vi.fn() };
});
const downloadMock = vi.mocked(downloadBackupPackage);
beforeEach(() => {
  downloadMock.mockReset();
  vi.mocked(toast.success).mockReset();
  vi.mocked(toast.error).mockReset();
});

const CANARY = '<img src=x onerror="window.__canary=1">';

const baseJob: BackupJob = {
  id: '0b6f0f0e-6a9c-4f51-8f3c-3d2a1c9e7a10',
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

const incompleteJob: BackupJob = {
  ...baseJob,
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

describe('JobDetail', () => {
  // TS-12a: every status of a non-backup job passes the zod schema, renders, and offers no download
  it.each(KNOWN_BACKUP_JOB_STATUSES)('ts12a_status_%s_parses_renders_and_offers_no_download', (status) => {
    const parsed = backupJobSchema.parse({ ...baseJob, status });
    const { container } = render(<JobDetail job={parsed} />);
    expect(screen.getByRole('heading', { name: /backup job details/i })).toBeInTheDocument();
    expect(screen.getByText(baseJob.id)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /download/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('link')).not.toBeInTheDocument();
    expect(container.querySelector('a, [download]')).toBeNull();
  });

  it('ts12a_an_unrecognised_status_renders_the_safe_fallback_with_no_download', () => {
    const parsed = backupJobSchema.parse({ ...baseJob, status: 'archived' });
    expect(parsed.status).toBe('unknown');
    render(<JobDetail job={parsed} />);
    expect(screen.getByText('Unknown status')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /download/i })).not.toBeInTheDocument();
  });

  it('shows the incomplete outcome, reason, components and measured progress as text', () => {
    render(<JobDetail job={incompleteJob} />);
    expect(screen.getByText('Incomplete')).toBeInTheDocument();
    expect(screen.getByText(/not restorable/i)).toBeInTheDocument();
    expect(screen.getByText('REQUIRED_COMPONENTS_UNAVAILABLE')).toBeInTheDocument();
    const components = screen.getByRole('list', { name: /components/i });
    expect(within(components).getAllByRole('listitem')).toHaveLength(3);
    expect(within(components).getByText(/database/i)).toBeInTheDocument();
    expect(within(components).getByText('AUTH_NOT_CAPTURED')).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/synthetic/i);
    expect(screen.getByText(/1 of 1/)).toBeInTheDocument();
    expect(screen.getByText('c-7f3a9e12')).toBeInTheDocument();
    expect(screen.getByText('Local development instance')).toBeInTheDocument();
  });

  it('says progress is not measured when the server reports none, and shows no components message', () => {
    render(<JobDetail job={baseJob} />);
    expect(screen.getByText(/not measured/i)).toBeInTheDocument();
    expect(screen.getByText(/no component results recorded/i)).toBeInTheDocument();
  });

  // TS-18: server strings are React text only
  it('ts18_html_bearing_server_strings_render_escaped_and_never_as_markup', () => {
    const job: BackupJob = {
      ...incompleteJob,
      instance_label: CANARY,
      reason_code: CANARY,
      correlation_id: CANARY,
      components: [{ name: 'database', state: 'unavailable', reason_code: CANARY }],
    };
    const { container } = render(<JobDetail job={job} />);
    expect(container.querySelector('img')).toBeNull();
    expect(container.querySelector('[onerror]')).toBeNull();
    expect(container.innerHTML).not.toContain('<img');
    expect(container.innerHTML).toContain('&lt;img');
    expect(screen.getAllByText(CANARY).length).toBeGreaterThanOrEqual(3);
    expect((window as unknown as { __canary?: number }).__canary).toBeUndefined();
  });

  // AC25: download only for a succeeded backup
  it('ac25_offers_download_only_for_a_succeeded_backup_job', async () => {
    const done: BackupJob = { ...baseJob, operation: 'backup', status: 'succeeded', download_eligible: true };
    const { rerender } = render(<JobDetail job={done} token="tok" />);
    downloadMock.mockResolvedValue();
    fireEvent.click(screen.getByRole('button', { name: /download/i }));
    await waitFor(() => expect(downloadMock).toHaveBeenCalledWith('tok', done.id));
    expect(toast.success).toHaveBeenCalledWith('Backup package download started.');
    rerender(<JobDetail job={{ ...done, operation: 'restore' }} token="tok" />);
    expect(screen.queryByRole('button', { name: /download/i })).not.toBeInTheDocument();
    rerender(<JobDetail job={{ ...done, status: 'running', download_eligible: false }} token="tok" />);
    expect(screen.queryByRole('button', { name: /download/i })).not.toBeInTheDocument();
  });

  it('shows the download failure reason in a fixed-copy toast', async () => {
    downloadMock.mockRejectedValue(new BackupApiError(403, 'Forbidden', 'PACKAGE_EXPIRED'));
    render(<JobDetail job={{ ...baseJob, operation: 'backup', status: 'succeeded', download_eligible: true }} />);
    fireEvent.click(screen.getByRole('button', { name: /download/i }));
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('Unable to download the package. Reason: PACKAGE_EXPIRED'));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('ac25_failed_restore_shows_step_reason_and_rollback_text', () => {
    const job: BackupJob = { ...baseJob, operation: 'restore', status: 'failed', step: 'db_apply', reason_code: 'ROLLED_BACK', warnings: 2 };
    render(<JobDetail job={job} />);
    expect(screen.getByText('db_apply')).toBeInTheDocument();
    expect(screen.getByText('ROLLED_BACK')).toBeInTheDocument();
    expect(screen.getByText('The target was rolled back to its state before the restore.')).toBeInTheDocument();
    expect(screen.getByText('2')).toBeInTheDocument();
  });

  it('does not show rollback text for other failure reasons', () => {
    render(<JobDetail job={{ ...baseJob, operation: 'restore', status: 'failed', step: 'verify', reason_code: 'VERIFY_FAILED' }} />);
    expect(screen.queryByText(/rolled back/i)).not.toBeInTheDocument();
  });

  it('shows an explicit recovery-required block with the recovery point', () => {
    render(<JobDetail job={{ ...baseJob, operation: 'restore', status: 'recovery-required', recovery_point_id: 'rp-7' }} />);
    expect(screen.getByRole('alert')).toHaveTextContent('Recovery required: target may be inconsistent; recovery point rp-7');
  });
});
