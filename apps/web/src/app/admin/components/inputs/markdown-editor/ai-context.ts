import type { EditorState, Text } from '@codemirror/state';

/** Minimal body context captured around the cursor for one AI suggestion request. */

export const AI_CONTEXT_BEFORE_MAX_CHARS = 2000;
export const AI_CONTEXT_AFTER_MAX_CHARS = 500;

export interface CapturedAiContext {
  anchor: number;
  doc: Text;
  contextBefore: string;
  contextAfter: string;
}

const isHighSurrogate = (code: number): boolean => code >= 0xd800 && code <= 0xdbff;
const isLowSurrogate = (code: number): boolean => code >= 0xdc00 && code <= 0xdfff;

function takeLastCodePoints(text: string, maxChars: number): string {
  let start = text.length;
  let count = 0;
  while (start > 0 && count < maxChars) {
    let index = start - 1;
    if (
      isLowSurrogate(text.charCodeAt(index)) &&
      index > 0 &&
      isHighSurrogate(text.charCodeAt(index - 1))
    ) {
      index -= 1;
    }
    start = index;
    count += 1;
  }
  return text.slice(start);
}

function takeFirstCodePoints(text: string, maxChars: number): string {
  let count = 0;
  let end = 0;
  for (const char of text) {
    if (count >= maxChars) break;
    end += char.length;
    count += 1;
  }
  return text.slice(0, end);
}

/**
 * Reads the CodeMirror state and returns the insertion anchor, document snapshot and only the
 * body context around the cursor (at most 2,000 characters before and 500 after), preserving line
 * breaks and slicing on code-point boundaries. No title, summary, ids or credentials are included.
 */
export function captureAiContext(state: EditorState): CapturedAiContext {
  const doc = state.doc;
  const fullText = doc.toString();
  const rawAnchor = state.selection.main.head;
  const anchor = Math.min(Math.max(rawAnchor, 0), fullText.length);

  // If a position somehow sits inside a surrogate pair, keep both slices on code-point boundaries.
  let splitsSurrogatePair = false;
  if (anchor > 0 && anchor < fullText.length) {
    splitsSurrogatePair =
      isHighSurrogate(fullText.charCodeAt(anchor - 1)) &&
      isLowSurrogate(fullText.charCodeAt(anchor));
  }
  const beforeEnd = splitsSurrogatePair ? anchor - 1 : anchor;
  const afterStart = splitsSurrogatePair ? anchor + 1 : anchor;

  return {
    anchor,
    doc,
    contextBefore: takeLastCodePoints(fullText.slice(0, beforeEnd), AI_CONTEXT_BEFORE_MAX_CHARS),
    contextAfter: takeFirstCodePoints(fullText.slice(afterStart), AI_CONTEXT_AFTER_MAX_CHARS),
  };
}
