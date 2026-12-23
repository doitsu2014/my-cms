import { EditorView } from '@codemirror/view';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  markdownArticle,
  markdownArticleHtml,
} from '../../../../../../../../packages/editor-prose/src/__fixtures__/markdown-article';

vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: 'token' }) }));
vi.mock('@/config/api.config', () => ({
  getMediaUploadApiUrl: () => '/media',
  getApiUrl: (path: string) => path,
  createAuthHeaders: (token: string) => ({ Authorization: `Bearer ${token}` }),
  authenticatedFetch: async () => new Response(JSON.stringify({ data: [] })),
}));

import { MarkdownEditor, type MarkdownEditorProps } from './markdown-editor';

// What CodeMirror measures and jsdom does not have.
Range.prototype.getClientRects ??= () => document.createElement('div').getClientRects();
Range.prototype.getBoundingClientRect ??= () => new DOMRect();

const setup = (props: Partial<MarkdownEditorProps> = {}) => {
  const onChange = vi.fn();
  const onUploadingChange = vi.fn();
  const result = render(<MarkdownEditor id="body" label="Article" initialValue="" onChange={onChange} onUploadingChange={onUploadingChange} {...props} />);
  const field = screen.getByRole('textbox', { name: 'Article' });
  const view = EditorView.findFromDOM(field);
  if (!view) throw new Error('no editor');
  return { ...result, field, view, onChange, onUploadingChange, text: () => view.state.doc.toString() };
};

const image = (name: string) => new File(['x'], name, { type: 'image/png' });
const clipboard = (files: File[], text = '') => ({ clipboardData: { files, getData: () => text } });

/** Uploads that the test finishes itself. */
const holdUploads = () => {
  const requests: { finish: (url: string) => Promise<void>; fail: () => Promise<void> }[] = [];
  const upload = vi.fn<typeof fetch>(() => new Promise<Response>((resolve) => {
    const answer = (response: Response) => act(async () => resolve(response));
    requests.push({
      finish: (url) => answer(new Response(JSON.stringify({ data: { url } }))),
      fail: () => answer(new Response(null, { status: 500 })),
    });
  }));
  vi.stubGlobal('fetch', upload);
  return { upload, requests };
};

beforeEach(() => {
  localStorage.clear();
  vi.spyOn(console, 'error').mockImplementation(() => undefined);
});

describe('text', () => {
  it('does not report a change on load, and gives CRLF text back as it was when an edit is undone', () => {
    const { view, onChange } = setup({ initialValue: 'a\r\nb' });
    expect(onChange).not.toHaveBeenCalled();
    act(() => view.dispatch({ changes: { from: 0, insert: 'x' } }));
    expect(onChange).toHaveBeenLastCalledWith('xa\nb');
    act(() => view.dispatch({ changes: { from: 0, to: 1 } }));
    expect(onChange).toHaveBeenLastCalledWith('a\r\nb');
  });

  it('runs a toolbar command on the selected line', async () => {
    const { text } = setup({ initialValue: 'Title' });
    await userEvent.click(screen.getByRole('button', { name: 'Heading 1' }));
    expect(text()).toBe('# Title');
    await userEvent.click(screen.getByRole('button', { name: 'Heading 5' }));
    expect(text()).toBe('##### Title');
  });

  it('gives every toolbar button a name', () => {
    setup();
    const names = within(screen.getByRole('toolbar', { name: 'Markdown formatting' }))
      .getAllByRole('button').map((button) => button.getAttribute('aria-label') ?? button.textContent);
    expect(names).not.toContain('');
    expect(new Set(names).size).toBe(names.length);
  });

  it('keeps the choice for plain text, also for other editors', async () => {
    const { unmount } = setup();
    expect(screen.getByRole('status', { name: 'Editor mode' })).toHaveTextContent('NORMAL');
    await userEvent.click(screen.getByRole('checkbox', { name: 'Vim keys' }));
    expect(screen.getByRole('status', { name: 'Editor mode' })).toHaveTextContent('PLAIN TEXT');
    unmount();
    setup();
    expect(screen.getByRole('checkbox', { name: 'Vim keys' })).not.toBeChecked();
  });

  it('links the error message to the field', () => {
    const { field } = setup({ errorId: 'error' });
    expect(field).toHaveAttribute('aria-invalid', 'true');
    expect(field).toHaveAttribute('aria-describedby', 'error');
  });
});

