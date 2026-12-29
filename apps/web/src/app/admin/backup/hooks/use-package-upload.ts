import { useCallback, useEffect, useRef, useState } from 'react';
import {
  BackupApiError,
  NETWORK_ERROR,
  cancelBackupUpload,
  uploadBackupPackage,
  type BackupPackage,
} from '@/domains/backup';

export type PackageUploadPhase = 'empty' | 'chosen' | 'uploading' | 'retrying' | 'checking' | 'failed' | 'rejected' | 'done';

export interface PackageUploadFailure {
  text: string;
  /** Reason code and HTTP status, as far as they are known. */
  reason: string;
  correlationId?: string;
}

interface PackageUploadState {
  phase: PackageUploadPhase;
  file: File | null;
  sentBytes: number;
  /** The try that is running, from 1 to `UPLOAD_TRIES`. */
  attempt: number;
  /** The server holds an unfinished upload of this file, so it can be resumed. */
  resumable: boolean;
  cancelled: boolean;
  failure: PackageUploadFailure | null;
  uploaded: BackupPackage | null;
}

export interface PackageUpload extends PackageUploadState {
  busy: boolean;
  percent: number;
  selectFile: (file: File | null) => void;
  /** Starts the upload, or resumes it when `resumable`. Does nothing while one is running. */
  start: () => void;
  /** Stops the upload and keeps the chosen file. */
  cancel: () => void;
}

const NOT_A_PACKAGE = 'It is not a complete my-cms backup package. Choose another file.';

/** The file itself was refused: sending it again cannot help. */
const REJECTED_FILE_TEXT: Record<string, string> = {
  PAYLOAD_TOO_LARGE: 'The file is larger than this server allows.',
  ZIP_CORRUPT: NOT_A_PACKAGE,
  MANIFEST_MISSING: NOT_A_PACKAGE,
  UPLOAD_EMPTY: NOT_A_PACKAGE,
  UNSAFE_PATH: 'The package contains a file path that is not allowed. Choose another file.',
  LIMIT_EXCEEDED: 'The package contains more data or files than this server allows. Choose another file.',
  UNSUPPORTED_FORMAT: 'The package was made in a format this CMS does not support. Choose another file.',
};

const FAILURE_TEXT: Record<string, string> = {
  ALLOCATION_LIMIT: 'The backup storage is full. Old packages are removed when they expire, or the operator can raise the limit.',
  UPLOAD_NOT_FOUND: 'The upload expired or was replaced by a newer one. Start again.',
  UPLOAD_BUSY: 'The previous upload is still being checked. Try again in a moment.',
};

function failureText({ status, reasonCode }: BackupApiError, begun: boolean): string {
  if (reasonCode === NETWORK_ERROR) {
    // Begin is not tried again, and nothing is on the server yet.
    return begun
      ? 'The server could not be reached after 4 tries. The uploaded part is kept for up to 2 hours.'
      : 'The server could not be reached. Nothing was uploaded.';
  }
  if (reasonCode) return REJECTED_FILE_TEXT[reasonCode] ?? FAILURE_TEXT[reasonCode] ?? 'The upload failed.';
  if (status === 413) return 'A proxy in front of the CMS refused the upload.';
  if (status === 404 && !begun) return 'The API is older than this page. Update the API.';
  return 'The upload failed.';
}

function describeFailure(error: unknown, begun: boolean): PackageUploadFailure {
  if (!(error instanceof BackupApiError)) return { text: 'The upload failed.', reason: 'UNEXPECTED_ERROR' };
  const { status, reasonCode, correlationId } = error;
  const http = status > 0 ? `HTTP ${status}` : '';
  const reason = reasonCode && http ? `${reasonCode} (${http})` : (reasonCode ?? http);
  return { text: failureText(error, begun), reason, correlationId };
}

const initialState = (file: File | null): PackageUploadState => ({
  phase: file ? 'chosen' : 'empty',
  file,
  sentBytes: 0,
  attempt: 1,
  resumable: false,
  cancelled: false,
  failure: null,
  uploaded: null,
});

