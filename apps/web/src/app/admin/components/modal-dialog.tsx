import { useEffect, useRef, useState, type ReactNode } from 'react';

export interface ModalDialogProps {
  /** Fired by the native `close` event: Escape, backdrop click or `dialog.close()`. */
  onClose: () => void;
  className?: string;
  role?: 'dialog' | 'alertdialog';
  labelledBy?: string;
  /** False blocks Escape and backdrop dismissal (e.g. while a request is in flight). Default true. */
  dismissible?: boolean;
  children: ReactNode;
}

/**
 * Native modal <dialog> (top layer, inert background, Escape). Mount it only while open: it calls
 * showModal() on mount, focuses a `data-autofocus` child, and returns focus to the element that was focused before, on unmount.
 */
export default function ModalDialog({ onClose, className = 'modal', role, labelledBy, dismissible = true, children }: ModalDialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const onCloseRef = useRef(onClose);
  // Read before commit, so it is the element focused before the dialog opened.
  const [opener] = useState(() => document.activeElement as HTMLElement | null);

  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    // StrictMode runs this twice; showModal() on an open dialog throws.
    if (!dialog.open) {
      dialog.showModal();
      // React's autoFocus fires while the dialog is still closed (not rendered), so it is a no-op.
      // Mark the child to focus with data-autofocus instead (e.g. Cancel on a destructive confirm).
      dialog.querySelector<HTMLElement>('[data-autofocus]')?.focus();
    }
    const handleClose = () => onCloseRef.current();
    dialog.addEventListener('close', handleClose);
    return () => {
      dialog.removeEventListener('close', handleClose);
      opener?.focus?.();
    };
  }, [opener]);

  return (
    <dialog
      ref={ref}
      className={className}
      role={role}
      aria-labelledby={labelledBy}
      onCancel={(e) => {
        if (!dismissible) e.preventDefault();
      }}
    >
      {children}
      <div className="modal-backdrop" aria-hidden="true" onClick={() => dismissible && ref.current?.close()} />
    </dialog>
  );
}
