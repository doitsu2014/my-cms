import { EditorView } from '@codemirror/view';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { PostModel } from '@/domains/post';

const auth = vi.hoisted(() => ({ token: 'token' }));
vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: auth.token }) }));
vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn(), info: vi.fn() } }));

const api = vi.hoisted(() => ({ fetch: vi.fn<(url: string, token: string | null, options?: RequestInit) => Promise<Response>>() }));
vi.mock('@/config/api.config', () => ({
  getApiUrl: (path: string) => path,
  getMediaUploadApiUrl: () => '/media',
  createAuthHeaders: () => ({}),
  authenticatedFetch: api.fetch,
}));

import { toast } from 'sonner';
import BlogForm from './blog-form';

// What CodeMirror measures and jsdom does not have.
Range.prototype.getClientRects ??= () => document.createElement('div').getClientRects();
Range.prototype.getBoundingClientRect ??= () => new DOMRect();

const POST_ID = '00000000-0000-0000-0000-0000000000a1';
const TRANSLATION_ID = '00000000-0000-0000-0000-0000000000b1';
const STORED_HTML = '<p>Hello <span style="color: red">red</span>\r\n</p>';
const STORED_TRANSLATION = '<p>Xin <a href="https://e.test" target="_blank">chào</a></p>';

const post = (body: Partial<PostModel> = {}, translation = {}): PostModel => ({
  id: POST_ID,
  title: 'Loaded post title',
  previewContent: 'Preview',
  content: STORED_HTML,
  contentFormat: 'html',
  thumbnailPaths: [],
  slug: 'loaded',
  published: false,
  createdBy: 'author',
  createdAt: '',
  lastModifiedBy: 'author',
  lastModifiedAt: '',
  tags: [],
  categoryId: 'cat-1',
  categoryDisplayName: 'Cat',
  categorySlug: 'cat',
  rowVersion: 1,
  translations: [
    {
      id: TRANSLATION_ID,
      languageCode: 'vi',
      title: 'Xin chao',
      previewContent: 'Ngan',
      content: STORED_TRANSLATION,
      contentFormat: 'html',
      slug: 'xin-chao',
      ...translation,
    },
  ],
  ...body,
});

const answer = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
let saveAnswer: () => Response;

const openForm = async (stored?: PostModel) => {
  api.fetch.mockImplementation(async (url, _token, options) => {
    if (options?.method === 'PUT' || options?.method === 'POST') return saveAnswer();
    return answer({ data: url.startsWith('/posts/') ? stored : [{ id: 'cat-1', displayName: 'Cat' }] });
  });
  const form = <MemoryRouter><BlogForm id={stored?.id} /></MemoryRouter>;
  const result = render(form);
  if (stored) await screen.findByDisplayValue(stored.title);
  await screen.findByRole('option', { name: 'Cat' });
  return { rerender: () => result.rerender(<MemoryRouter><BlogForm id={stored?.id} /></MemoryRouter>) };
};

const editorOf = (name: string) => {
  const view = EditorView.findFromDOM(screen.getByRole('textbox', { name, hidden: true }));
  if (!view) throw new Error(`no editor ${name}`);
  return view;
};
const article = () => editorOf('Full article content');
const translation = (number = 1) => editorOf(`Content of translation #${number}`);
const write = (view: EditorView, text: string) =>
  act(() => view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } }));

const save = () => userEvent.click(screen.getByRole('button', { name: 'Save' }));
const writeRequests = () => api.fetch.mock.calls.filter(([, , options]) => options?.method && options.method !== 'GET');
const savedPost = async () => {
  await waitFor(() => expect(writeRequests()).toHaveLength(1));
  const [url, , options] = writeRequests()[0];
  expect(url).toBe('/posts');
  return { method: options?.method, body: JSON.parse(String(options?.body)) };
};

beforeEach(() => {
  api.fetch.mockReset();
  auth.token = 'token';
  saveAnswer = () => answer({ data: POST_ID });
  vi.mocked(toast.error).mockClear();
});

describe('BlogForm translations tab', () => {
  it('offers manual translation editing without AI translate controls', async () => {
    await openForm(post());
    await userEvent.click(screen.getByRole('button', { name: /Translations/i }));

    expect(screen.getByRole('button', { name: /Add Language/i })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /AI Translate/i })).toBeNull();
    expect(screen.queryByRole('button', { name: /Re-translate/i })).toBeNull();
    const requested = api.fetch.mock.calls.map(([url]) => url);
    expect(requested).not.toContain('/ai/models');
    expect(requested.some((url) => url.includes('/translate/background'))).toBe(false);
  });
});