const BUSY_PHASES: readonly PackageUploadPhase[] = ['uploading', 'retrying', 'checking'];

/**
 * State of one package upload to one target. Leaving the page part, choosing another file or target, and Cancel
 * all end the server's session, so its reserved space is free at once.
 */
export function usePackageUpload(token: string | null, targetId: string | null): PackageUpload {
  const [state, setState] = useState<PackageUploadState>(() => initialState(null));
  const running = useRef<AbortController | null>(null);
  const lastRun = useRef<Promise<void>>(Promise.resolve());
  const sessionId = useRef<string | null>(null);
  const latestToken = useRef(token);

  useEffect(() => { latestToken.current = token; }, [token]);

  const endSession = useCallback((id: string) => {
    // Best effort: the server also removes an unfinished upload by itself.
    cancelBackupUpload(latestToken.current, id).catch(() => {});
  }, []);

  const discard = useCallback(() => {
    running.current?.abort();
    running.current = null;
    if (sessionId.current) endSession(sessionId.current);
    sessionId.current = null;
  }, [endSession]);

  // A session belongs to one target.
  const [sessionTarget, setSessionTarget] = useState(targetId);
  if (sessionTarget !== targetId) {
    setSessionTarget(targetId);
    setState(initialState(state.file));
  }
  // Runs when the target changes and when the page part goes away.
  useEffect(() => discard, [discard, targetId]);

  const upload = async (file: File, target: string, controller: AbortController) => {
    const isCurrent = () => running.current === controller;
    try {
      const uploaded = await uploadBackupPackage(latestToken.current, target, file, {
        signal: controller.signal,
        resume: sessionId.current ?? undefined,
        onSession: (session) => {
          if (!isCurrent()) {
            if (session) endSession(session.id);
            return;
          }
          sessionId.current = session?.id ?? null;
          if (!session) setState((current) => ({ ...current, sentBytes: 0 }));
        },
        onProgress: ({ phase, sentBytes, attempt }) => {
          if (isCurrent()) setState((current) => ({ ...current, phase, attempt, sentBytes: sentBytes ?? current.sentBytes }));
        },
      });
      if (!isCurrent()) return;
      running.current = null;
      sessionId.current = null;
      setState((current) => ({ ...current, phase: 'done', resumable: false, uploaded }));
    } catch (error) {
      if (!isCurrent()) return;
      running.current = null;
      const reasonCode = error instanceof BackupApiError ? error.reasonCode : undefined;
      const rejected = reasonCode !== undefined && reasonCode in REJECTED_FILE_TEXT;
      const failure = describeFailure(error, sessionId.current !== null);
      if (rejected || reasonCode === 'UPLOAD_NOT_FOUND') sessionId.current = null;
      const resumable = sessionId.current !== null;
      setState((current) => ({ ...current, phase: rejected ? 'rejected' : 'failed', resumable, failure }));
    }
  };

  const start = () => {
    const { file } = state;
    if (running.current || !targetId || !file) return;
    const controller = new AbortController();
    running.current = controller;
    setState((current) => ({
      ...initialState(file),
      phase: 'uploading',
      resumable: current.resumable,
      sentBytes: current.resumable ? current.sentBytes : 0,
    }));
    // A cancelled run may still be opening its session. The server keeps one per administrator, so wait for it.
    lastRun.current = lastRun.current.then(() =>
      (running.current === controller ? upload(file, targetId, controller) : undefined));
  };

  const cancel = () => {
    discard();
    setState((current) => ({ ...initialState(current.file), cancelled: true }));
  };

  const selectFile = (file: File | null) => {
    discard();
    setState(initialState(file));
  };

  const busy = BUSY_PHASES.includes(state.phase);
  const total = state.file?.size ?? 0;
  const percent = total > 0 ? Math.floor((state.sentBytes / total) * 100) : 0;
  return { ...state, busy, percent, start, cancel, selectFile };
}
