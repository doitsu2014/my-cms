import { DatabaseBackup, Home, Plus, X } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from 'react';
import Breadcrumbs from '@/app/admin/components/my-breadcrumbs';
import ModalDialog from '@/app/admin/components/modal-dialog';
import { useAuth } from '@/auth/AuthContext';
import { listBackupInstances, type BackupInstance, type BackupJob } from '@/domains/backup';
import BackupStatusBanner from './components/backup-status-banner';
import BackupSummary from './components/backup-summary';
import InstanceSelector from './components/instance-selector';
import JobCreatePanel from './components/job-create-panel';
import JobDetail from './components/job-detail';
import JobList from './components/job-list';
import RestorePanel from './components/restore-panel';
import { useBackupJobs } from './hooks/use-backup-jobs';
import { useBackupStatus } from './hooks/use-backup-status';

type Tab = 'backups' | 'restore';
const TABS: { id: Tab; label: string }[] = [
  { id: 'backups', label: 'Backups' },
  { id: 'restore', label: 'Restore' },
];

export default function AdminBackupPage() {
  const { token } = useAuth();
  const [instances, setInstances] = useState<BackupInstance[]>([]);
  const [state, setState] = useState<'loading' | 'ready' | 'error'>('loading');
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectedJobId, setSelectedJobId] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>('backups');
  const [createOpen, setCreateOpen] = useState(false);
  const tabRefs = useRef<Record<Tab, HTMLButtonElement | null>>({ backups: null, restore: null });
  const backupJobs = useBackupJobs(token);
  const backupStatus = useBackupStatus(token);
  const { refresh: refreshJobs } = backupJobs;
  const { refresh: refreshStatus } = backupStatus;

  const load = useCallback(async () => {
    setState('loading');
    try {
      const { instances: listed } = await listBackupInstances(token);
      setInstances(listed);
      setSelectedId(listed.length === 1 ? listed[0].id : null);
      setState('ready');
    } catch {
      setInstances([]);
      setSelectedId(null);
      setState('error');
    }
  }, [token]);

  // Fetch instances on mount / token change; keep load() so Retry still works.
  // eslint-disable-next-line react-hooks/set-state-in-effect -- initial load is required product behaviour
  useEffect(() => { void load(); }, [load]);

  const submitInstanceId = state === 'ready' && instances.some((item) => item.id === selectedId) ? selectedId : null;
  // Same rule as before: no create control while backup is disabled.
  const createAllowed = backupStatus.status?.state !== 'disabled';

  // A created backup or a started restore: select it (its drawer opens once the refreshed list has it).
  const handleJobStarted = useCallback((job: BackupJob) => {
    setSelectedJobId(job.id);
    refreshJobs();
    refreshStatus();
  }, [refreshJobs, refreshStatus]);

  const handleCreated = useCallback((job: BackupJob) => {
    setCreateOpen(false);
    handleJobStarted(job);
  }, [handleJobStarted]);

  // Keep the drawer on the last known job if it drops out of the loaded/polled list.
  const listedJob = backupJobs.jobs.find((job) => job.id === selectedJobId) ?? null;
  const [lastJob, setLastJob] = useState<BackupJob | null>(null);
  if (listedJob && listedJob !== lastJob) setLastJob(listedJob);
  const selectedJob = listedJob ?? (lastJob?.id === selectedJobId ? lastJob : null);

  const onTabKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    const index = TABS.findIndex((item) => item.id === tab);
    const nextTab = TABS[(index + (event.key === 'ArrowRight' ? 1 : TABS.length - 1)) % TABS.length].id;
    setTab(nextTab);
    tabRefs.current[nextTab]?.focus();
  };

  return (
    <div className="max-w-7xl mx-auto w-full flex flex-col gap-6">
      <Breadcrumbs items={[{ label: 'Admin', href: '/admin', icon: <Home className="w-4 h-4" /> }, { label: 'Backup' }]} />
      <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="text-2xl font-bold">Backup</h1>
            <span className="badge badge-outline">Admins only</span>
          </div>
          <p className="text-base-content/60 text-sm mt-1">Create a backup or restore from a backup package.</p>
        </div>
        {createAllowed && (
          <button type="button" className="btn btn-primary gap-2" onClick={() => setCreateOpen(true)}>
            <Plus className="w-4 h-4" aria-hidden="true" />
            Create backup
          </button>
        )}
      </div>

      <BackupSummary status={backupStatus.status} phase={backupStatus.phase} instances={instances} instancesState={state} jobs={backupJobs.jobs} />
      <BackupStatusBanner status={backupStatus.status} phase={backupStatus.phase} />

      <div role="tablist" aria-label="Backup sections" className="tabs tabs-border">
        {TABS.map((item) => (
          <button
            key={item.id}
            ref={(element) => { tabRefs.current[item.id] = element; }}
            type="button"
            role="tab"
            id={`backup-tab-${item.id}`}
            aria-selected={tab === item.id}
            aria-controls={`backup-panel-${item.id}`}
            tabIndex={tab === item.id ? 0 : -1}
            className={`tab ${tab === item.id ? 'tab-active' : ''}`}
            onClick={() => setTab(item.id)}
            onKeyDown={onTabKeyDown}
          >
            {item.label}
          </button>
        ))}
      </div>

      {/* Only the active panel is mounted: leaving Restore discards a half-finished restore on purpose. */}
      {tab === 'backups' ? (
        <div role="tabpanel" id="backup-panel-backups" aria-labelledby="backup-tab-backups" className="card bg-base-100 border border-base-300">
          <div className="card-body space-y-4">
            <JobList jobs={backupJobs.jobs} phase={backupJobs.phase} polling={backupJobs.polling} exhausted={backupJobs.exhausted} selectedId={selectedJobId} onSelect={setSelectedJobId} onRefresh={refreshJobs} />
          </div>
        </div>
      ) : (
        <div role="tabpanel" id="backup-panel-restore" aria-labelledby="backup-tab-restore" className="card bg-base-100 border border-base-300">
          <div className="card-body">
            <RestorePanel token={token} instances={instances} instancesState={state} onRetry={() => void load()} onStarted={handleJobStarted} />
          </div>
        </div>
      )}

      {createOpen && createAllowed && (
        <ModalDialog labelledBy="create-backup-title" onClose={() => setCreateOpen(false)}>
          <div className="modal-box space-y-4">
            <h2 id="create-backup-title" className="text-lg font-bold flex items-center gap-2">
              <DatabaseBackup className="w-5 h-5 text-primary" aria-hidden="true" />
              Create a backup
            </h2>
            <InstanceSelector instances={instances} state={state} selectedId={selectedId} onSelect={setSelectedId} onRetry={() => void load()} />
            <div className="modal-action items-start">
              <button type="button" className="btn btn-ghost" onClick={() => setCreateOpen(false)}>Cancel</button>
              <JobCreatePanel token={token} instanceId={submitInstanceId} onCreated={handleCreated} />
            </div>
          </div>
        </ModalDialog>
      )}

      {selectedJob && (
        <ModalDialog className="modal modal-end" labelledBy="backup-job-details-heading" onClose={() => setSelectedJobId(null)}>
          <div className="modal-box w-full sm:w-[520px] max-w-none h-full max-h-none rounded-none">
            <div className="flex justify-end">
              <button type="button" className="btn btn-ghost btn-sm btn-square min-h-11 min-w-11" aria-label="Close" onClick={() => setSelectedJobId(null)}>
                <X className="w-4 h-4" aria-hidden="true" />
              </button>
            </div>
            <JobDetail job={selectedJob} token={token} />
          </div>
        </ModalDialog>
      )}
    </div>
  );
}
