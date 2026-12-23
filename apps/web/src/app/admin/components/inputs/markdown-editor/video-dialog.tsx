import { useId, useState } from 'react';
import ModalDialog from '../../modal-dialog';
import { parseYoutubeUrl, type YoutubeVideo } from './youtube';

export interface VideoDialogProps {
  onInsert: (video: YoutubeVideo) => void;
  onClose: () => void;
}

export function VideoDialog({ onInsert, onClose }: VideoDialogProps) {
  const id = useId();
  const [address, setAddress] = useState('');
  const [hasError, setHasError] = useState(false);

  const insert = () => {
    const video = parseYoutubeUrl(address);
    if (video) onInsert(video);
    else setHasError(true);
  };

  return (
    <ModalDialog onClose={onClose} labelledBy={`${id}-title`}>
      <div className="modal-box">
        <h2 id={`${id}-title`} className="text-lg font-bold">Add YouTube video</h2>
        <label className="mt-4 block text-sm font-medium" htmlFor={`${id}-address`}>YouTube URL</label>
        <input
          id={`${id}-address`}
          data-autofocus
          type="url"
          className={`input mt-1 w-full ${hasError ? 'input-error' : ''}`}
          value={address}
          aria-invalid={hasError}
          aria-describedby={hasError ? `${id}-error` : undefined}
          onChange={(event) => {
            setAddress(event.target.value);
            setHasError(false);
          }}
          onKeyDown={(event) => {
            if (event.key !== 'Enter') return;
            // The dialog is inside the article form, which Enter would submit.
            event.preventDefault();
            insert();
          }}
        />
        {hasError && <p id={`${id}-error`} role="alert" className="mt-1 text-sm text-error">This is not the address of a YouTube video.</p>}
        <div className="modal-action">
          <button type="button" className="btn btn-ghost" onClick={onClose}>Cancel</button>
          <button type="button" className="btn btn-primary" onClick={insert}>Add video</button>
        </div>
      </div>
    </ModalDialog>
  );
}
