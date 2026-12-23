import { ArticleProse } from 'editor-prose';
import 'editor-prose/styles.css';
import ModalDialog from '../../modal-dialog';

export interface ArticlePreviewDialogProps {
  markdown: string;
  /** The HTML that readers see now. When given, both versions are shown. */
  storedHtml?: string;
  onClose: () => void;
}

/** The article as the public site shows it. */
export function ArticlePreviewDialog({ markdown, storedHtml, onClose }: ArticlePreviewDialogProps) {
  const isComparison = storedHtml !== undefined;
  const pane = 'min-w-0 overflow-x-auto rounded-box border border-base-300 p-4';
  return (
    <ModalDialog onClose={onClose} labelledBy="article-preview-title">
      <div className={`modal-box flex max-h-[90vh] w-[94vw] flex-col ${isComparison ? 'max-w-7xl' : 'max-w-5xl'}`}>
        <h2 id="article-preview-title" className="mb-4 text-lg font-bold">Article preview</h2>
        <div tabIndex={0} role="group" aria-labelledby="article-preview-title" className={`grid min-h-0 flex-1 gap-4 overflow-y-auto ${isComparison ? 'md:grid-cols-2' : ''}`}>
          {isComparison && (
            <section className={pane} aria-labelledby="preview-stored-title">
              <h3 id="preview-stored-title" className="mb-2 text-sm font-semibold text-base-content/80">Now (stored HTML)</h3>
              <ArticleProse content={storedHtml} format="html" />
            </section>
          )}
          <section className={pane} aria-labelledby={isComparison ? 'preview-markdown-title' : 'article-preview-title'}>
            {isComparison && <h3 id="preview-markdown-title" className="mb-2 text-sm font-semibold text-base-content/80">As Markdown (what readers will see)</h3>}
            <ArticleProse content={markdown} format="markdown" />
          </section>
        </div>
        <div className="modal-action">
          <button type="button" className="btn btn-primary" data-autofocus onClick={onClose}>Close</button>
        </div>
      </div>
    </ModalDialog>
  );
}
