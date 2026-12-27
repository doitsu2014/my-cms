import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { TipTapSuggestionPrototype, type FeasibilityEditorMode } from './tiptap-suggestion-prototype';

afterEach(cleanup);

const INITIAL_TEXT = 'alpha beta';
const SUGGESTION = 'Inserted sentence.';
const REQUEST_KEYS = '{Control>}{Alt>}{Shift>}{Enter}{/Shift}{/Alt}{/Control}';
const ACCEPT_KEYS = '{Alt>}{Enter}{/Alt}';
const DISMISS_KEYS = '{Escape}';

interface SetupOptions {
  mode: FeasibilityEditorMode;
  initialText?: string;
  previewText?: string | null;
}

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

const press = async (keys: string) => {
  await act(async () => {
    await userEvent.keyboard(keys);
  });
};

const setup = ({ mode, initialText = INITIAL_TEXT, previewText = null }: SetupOptions) => {
  const onRequest = vi.fn();
  const onAccept = vi.fn();
  const onDismiss = vi.fn();
  const props = { mode, initialText, previewText, onRequest, onAccept, onDismiss };
  const result = render(<TipTapSuggestionPrototype {...props} />);
  const field = screen.getByRole('textbox', { name: 'Feasibility editor' });
  const modeLabel = () => screen.getByRole('status', { name: 'Editor mode' }).textContent;
  const setPreview = (next: string | null) => {
    result.rerender(<TipTapSuggestionPrototype {...props} previewText={next} />);
  };
  return {
    ...result,
    field,
    onRequest,
    onAccept,
    onDismiss,
    modeLabel,
    setPreview,
    text: () => field.textContent,
    paragraphCount: () => field.querySelectorAll('p').length,
    focus: () => {
      field.focus();
    },
  };
};

describe('TipTap feasibility prototype in plain mode', () => {
  it('Ctrl+Alt+Shift+Enter requests a suggestion without changing the document or mode', async () => {
    const prototype = setup({ mode: 'plain' });
    prototype.focus();
    const prevention = listKeyPrevention('Enter');

    await press(REQUEST_KEYS);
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
    const prototype = setup({ mode: 'plain', previewText: SUGGESTION });
    prototype.focus();
    const prevention = listKeyPrevention('Enter');

    await press(ACCEPT_KEYS);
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
    const prototype = setup({ mode: 'plain', previewText: SUGGESTION });
    prototype.focus();
    const prevention = listKeyPrevention('Escape');

    await press(DISMISS_KEYS);
    prevention.stop();

    expect(prototype.onDismiss).toHaveBeenCalledTimes(1);
    expect(prototype.onRequest).not.toHaveBeenCalled();
    expect(prototype.onAccept).not.toHaveBeenCalled();
    expect(prototype.text()).toBe(INITIAL_TEXT);
    expect(prototype.paragraphCount()).toBe(1);
    expect(prototype.modeLabel()).toBe('PLAIN');
    expect(prevention.prevented).toEqual([true]);
  });
});

