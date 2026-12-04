import { useRef, useState } from 'react';
import { toast } from 'sonner';
import { createBackupJob, type BackupJob } from '@/domains/backup';

export interface JobCreatePanelProps {
  token: string | null;
  instanceId: string | null;
  onCreated?: (job: BackupJob, replayed: boolean) => void;
}

/**
 * F-44: creates a backup job for the selected instance. Every submit sends a fresh `crypto.randomUUID()`
 * idempotency key. A ref guard (not just the disabled state) stops a second request while one is in flight,
 * because two clicks can land before React re-renders. The failure copy is fixed text: server strings are
 * never shown. Client checks are UX only; the server enforces authorization and validation.
 */
export default function JobCreatePanel({ token, instanceId, onCreated }: JobCreatePanelProps) {
  const inFlight = useRef(false);
  const [submitting, setSubmitting] = useState(false);

  const submit = async () => {
    if (!instanceId || inFlight.current) return;
    inFlight.current = true;
    setSubmitting(true);
    try {
      const { job, replayed } = await createBackupJob(token, instanceId, crypto.randomUUID());
      toast.success(`Backup job created. Reference: ${job.id}`);
      onCreated?.(job, replayed);
    } catch {
      toast.error('Unable to create the backup job. Try again.');
    } finally {
      inFlight.current = false;
      setSubmitting(false);
    }
  };

  return (
    <div className="space-y-3">
      <button
        type="button"
        className="btn btn-primary"
        disabled={!instanceId || submitting}
        onClick={() => void submit()}
      >
        {submitting && <span className="loading loading-spinner loading-sm" aria-hidden="true" />}
        Create backup
      </button>
    </div>
  );
}
