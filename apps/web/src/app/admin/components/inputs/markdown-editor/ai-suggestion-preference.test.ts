import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAiSuggestionPreference } from './ai-suggestion-preference';

beforeEach(() => localStorage.clear());
afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

describe('useAiSuggestionPreference', () => {
  it('defaults off when nothing is stored', () => {
    const { result } = renderHook(() => useAiSuggestionPreference());
    expect(result.current[0]).toBe(false);
  });

  it('persists the choice under its own storage key and stays separate from Vim preference', () => {
    localStorage.setItem('markdown-editor-vim', 'on');
    const first = renderHook(() => useAiSuggestionPreference());
    expect(first.result.current[0]).toBe(false);
    act(() => first.result.current[1](true));
    expect(first.result.current[0]).toBe(true);
    expect(localStorage.getItem('markdown-editor-ai-suggestions')).toBe('on');
    expect(localStorage.getItem('markdown-editor-vim')).toBe('on');
    first.unmount();

    const second = renderHook(() => useAiSuggestionPreference());
    expect(second.result.current[0]).toBe(true);
    act(() => second.result.current[1](false));
    expect(second.result.current[0]).toBe(false);
    expect(localStorage.getItem('markdown-editor-ai-suggestions')).toBe('off');
    expect(localStorage.getItem('markdown-editor-vim')).toBe('on');
  });

  it('falls back to an in-memory choice when storage is blocked', () => {
    const warmup = renderHook(() => useAiSuggestionPreference());
    warmup.unmount();
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('blocked');
    });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('blocked');
    });
    const { result, unmount } = renderHook(() => useAiSuggestionPreference());
    expect(result.current[0]).toBe(false);
    act(() => result.current[1](true));
    expect(result.current[0]).toBe(true);
    unmount();
    const again = renderHook(() => useAiSuggestionPreference());
    expect(again.result.current[0]).toBe(true);
  });
});
