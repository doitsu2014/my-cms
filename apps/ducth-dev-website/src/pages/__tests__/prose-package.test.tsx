import '@testing-library/jest-dom/vitest';
import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { ArticleProse } from 'editor-prose';
import { MockedProvider } from '@apollo/client/testing/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import {
  markdownArticle,
  markdownArticleHtml,
} from '../../../../../packages/editor-prose/src/__fixtures__/markdown-article';
import { GET_BLOG_POST_BY_SLUG, GET_BLOG_POSTS } from '../../infrastructure/graphql/queries';
import PostDetailPage from '../PostDetailPage';

const fixture = `<h2>Heading</h2><p>Paragraph with <u>underline</u>, <s>strikethrough</s>, and <mark>highlight</mark>.</p><ul><li>List item</li></ul><blockquote>Quote</blockquote><pre><code>const value = 1;</code></pre><ul data-type="taskList"><li data-type="taskItem"><label><input type="checkbox" /></label><div>Task item</div></li></ul><table class="tiptap-table"><tbody><tr><td>Cell</td></tr></tbody></table>`;

describe('editor-prose package', () => {
  it('renders the complete TipTap fixture through the shared package', () => {
    const { container } = render(<ArticleProse content={fixture} format="html" />);
    const prose = container.querySelector('.article-prose');

    expect(prose).toBeInTheDocument();
    expect(prose?.querySelector('h2')).toBeInTheDocument();
    expect(prose?.querySelector('p')).toBeInTheDocument();
    expect(prose?.querySelector('ul:not([data-type])')).toBeInTheDocument();
    expect(prose?.querySelector('blockquote')).toBeInTheDocument();
    expect(prose?.querySelector('pre')).toBeInTheDocument();
    expect(prose?.querySelector('li[data-type="taskItem"]')).toBeInTheDocument();
    expect(prose?.querySelector('u')).toBeInTheDocument();
    expect(prose?.querySelector('s')).toBeInTheDocument();
    expect(prose?.querySelector('mark')).toBeInTheDocument();
    expect(prose?.querySelector('table.tiptap-table')).toBeInTheDocument();
    expect(screen.getByText('Task item')).toBeInTheDocument();
  });
});

describe('public article page', () => {
  const post = (translation: { content: string; contentFormat: string }) => ({
    __typename: 'Post', id: 'post-1', title: 'Sample', slug: 'sample', previewContent: 'Preview',
    content: '<p>Old</p>', contentFormat: 'html', createdBy: null, createdAt: '2025-03-14T00:00:00.000Z',
    lastModifiedBy: null, lastModifiedAt: null, categoryId: null, categories: null, rowVersion: 1, published: true,
    thumbnailPaths: [], postTags: { nodes: [] },
    postTranslations: { nodes: [{ languageCode: 'vi', title: 'Mẫu', previewContent: 'Mô tả', ...translation }] },
  });

  const renderPage = async (translation: { content: string; contentFormat: string }) => {
    document.body.innerHTML = `<script id="app-config" type="application/json">${JSON.stringify({
      siteName: 'Test site', siteUrl: 'https://example.test', defaultTitle: 'Test', defaultDescription: 'Test',
      defaultLocale: 'en', graphqlApiUrl: 'https://example.test/graphql', graphqlCacheApiUrl: 'https://example.test/graphql',
      mediaBaseUrl: 'https://example.test/media', port: '3001',
    })}</script>`;
    const nodes = [post(translation)];
    const { container } = render(
      <MockedProvider mocks={[
        { request: { query: GET_BLOG_POST_BY_SLUG, variables: { slug: 'sample' } }, result: { data: { posts: { nodes } } } },
        { request: { query: GET_BLOG_POSTS }, result: { data: { posts: { nodes } } } },
      ]}>
        <MemoryRouter initialEntries={['/vi/posts/sample']}>
          <Routes><Route path="/:lang/posts/:slug" element={<PostDetailPage />} /></Routes>
        </MemoryRouter>
      </MockedProvider>,
    );
    await screen.findByRole('heading', { level: 1, name: 'Mẫu' });
    return container.querySelector('.article-prose');
  };

  // The admin half is "gives the same article HTML as the public page (AC12)" in apps/web.
  it('gives the same article HTML as the admin preview (AC12)', async () => {
    const expected = document.createElement('div');
    expected.innerHTML = markdownArticleHtml;
    const prose = await renderPage({ content: markdownArticle, contentFormat: 'markdown' });
    // Colours that the page adds to code are not part of the article.
    prose?.querySelectorAll('code.hljs').forEach((code) => {
      code.textContent = String(code.textContent);
      code.classList.remove('hljs');
      code.removeAttribute('data-highlighted');
    });
    expect(prose?.innerHTML).toBe(expected.innerHTML);
  });
});
