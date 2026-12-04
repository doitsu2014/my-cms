import type { BackupInstance } from '@/domains/backup';

export interface InstanceSelectorProps {
  instances: BackupInstance[];
  state: 'loading' | 'ready' | 'error';
  selectedId: string | null;
  onSelect: (id: string) => void;
  onRetry?: () => void;
  /** Radio group name and legend, so a second selector can sit on the same page. */
  name?: string;
  legend?: string;
  /** Returns an explanation to disable (and explain) an instance, or null when it is selectable. */
  disabledReason?: (instance: BackupInstance) => string | null;
}

/**
 * F-43: lists the eligible backup instances (label and environment). An empty, loading or failed list offers
 * nothing to select, so the page keeps submission disabled. Server strings render as React text only.
 */
export default function InstanceSelector({
  instances,
  state,
  selectedId,
  onSelect,
  onRetry,
  name = 'backup-instance',
  legend = 'Instance',
  disabledReason,
}: InstanceSelectorProps) {
  if (state === 'loading') {
    return <div role="status" aria-label="Loading backup instances" className="space-y-2"><div className="skeleton h-6 w-64 max-w-full" /><div className="skeleton h-6 w-64 max-w-full" /></div>;
  }

  if (state === 'error') {
    return (
      <div role="alert" className="alert alert-error">
        <span>Unable to load backup instances.</span>
        {onRetry && <button type="button" className="btn btn-sm" onClick={onRetry}>Retry</button>}
      </div>
    );
  }

  if (instances.length === 0) {
    return <div className="alert alert-warning"><span>No backup instance is available.</span></div>;
  }

  return (
    <fieldset className="space-y-2">
      <legend className="label-text font-medium mb-2">{legend}</legend>
      {instances.map((instance) => {
        const reason = disabledReason?.(instance) ?? null;
        return (
          <label key={instance.id} htmlFor={`${name}-${instance.id}`} className="flex flex-wrap items-center gap-3 cursor-pointer">
            <input id={`${name}-${instance.id}`} type="radio" name={name} disabled={reason !== null} className="radio radio-primary" value={instance.id} checked={selectedId === instance.id} onChange={() => onSelect(instance.id)} onInput={() => onSelect(instance.id)} />
            <span className="font-medium">{instance.label}</span>
            <span className="badge badge-outline">{instance.environment}</span>
            {reason && <span className="text-sm text-base-content/70">{reason}</span>}
          </label>
        );
      })}
    </fieldset>
  );
}
