import { EditorView } from '@codemirror/view';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { userEvent } from 'vitest/browser';

vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: 'token' }) }));

import { MarkdownEditor } from './markdown-editor';

beforeEach(() => localStorage.clear());
afterEach(cleanup);

const setup = async (initialValue: string) => {
  render(<><MarkdownEditor id="body" label="Article" initialValue={initialValue} onChange={vi.fn()} /><button type="button">After</button></>);
  const field = screen.getByRole('textbox', { name: 'Article' });
  await userEvent.click(field);
  const view = EditorView.findFromDOM(field);
  if (!view) throw new Error('no editor');
  view.dispatch({ selection: { anchor: 0 } });
  return {
    view,
    text: () => view.state.doc.toString(),
    cursor: () => view.state.selection.main.head,
    mode: () => screen.getByRole('status', { name: 'Editor mode' }).textContent,
  };
};

describe('Vim keys', () => {
  it('changes text, cursor and mode with i, Escape, dd, u and / as Vim does', async () => {
    const { text, cursor, mode } = await setup('first\nsecond\nthird');
    expect(mode()).toBe('NORMAL');
    await userEvent.keyboard('iNew ');
    expect(mode()).toBe('INSERT');
    expect(text()).toBe('New first\nsecond\nthird');
    await userEvent.keyboard('{Escape}');
    expect(mode()).toBe('NORMAL');
    expect(cursor()).toBe(3);
    await userEvent.keyboard('dd');
    expect(text()).toBe('second\nthird');
    await userEvent.keyboard('u');
    expect(text()).toBe('New first\nsecond\nthird');
    await userEvent.keyboard('/third{Enter}');
    expect(cursor()).toBe(text().indexOf('third'));
    await userEvent.keyboard('V');
    expect(mode()).toBe('VISUAL LINE');
  });

  it('keeps text, cursor and undo when switched to plain text and back', async () => {
    const { view, text, cursor, mode } = await setup('first\nsecond');
    await userEvent.keyboard('ddi');
    expect(text()).toBe('second');
    view.dispatch({ selection: { anchor: 3 } });
    const vimKeys = screen.getByRole('checkbox', { name: 'Vim keys' });
    await userEvent.click(vimKeys);
    expect([text(), cursor(), mode()]).toEqual(['second', 3, 'PLAIN TEXT']);
    await userEvent.click(screen.getByRole('textbox', { name: 'Article' }), { position: { x: 200, y: 25 } });
    await userEvent.keyboard('dd');
    expect(text()).toBe('seconddd');
    await userEvent.click(vimKeys);
    expect([text(), mode()]).toEqual(['seconddd', 'NORMAL']);
    screen.getByRole('textbox', { name: 'Article' }).focus();
    await userEvent.keyboard('uu');
    expect(text()).toBe('first\nsecond');
  });

  it('keeps Escape away from fullscreen and from the page', async () => {
    const onPageKey = vi.fn();
    document.addEventListener('keydown', onPageKey);
    const { mode } = await setup('a');
    const fullscreen = screen.getByRole('button', { name: 'Fullscreen' });
    await userEvent.click(fullscreen);
    screen.getByRole('textbox', { name: 'Article' }).focus();
    await userEvent.keyboard('i{Escape}{Escape}');
    document.removeEventListener('keydown', onPageKey);
    expect(mode()).toBe('NORMAL');
    expect(fullscreen).toHaveAttribute('aria-pressed', 'true');
    expect(onPageKey.mock.calls.filter(([event]) => event.key === 'Escape')).toEqual([]);
    fullscreen.focus();
    await userEvent.keyboard('{Escape}');
    expect(fullscreen).toHaveAttribute('aria-pressed', 'false');
  });
});

it.each(['Vim', 'plain text'])('lets Tab leave the editor in %s mode', async (mode) => {
  const { text } = await setup('a');
  if (mode === 'plain text') await userEvent.click(screen.getByRole('checkbox', { name: 'Vim keys' }));
  const field = screen.getByRole('textbox', { name: 'Article' });
  field.focus();
  await userEvent.keyboard('{Tab}');
  expect(screen.getByRole('checkbox', { name: 'Vim keys' })).toHaveFocus();
  expect(text()).toBe('a');
});

it('draws the valid diagram in the preview, and shows the source of the invalid one (AC17)', async () => {
  await setup('```mermaid\nflowchart LR\n  A --> B\n```\n\n```mermaid\nflowchart LR\n  A --> --> B[\n```');
  await userEvent.click(screen.getByRole('button', { name: 'Preview' }));
  const image = await screen.findByRole<HTMLImageElement>('img', { name: /Mermaid diagram/ }, { timeout: 20_000 });
  await waitFor(() => expect(image.naturalWidth).toBeGreaterThan(50));
  await screen.findByText('Diagram could not be rendered. Source remains available.', undefined, { timeout: 20_000 });
  expect(screen.getAllByRole('img', { name: /Mermaid diagram/ })).toHaveLength(1);
  expect(screen.getByRole('dialog').querySelector('details[open] code')?.textContent).toContain('A --> --> B[');
}, 30_000);
