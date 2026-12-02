import { useRef, useState } from 'react';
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
  onStarted?: (job: BackupJob) => void;
}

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
    <table className="table table-sm">
      <thead>
        <tr>
          <th>Item</th>
          <th>Current</th>
          <th>Incoming</th>
        </tr>
      </thead>
      <tbody>
        {rows.map(([label, now, next]) => (
          <tr key={label}>
            <td>{label}</td>
            <td>{now}</td>
            <td>{next}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function VerdictPanel({ preflight }: { preflight: BackupPreflight }) {
  const { report } = preflight;
  return (
    <div className="space-y-3" aria-label="Preflight verdict">
      <p className="font-medium">
        Preflight {preflight.verdict === 'passed' ? 'passed' : 'rejected'}
        {preflight.reason_code && <> (<span>{preflight.reason_code}</span>)</>}
      </p>
      {report && (
        <>
          <dl className="grid grid-cols-1 sm:grid-cols-[max-content_1fr] gap-x-6 gap-y-1 text-sm">
            <dt className="font-medium">Source</dt>
            <dd>{report.source.instance_id} ({report.source.label})</dd>
            <dt className="font-medium">Target</dt>
            <dd>{report.target.instance_id} ({report.target.label})</dd>
            <dt className="font-medium">Environment</dt>
            <dd>{report.target.environment}</dd>
            <dt className="font-medium">Created</dt>
            <dd>{report.created_at}</dd>
            <dt className="font-medium">Components</dt>
            <dd>{report.components.map((component) => `${component.name} (${component.bytes} bytes)`).join(', ') || NONE}</dd>
          </dl>
          <CountsTable current={report.current_counts} incoming={report.incoming_counts} />
          {report.warnings.length > 0 && (
            <ul className="list-disc pl-5 text-sm">
              {report.warnings.map((code) => (
                <li key={code}>{WARNING_TEXT[code] ?? code}</li>
              ))}
            </ul>
          )}
        </>
      )}
    </div>
  );
}

const NONE = 'None';

/**
 * Restore flow: upload a package for a target, run preflight, then type the target id to start. The server
 * re-checks everything (preflight, confirmation, production); the disabled states here are UX only.
 */
export default function RestorePanel({ token, instances, onStarted }: RestorePanelProps) {
  const inFlight = useRef(false);
  const [targetId, setTargetId] = useState<string | null>(null);
  const [file, setFile] = useState<File | null>(null);
  const [pkg, setPkg] = useState<BackupPackage | null>(null);
  const [preflight, setPreflight] = useState<BackupPreflight | null>(null);
  const [confirmText, setConfirmText] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [startedId, setStartedId] = useState<string | null>(null);

  const run = async (action: () => Promise<void>) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (failure) {
      setError(errorReason(failure));
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  };

  const selectTarget = (id: string) => {
    // A package and its preflight belong to one target.
    setTargetId(id);
    setPkg(null);
    setPreflight(null);
    setConfirmText('');
    setStartedId(null);
  };

  const upload = () =>
    run(async () => {
      if (!targetId || !file) return;
      setPreflight(null);
      setConfirmText('');
      setPkg(await uploadBackupPackage(token, targetId, file));
    });

  const preflightNow = () =>
    run(async () => {
      if (!targetId || !pkg) return;
      setPreflight(await runBackupPreflight(token, pkg.id, targetId));
    });

  const canStart =
    !busy && !!pkg && !!targetId && preflight?.verdict === 'passed' && confirmText === targetId;

  const start = () =>
    run(async () => {
      if (!canStart || !pkg || !targetId) return;
      const { job } = await startBackupRestore(
        token,
        { package_id: pkg.id, target_instance_id: targetId, confirm_target: confirmText },
        crypto.randomUUID(),
      );
      setStartedId(job.id);
      setConfirmText('');
      onStarted?.(job);
    });

  return (
    <section aria-labelledby="backup-restore-heading" className="space-y-4">
      <h2 id="backup-restore-heading" className="text-lg font-semibold">
        Restore from a backup package
      </h2>
      {/* Loading, empty and failed lists are reported once, by the page's own selector. */}
      {instances.length > 0 && (
        <InstanceSelector
          instances={instances}
          state="ready"
          selectedId={targetId}
          onSelect={selectTarget}
          name="restore-target"
          legend="Restore target"
          disabledReason={restoreBlockedReason}
        />
      )}
      <div className="space-y-2">
        <label className="block font-medium" htmlFor="restore-package-file">
          Backup package (.zip)
        </label>
        <input
          id="restore-package-file"
          type="file"
          accept=".zip,application/zip"
          className="file-input file-input-bordered"
          onChange={(event) => {
            setFile(event.target.files?.[0] ?? null);
            setPkg(null);
            setPreflight(null);
          }}
        />
        <div className="flex gap-2">
          <button type="button" className="btn btn-sm" disabled={busy || !targetId || !file} onClick={() => void upload()}>
            Upload
          </button>
          <button type="button" className="btn btn-sm" disabled={busy || !pkg} onClick={() => void preflightNow()}>
            Preflight
          </button>
        </div>
        {pkg && <p className="text-sm">Package uploaded. Reference: {pkg.id}</p>}
      </div>
      {preflight && <VerdictPanel preflight={preflight} />}
      <div className="space-y-2">
        <label className="block font-medium" htmlFor="restore-confirm-target">
          Type the target id to confirm
        </label>
        <input
          id="restore-confirm-target"
          type="text"
          autoComplete="off"
          className="input input-bordered"
          value={confirmText}
          onChange={(event) => setConfirmText(event.target.value)}
        />
        <div>
          <button type="button" className="btn btn-error" disabled={!canStart} onClick={() => void start()}>
            Start restore
          </button>
        </div>
      </div>
      {error && (
        <div role="alert" className="alert alert-error">
          <span>The request failed. Reason: {error}</span>
        </div>
      )}
      {startedId && (
        <div role="status" className="alert alert-success">
          <span>Restore started. Reference: {startedId}</span>
        </div>
      )}
    </section>
  );
}
