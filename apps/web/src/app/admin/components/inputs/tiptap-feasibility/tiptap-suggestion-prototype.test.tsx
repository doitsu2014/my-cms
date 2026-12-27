import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

// vim-prose 0.3.1 publishes extensionless ESM imports, which Vitest's jsdom (Node) runner cannot load.
// Plain mode does not use VimMode; the real Vim integration and all six cases run in the browser test.
vi.mock('vim-prose/tiptap', () => ({
  VimMode: {},
  getVimMode: () => 'normal',
}));

import { TipTapSuggestionPrototype } from './tiptap-suggestion-prototype';

// What ProseMirror measures and jsdom does not have.
Range.prototype.getClientRects ??= () => document.createElement('div').getClientRects();
Range.prototype.getBoundingClientRect ??= () => new DOMRect();

afterEach(cleanup);

const INITIAL_TEXT = 'alpha beta';
const SUGGESTION = 'Inserted sentence.';
const REQUEST_KEYS = '{Control>}{Alt>}{Shift>}{Enter}{/Shift}{/Alt}{/Control}';
const ACCEPT_KEYS = '{Alt>}{Enter}{/Alt}';
const DISMISS_KEYS = '{Escape}';

const listKeyPrevention = (key: string) => {
  const prevented: boolean[] = [];
  const listener = (event: KeyboardEvent) => {
    if (event.key === key) prevented.push(event.defaultPrevented);
  };
  document.addEventListener('keydown', listener);
  return {
    prevented,
    stop: () => document.removeEventListener('keydown', listener),
  };
};

const setup = ({ initialText = INITIAL_TEXT, previewText = null }: { initialText?: string; previewText?: string | null } = {}) => {
  const onRequest = vi.fn();
  const onAccept = vi.fn();
  const onDismiss = vi.fn();
  const props = { mode: 'plain' as const, initialText, previewText, onRequest, onAccept, onDismiss };
  const result = render(<TipTapSuggestionPrototype {...props} />);
  const field = screen.getByRole('textbox', { name: 'Feasibility editor' });
  const modeLabel = () => screen.getByRole('status', { name: 'Editor mode' }).textContent;
  return {
    ...result,
    field,
    onRequest,
    onAccept,
    onDismiss,
    modeLabel,
    text: () => field.textContent,
    paragraphCount: () => field.querySelectorAll('p').length,
    focus: () => {
      field.focus();
    },
  };
};

describe('TipTap feasibility prototype in plain mode (jsdom; Vim cases run in the browser test)', () => {
  it('Ctrl+Alt+Shift+Enter requests a suggestion without changing the document or mode', async () => {
    const prototype = setup();
    prototype.focus();
    const prevention = listKeyPrevention('Enter');

    await userEvent.keyboard(REQUEST_KEYS);
    prevention.stop();

    expect(prototype.onRequest).toHaveBeenCalledTimes(1);
    expect(prototype.onAccept).not.toHaveBeenCalled();
    expect(prototype.onDismiss).not.toHaveBeenCalled();
    expect(prototype.text()).toBe(INITIAL_TEXT);
    expect(prototype.paragraphCount()).toBe(1);
    expect(prototype.modeLabel()).toBe('PLAIN');
    expect(prevention.prevented).toEqual([true]);
  });

  it('Alt-Enter accepts only the preview sentence, without inserting a newline', async () => {
    const prototype = setup({ previewText: SUGGESTION });
    prototype.focus();
    const prevention = listKeyPrevention('Enter');

    await userEvent.keyboard(ACCEPT_KEYS);
    prevention.stop();

    expect(prototype.onAccept).toHaveBeenCalledTimes(1);
    expect(prototype.onRequest).not.toHaveBeenCalled();
    expect(prototype.onDismiss).not.toHaveBeenCalled();
    expect(prototype.text()).toBe(`${SUGGESTION}${INITIAL_TEXT}`);
    expect(prototype.paragraphCount()).toBe(1);
    expect(prototype.modeLabel()).toBe('PLAIN');
    expect(prevention.prevented).toEqual([true]);
  });

  it('Escape dismisses the preview without changing the document', async () => {
    const prototype = setup({ previewText: SUGGESTION });
    prototype.focus();
    const prevention = listKeyPrevention('Escape');

    await userEvent.keyboard(DISMISS_KEYS);
    prevention.stop();

    expect(prototype.onDismiss).toHaveBeenCalledTimes(1);
    expect(prototype.onRequest).not.toHaveBeenCalled();
    expect(prototype.onAccept).not.toHaveBeenCalled();
    expect(prototype.text()).toBe(INITIAL_TEXT);
    expect(prototype.paragraphCount()).toBe(1);
    expect(prototype.modeLabel()).toBe('PLAIN');
    expect(prevention.prevented).toEqual([true]);
  });

  it('consumes Alt-Enter without a preview and leaves the document unchanged', async () => {
    const prototype = setup();
    prototype.focus();

    await userEvent.keyboard(ACCEPT_KEYS);

    expect(prototype.onAccept).not.toHaveBeenCalled();
    expect(prototype.text()).toBe(INITIAL_TEXT);
    expect(prototype.paragraphCount()).toBe(1);
  });
});
