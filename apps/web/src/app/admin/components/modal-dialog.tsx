import { useEffect, useRef, useState, type ReactNode } from 'react';

export interface ModalDialogProps {
  /** Fired by the native `close` event: Escape, backdrop click or `dialog.close()`. */
  onClose: () => void;
  className?: string;
  role?: 'dialog' | 'alertdialog';
  labelledBy?: string;
  children: ReactNode;
}

/**
 * Native modal <dialog> (top layer, inert background, Escape). Mount it only while open: it calls
 * showModal() on mount and returns focus to the element that was focused before, on unmount.
 */
export default function ModalDialog({ onClose, className = 'modal', role, labelledBy, children }: ModalDialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const onCloseRef = useRef(onClose);
  // Read before commit: children with autoFocus take focus before any effect runs.
  const [opener] = useState(() => document.activeElement as HTMLElement | null);

  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    // StrictMode runs this twice; showModal() on an open dialog throws.
    if (!dialog.open) {
      const autoFocused = document.activeElement as HTMLElement | null;
      dialog.showModal();
      // showModal() runs its own focus steps; keep a child's autoFocus (e.g. Cancel) when it had one.
      if (autoFocused && dialog.contains(autoFocused)) autoFocused.focus();
    }
    const handleClose = () => onCloseRef.current();
    dialog.addEventListener('close', handleClose);
    return () => {
      dialog.removeEventListener('close', handleClose);
      opener?.focus?.();
    };
  }, [opener]);

  return (
    <dialog ref={ref} className={className} role={role} aria-labelledby={labelledBy}>
      {children}
      <div className="modal-backdrop" aria-hidden="true" onClick={() => ref.current?.close()} />
    </dialog>
  );
}