describe('image upload', () => {
  it('uploads once and inserts one link where the image was pasted, even if text was typed meanwhile', async () => {
    const { upload, requests } = holdUploads();
    const { view, field, text, onUploadingChange } = setup({ initialValue: 'one two' });
    act(() => view.dispatch({ selection: { anchor: 4 } }));
    fireEvent.paste(field, clipboard([image('my [1].png')]));

    expect(screen.getByText(/Uploading "my \[1\]\.png"/)).toBeInTheDocument();
    expect(onUploadingChange).toHaveBeenLastCalledWith(true);
    expect(text()).toBe('one two');
    act(() => view.dispatch({ changes: [{ from: 0, insert: 'zero ' }, { from: 7, insert: '!' }] }));
    await requests[0].finish('https://media.example.test/a.png');

    expect(text()).toBe('zero one ![my \\[1\\].png](https://media.example.test/a.png)two!');
    expect(upload).toHaveBeenCalledTimes(1);
    expect(onUploadingChange).toHaveBeenLastCalledWith(false);
    expect(screen.queryByText(/Uploading/)).toBeNull();
  });

  it('keeps the text and shows an error when the upload fails', async () => {
    const { requests } = holdUploads();
    const { field, text, onChange, onUploadingChange } = setup({ initialValue: 'one' });
    fireEvent.paste(field, clipboard([image('a.png')]));
    await requests[0].fail();

    expect(screen.getByRole('alert')).toHaveTextContent('Image upload failed: "a.png". Your text was not changed.');
    expect(text()).toBe('one');
    expect(onChange).not.toHaveBeenCalled();
    expect(onUploadingChange).toHaveBeenLastCalledWith(false);
    await userEvent.click(screen.getByRole('button', { name: 'Dismiss' }));
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('inserts several images in their order, without the ones that failed', async () => {
    const { upload, requests } = holdUploads();
    const { field, text } = setup();
    fireEvent.drop(field, { dataTransfer: { files: [image('a.png'), image('b.png'), image('c.png')], getData: () => '' } });
    await requests[0].finish('https://e.test/a');
    await requests[1].fail();
    await requests[2].finish('https://e.test/c');
    expect(text()).toBe('![a.png](https://e.test/a)\n\n![c.png](https://e.test/c)');
    expect(upload).toHaveBeenCalledTimes(3);
  });

  it('does not upload when the clipboard has text too, or no image', () => {
    const { upload } = holdUploads();
    const { field } = setup();
    fireEvent.paste(field, clipboard([image('a.png')], 'copied cells'));
    fireEvent.paste(field, clipboard([new File(['x'], 'a.pdf', { type: 'application/pdf' })]));
    expect(upload).not.toHaveBeenCalled();
  });

  it('ends the upload state when the editor is removed, and then changes nothing', async () => {
    const { requests } = holdUploads();
    const { field, unmount, onChange, onUploadingChange } = setup();
    fireEvent.paste(field, clipboard([image('a.png'), image('b.png')]));
    unmount();
    expect(onUploadingChange).toHaveBeenLastCalledWith(false);
    await requests[0].finish('https://e.test/a');
    expect(onChange).not.toHaveBeenCalled();
    expect(requests).toHaveLength(1);
  });

  it('inserts an image from the dialog where the cursor was', async () => {
    const { requests } = holdUploads();
    const { view, text, onUploadingChange } = setup({ initialValue: 'one two' });
    act(() => view.dispatch({ selection: { anchor: 3 } }));
    await userEvent.click(screen.getByRole('button', { name: 'Image' }));
    await userEvent.upload(await screen.findByLabelText('Upload local images'), image('a.png'));
    expect(onUploadingChange).toHaveBeenLastCalledWith(true);
    await requests[0].finish('https://e.test/a.png');
    await waitFor(() => expect(text()).toBe('one![a.png](https://e.test/a.png) two'));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(onUploadingChange).toHaveBeenLastCalledWith(false);
  });
});

describe('video', () => {
  it('asks for an address and inserts the embed', async () => {
    const { text } = setup();
    await userEvent.click(screen.getByRole('button', { name: 'YouTube video' }));
    const address = screen.getByRole('textbox', { name: 'YouTube URL' });
    await userEvent.type(address, 'https://e.test/{Enter}');
    expect(screen.getByRole('alert')).toHaveTextContent('not the address of a YouTube video');
    await userEvent.clear(address);
    await userEvent.type(address, 'https://youtu.be/dQw4w9WgXcQ{Enter}');
    expect(text()).toMatch(/^<iframe src="https:\/\/www\.youtube\.com\/embed\/dQw4w9WgXcQ"/);
  });
});

describe('preview', () => {
  // The public half is "gives the same article HTML as the admin preview (AC12)" in apps/ducth-dev-website.
  it('gives the same article HTML as the public page (AC12)', async () => {
    setup({ initialValue: markdownArticle });
    await userEvent.click(screen.getByRole('button', { name: 'Preview' }));
    const expected = document.createElement('div');
    expected.innerHTML = markdownArticleHtml;
    const prose = screen.getByRole('dialog', { name: 'Article preview' }).querySelector('.article-prose');
    expect(prose?.innerHTML).toBe(expected.innerHTML);
  });

  it('shows both versions of an article that is still stored as HTML', async () => {
    setup({ initialValue: '**new**', storedHtml: '<p><b>old</b></p>' });
    await userEvent.click(screen.getByRole('button', { name: 'Preview' }));
    expect(screen.getByRole('region', { name: 'Now (stored HTML)' })).toHaveTextContent('old');
    expect(screen.getByRole('region', { name: 'As Markdown (what readers will see)' })).toHaveTextContent('new');
  });
});
