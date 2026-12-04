import { DatabaseBackup, Home, ListChecks } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import Breadcrumbs from '@/app/admin/components/my-breadcrumbs';
import { useAuth } from '@/auth/AuthContext';
import { listBackupInstances, type BackupInstance, type BackupJob } from '@/domains/backup';
import BackupStatusBanner from './components/backup-status-banner';
import InstanceSelector from './components/instance-selector';
import JobCreatePanel from './components/job-create-panel';
import JobDetail from './components/job-detail';
import JobList from './components/job-list';
import RestorePanel from './components/restore-panel';
import { useBackupJobs } from './hooks/use-backup-jobs';
import { useBackupStatus } from './hooks/use-backup-status';

export default function AdminBackupPage() {
  const { token } = useAuth();
  const [instances, setInstances] = useState<BackupInstance[]>([]);
  const [state, setState] = useState<'loading' | 'ready' | 'error'>('loading');
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectedJobId, setSelectedJobId] = useState<string | null>(null);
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

  const handleCreated = useCallback((job: BackupJob) => {
    setSelectedJobId(job.id);
    refreshJobs();
    refreshStatus();
  }, [refreshJobs, refreshStatus]);

  const handleRestoreStarted = useCallback((job: BackupJob) => {
    setSelectedJobId(job.id);
    refreshJobs();
    refreshStatus();
  }, [refreshJobs, refreshStatus]);

  const selectedJob = backupJobs.jobs.find((job) => job.id === selectedJobId) ?? null;

  return (
    <div className="space-y-6">
      <Breadcrumbs items={[{ label: 'Admin', href: '/admin', icon: <Home className="w-4 h-4" /> }, { label: 'Backup' }]} />
      <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
        <div><h1 className="text-2xl font-bold">Backup</h1><p className="text-base-content/60 text-sm mt-1">Create a backup or restore from a backup package.</p></div>
      </div>
      <BackupStatusBanner status={backupStatus.status} phase={backupStatus.phase} />
      <div className="card bg-base-100 shadow-lg border-t-4 border-t-primary">
        <div className="card-body space-y-4">
          <h2 className="card-title"><span className="p-3 rounded-xl bg-primary/10 text-primary"><DatabaseBackup aria-hidden="true" /></span><span>Create a backup</span></h2>
          <InstanceSelector instances={instances} state={state} selectedId={selectedId} onSelect={setSelectedId} onRetry={() => void load()} />
          {backupStatus.status?.state !== 'disabled' && <JobCreatePanel token={token} instanceId={submitInstanceId} onCreated={handleCreated} />}
        </div>
      </div>
      <div className="card bg-base-100 shadow-sm">
        <div className="card-body space-y-4">
          <h2 className="card-title"><span className="p-3 rounded-xl bg-secondary/10 text-secondary"><ListChecks aria-hidden="true" /></span><span>Backup jobs</span></h2>
          <JobList jobs={backupJobs.jobs} phase={backupJobs.phase} polling={backupJobs.polling} exhausted={backupJobs.exhausted} selectedId={selectedJobId} onSelect={setSelectedJobId} onRefresh={refreshJobs} />
          {selectedJob && <JobDetail job={selectedJob} token={token} />}
        </div>
      </div>
      <div className="card bg-base-100 shadow-lg border-t-4 border-t-error">
        <div className="card-body"><RestorePanel token={token} instances={instances} onStarted={handleRestoreStarted} /></div>
      </div>
    </div>
  );
}
