import { EditorView } from '@codemirror/view';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { userEvent } from 'vitest/browser';

const api = vi.hoisted(() => ({
  suggestionCalls: 0,
  response: () => new Response(JSON.stringify({ suggestion: 'Suggested sentence.' })),
}));

vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: 'token' }) }));
vi.mock('@/config/api.config', () => ({
  getApiUrl: (path: string) => path,
  getMediaUploadApiUrl: () => '/media',
  createAuthHeaders: () => ({}),
  authenticatedFetch: async (url: string) => {
    if (String(url).includes('/ai/suggestions')) {
      api.suggestionCalls += 1;
      return api.response();
    }
    return new Response(JSON.stringify({ data: [] }));
  },
}));

import { MarkdownEditor } from './markdown-editor';

type VimMode = 'plain' | 'normal' | 'insert';

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem('markdown-editor-vim', 'on');
  api.suggestionCalls = 0;
  api.response = () => new Response(JSON.stringify({ suggestion: 'Suggested sentence.' }));
});
afterEach(cleanup);

const modeText = (vimMode: VimMode) =>
  vimMode === 'plain' ? 'PLAIN TEXT' : vimMode === 'insert' ? 'INSERT' : 'NORMAL';

const setup = async (vimMode: VimMode = 'normal') => {
  render(
    <MarkdownEditor
      id="body"
      label="Article"
      initialValue="Intro: "
      onChange={vi.fn()}
      aiTarget="article_body"
    />,
  );
  const field = screen.getByRole('textbox', { name: 'Article' });
  await userEvent.click(field);
  const view = EditorView.findFromDOM(field);
  if (!view) throw new Error('no editor');
  if (vimMode === 'plain') await userEvent.click(screen.getByRole('checkbox', { name: 'Vim keys' }));
  view.dispatch({ selection: { anchor: view.state.doc.length } });
  const text = () => view.state.doc.toString();
  const mode = () => screen.getByRole('status', { name: 'Editor mode' }).textContent;
  const enable = async () => {
    await userEvent.click(screen.getByRole('switch', { name: 'AI suggestions' }));
    await userEvent.click(
      screen.getByRole('checkbox', { name: 'Allow sending this draft body to the AI provider' }),
    );
    field.focus();
  };
  if (vimMode === 'insert') {
    await enable();
    field.focus();
    await userEvent.keyboard('i');
  }
  return {
    field,
    view,
    text,
    mode,
    enable,
    pressRequest: () => userEvent.keyboard('{Control>}{Alt>}{Shift>}{Enter}{/Shift}{/Alt}{/Control}'),
    pressAccept: () => userEvent.keyboard('{Alt>}{Enter}{/Alt}'),
  };
};

describe('AI suggestions in the production MarkdownEditor', () => {
  it.each(['plain', 'normal', 'insert'] as const)(
    'requests a suggestion with Ctrl+Alt+Shift+Enter in %s mode without changing text or mode',
    async (vimMode) => {
      const ctx = await setup(vimMode);
      if (vimMode !== 'insert') await ctx.enable();
      expect(ctx.mode()).toBe(modeText(vimMode));
      await ctx.pressRequest();
      const preview = await screen.findByRole('region', { name: 'AI suggestion preview' });
      expect(preview).toHaveTextContent('Suggested sentence.');
      expect(ctx.text()).toBe('Intro: ');
      expect(ctx.mode()).toBe(modeText(vimMode));
      expect(api.suggestionCalls).toBe(1);
    },
  );

  it.each(['plain', 'normal', 'insert'] as const)(
    'accepts with Alt+Enter in %s mode and inserts only the sentence at the captured anchor',
    async (vimMode) => {
      const ctx = await setup(vimMode);
      if (vimMode !== 'insert') await ctx.enable();
      await ctx.pressRequest();
      await screen.findByRole('region', { name: 'AI suggestion preview' });
      await ctx.pressAccept();
      await waitFor(() => expect(ctx.text()).toBe('Intro: Suggested sentence.'));
      expect(ctx.text()).not.toContain('\n');
      expect(ctx.mode()).toBe(modeText(vimMode));
      expect(
        screen.queryByRole('region', { name: 'AI suggestion preview' }),
      ).not.toBeInTheDocument();
    },
  );

  it.each(['plain', 'insert'] as const)(
    'dismisses with Escape only when a preview is visible in %s mode',
    async (vimMode) => {
      const ctx = await setup(vimMode);
      if (vimMode !== 'insert') await ctx.enable();
      const modeBefore = ctx.mode();
      await ctx.pressRequest();
      await screen.findByRole('region', { name: 'AI suggestion preview' });
      await userEvent.keyboard('{Escape}');
      await waitFor(() =>
        expect(
          screen.queryByRole('region', { name: 'AI suggestion preview' }),
        ).not.toBeInTheDocument(),
      );
      expect(ctx.text()).toBe('Intro: ');
      expect(ctx.mode()).toBe(modeBefore);
      if (vimMode === 'insert') {
        // Without a preview, the next Escape leaves insert mode as Vim normally does.
        await userEvent.keyboard('{Escape}');
        await waitFor(() => expect(ctx.mode()).toBe('NORMAL'));
        expect(ctx.text()).toBe('Intro: ');
      }
    },
  );

  it.each(['plain', 'normal', 'insert'] as const)(
    'never requests on Alt+Enter and consumes it without changing text or mode in %s mode',
    async (vimMode) => {
      const ctx = await setup(vimMode);
      if (vimMode !== 'insert') await ctx.enable();
      const modeBefore = ctx.mode();
      await ctx.pressAccept();
      expect(api.suggestionCalls).toBe(0);
      expect(ctx.text()).toBe('Intro: ');
      expect(ctx.mode()).toBe(modeBefore);
      expect(
        screen.queryByRole('region', { name: 'AI suggestion preview' }),
      ).not.toBeInTheDocument();
    },
  );

  it('makes no request while the switch is off or consent is unchecked', async () => {
    const ctx = await setup('normal');
    await ctx.pressRequest();
    expect(api.suggestionCalls).toBe(0);
    await userEvent.click(screen.getByRole('switch', { name: 'AI suggestions' }));
    ctx.field.focus();
    await ctx.pressRequest();
    expect(api.suggestionCalls).toBe(0);
    expect(
      screen.queryByRole('region', { name: 'AI suggestion preview' }),
    ).not.toBeInTheDocument();
  });

  it('shows a rate-limit alert without an automatic retry', async () => {
    api.response = () =>
      new Response(
        JSON.stringify({
          errorCode: 'AI_RATE_LIMITED',
          message: 'Too many AI suggestion requests. Try again in 37 seconds.',
          retryAfterSeconds: 37,
        }),
        { status: 429 },
      );
    const ctx = await setup('normal');
    await ctx.enable();
    await ctx.pressRequest();
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Too many AI suggestion requests. Try again in 37 seconds.');
    expect(alert).toHaveTextContent('Retry after 37 seconds.');
    expect(api.suggestionCalls).toBe(1);
    await new Promise((resolve) => setTimeout(resolve, 1400));
    expect(api.suggestionCalls).toBe(1);
    expect(ctx.text()).toBe('Intro: ');
  });
});
