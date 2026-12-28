import { isolateHistory } from '@codemirror/commands';
import { EditorState, type Transaction } from '@codemirror/state';
import { EditorView, type ViewUpdate } from '@codemirror/view';
import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AiApiError, type AiSuggestionRequest } from '@/domains/ai';

vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: 'token-1' }) }));
vi.mock('@/infrastructure/ai/ai-client', () => ({ requestAiSuggestion: vi.fn() }));

import { requestAiSuggestion } from '@/infrastructure/ai/ai-client';
import { PAUSE_DEBOUNCE_MS, useAiSuggestion } from './use-ai-suggestion';

Range.prototype.getClientRects ??= () => document.createElement('div').getClientRects();
Range.prototype.getBoundingClientRect ??= () => new DOMRect();

const requestMock = vi.mocked(requestAiSuggestion);

type Deferred<T> = {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
};

const deferred = <T,>(): Deferred<T> => {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
};

interface SetupOptions {
  doc?: string;
  anchor?: number;
  aiTarget?: 'article_body' | 'translation_body' | undefined;
}

const cleanups: Array<() => void> = [];

const setup = (options: SetupOptions = {}) => {
  const doc = options.doc ?? 'Hello world';
  const anchor = options.anchor ?? 5;
  const aiTarget = 'aiTarget' in options ? options.aiTarget : 'article_body';
  const holder: { current: EditorView | null } = { current: null };
  const transactions: Transaction[] = [];
  const updateHandler: { current: ((update: ViewUpdate) => void) | null } = { current: null };
  const parent = document.createElement('div');
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc,
      selection: { anchor },
      extensions: [
        EditorView.updateListener.of((update: ViewUpdate) => {
          transactions.push(...update.transactions);
          updateHandler.current?.(update);
        }),
      ],
    }),
  });
  document.body.appendChild(view.dom);
  holder.current = view;
  const hook = renderHook(() => useAiSuggestion({ aiTarget, getView: () => holder.current }));
  updateHandler.current = (update) => hook.result.current.handleEditorUpdate(update);
  const cleanup = () => {
    hook.unmount();
    view.destroy();
    view.dom.remove();
  };
  cleanups.push(cleanup);
  return { hook, view, transactions };
};

const enable = (hook: ReturnType<typeof setup>['hook']) => {
  act(() => hook.result.current.setSuggestionEnabled(true));
  act(() => hook.result.current.setConsent(true));
};

const typeInput = (view: EditorView, text = 'X') => {
  act(() => {
    const head = view.state.selection.main.head;
    view.dispatch({ changes: { from: head, insert: text }, userEvent: 'input.type' });
  });
};

const advance = async (ms: number) => {
  await act(async () => {
    vi.advanceTimersByTime(ms);
    await Promise.resolve();
    await Promise.resolve();
  });
};

const flush = async () => {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
};

const requestKey = {
  key: 'Enter',
  code: 'Enter',
  ctrlKey: true,
  altKey: true,
  shiftKey: true,
  metaKey: false,
};
const acceptKey = { key: 'Enter', code: 'Enter', altKey: true, ctrlKey: false, shiftKey: false, metaKey: false };
const escapeKey = { key: 'Escape', code: 'Escape', altKey: false, ctrlKey: false, shiftKey: false, metaKey: false };

beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  requestMock.mockReset();
});

afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('useAiSuggestion', () => {
  it('is inactive without aiTarget', async () => {
    const { hook, view } = setup({ aiTarget: undefined });
    enable(hook);
    let action: unknown;
    act(() => {
      action = hook.result.current.handleKeyDown(requestKey);
    });
    expect(action).toBeNull();
    typeInput(view);
    await advance(PAUSE_DEBOUNCE_MS + 100);
    expect(requestMock).not.toHaveBeenCalled();
    expect(hook.result.current.phase).toBe('off');
  });

  it('makes no request with the switch off or consent unchecked', async () => {
    const { hook, view } = setup();
    typeInput(view);
    await advance(PAUSE_DEBOUNCE_MS + 100);
    expect(requestMock).not.toHaveBeenCalled();

    act(() => hook.result.current.setSuggestionEnabled(true));
    let action: unknown;
    act(() => {
      action = hook.result.current.handleKeyDown(requestKey);
    });
    expect(action).toBe('request');
    expect(hook.result.current.phase).toBe('off');
    typeInput(view);
    await advance(PAUSE_DEBOUNCE_MS + 100);
    expect(requestMock).not.toHaveBeenCalled();
  });

  it('schedules a pause request only for user input and exposes the state transitions', async () => {
    const pending = deferred<{ suggestion: string }>();
    requestMock.mockReturnValue(pending.promise);
    const { hook, view } = setup({ doc: 'Hello world', anchor: 5 });
    enable(hook);
    expect(hook.result.current.phase).toBe('ready');

    typeInput(view, '!');
    expect(hook.result.current.phase).toBe('debouncing');
    await advance(PAUSE_DEBOUNCE_MS - 1);
    expect(requestMock).not.toHaveBeenCalled();
    await advance(1);
    expect(requestMock).toHaveBeenCalledTimes(1);
    const [token, request] = requestMock.mock.calls[0];
    expect(token).toBe('token-1');
    expect(request).toEqual({
      field: 'article_body',
      contextBefore: 'Hello',
      contextAfter: '! world',
      draftConsent: true,
    } satisfies AiSuggestionRequest);
    expect(hook.result.current.phase).toBe('loading');

    await act(async () => {
      pending.resolve({ suggestion: 'A continuation.' });
      await Promise.resolve();
    });
    expect(hook.result.current.phase).toBe('preview');
    expect(hook.result.current.preview).toMatchObject({
      anchor: 5,
      sentence: 'A continuation.',
    });
    expect(hook.result.current.preview?.doc).toBe(view.state.doc);
  });

  it('does not schedule pauses for programmatic or accepted-sentence changes', async () => {
    const { hook, view } = setup();
    enable(hook);
    act(() => {
      view.dispatch({ changes: { from: 0, insert: 'programmatic ' } });
    });
    await advance(PAUSE_DEBOUNCE_MS + 100);
    expect(requestMock).not.toHaveBeenCalled();

    act(() => {
      view.dispatch({
        changes: { from: 0, insert: 'accepted ' },
        userEvent: 'input.aiAccept',
      });
    });
    await advance(PAUSE_DEBOUNCE_MS + 100);
    expect(requestMock).not.toHaveBeenCalled();
  });

  it('fires shortcut requests immediately, cancels a pending pause and aborts older requests', async () => {
    const first = deferred<{ suggestion: string }>();
    const second = deferred<{ suggestion: string }>();
    requestMock
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);
    const { hook, view } = setup();
    enable(hook);
    typeInput(view);
    expect(hook.result.current.phase).toBe('debouncing');

    let action: unknown;
    act(() => {
      action = hook.result.current.handleKeyDown(requestKey);
    });
    expect(action).toBe('request');
    expect(requestMock).toHaveBeenCalledTimes(1);
    const firstSignal = requestMock.mock.calls[0][2];
    expect(firstSignal?.aborted).toBe(false);

    act(() => {
      hook.result.current.handleKeyDown(requestKey);
    });
    expect(requestMock).toHaveBeenCalledTimes(2);
    expect(firstSignal?.aborted).toBe(true);

    await act(async () => {
      first.resolve({ suggestion: 'Stale sentence.' });
      await Promise.resolve();
    });
    expect(hook.result.current.preview).toBeNull();
    expect(hook.result.current.phase).toBe('loading');

    await act(async () => {
      second.resolve({ suggestion: 'Fresh sentence.' });
      await Promise.resolve();
    });
    expect(hook.result.current.preview?.sentence).toBe('Fresh sentence.');

    await advance(PAUSE_DEBOUNCE_MS + 100);
    expect(requestMock).toHaveBeenCalledTimes(2);
  });

  it('accepts at the captured anchor with the aiAccept annotation and does not request again', async () => {
    requestMock.mockResolvedValue({ suggestion: 'world.' });
    const { hook, view, transactions } = setup({ doc: 'Hello ', anchor: 6 });
    enable(hook);
    act(() => {
      hook.result.current.handleKeyDown(requestKey);
    });
    await flush();
    expect(hook.result.current.preview?.sentence).toBe('world.');

    let action: unknown;
    act(() => {
      action = hook.result.current.handleKeyDown(acceptKey);
    });
    expect(action).toBe('accept');
    expect(view.state.doc.toString()).toBe('Hello world.');
    expect(view.state.selection.main.head).toBe(12);
    expect(view.state.selection.main.empty).toBe(true);
    expect(hook.result.current.preview).toBeNull();
    expect(hook.result.current.phase).toBe('ready');
    const acceptTransaction = transactions.find((tx) => tx.isUserEvent('input.aiAccept'));
    expect(acceptTransaction).toBeDefined();
    expect(acceptTransaction?.annotation(isolateHistory)).toBe('full');
    expect(view.state.doc.toString()).not.toContain('\n');

    await advance(PAUSE_DEBOUNCE_MS + 100);
    expect(requestMock).toHaveBeenCalledTimes(1);
  });

  it('consumes Alt-Enter without a preview and leaves Escape alone without a preview', async () => {
    const { hook, view } = setup();
    enable(hook);
    let acceptAction: unknown;
    let escapeAction: unknown;
    act(() => {
      acceptAction = hook.result.current.handleKeyDown(acceptKey);
      escapeAction = hook.result.current.handleKeyDown(escapeKey);
    });
    expect(acceptAction).toBe('accept');
    expect(escapeAction).toBeNull();
    expect(view.state.doc.toString()).toBe('Hello world');
  });

  it('dismisses only when a preview is visible without changing the document', async () => {
    requestMock.mockResolvedValue({ suggestion: 'Suggested sentence.' });
    const { hook, view } = setup();
    enable(hook);
    act(() => {
      hook.result.current.handleKeyDown(requestKey);
    });
    await flush();
    expect(hook.result.current.preview).not.toBeNull();
    let action: unknown;
    act(() => {
      action = hook.result.current.handleKeyDown(escapeKey);
    });
    expect(action).toBe('dismiss');
    expect(hook.result.current.preview).toBeNull();
    expect(view.state.doc.toString()).toBe('Hello world');
  });

  it('cancels in-flight requests and clears previews on document, selection, mode, consent and switch changes', async () => {
    const cases: Array<{
      name: string;
      cancel: (ctx: ReturnType<typeof setup>) => void;
      expectPhase: string;
    }> = [
      {
        name: 'document change',
        cancel: ({ view }) => {
          act(() => view.dispatch({ changes: { from: 0, insert: 'x' } }));
        },
        expectPhase: 'ready',
      },
      {
        name: 'selection move',
        cancel: ({ view }) => {
          act(() => view.dispatch({ selection: { anchor: 0 } }));
        },
        expectPhase: 'ready',
      },
      {
        name: 'mode change',
        cancel: ({ hook }) => {
          act(() => hook.result.current.handleModeChange());
        },
        expectPhase: 'ready',
      },
      {
        name: 'consent off',
        cancel: ({ hook }) => {
          act(() => hook.result.current.setConsent(false));
        },
        expectPhase: 'off',
      },
      {
        name: 'switch off',
        cancel: ({ hook }) => {
          act(() => hook.result.current.setSuggestionEnabled(false));
        },
        expectPhase: 'off',
      },
    ];
    for (const testCase of cases) {
      const { hook, view } = setup();
      enable(hook);
      const pending = deferred<{ suggestion: string }>();
      requestMock.mockReset().mockReturnValueOnce(pending.promise);
      act(() => {
        hook.result.current.handleKeyDown(requestKey);
      });
      const signal = requestMock.mock.calls[0][2];
      expect(signal?.aborted).toBe(false);
      testCase.cancel({ hook, view, transactions: [] });
      expect(signal?.aborted).toBe(true);
      expect(hook.result.current.preview).toBeNull();
      expect(hook.result.current.phase).toBe(testCase.expectPhase);
      await act(async () => {
        pending.resolve({ suggestion: 'Late sentence.' });
        await Promise.resolve();
      });
      expect(hook.result.current.preview).toBeNull();
    }
  });

  it('clears a visible preview on document or selection change and on mode change', async () => {
    for (const cancel of [
      (ctx: ReturnType<typeof setup>) => {
        act(() => ctx.view.dispatch({ selection: { anchor: 0 } }));
      },
      (ctx: ReturnType<typeof setup>) => {
        act(() => ctx.hook.result.current.handleModeChange());
      },
      (ctx: ReturnType<typeof setup>) => {
        act(() => {
          ctx.view.dispatch({ changes: { from: 0, insert: 'z' }, userEvent: 'input.type' });
        });
      },
      (ctx: ReturnType<typeof setup>) => {
        act(() => ctx.hook.result.current.dismiss());
      },
    ]) {
      requestMock.mockReset().mockResolvedValue({ suggestion: 'Preview sentence.' });
      const ctx = setup();
      enable(ctx.hook);
      act(() => {
        ctx.hook.result.current.handleKeyDown(requestKey);
      });
      await flush();
      expect(ctx.hook.result.current.preview?.sentence).toBe('Preview sentence.');
      cancel(ctx);
      expect(ctx.hook.result.current.preview).toBeNull();
    }
  });

  it('aborts in-flight requests on unmount', () => {
    const pending = deferred<{ suggestion: string }>();
    requestMock.mockReturnValue(pending.promise);
    const { hook } = setup();
    enable(hook);
    act(() => {
      hook.result.current.handleKeyDown(requestKey);
    });
    const signal = requestMock.mock.calls[0][2];
    expect(signal?.aborted).toBe(false);
    hook.unmount();
    expect(signal?.aborted).toBe(true);
  });

  it('shows rate-limit and provider errors without auto-retry or auto-insert', async () => {
    requestMock.mockRejectedValue(
      new AiApiError(
        429,
        'AI_RATE_LIMITED',
        'Too many AI suggestion requests. Try again in 42 seconds.',
        42,
      ),
    );
    const { hook, view } = setup();
    enable(hook);
    act(() => {
      hook.result.current.handleKeyDown(requestKey);
    });
    await flush();
    expect(hook.result.current.phase).toBe('rateLimited');
    expect(hook.result.current.rateLimit).toEqual({
      message: 'Too many AI suggestion requests. Try again in 42 seconds.',
      retryAfterSeconds: 42,
    });
    expect(hook.result.current.preview).toBeNull();
    expect(view.state.doc.toString()).toBe('Hello world');
    await advance(5000);
    expect(requestMock).toHaveBeenCalledTimes(1);

    requestMock.mockReset().mockRejectedValue(
      new AiApiError(502, 'AI_PROVIDER_ERROR', 'The AI provider request failed. Try again later.'),
    );
    act(() => hook.result.current.setConsent(false));
    act(() => hook.result.current.setConsent(true));
    act(() => {
      hook.result.current.handleKeyDown(requestKey);
    });
    await flush();
    expect(hook.result.current.phase).toBe('error');
    expect(hook.result.current.errorMessage).toBe('The AI provider request failed. Try again later.');
    expect(view.state.doc.toString()).toBe('Hello world');
  });
});
