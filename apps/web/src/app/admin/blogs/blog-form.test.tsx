import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router-dom';
import { describe, expect, it, vi } from 'vitest';

vi.mock('@/auth/AuthContext', () => ({
  useAuth: () => ({ token: 'token' }),
}));

vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn(), info: vi.fn() } }));

// The TipTap editor does not render in jsdom; a textarea keeps the form's contract.
vi.mock('../components/inputs/rich-text-editor/rich-text-editor', () => ({
  RichTextEditor: ({ id, defaultValue }: { id: string; defaultValue: string }) => (
    <textarea id={id} defaultValue={defaultValue} />
  ),
}));

const POST_ID = '00000000-0000-0000-0000-0000000000a1';

const post = {
  id: POST_ID,
  title: 'Loaded post title',
  previewContent: 'Preview',
  content: '<p>Hello</p>',
  thumbnailPaths: [],
  published: false,
  tags: [],
  categoryId: 'cat-1',
  rowVersion: 1,
  translations: [
    {
      id: 'tr-1',
      languageCode: 'vi',
      title: 'Xin chao',
      previewContent: 'Ngan',
      content: '<p>Xin chao</p>',
      slug: 'xin-chao',
    },
  ],
};

const authenticatedFetch = vi.fn(async (url: string) => {
  const data = url === `/posts/${POST_ID}` ? post : [{ id: 'cat-1', displayName: 'Cat' }];
  return { ok: true, json: async () => ({ data }) };
});

vi.mock('@/config/api.config', () => ({
  getApiUrl: (path: string) => path,
  authenticatedFetch: (url: string) => authenticatedFetch(url),
}));

import BlogForm from './blog-form';

describe('BlogForm translations tab', () => {
  it('offers manual translation editing without AI translate controls', async () => {
    render(
      <MemoryRouter>
        <BlogForm id={POST_ID} />
      </MemoryRouter>,
    );
    await screen.findByDisplayValue('Loaded post title');

    await userEvent.click(screen.getByRole('button', { name: /Translations/i }));

    expect(screen.getByRole('button', { name: /Add Language/i })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /AI Translate/i })).toBeNull();
    expect(screen.queryByRole('button', { name: /Re-translate/i })).toBeNull();
    const requested = authenticatedFetch.mock.calls.map(([url]) => url);
    expect(requested).not.toContain('/ai/models');
    expect(requested.some((url) => url.includes('/translate/background'))).toBe(false);
  });
});
