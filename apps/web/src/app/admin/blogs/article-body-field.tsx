import { useMemo, useState } from 'react';
import type { ContentFormat } from '@/domains/post';
import { ArticlePreviewDialog } from '../components/inputs/markdown-editor/article-preview-dialog';
import { convertArticle } from '../components/inputs/markdown-editor/conversion-loss';
import { MarkdownEditor } from '../components/inputs/markdown-editor/markdown-editor';
import { ConversionBanner } from './conversion-banner';

export interface ArticleBody {
  content: string;
  contentFormat: ContentFormat;
}

export interface ArticleBodyFieldProps {
  id: string;
  label: string;
  /** What the text is, for example "article" or "translation". */
  subject: string;
  /** What the server has. Undefined for a text that was never saved. */
  stored: ArticleBody | undefined;
  /** What the form would save now. */
  value: ArticleBody;
  onChange: (body: ArticleBody) => void;
  onUploadingChange: (isUploading: boolean) => void;
  error?: string;
}

/**
 * Edits one article text as Markdown. A text that is still stored as HTML is shown as a Markdown
 * draft, but the form keeps the stored HTML until the author edits the draft or asks to convert.
 */
export function ArticleBodyField({ id, label, subject, stored, value, onChange, onUploadingChange, error }: ArticleBodyFieldProps) {
  const [editorVersion, setEditorVersion] = useState(0);
  const [isComparing, setIsComparing] = useState(false);
  const storedHtml = stored?.contentFormat === 'html' ? stored.content : undefined;
  const conversion = useMemo(() => (storedHtml === undefined ? undefined : convertArticle(storedHtml)), [storedHtml]);
  const isConverting = value.contentFormat === 'markdown';
  const saveMarkdown = (content: string) => onChange({ content, contentFormat: 'markdown' });
  const errorId = `${id}-error`;
  const aiTarget =
    subject === 'article'
      ? ('article_body' as const)
      : subject === 'translation'
        ? ('translation_body' as const)
        : undefined;

  return (
    <div>
      {conversion && stored && (
        <ConversionBanner
          subject={subject}
          losses={conversion.losses}
          isConverting={isConverting}
          onCompare={() => setIsComparing(true)}
          onConvert={() => saveMarkdown(conversion.markdown)}
          onDiscard={() => {
            onChange(stored);
            setEditorVersion((version) => version + 1);
          }}
        />
      )}
      <MarkdownEditor
        key={editorVersion}
        id={id}
        label={label}
        initialValue={conversion?.markdown ?? value.content}
        onChange={saveMarkdown}
        onUploadingChange={onUploadingChange}
        formatLabel={conversion ? (isConverting ? 'HTML, will save as Markdown' : 'Stored as HTML') : 'Markdown'}
        storedHtml={storedHtml}
        errorId={error && errorId}
        aiTarget={aiTarget}
      />
      {error && <p id={errorId} className="mt-1 text-sm text-error">{error}</p>}
      {isComparing && conversion && (
        <ArticlePreviewDialog
          markdown={isConverting ? value.content : conversion.markdown}
          storedHtml={storedHtml}
          onClose={() => setIsComparing(false)}
        />
      )}
    </div>
  );
}
