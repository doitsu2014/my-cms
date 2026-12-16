import { render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { BackupInstance, BackupJob, BackupStatus } from '@/domains/backup';
import BackupSummary from './backup-summary';

const caps = { create: true, upload: true, preflight: true, restore: true, download: true };
const instance = (id: string, environment: string): BackupInstance => ({
  id,
  label: id,
  environment,
  operations: [],
  capabilities: caps,
});
const job = (id: string, over: Partial<BackupJob> = {}): BackupJob => ({
  id,
  instance_id: 'local-1',
  instance_label: 'Local',
  operation: 'backup',
  status: 'failed',
  reason_code: null,
  step: null,
  package_id: null,
  warnings: 0,
  recovery_point_id: null,
  synthetic: false,
  download_eligible: false,
  components: [],
  progress: null,
  correlation_id: `c-${id}`,
  created_at: '2026-11-20T10:00:00Z',
  started_at: null,
  finished_at: null,
  ...over,
});
const degraded: BackupStatus = {
  state: 'degraded',
  disabled_reason: null,
  db_healthy: true,
  admissions_open: true,
  reconciliation: null,
  cleanup: null,
  escalation: { owner: 'project_owner', visible: false },
};

const stat = (title: string) => screen.getByText(title).closest('.stat') as HTMLElement;

describe('BackupSummary', () => {
  // AC-18
  it('shows health with an icon, the newest succeeded backup, instances and the recent job count', () => {
    const jobs = [
      job('old', { status: 'succeeded', finished_at: '2026-11-21T10:00:00Z' }),
      job('new', { status: 'succeeded', finished_at: '2026-11-25T08:30:00Z' }),
      job('restore', { operation: 'restore', status: 'succeeded', finished_at: '2026-11-30T00:00:00Z' }),
      job('failed'),
    ];
    render(
      <BackupSummary
        status={degraded}
        phase="ready"
        instances={[instance('a', 'local'), instance('b', 'staging'), instance('c', 'local')]}
        instancesState="ready"
        jobs={jobs}
      />,
    );
    const health = stat('Health');
    expect(health).toHaveTextContent('Degraded');
    expect(health.querySelector('svg')).not.toBeNull();
    expect(stat('Last successful backup')).toHaveTextContent(new Date('2026-11-25T08:30:00Z').toLocaleString());
    expect(within(stat('Instances')).getByText('3')).toBeInTheDocument();
    expect(stat('Instances')).toHaveTextContent('local, staging');
    expect(within(stat('Recent jobs')).getByText('4')).toBeInTheDocument();
  });

  it('says "None in recent jobs" without a succeeded backup, and Unavailable when lists fail', () => {
    render(<BackupSummary status={null} phase="error" instances={[]} instancesState="error" jobs={[job('failed')]} />);
    expect(stat('Last successful backup')).toHaveTextContent('None in recent jobs');
    expect(stat('Health')).toHaveTextContent('Unavailable');
    expect(stat('Instances')).toHaveTextContent('Unavailable');
  });
});
