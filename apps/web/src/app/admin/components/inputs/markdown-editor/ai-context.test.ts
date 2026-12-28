import { EditorState } from '@codemirror/state';
import { describe, expect, it } from 'vitest';
import {
  AI_CONTEXT_AFTER_MAX_CHARS,
  AI_CONTEXT_BEFORE_MAX_CHARS,
  captureAiContext,
} from './ai-context';

const stateAt = (doc: string, anchor: number) =>
  EditorState.create({ doc, selection: { anchor } });

describe('captureAiContext', () => {
  it('captures the anchor, document snapshot and surrounding context preserving line breaks', () => {
    const state = stateAt('alpha\nbeta\ngamma', 6);
    const captured = captureAiContext(state);
    expect(captured.anchor).toBe(6);
    expect(captured.doc).toBe(state.doc);
    expect(captured.contextBefore).toBe('alpha\n');
    expect(captured.contextAfter).toBe('beta\ngamma');
    expect(Object.keys(captured).sort()).toEqual(['anchor', 'contextAfter', 'contextBefore', 'doc']);
  });

  it('is empty-safe at both document edges', () => {
    const doc = 'start and end';
    const atStart = captureAiContext(stateAt(doc, 0));
    expect(atStart.contextBefore).toBe('');
    expect(atStart.contextAfter).toBe(doc);
    const atEnd = captureAiContext(stateAt(doc, doc.length));
    expect(atEnd.contextBefore).toBe(doc);
    expect(atEnd.contextAfter).toBe('');
    expect(captureAiContext(stateAt('', 0))).toMatchObject({
      anchor: 0,
      contextBefore: '',
      contextAfter: '',
    });
  });

  it('caps context at 2000 characters before and 500 after', () => {
    const before = Array.from({ length: AI_CONTEXT_BEFORE_MAX_CHARS + 50 }, (_, index) => String.fromCharCode(0x61 + (index % 26))).join('');
    const after = 'z'.repeat(AI_CONTEXT_AFTER_MAX_CHARS + 20);
    const doc = `${before}${after}`;
    const captured = captureAiContext(stateAt(doc, before.length));
    expect(Array.from(captured.contextBefore)).toHaveLength(AI_CONTEXT_BEFORE_MAX_CHARS);
    expect(captured.contextBefore).toBe(before.slice(-AI_CONTEXT_BEFORE_MAX_CHARS));
    expect(Array.from(captured.contextAfter)).toHaveLength(AI_CONTEXT_AFTER_MAX_CHARS);
    expect(captured.contextAfter).toBe(after.slice(0, AI_CONTEXT_AFTER_MAX_CHARS));
  });

  it('slices on code-point boundaries for multi-unit Unicode characters', () => {
    const prefix = `${'a'.repeat(AI_CONTEXT_BEFORE_MAX_CHARS - 1)}😀`;
    const suffix = `😀${'b'.repeat(AI_CONTEXT_AFTER_MAX_CHARS)}c`;
    const doc = `${prefix}${suffix}`;
    const captured = captureAiContext(stateAt(doc, prefix.length));
    expect(Array.from(captured.contextBefore)).toHaveLength(AI_CONTEXT_BEFORE_MAX_CHARS);
    expect(captured.contextBefore.startsWith('a')).toBe(true);
    expect(captured.contextBefore.endsWith('😀')).toBe(true);
    expect(captured.contextBefore.includes('\uFFFD')).toBe(false);
    expect(Array.from(captured.contextAfter)).toHaveLength(AI_CONTEXT_AFTER_MAX_CHARS);
    expect(captured.contextAfter.startsWith('😀')).toBe(true);
    expect(captured.contextAfter.includes('\uFFFD')).toBe(false);
    expect(captured.contextAfter.endsWith('b')).toBe(true);
  });

  it('keeps a large all-emoji context within the character caps', () => {
    const before = '😀'.repeat(AI_CONTEXT_BEFORE_MAX_CHARS + 10);
    const after = '😀'.repeat(AI_CONTEXT_AFTER_MAX_CHARS + 10);
    const doc = `${before}${after}`;
    const captured = captureAiContext(stateAt(doc, before.length));
    expect(Array.from(captured.contextBefore)).toHaveLength(AI_CONTEXT_BEFORE_MAX_CHARS);
    expect(Array.from(captured.contextAfter)).toHaveLength(AI_CONTEXT_AFTER_MAX_CHARS);
    expect(captured.contextBefore).toBe('😀'.repeat(AI_CONTEXT_BEFORE_MAX_CHARS));
    expect(captured.contextAfter).toBe('😀'.repeat(AI_CONTEXT_AFTER_MAX_CHARS));
  });
});