describe('TipTap feasibility prototype in Vim mode', () => {
  it('Ctrl+Alt+Shift+Enter requests a suggestion without running a Vim command or changing text', async () => {
    const prototype = setup({ mode: 'vim' });
    prototype.focus();
    expect(prototype.modeLabel()).toBe('VIM NORMAL');
    const prevention = listKeyPrevention('Enter');

    await press(REQUEST_KEYS);
    prevention.stop();

    expect(prototype.onRequest).toHaveBeenCalledTimes(1);
    expect(prototype.onAccept).not.toHaveBeenCalled();
    expect(prototype.onDismiss).not.toHaveBeenCalled();
    expect(prototype.text()).toBe(INITIAL_TEXT);
    expect(prototype.paragraphCount()).toBe(1);
    expect(prototype.modeLabel()).toBe('VIM NORMAL');
    expect(prevention.prevented).toEqual([true]);
  });

  it('Alt-Enter accepts only the preview sentence in insert mode, without a newline or mode change', async () => {
    const prototype = setup({ mode: 'vim', previewText: SUGGESTION });
    prototype.focus();

    await press('i');
    expect(prototype.modeLabel()).toBe('VIM INSERT');
    const prevention = listKeyPrevention('Enter');

    await press(ACCEPT_KEYS);
    prevention.stop();

    expect(prototype.onAccept).toHaveBeenCalledTimes(1);
    expect(prototype.onRequest).not.toHaveBeenCalled();
    expect(prototype.onDismiss).not.toHaveBeenCalled();
    expect(prototype.text()).toBe(`${SUGGESTION}${INITIAL_TEXT}`);
    expect(prototype.paragraphCount()).toBe(1);
    expect(prototype.modeLabel()).toBe('VIM INSERT');
    expect(prevention.prevented).toEqual([true]);
  });

  it('Escape dismisses the preview without leaving Vim insert mode, and Escape works again once dismissed', async () => {
    const prototype = setup({ mode: 'vim', previewText: SUGGESTION });
    prototype.focus();

    await press('i');
    expect(prototype.modeLabel()).toBe('VIM INSERT');
    const prevention = listKeyPrevention('Escape');

    await press(DISMISS_KEYS);
    prevention.stop();

    expect(prototype.onDismiss).toHaveBeenCalledTimes(1);
    expect(prototype.onRequest).not.toHaveBeenCalled();
    expect(prototype.onAccept).not.toHaveBeenCalled();
    expect(prototype.text()).toBe(INITIAL_TEXT);
    expect(prototype.paragraphCount()).toBe(1);
    expect(prototype.modeLabel()).toBe('VIM INSERT');
    expect(prevention.prevented).toEqual([true]);

    prototype.setPreview(null);
    await press(DISMISS_KEYS);

    expect(prototype.modeLabel()).toBe('VIM NORMAL');
    expect(prototype.onDismiss).toHaveBeenCalledTimes(1);
    expect(prototype.text()).toBe(INITIAL_TEXT);
  });

  it('Ctrl+Alt+Shift+Enter requests a suggestion in insert mode without inserting a newline or leaving insert mode', async () => {
    const prototype = setup({ mode: 'vim' });
    prototype.focus();

    await press('i');
    expect(prototype.modeLabel()).toBe('VIM INSERT');
    const prevention = listKeyPrevention('Enter');

    await press(REQUEST_KEYS);
    prevention.stop();

    expect(prototype.onRequest).toHaveBeenCalledTimes(1);
    expect(prototype.onAccept).not.toHaveBeenCalled();
    expect(prototype.onDismiss).not.toHaveBeenCalled();
    expect(prototype.text()).toBe(INITIAL_TEXT);
    expect(prototype.paragraphCount()).toBe(1);
    expect(prototype.modeLabel()).toBe('VIM INSERT');
    expect(prevention.prevented).toEqual([true]);
  });

  it('Alt-Enter accepts only the preview sentence in normal mode, without running a Vim command or changing mode', async () => {
    const prototype = setup({ mode: 'vim', previewText: SUGGESTION });
    prototype.focus();
    expect(prototype.modeLabel()).toBe('VIM NORMAL');
    const prevention = listKeyPrevention('Enter');

    await press(ACCEPT_KEYS);
    prevention.stop();

    expect(prototype.onAccept).toHaveBeenCalledTimes(1);
    expect(prototype.onRequest).not.toHaveBeenCalled();
    expect(prototype.onDismiss).not.toHaveBeenCalled();
    expect(prototype.text()).toBe(`${SUGGESTION}${INITIAL_TEXT}`);
    expect(prototype.paragraphCount()).toBe(1);
    expect(prototype.modeLabel()).toBe('VIM NORMAL');
    expect(prevention.prevented).toEqual([true]);
  });

  it('Vim keys reach the editor: x deletes a character and i enters insert mode', async () => {
    const prototype = setup({ mode: 'vim' });
    prototype.focus();

    await press('x');
    expect(prototype.text()).toBe('lpha beta');

    await press('i');
    expect(prototype.modeLabel()).toBe('VIM INSERT');
  });
});

const screenshotPath = (): string => {
  const value: unknown = Reflect.get(import.meta.env, 'VITE_TIPTAP_SCREENSHOT_PATH');
  return typeof value === 'string' ? value : '';
};

it('renders the synthetic prototype screen for evidence', async () => {
  render(
    <TipTapSuggestionPrototype
      mode="vim"
      initialText="Synthetic draft sentence for layout only."
      previewText="Synthetic suggestion preview sentence."
      onRequest={vi.fn()}
      onAccept={vi.fn()}
      onDismiss={vi.fn()}
    />,
  );
  expect(screen.getByRole('status', { name: 'Editor mode' })).toHaveTextContent('VIM NORMAL');
  expect(screen.getByRole('region', { name: 'Suggestion preview' })).toHaveTextContent('Synthetic suggestion preview sentence.');

  const path = screenshotPath();
  if (path.length > 0) {
    await page.screenshot({ path });
  }
});
