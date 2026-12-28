import { isolateHistory } from '@codemirror/commands';
import { Compartment, EditorState } from '@codemirror/state';
import { EditorView, type ViewUpdate } from '@codemirror/view';
import { getCM, vim } from '@replit/codemirror-vim';
import { useCallback, useEffect, useEffectEvent, useRef, useState } from 'react';
import { useAuth } from '@/auth/AuthContext';
import { AiSuggestionPanel } from './ai-suggestion-panel';
import { ArticlePreviewDialog } from './article-preview-dialog';
import { editorSetup } from './editor-setup';
import { ImageInsertionDialog } from './image-insertion-dialog';
import { imagesOf, uploadImage } from './image-upload';
import { imagesMarkdown, insertVideo, markdownCommands, type MarkdownCommand } from './markdown-commands';
import { imageMarkdown } from './markdown-text';
import { Toolbar } from './toolbar';
import { useAiSuggestion } from './use-ai-suggestion';
import { VideoDialog } from './video-dialog';
import { useVimPreference } from './vim-preference';

export interface MarkdownEditorProps {
  id: string;
  /** The accessible name of the text field. */
  label: string;
  /** The text to start with. Later changes are ignored: give the editor a new `key` to load another text. */
  initialValue: string;
  /** Called when the text changes, never on load. Gets `initialValue` itself when the text is back to that. */
  onChange: (markdown: string) => void;
  /** Called when the first upload starts and the last one ends, also when the editor is removed before that. */
  onUploadingChange?: (isUploading: boolean) => void;
  /** Says how the article is stored, for the status bar. */
  formatLabel?: string;
  /** The HTML that readers still see. The preview then shows both versions. */
  storedHtml?: string;
  /** The id of the error message of this field, when there is one. */
  errorId?: string;
  /** Enables AI suggestions for this body field only (article or translation body). */
  aiTarget?: 'article_body' | 'translation_body';
}

/** A place in the text that keeps its meaning while the text around it changes. */
interface TrackedPosition {
  offset: number;
}

const vimKeys = new Compartment();
const fieldAttributes = new Compartment();

const LINE_BREAK = /\r\n?/g;

