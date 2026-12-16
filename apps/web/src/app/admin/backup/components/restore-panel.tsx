import { useRef, useState } from 'react';
import { ArchiveRestore, ShieldAlert, ShieldCheck } from 'lucide-react';
import { toast } from 'sonner';
import {
  BackupApiError,
  runBackupPreflight,
  startBackupRestore,
  uploadBackupPackage,
  type BackupCounts,
  type BackupInstance,
  type BackupJob,
  type BackupPackage,
  type BackupPreflight,
} from '@/domains/backup';
import InstanceSelector from './instance-selector';

export interface RestorePanelProps {
  token: string | null;
  instances: BackupInstance[];
  /** State of the instance list, so step 1 can show loading and a failed load with Retry. */
  instancesState?: 'loading' | 'ready' | 'error';
  onRetry?: () => void;
  onStarted?: (job: BackupJob) => void;
}

const STEPS = ['Choose target', 'Upload package', 'Preflight review', 'Confirm'] as const;

const WARNING_TEXT: Record<string, string> = {
  USERS_SIGNED_OUT_MFA_REENROL: 'All users will be signed out and must re-enrol MFA.',
  NOT_POINT_IN_TIME: 'This package is not a point-in-time snapshot: database, auth and storage were captured separately.',
  FLAGGED_OBJECTS: 'Some storage objects were flagged during capture and may be missing or damaged.',
  CMS_BLOCKED_DURING_RESTORE: 'The CMS is blocked while the restore runs.',
};

const restoreBlockedReason = (instance: BackupInstance): string | null => {
  if (instance.capabilities.restore) return null;
  return instance.environment === 'production'
    ? 'Restore is disabled for production.'
    : 'Restore is not available for this instance.';
};

const errorReason = (error: unknown): string =>
  error instanceof BackupApiError ? (error.reasonCode ?? `HTTP ${error.status}`) : 'REQUEST_FAILED';

function CountsTable({ current, incoming }: { current: BackupCounts; incoming: BackupCounts }) {
  const rows: [string, number, number][] = [
    ...Object.keys({ ...current.tables, ...incoming.tables }).map(
      (table): [string, number, number] => [`Table ${table}`, current.tables[table] ?? 0, incoming.tables[table] ?? 0],
    ),
    ['Auth users', current.auth_users, incoming.auth_users],
    ['Storage buckets', current.storage_buckets, incoming.storage_buckets],
    ['Storage objects', current.storage_objects, incoming.storage_objects],
  ];
  return (
    <div className="overflow-x-auto rounded-lg border border-base-300">
      <table className="table table-sm table-zebra">
        <thead className="bg-base-200/50"><tr><th>Item</th><th>Current</th><th>Incoming</th></tr></thead>
        <tbody>{rows.map(([label, now, next]) => <tr key={label}><td>{label}</td><td>{now}</td><td>{next}</td></tr>)}</tbody>
      </table>
    </div>
  );
}

function VerdictPanel({ preflight }: { preflight: BackupPreflight }) {
  const { report } = preflight;
  const passed = preflight.verdict === 'passed';
  return (
    <div className="space-y-3" aria-label="Preflight verdict">
      <p className="font-medium"><span className={`badge ${passed ? 'badge-success' : 'badge-error'}`}>{passed ? <ShieldCheck aria-hidden="true" /> : <ShieldAlert aria-hidden="true" />}<span>{passed ? 'Passed' : 'Rejected'}</span></span>{' '}
        Preflight {passed ? 'passed' : 'rejected'}{preflight.reason_code && <> (<span>{preflight.reason_code}</span>)</>}
      </p>
      {report && <>
        <dl className="grid grid-cols-1 sm:grid-cols-[max-content_1fr] gap-x-6 gap-y-1 text-sm">
          <dt className="font-medium">Source</dt><dd>{report.source.instance_id} ({report.source.label})</dd>
          <dt className="font-medium">Target</dt><dd>{report.target.instance_id} ({report.target.label})</dd>
          <dt className="font-medium">Environment</dt><dd>{report.target.environment}</dd>
          <dt className="font-medium">Created</dt><dd>{report.created_at}</dd>
          <dt className="font-medium">Components</dt><dd>{report.components.map((component) => `${component.name} (${component.bytes} bytes)`).join(', ') || NONE}</dd>
        </dl>
        <CountsTable current={report.current_counts} incoming={report.incoming_counts} />
        {report.warnings.length > 0 && <div className="alert alert-warning"><ul className="list-disc pl-5 text-sm">{report.warnings.map((code) => <li key={code}>{WARNING_TEXT[code] ?? code}</li>)}</ul></div>}
      </>}
    </div>
  );
}

