import type { ReactNode } from 'react';
import { AlertTriangle, Ban, CheckCircle2, Clock, HelpCircle, Loader2 } from 'lucide-react';
import type { BackupInstance, BackupJob, BackupStatus } from '@/domains/backup';

export interface BackupSummaryProps {
  status: BackupStatus | null;
  phase: 'loading' | 'ready' | 'error';
  instances: BackupInstance[];
  instancesState: 'loading' | 'ready' | 'error';
  jobs: BackupJob[];
}

const HEALTH: Record<BackupStatus['state'], { text: string; icon: ReactNode; tone: string }> = {
  ready: { text: 'Ready', icon: <CheckCircle2 aria-hidden="true" />, tone: 'text-success' },
  not_ready: { text: 'Not ready', icon: <Clock aria-hidden="true" />, tone: 'text-warning' },
  degraded: { text: 'Degraded', icon: <AlertTriangle aria-hidden="true" />, tone: 'text-warning' },
  disabled: { text: 'Disabled', icon: <Ban aria-hidden="true" />, tone: 'text-error' },
};

function health(status: BackupStatus | null, phase: BackupSummaryProps['phase']) {
  if (status) return HEALTH[status.state];
  if (phase === 'error') return { text: 'Unavailable', icon: <HelpCircle aria-hidden="true" />, tone: 'text-base-content/70' };
  return { text: 'Loading…', icon: <Loader2 aria-hidden="true" />, tone: 'text-base-content/70' };
}

/** Status summary from data the page already loads (R-B1). "Recent" figures cover the loaded job page only. */
export default function BackupSummary({ status, phase, instances, instancesState, jobs }: BackupSummaryProps) {
  const h = health(status, phase);
  const lastSucceeded = jobs
    .filter((job) => job.operation === 'backup' && job.status === 'succeeded')
    .map((job) => job.finished_at ?? job.created_at)
    .sort()
    .pop();
  const environments = [...new Set(instances.map((instance) => instance.environment))].join(', ');

  return (
    <div className="stats stats-vertical sm:stats-horizontal w-full border border-base-300 bg-base-100" aria-label="Backup summary">
      <div className="stat">
        <div className="stat-title">Health</div>
        <div className={`stat-value text-2xl flex items-center gap-2 ${h.tone}`}>
          {h.icon}
          <span>{h.text}</span>
        </div>
      </div>
      <div className="stat">
        <div className="stat-title">Last successful backup</div>
        <div className="stat-value text-base font-semibold whitespace-normal">
          {lastSucceeded ? new Date(lastSucceeded).toLocaleString() : 'None in recent jobs'}
        </div>
      </div>
      <div className="stat">
        <div className="stat-title">Instances</div>
        {instancesState === 'error' ? (
          <div className="stat-value text-2xl">Unavailable</div>
        ) : instancesState === 'loading' ? (
          <div className="stat-value text-2xl">Loading…</div>
        ) : (
          <>
            <div className="stat-value text-2xl">{instances.length}</div>
            {environments && <div className="stat-desc">{environments}</div>}
          </>
        )}
      </div>
      <div className="stat">
        <div className="stat-title">Recent jobs</div>
        <div className="stat-value text-2xl">{jobs.length}</div>
      </div>
    </div>
  );
}
