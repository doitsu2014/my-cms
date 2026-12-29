import { useEffect, useRef } from 'react';
import { CircleAlert, CircleCheck, Upload } from 'lucide-react';
import { UPLOAD_TRIES } from '@/domains/backup';
import type { PackageUpload } from '../hooks/use-package-upload';

export interface RestoreUploadStepProps {
  upload: PackageUpload;
  onSelectFile: (file: File | null) => void;
}

const megabytes = (bytes: number): string => `${(bytes / (1024 * 1024)).toFixed(1)} MB`;

function phaseText({ phase, attempt }: PackageUpload): string {
  switch (phase) {
    case 'retrying':
      return `Connection problem. Retrying (${attempt} of ${UPLOAD_TRIES})`;
    case 'checking':
      return 'Checking the package';
    case 'failed':
      return 'Upload stopped';
    default:
      return 'Uploading';
  }
}

/** What a screen reader hears: start, each quarter, checking, success and cancel. Errors have their own alert. */
function announcement({ phase, percent, cancelled }: PackageUpload): string {
  switch (phase) {
    case 'uploading':
    case 'retrying': {
      const quarter = Math.floor(percent / 25) * 25;
      return quarter === 0 ? 'Upload started' : `Uploading, ${quarter} percent`;
    }
    case 'checking':
      return 'Checking the package';
    case 'done':
      return 'Package uploaded';
    default:
      return cancelled ? 'Upload cancelled' : '';
  }
}

function buttonText({ phase, busy, resumable }: PackageUpload): string {
  if (phase === 'checking') return 'Checking…';
  if (busy) return 'Uploading…';
  return resumable ? 'Resume upload' : 'Upload';
}

function failureTitle({ phase, percent }: PackageUpload, hasProgress: boolean): string {
  if (phase === 'rejected') return 'This file cannot be used';
  return hasProgress ? `The upload stopped at ${percent}%` : 'The upload did not start';
}

/** Step 2 of the restore: choose a package and upload it. The state lives in the panel, so the upload outlives this view. */
export default function RestoreUploadStep({ upload, onSelectFile }: RestoreUploadStepProps) {
  const { phase, busy, file, percent, sentBytes, resumable, failure, uploaded } = upload;
  const fileInput = useRef<HTMLInputElement>(null);
  const phaseHeading = useRef<HTMLParagraphElement>(null);
  const successHeading = useRef<HTMLParagraphElement>(null);
  const uploadButton = useRef<HTMLButtonElement>(null);
  const wasBusy = useRef(busy);

  // On start, focus moves to the status, so a second Enter does nothing. At the end, it moves on only if the
  // focused element has gone.
  useEffect(() => {
    if (busy === wasBusy.current) return;
    wasBusy.current = busy;
    if (busy) phaseHeading.current?.focus();
    else if (document.activeElement !== document.body) return;
    else if (phase === 'done') successHeading.current?.focus();
    else if (phase === 'rejected') fileInput.current?.focus();
    else uploadButton.current?.focus();
  }, [busy, phase]);

  const hasProgress = resumable || sentBytes > 0;
  const canCancel = phase === 'uploading' || phase === 'retrying';

  return (
    <div className="space-y-4">
      <div className="space-y-2">
        <label className="block font-semibold" htmlFor="restore-package-file">Backup package (.zip)</label>
        <input
          ref={fileInput}
          id="restore-package-file"
          type="file"
          accept=".zip,application/zip"
          aria-describedby="restore-package-help"
          className="file-input h-11 w-full max-w-lg"
          disabled={busy}
          onChange={(event) => onSelectFile(event.target.files?.[0] ?? null)}
        />
        <p id="restore-package-help" className="text-sm text-base-content/75">
          A package downloaded from my-cms. It is kept on the server for 24 hours. Uploading does not change the target.
        </p>
        {file && <p className="text-sm wrap-anywhere">Selected: {file.name} ({megabytes(file.size)})</p>}
      </div>

      {(busy || (phase === 'failed' && hasProgress)) && (
        <div className="max-w-lg space-y-2 rounded-xl border border-base-300 p-4">
          <div className="flex justify-between gap-4">
            <div className="flex items-center gap-2">
              {busy && <span className="loading loading-spinner loading-sm shrink-0" aria-hidden="true" />}
              <p ref={phaseHeading} tabIndex={-1} className="font-semibold outline-offset-2 focus-visible:outline-2">{phaseText(upload)}</p>
            </div>
            <span className="tabular-nums">{percent}%</span>
          </div>
          <progress className="progress progress-primary block w-full" max={100} value={percent} aria-label="Package upload" aria-valuetext={`${percent} percent`} />
          <p className="text-sm tabular-nums text-base-content/75">{megabytes(sentBytes)} of {megabytes(file?.size ?? 0)}</p>
        </div>
      )}

      {failure && (
        <div role="alert" className="alert alert-error max-w-lg">
          <CircleAlert aria-hidden="true" />
          <div className="min-w-0 wrap-anywhere">
            <p className="font-semibold">{failureTitle(upload, hasProgress)}</p>
            <p>{failure.text}</p>
            <p className="text-sm">
              Reason: {failure.reason}{failure.correlationId && `. Support reference: ${failure.correlationId}`}
            </p>
          </div>
        </div>
      )}

      {uploaded && (
        <div className="alert alert-success max-w-lg">
          <CircleCheck aria-hidden="true" />
          <div className="min-w-0 wrap-anywhere">
            <p ref={successHeading} tabIndex={-1} className="font-semibold outline-offset-2 focus-visible:outline-2">Package uploaded</p>
            <p>{file?.name}, {megabytes(uploaded.bytes)}</p>
            <p className="text-sm">Reference: {uploaded.id}</p>
          </div>
        </div>
      )}

      <p role="status" className="sr-only">{announcement(upload)}</p>

      <div className="flex flex-wrap gap-2">
        {phase !== 'done' && (
          <button
            ref={uploadButton}
            type="button"
            className="btn btn-primary min-h-11 w-full sm:w-auto"
            disabled={busy || phase === 'empty' || phase === 'rejected'}
            onClick={upload.start}
          >
            <Upload className="w-4 h-4" aria-hidden="true" />
            {buttonText(upload)}
          </button>
        )}
        {canCancel && <button type="button" className="btn btn-ghost min-h-11 w-full sm:w-auto" onClick={upload.cancel}>Cancel upload</button>}
      </div>
    </div>
  );
}