export function MarkdownEditor({
  id, label, initialValue, onChange, onUploadingChange, formatLabel = 'Markdown', storedHtml, errorId, aiTarget,
}: MarkdownEditorProps) {
  const { token } = useAuth();
  const [isVimOn, setVimOn] = useVimPreference();
  const [vimMode, setVimMode] = useState('NORMAL');
  const [loadedText] = useState(initialValue);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [previewText, setPreviewText] = useState<string | null>(null);
  const [dialog, setDialog] = useState<'image' | 'video' | null>(null);
  const [uploads, setUploads] = useState<string[]>([]);
  const [isDialogUploading, setIsDialogUploading] = useState(false);
  const [failedUploads, setFailedUploads] = useState<string[]>([]);
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView>(null);
  const positionsRef = useRef(new Set<TrackedPosition>());
  const dialogPositionRef = useRef<TrackedPosition>(null);
  const getView = useCallback(() => viewRef.current, []);
  const aiSuggestion = useAiSuggestion({ aiTarget, getView });
  const onAiKeyDown = useEffectEvent((event: KeyboardEvent) => aiSuggestion.handleKeyDown(event));
  const onAiEditorUpdate = useEffectEvent((update: ViewUpdate) => aiSuggestion.handleEditorUpdate(update));
  const onAiModeChange = useEffectEvent(() => aiSuggestion.handleModeChange());

  const trackPosition = (offset: number): TrackedPosition => {
    const position = { offset };
    positionsRef.current.add(position);
    return position;
  };

  /** Puts text at a tracked position, which then stands behind it. */
  const insertAt = (view: EditorView, position: TrackedPosition, text: string) => {
    const { offset } = position;
    const { main } = view.state.selection;
    view.dispatch({
      changes: { from: offset, insert: text },
      selection: main.empty && main.head === offset ? { anchor: offset + text.length } : undefined,
      annotations: isolateHistory.of('full'),
      userEvent: 'input.paste',
    });
    position.offset = offset + text.length;
  };

  /** One after the other, so that the images keep their order. */
  const uploadFiles = async (view: EditorView, files: File[], offset: number) => {
    const position = trackPosition(offset);
    let isFirst = true;
    setFailedUploads([]);
    setUploads((current) => [...current, ...files.map((file) => file.name)]);
    for (const file of files) {
      try {
        const address = await uploadImage(file, token);
        // The editor may have been closed meanwhile.
        if (viewRef.current !== view) break;
        insertAt(view, position, `${isFirst ? '' : '\n\n'}${imageMarkdown(address, file.name)}`);
        isFirst = false;
      } catch (error) {
        console.error('Unable to upload image', error);
        setFailedUploads((current) => [...current, file.name]);
      }
      setUploads((current) => current.filter((_, index) => index !== current.indexOf(file.name)));
    }
    positionsRef.current.delete(position);
  };

  const reportChange = useEffectEvent((state: EditorState) => {
    const text = state.doc.toString();
    // The editor only knows LF. Unedited text must keep the line breaks that it was stored with.
    onChange(text === loadedText.replace(LINE_BREAK, '\n') ? loadedText : text);
  });

  const receiveImages = useEffectEvent((view: EditorView, data: DataTransfer | null, offset: number): boolean => {
    const images = imagesOf(data);
    if (images.length > 0) void uploadFiles(view, images, offset);
    return images.length > 0;
  });

  useEffect(() => {
    if (!hostRef.current) return;
    const positions = positionsRef.current;
    const view = new EditorView({
      parent: hostRef.current,
      state: EditorState.create({
        doc: loadedText,
        extensions: [
          EditorView.domEventHandlers({
            paste: (event, target) => receiveImages(target, event.clipboardData, target.state.selection.main.head),
            drop: (event, target) =>
              receiveImages(target, event.dataTransfer, target.posAtCoords({ x: event.clientX, y: event.clientY }) ?? target.state.selection.main.head),
          }),
          vimKeys.of([]),
          fieldAttributes.of([]),
          editorSetup,
          EditorView.updateListener.of((update) => {
            onAiEditorUpdate(update);
            if (!update.docChanged) return;
            positions.forEach((position) => {
              position.offset = update.changes.mapPos(position.offset, -1);
            });
            reportChange(update.state);
          }),
        ],
      }),
    });
    // In Vim, Escape only leaves a mode. It must not also close something on the page.
    const stopVimEscape = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && getCM(view)) event.stopPropagation();
    };
    view.dom.addEventListener('keydown', stopVimEscape);
    viewRef.current = view;
    return () => {
      viewRef.current = null;
      view.dom.removeEventListener('keydown', stopVimEscape);
      positions.clear();
      view.destroy();
    };
  }, [loadedText]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view || !aiTarget) return;
    const onKeyDown = (event: KeyboardEvent) => {
      const action = onAiKeyDown(event);
      if (action) {
        event.preventDefault();
        event.stopPropagation();
        event.stopImmediatePropagation();
      }
    };
    view.dom.addEventListener('keydown', onKeyDown, true);
    return () => view.dom.removeEventListener('keydown', onKeyDown, true);
  }, [aiTarget, loadedText]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: fieldAttributes.reconfigure(EditorView.contentAttributes.of({
        id,
        'aria-label': label,
        ...(errorId && { 'aria-invalid': 'true', 'aria-describedby': errorId }),
      })),
    });
  }, [id, label, errorId, loadedText]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    // The document, the cursor and the undo history belong to the editor, not to the Vim keys.
    view.dispatch({ effects: vimKeys.reconfigure(isVimOn ? vim() : []) });
    onAiModeChange();
    const adapter = getCM(view);
    if (!adapter) return;
    const showMode = ({ mode, subMode }: { mode: string; subMode?: string }) => {
      setVimMode([mode, subMode?.replace('wise', '')].filter(Boolean).join(' ').toUpperCase());
      onAiModeChange();
    };
    adapter.on('vim-mode-change', showMode);
    return () => {
      adapter.off('vim-mode-change', showMode);
      setVimMode('NORMAL');
    };
  }, [isVimOn, loadedText]);

  const isUploading = uploads.length > 0 || isDialogUploading;
  const reportUploading = useEffectEvent((value: boolean) => onUploadingChange?.(value));
  useEffect(() => {
    if (!isUploading) return;
    reportUploading(true);
    return () => reportUploading(false);
  }, [isUploading]);

  const runCommand = (command: MarkdownCommand) => {
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({ ...command(view.state), scrollIntoView: true, userEvent: 'input' });
    view.focus();
  };

  const openImageDialog = () => {
    const view = viewRef.current;
    if (!view) return;
    dialogPositionRef.current = trackPosition(view.state.selection.main.head);
    setDialog('image');
  };

  const closeImageDialog = useCallback(() => {
    setDialog(null);
    viewRef.current?.focus();
  }, []);

  const insertImages = useCallback((addresses: string[]) => {
    const view = viewRef.current;
    const position = dialogPositionRef.current;
    if (view && position) {
      insertAt(view, position, imagesMarkdown(addresses));
      positionsRef.current.delete(position);
      view.focus();
    }
    setDialog(null);
  }, []);

  return (
    <div
      className={isFullscreen
        ? 'fixed inset-0 z-50 flex flex-col bg-base-100 [&_.cm-editor]:h-full [&_.cm-scroller]:max-h-none!'
        : 'rounded-lg border-2 border-base-300 bg-base-100'}
      onKeyDown={(event) => {
        if (event.key === 'Escape' && isFullscreen && !(event.target instanceof Element && event.target.closest('dialog, [role="dialog"]'))) setIsFullscreen(false);
      }}
    >
      <Toolbar
        controls={id}
        isFullscreen={isFullscreen}
        onCommand={(name) => runCommand(markdownCommands[name])}
        onImage={openImageDialog}
        onVideo={() => setDialog('video')}
        onPreview={() => setPreviewText(viewRef.current?.state.doc.toString() ?? '')}
        onToggleFullscreen={() => setIsFullscreen((current) => !current)}
      />
      {uploads.length > 0 && (
        <p role="status" className="alert alert-info rounded-none py-2 text-sm">
          Uploading {uploads.map((name) => `"${name}"`).join(', ')}… Save is off until it finishes.
        </p>
      )}
      {failedUploads.length > 0 && (
        <div role="alert" className="alert alert-error rounded-none py-2 text-sm">
          <span>Image upload failed: {failedUploads.map((name) => `"${name}"`).join(', ')}. Your text was not changed.</span>
          <button type="button" className="btn btn-sm" onClick={() => setFailedUploads([])}>Dismiss</button>
        </div>
      )}
      <div ref={hostRef} className="min-h-0 flex-1" />
      {aiTarget && (
        <AiSuggestionPanel
          suggestionEnabled={aiSuggestion.suggestionEnabled}
          onSuggestionEnabledChange={aiSuggestion.setSuggestionEnabled}
          consent={aiSuggestion.consent}
          onConsentChange={aiSuggestion.setConsent}
          preview={aiSuggestion.preview?.sentence ?? null}
          phase={aiSuggestion.phase}
          errorMessage={aiSuggestion.errorMessage}
          rateLimit={aiSuggestion.rateLimit}
          onAccept={aiSuggestion.accept}
          onDismiss={aiSuggestion.dismiss}
        />
      )}
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 rounded-b-lg border-t border-base-300 bg-base-200 px-3 py-1.5 font-mono text-xs">
        <span role="status" aria-label="Editor mode" className="font-bold">{isVimOn ? vimMode : 'PLAIN TEXT'}</span>
        <span>{formatLabel}</span>
        <label className="ml-auto flex cursor-pointer items-center gap-2">
          <input type="checkbox" className="checkbox checkbox-xs" checked={isVimOn} onChange={(event) => setVimOn(event.target.checked)} />
          Vim keys
        </label>
      </div>
      <ImageInsertionDialog
        isOpen={dialog === 'image'}
        onInsert={insertImages}
        onClose={closeImageDialog}
        onUploadingChange={setIsDialogUploading}
      />
      {dialog === 'video' && (
        <VideoDialog
          onClose={() => setDialog(null)}
          onInsert={(video) => {
            setDialog(null);
            runCommand(insertVideo(video));
          }}
        />
      )}
      {previewText !== null && (
        <ArticlePreviewDialog markdown={previewText} storedHtml={storedHtml} onClose={() => setPreviewText(null)} />
      )}
    </div>
  );
}
