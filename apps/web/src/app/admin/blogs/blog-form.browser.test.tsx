import { cleanup, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { userEvent } from 'vitest/browser';

const aiApi = vi.hoisted(() => ({ suggestionCalls: 0 }));

vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: 'token' }) }));
vi.mock('@/config/api.config', () => ({
  getApiUrl: (path: string) => path,
  getMediaUploadApiUrl: () => '/media',
  createAuthHeaders: () => ({}),
  authenticatedFetch: async (url: string, _token: string | null, options?: RequestInit) => {
    if (String(url).includes('/ai/suggestions')) {
      aiApi.suggestionCalls += 1;
      const request = options?.body ? JSON.parse(String(options.body)) as { field?: string } : {};
      const suggestion = request.field === 'translation_body' ? 'Translation suggestion.' : 'Article suggestion.';
      return new Response(JSON.stringify({ suggestion }));
    }
    const body = { previewContent: 'Preview', contentFormat: 'markdown', slug: 'sample' };
    const post = {
      ...body, id: 'post-1', title: 'Sample', content: 'one\ntwo\nthree', categoryId: 'cat-1', published: false, rowVersion: 1,
      translations: [{ ...body, id: 'translation-1', languageCode: 'vi', title: 'Mẫu', content: 'một\nhai\nba' }],
    };
    return new Response(JSON.stringify({ data: url.startsWith('/posts/') ? post : [{ id: 'cat-1', displayName: 'Cat' }] }));
  },
}));

import BlogForm from './blog-form';

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem('markdown-editor-vim', 'on');
  aiApi.suggestionCalls = 0;
});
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

const editorRoot = (field: HTMLElement): HTMLElement => {
  const cm = field.closest('.cm-editor');
  const root = cm?.parentElement?.parentElement;
  if (!root) throw new Error('editor root not found');
  return root as HTMLElement;
};

const shortcutRequest = () =>
  userEvent.keyboard('{Control>}{Alt>}{Shift>}{Enter}{/Shift}{/Alt}{/Control}');

it('shows AI suggestions for article and translation bodies only, never for title or preview inputs', async () => {
  render(<MemoryRouter><BlogForm id="post-1" /></MemoryRouter>);
  await screen.findByDisplayValue('Sample');

  for (const body of [
    { tab: 'Main Content', name: 'Full article content', expected: 'Article suggestion.' },
    { tab: /^Translations/, name: 'Content of translation #1', expected: 'Translation suggestion.' },
  ]) {
    await userEvent.click(screen.getByRole('button', { name: body.tab }));
    const field = screen.getByRole('textbox', { name: body.name });
    const root = editorRoot(field);
    const toggle = within(root).getByRole('switch', { name: 'AI suggestions' });
    if (toggle.getAttribute('aria-checked') !== 'true') await userEvent.click(toggle);
    await userEvent.click(
      within(root).getByRole('checkbox', { name: 'Allow sending this draft body to the AI provider' }),
    );
    field.focus();
    await shortcutRequest();
    const preview = await within(root).findByRole('region', { name: 'AI suggestion preview' });
    expect(preview).toHaveTextContent(body.expected);
    await userEvent.keyboard('{Escape}');
    await waitFor(() =>
      expect(within(root).queryByRole('region', { name: 'AI suggestion preview' })).not.toBeInTheDocument(),
    );
  }
  expect(aiApi.suggestionCalls).toBe(2);
  const callsBeforeNonBodyFields = aiApi.suggestionCalls;

  await userEvent.click(screen.getByRole('button', { name: 'Main Content' }));
  const title = screen.findByDisplayValue('Sample');
  await userEvent.click(await title);
  await userEvent.type(await title, ' edited');
  await shortcutRequest();
  const previewContent = screen.getByPlaceholderText('Enter a brief preview of your blog post...');
  await userEvent.click(previewContent);
  await userEvent.type(previewContent, ' edited');
  await shortcutRequest();

  await userEvent.click(screen.getByRole('button', { name: /^Translations/ }));
  const translatedTitle = screen.getByPlaceholderText('Enter translated title');
  await userEvent.click(translatedTitle);
  await userEvent.type(translatedTitle, ' edited');
  await shortcutRequest();
  const translatedPreview = screen.getByPlaceholderText('Enter translated preview content');
  await userEvent.click(translatedPreview);
  await userEvent.type(translatedPreview, ' edited');
  await shortcutRequest();

  await new Promise((resolve) => setTimeout(resolve, 1400));
  expect(aiApi.suggestionCalls).toBe(callsBeforeNonBodyFields);
  expect(screen.queryByRole('region', { name: 'AI suggestion preview' })).not.toBeInTheDocument();
});
