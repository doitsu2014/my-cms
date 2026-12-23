import ModalDialog from '../components/modal-dialog';

export interface ConvertedBody {
  name: string;
  losses: string[];
}

export interface ConversionDialogProps {
  bodies: ConvertedBody[];
  onCancel: () => void;
  onKeepHtml: () => void;
  onConvert: () => void;
}

/** Asks before the stored HTML of a post is replaced by Markdown. */
export function ConversionDialog({ bodies, onCancel, onKeepHtml, onConvert }: ConversionDialogProps) {
  return (
    <ModalDialog onClose={onCancel} labelledBy="conversion-dialog-title">
      <div className="modal-box max-w-2xl">
        <h2 id="conversion-dialog-title" className="text-lg font-bold">Save as Markdown?</h2>
        <p className="mt-2">This turns the stored HTML into Markdown. The original HTML is kept as a backup.</p>
        {bodies.map(({ name, losses }) => (
          <section key={name} className="mt-3" aria-label={name}>
            <p><strong>{name}</strong>: {losses.length === 0 ? 'nothing will be lost' : 'these will be lost'}</p>
            <ul className="mt-1 list-disc space-y-0.5 pl-5 text-sm">
              {losses.map((loss) => <li key={loss}>{loss}</li>)}
            </ul>
          </section>
        ))}
        <p className="mt-3 text-sm">"Keep HTML" saves the other fields only. Your Markdown changes are not saved.</p>
        <div className="mt-5 flex flex-col justify-end gap-2 sm:flex-row sm:flex-wrap">
          <button type="button" className="btn" data-autofocus onClick={onCancel}>Cancel</button>
          <button type="button" className="btn" onClick={onKeepHtml}>Keep HTML, save other fields</button>
          <button type="button" className="btn btn-primary" onClick={onConvert}>Save as Markdown</button>
        </div>
      </div>
    </ModalDialog>
  );
}