const NONE = 'None';

/** Restore flow: the server re-checks preflight, confirmation and production; disabled states here are UX only. */
export default function RestorePanel({ token, instances, instancesState = 'ready', onRetry, onStarted }: RestorePanelProps) {
  const inFlight = useRef(false);
  const [targetId, setTargetId] = useState<string | null>(null);
  const [file, setFile] = useState<File | null>(null);
  const [pkg, setPkg] = useState<BackupPackage | null>(null);
  const [preflight, setPreflight] = useState<BackupPreflight | null>(null);
  const [confirmText, setConfirmText] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [startedId, setStartedId] = useState<string | null>(null);
  const [viewStep, setViewStep] = useState(1);

  const run = async (action: () => Promise<void>, kind: 'routine' | 'restore') => {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (failure) {
      const code = errorReason(failure);
      if (kind === 'routine') toast.error(`The request failed. Reason: ${code}`);
      else { setError(code); toast.error(`The request failed. Reason: ${code}`); }
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  };

  const selectTarget = (id: string) => {
    setTargetId(id);
    setPkg(null);
    setPreflight(null);
    setConfirmText('');
    setStartedId(null);
  };

  const upload = () => run(async () => {
    if (!targetId || !file) return;
    setPreflight(null);
    setConfirmText('');
    const uploaded = await uploadBackupPackage(token, targetId, file);
    setPkg(uploaded);
    toast.success(`Package uploaded. Reference: ${uploaded.id}`);
  }, 'routine');

  const preflightNow = () => run(async () => {
    if (!targetId || !pkg) return;
    const result = await runBackupPreflight(token, pkg.id, targetId);
    setPreflight(result);
    if (result.verdict === 'passed') toast.success('Preflight passed.');
    else toast.error(`Preflight rejected. Reason: ${result.reason_code}`);
  }, 'routine');

  const canStart = !busy && !!pkg && !!targetId && preflight?.verdict === 'passed' && confirmText === targetId;

  const start = () => run(async () => {
    if (!canStart || !pkg || !targetId) return;
    const { job } = await startBackupRestore(
      token,
      { package_id: pkg.id, target_instance_id: targetId, confirm_target: confirmText },
      crypto.randomUUID(),
    );
    setStartedId(job.id);
    setConfirmText('');
    toast.success(`Restore started. Reference: ${job.id}`);
    onStarted?.(job);
  }, 'restore');

  // The stepper only gates what is shown; canStart above still gates Start inside step 4.
  const target = instances.find((instance) => instance.id === targetId);
  const maxUnlocked = !target?.capabilities.restore ? 1 : !pkg ? 2 : preflight?.verdict !== 'passed' ? 3 : 4;
  // Clamp, so a reset never leaves the view on a locked step.
  const step = Math.min(viewStep, maxUnlocked);

  return (
    <section aria-labelledby="backup-restore-heading" className="space-y-4">
      <h2 id="backup-restore-heading" className="card-title">
        <span className="p-3 rounded-xl bg-error/10 text-error"><ArchiveRestore aria-hidden="true" /></span>
        <span>Restore from a backup package</span>
      </h2>
      <p className="text-sm opacity-70">Overwrites all data on the selected target instance.</p>
      <ul className="steps steps-vertical sm:steps-horizontal w-full">
        {STEPS.map((label, index) => (
          <li key={label} className={`step ${index + 1 <= step ? 'step-primary' : ''}`} aria-current={index + 1 === step ? 'step' : undefined}>
            {label}
          </li>
        ))}
      </ul>
      {step === 1 && (
        <InstanceSelector instances={instances} state={instancesState} selectedId={targetId} onSelect={selectTarget} onRetry={onRetry} name="restore-target" legend="Restore target" disabledReason={restoreBlockedReason} />
      )}
      {step === 2 && (
        <div className="space-y-3">
          <div className="form-control w-full sm:max-w-md">
            <label className="label" htmlFor="restore-package-file"><span className="label-text font-medium">Backup package (.zip)</span></label>
            <input id="restore-package-file" type="file" accept=".zip,application/zip" className="file-input file-input-bordered w-full" onChange={(event) => { setFile(event.target.files?.[0] ?? null); setPkg(null); setPreflight(null); setViewStep(2); }} />
          </div>
          <button type="button" className="btn btn-sm btn-outline min-h-11" disabled={busy || !targetId || !file} onClick={() => void upload()}>{busy && <span className="loading-spinner loading-xs" aria-hidden="true" />}Upload</button>
          {pkg && <p className="text-sm">Package uploaded. Reference: {pkg.id}</p>}
        </div>
      )}
      {step === 3 && (
        <div className="space-y-3">
          <button type="button" className="btn btn-sm btn-outline min-h-11" disabled={busy || !pkg} onClick={() => void preflightNow()}>{busy && <span className="loading-spinner loading-xs" aria-hidden="true" />}Preflight</button>
          {preflight && <VerdictPanel preflight={preflight} />}
        </div>
      )}
      {step === 4 && (
        <div className="space-y-4">
          <dl className="grid grid-cols-1 sm:grid-cols-[max-content_1fr] gap-x-6 gap-y-1 text-sm" aria-label="Restore summary">
            <dt className="font-medium">Target</dt><dd className="break-all">{targetId}</dd>
            <dt className="font-medium">Package reference</dt><dd className="break-all">{pkg?.id}</dd>
            <dt className="font-medium">Preflight</dt><dd>Passed</dd>
          </dl>
          <div className="rounded-box border border-error bg-error/5 p-4 space-y-3">
            <div className="form-control w-full sm:max-w-md">
              <label className="label" htmlFor="restore-confirm-target"><span className="label-text font-medium">Type the target id to confirm</span></label>
              <input id="restore-confirm-target" type="text" autoComplete="off" aria-describedby={targetId ? 'restore-target-hint' : undefined} className="input input-bordered w-full focus:input-primary" value={confirmText} onChange={(event) => setConfirmText(event.target.value)} onInput={(event) => setConfirmText((event.target as HTMLInputElement).value)} />
              {targetId && <div id="restore-target-hint" className="label"><span className="label-text-alt">Type {targetId} to confirm.</span></div>}
            </div>
            <button type="button" className="btn btn-error" disabled={!canStart} onClick={() => void start()}><ShieldAlert aria-hidden="true" />Start restore</button>
          </div>
        </div>
      )}
      <div className="flex gap-2">
        {step > 1 && <button type="button" className="btn btn-ghost" onClick={() => setViewStep(step - 1)}>Back</button>}
        {step < 4 && <button type="button" className="btn btn-primary" disabled={step + 1 > maxUnlocked} onClick={() => setViewStep(step + 1)}>Continue</button>}
      </div>
      {error && <div role="alert" className="alert alert-error"><span>The request failed. Reason: {error}</span></div>}
      {startedId && <div role="status" className="alert alert-success"><span>Restore started. Reference: {startedId}</span></div>}
    </section>
  );
}
