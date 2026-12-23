import type { BlogPost, LocalizedPost, PostTranslation } from '../../types/content';

const PARAGRAPH_TAG = /<p\b[^>]*>/i;
const MERMAID_CODE_BLOCK = /<pre\b[^>]*>\s*<code\b([^>]*)>/gi;

const hasLocalizedHtml = (html: string): boolean => {
  if (PARAGRAPH_TAG.test(html)) return true;
  return Array.from(html.matchAll(MERMAID_CODE_BLOCK)).some((match) => {
    const classNames = match[1].match(/class=(['"])(.*?)\1/i)?.[2]?.split(/\s+/) ?? [];
    return classNames.includes('language-mermaid');
  });
};

const hasLocalizedContent = ({ content, contentFormat }: PostTranslation): boolean => {
  if (!content?.trim()) return false;
  return contentFormat !== 'html' || hasLocalizedHtml(content);
};

export function getLocalizedPost(post: BlogPost, lang: string): LocalizedPost {
  const translation = post.postTranslations?.nodes?.find(
    (candidate) => candidate.languageCode === lang,
  );

  // Text and format always come from the same body.
  const body = translation && hasLocalizedContent(translation) ? translation : post;

  return {
    ...post,
    title: translation?.title || post.title,
    previewContent: translation?.previewContent || post.previewContent || '',
    content: body.content || '',
    contentFormat: body.contentFormat,
  };
}