describe('a post that is stored as HTML', () => {
  it('opens as Markdown, lists the losses and writes nothing when it is left', async () => {
    await openForm(post());
    expect(article().state.doc.toString()).toBe('Hello red');
    const banner = screen.getByRole('region', { name: 'This article is still stored as HTML' });
    expect(within(banner).getByRole('listitem')).toHaveTextContent('Text colour');
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(writeRequests()).toEqual([]);
  });

  it('sends the exact stored HTML when only the title changes', async () => {
    await openForm(post());
    const title = screen.getByDisplayValue('Loaded post title');
    await userEvent.clear(title);
    await userEvent.type(title, 'New title');
    await save();

    const { method, body } = await savedPost();
    expect(method).toBe('PUT');
    expect(body).toMatchObject({
      id: POST_ID,
      title: 'New title',
      content: STORED_HTML,
      contentFormat: 'html',
      rowVersion: 1,
      translations: [{ id: TRANSLATION_ID, languageCode: 'vi', content: STORED_TRANSLATION, contentFormat: 'html' }],
    });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('asks before an edited text is saved, and sends nothing on Cancel', async () => {
    await openForm(post());
    write(article(), '**new**');
    expect(screen.getByRole('region', { name: 'This article will be saved as Markdown' })).toHaveTextContent('1 thing will be lost');
    await save();

    const dialog = await screen.findByRole('dialog', { name: 'Save as Markdown?' });
    expect(within(dialog).getByRole('region', { name: 'Main article' })).toHaveTextContent('Text colour');
    expect(within(dialog).queryByRole('region', { name: /Translation/ })).toBeNull();
    expect(within(dialog).getByText(/Your Markdown changes are not saved/)).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(writeRequests()).toEqual([]);
    expect(article().state.doc.toString()).toBe('**new**');
  });

  it('sends the stored HTML on Keep HTML, with the other fields', async () => {
    await openForm(post());
    write(article(), '**new**');
    write(translation(), '**mới**');
    await userEvent.type(screen.getByDisplayValue('Loaded post title'), '!');
    await save();
    await userEvent.click(await screen.findByRole('button', { name: 'Keep HTML, save other fields' }));

    const { body } = await savedPost();
    expect(body).toMatchObject({ title: 'Loaded post title!', content: STORED_HTML, contentFormat: 'html' });
    expect(body.translations).toMatchObject([{ id: TRANSLATION_ID, content: STORED_TRANSLATION, contentFormat: 'html' }]);
  });

  it('sends the Markdown of an edited translation, and leaves the article alone', async () => {
    await openForm(post());
    write(translation(), '**mới**');
    await save();
    const dialog = await screen.findByRole('dialog', { name: 'Save as Markdown?' });
    expect(within(dialog).getByRole('region', { name: 'Translation (vi)' })).toHaveTextContent('new tab');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Save as Markdown' }));

    const { body } = await savedPost();
    expect(body).toMatchObject({ content: STORED_HTML, contentFormat: 'html' });
    expect(body.translations).toMatchObject([{ id: TRANSLATION_ID, content: '**mới**', contentFormat: 'markdown' }]);
  });

  it.each([
    ['Keep HTML, save other fields', { content: STORED_TRANSLATION, contentFormat: 'html' }],
    ['Save as Markdown', { content: '**mới**', contentFormat: 'markdown' }],
  ])('asks before a removed and re-added language replaces its HTML: %s', async (choice, sent) => {
    await openForm(post({}, { languageCode: 'VI' }));
    await userEvent.click(screen.getByRole('button', { name: /^Translations/ }));
    await userEvent.click(screen.getByRole('button', { name: 'Remove' }));
    await userEvent.click(screen.getByRole('button', { name: 'Add Language' }));
    await userEvent.selectOptions(screen.getByRole('combobox', { name: 'Language' }), 'vi');
    await userEvent.type(screen.getByRole('textbox', { name: 'Translated Title' }), 'Mới');
    await userEvent.type(screen.getByRole('textbox', { name: 'Translated Preview' }), 'Ngắn');
    write(translation(), '**mới**');
    await save();

    const dialog = await screen.findByRole('dialog', { name: 'Save as Markdown?' });
    expect(within(dialog).getByRole('region', { name: 'Translation (vi)' })).toHaveTextContent('new tab');
    expect(writeRequests()).toEqual([]);
    await userEvent.click(within(dialog).getByRole('button', { name: choice }));

    const { body } = await savedPost();
    expect(body.translations).toMatchObject([{ languageCode: 'vi', ...sent }]);
    expect(body.translations[0]).not.toHaveProperty('id');
  });

  it('converts without an edit when asked, and goes back to the stored HTML', async () => {
    await openForm(post());
    await userEvent.click(within(screen.getByRole('region', { name: 'This article is still stored as HTML' })).getByRole('button', { name: 'Convert without editing' }));
    await save();
    const dialog = await screen.findByRole('dialog', { name: 'Save as Markdown?' });
    await userEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    write(article(), 'other');
    await userEvent.click(screen.getByRole('button', { name: 'Discard my changes and keep HTML' }));
    expect(article().state.doc.toString()).toBe('Hello red');
    await save();
    const { body } = await savedPost();
    expect(body).toMatchObject({ content: STORED_HTML, contentFormat: 'html' });
  });

  it('keeps the draft and shows the reason of the API when saving fails', async () => {
    saveAnswer = () => answer({ errorCode: '400', errors: ['Row version is not matched'] }, 400);
    await openForm(post());
    write(article(), '**new**');
    await save();
    await userEvent.click(await screen.findByRole('button', { name: 'Keep HTML, save other fields' }));
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('Row version is not matched'));
    expect(article().state.doc.toString()).toBe('**new**');
    expect(screen.getByRole('region', { name: 'This article will be saved as Markdown' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled();
  });
});

describe('a post that is stored as Markdown', () => {
  const markdownPost = () => post(
    { content: '# A\r\n\r\ntext  \r\n', contentFormat: 'markdown' },
    { content: 'Một\r\nhai', contentFormat: 'markdown' },
  );

  it('sends unedited texts back byte for byte, also with CRLF', async () => {
    await openForm(markdownPost());
    expect(screen.queryByRole('region', { name: /stored as HTML/, hidden: true })).toBeNull();
    await save();
    const { body } = await savedPost();
    expect(body).toMatchObject({ content: '# A\r\n\r\ntext  \r\n', contentFormat: 'markdown' });
    expect(body.translations).toMatchObject([{ content: 'Một\r\nhai', contentFormat: 'markdown' }]);
  });

  it('saves an edit without a question', async () => {
    await openForm(markdownPost());
    write(article(), '# B');
    await save();
    expect((await savedPost()).body).toMatchObject({ content: '# B', contentFormat: 'markdown' });
  });

  it('keeps unsaved text when the access token is renewed', async () => {
    const { rerender } = await openForm(markdownPost());
    write(article(), '# Draft');
    auth.token = 'renewed';
    rerender();
    await waitFor(() => expect(api.fetch).toHaveBeenCalledWith('/categories', 'renewed', expect.anything()));
    expect(article().state.doc.toString()).toBe('# Draft');
    expect(api.fetch.mock.calls.filter(([url]) => url === `/posts/${POST_ID}`)).toHaveLength(1);
  });

  it('keeps each editor with its translation when another one is removed and added', async () => {
    const stored = markdownPost();
    const [first] = stored.translations ?? [];
    await openForm({ ...stored, translations: [first, { ...first, id: 'second', languageCode: 'en', content: 'Second' }] });
    write(translation(2), 'Second, edited');
    await userEvent.click(screen.getByRole('button', { name: /^Translations/ }));
    await userEvent.click(screen.getAllByRole('button', { name: 'Remove' })[0]);
    expect(translation(1).state.doc.toString()).toBe('Second, edited');
    await save();
    expect((await savedPost()).body.translations).toMatchObject([{ id: 'second', content: 'Second, edited' }]);
  });
});

describe('a new post', () => {
  it('is Markdown, with its translations', async () => {
    await openForm();
    await userEvent.type(screen.getByRole('textbox', { name: 'Title' }), 'New');
    await userEvent.type(screen.getByPlaceholderText(/brief preview/), 'Preview');
    write(article(), '# New');
    await userEvent.click(screen.getByRole('button', { name: /^Translations/ }));
    await userEvent.click(screen.getByRole('button', { name: 'Add Language' }));
    await userEvent.selectOptions(screen.getByRole('combobox', { name: 'Language' }), 'vi');
    await userEvent.type(screen.getByRole('textbox', { name: 'Translated Title' }), 'Mới');
    await userEvent.type(screen.getByRole('textbox', { name: 'Translated Preview' }), 'Ngắn');
    write(translation(), '# Mới');
    await save();

    const { method, body } = await savedPost();
    expect(method).toBe('POST');
    expect(body).toMatchObject({
      content: '# New',
      contentFormat: 'markdown',
      translations: [{ languageCode: 'vi', content: '# Mới', contentFormat: 'markdown' }],
    });
    expect(body.translations[0]).not.toHaveProperty('id');
    expect(body.translations[0]).not.toHaveProperty('fieldKey');
  });

  it('shows the error of an empty text at the editor', async () => {
    await openForm();
    await save();
    const field = await screen.findByRole('textbox', { name: 'Full article content', description: 'Content is required' });
    expect(field).toHaveAttribute('aria-invalid', 'true');
    expect(writeRequests()).toEqual([]);
  });
});

it('turns Save off while an image of any text is uploading', async () => {
  const uploads: ((response: Response) => void)[] = [];
  vi.stubGlobal('fetch', () => new Promise<Response>((resolve) => uploads.push(resolve)));
  await openForm(post({ content: 'a', contentFormat: 'markdown' }, { content: 'b', contentFormat: 'markdown' }));
  fireEvent.paste(translation().contentDOM, {
    clipboardData: { files: [new File(['x'], 'a.png', { type: 'image/png' })], getData: () => '' },
  });
  expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
  await act(async () => uploads[0](answer({ data: { url: 'https://e.test/a.png' } })));
  expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled();
  expect(translation().state.doc.toString()).toBe('![a.png](https://e.test/a.png)b');
});
