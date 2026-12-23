import { describe, expect, it } from 'vitest';
import { getLocalizedPost } from './getLocalizedPost';
import type { BlogPost } from '../../types/content';

const post = {
  id: 'post-1',
  title: 'English',
  content: '<p>English content</p>',
  contentFormat: 'html',
  postTranslations: {
    nodes: [{ languageCode: 'vi', title: 'Tiếng Việt', content: '<pre><code class="language-mermaid">flowchart LR\nA-->B</code></pre>', contentFormat: 'html' }],
  },
} as BlogPost;

describe('getLocalizedPost', () => {
  it('uses a diagram-only translation only for the exact Mermaid language class', () => {
    expect(getLocalizedPost(post, 'vi').content).toContain('flowchart LR');
    const falsePositive = {
      ...post,
      postTranslations: { nodes: [{ languageCode: 'vi', content: '<pre><code class="language-mermaid-note">not a diagram</code></pre>', contentFormat: 'html' }] },
    } as BlogPost;
    expect(getLocalizedPost(falsePositive, 'vi').content).toBe('<p>English content</p>');
  });

  const localized = (content: string, contentFormat?: string) => {
    const translated: BlogPost = { ...post, postTranslations: { nodes: [{ languageCode: 'vi', content, contentFormat }] } };
    const result = getLocalizedPost(translated, 'vi');
    return { content: result.content, format: result.contentFormat };
  };
  const source = { content: '<p>English content</p>', format: 'html' };

  it('uses a Markdown translation that has no HTML paragraph', () => {
    expect(localized('# Tiêu đề', 'markdown')).toEqual({ content: '# Tiêu đề', format: 'markdown' });
  });

  it('reads a translation without a format as Markdown', () => {
    expect(localized('# Tiêu đề')).toEqual({ content: '# Tiêu đề', format: undefined });
  });

  it.each([['', 'markdown'], [' \n\t', 'markdown'], ['<h2>Only a heading</h2>', 'html']])(
    'falls back to the text and format of the post for %j as %s',
    (content, format) => expect(localized(content, format)).toEqual(source),
  );

  it('takes the format of an HTML translation of a Markdown post from the translation', () => {
    const markdownPost: BlogPost = {
      ...post,
      content: '# English',
      contentFormat: 'markdown',
      postTranslations: { nodes: [{ languageCode: 'vi', content: '<p>Cũ</p>', contentFormat: 'html' }] },
    };
    expect(getLocalizedPost(markdownPost, 'vi')).toMatchObject({ content: '<p>Cũ</p>', contentFormat: 'html' });
    expect(getLocalizedPost(markdownPost, 'en')).toMatchObject({ content: '# English', contentFormat: 'markdown' });
  });
});
