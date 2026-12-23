import { cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { userEvent } from 'vitest/browser';

vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: 'token' }) }));
vi.mock('@/config/api.config', () => ({
  getApiUrl: (path: string) => path,
  getMediaUploadApiUrl: () => '/media',
  createAuthHeaders: () => ({}),
  authenticatedFetch: async (url: string) => {
    const body = { previewContent: 'Preview', contentFormat: 'markdown', slug: 'sample' };
    const post = {
      ...body, id: 'post-1', title: 'Sample', content: 'one\ntwo\nthree', categoryId: 'cat-1', published: false, rowVersion: 1,
      translations: [{ ...body, id: 'translation-1', languageCode: 'vi', title: 'Mẫu', content: 'một\nhai\nba' }],
    };
    return new Response(JSON.stringify({ data: url.startsWith('/posts/') ? post : [{ id: 'cat-1', displayName: 'Cat' }] }));
  },
}));

import BlogForm from './blog-form';

beforeEach(() => localStorage.clear());
afterEach(cleanup);

const lines = (field: HTMLElement) => Array.from(field.querySelectorAll('.cm-line'), (line) => line.textContent);

// AC7, for both editors.
it.each([
  { tab: 'Main Content', other: /^Translations/, name: 'Full article content', stored: ['one', 'two', 'three'] },
  { tab: /^Translations/, other: 'Main Content', name: 'Content of translation #1', stored: ['một', 'hai', 'ba'] },
])('$name: Vim keys work, and unsaved text, cursor and undo survive a change of mode and tab', async ({ tab, other, name, stored }) => {
  render(<MemoryRouter><BlogForm id="post-1" /></MemoryRouter>);
  await screen.findByDisplayValue('Sample');
  await userEvent.click(screen.getByRole('button', { name: tab }));
  const field = screen.getByRole('textbox', { name });
  const mode = () => screen.getByRole('status', { name: 'Editor mode' }).textContent;
  const focusEditor = () => {
    field.focus();
  };

  focusEditor();
  await userEvent.keyboard('gg');
  await userEvent.keyboard('dd');
  expect(lines(field)).toEqual(stored.slice(1));
  await userEvent.keyboard('u');
  expect(lines(field)).toEqual(stored);
  await userEvent.keyboard(`/${stored[2]}{Enter}`);
  await userEvent.keyboard('iX');
  expect(mode()).toBe('INSERT');
  await userEvent.keyboard('{Escape}');
  expect(mode()).toBe('NORMAL');
  const edited = [stored[0], stored[1], `X${stored[2]}`];
  expect(lines(field)).toEqual(edited);

  await userEvent.click(screen.getByRole('checkbox', { name: 'Vim keys' }));
  expect(mode()).toBe('PLAIN TEXT');
  await userEvent.click(screen.getByRole('checkbox', { name: 'Vim keys' }));
  await userEvent.click(screen.getByRole('button', { name: other }));
  expect(screen.queryByRole('textbox', { name })).toBeNull();
  await userEvent.click(screen.getByRole('button', { name: tab }));

  expect(screen.getByRole('textbox', { name })).toBe(field);
  expect(lines(field)).toEqual(edited);
  focusEditor();
  // The cursor is still on the X, and the undo history is still there.
  await userEvent.keyboard('x');
  expect(lines(field)).toEqual(stored);
  await userEvent.keyboard('uu');
  expect(lines(field)).toEqual(stored);
});
