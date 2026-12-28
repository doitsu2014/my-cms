import { describe, expect, it } from 'vitest';
import { classifySuggestionKey, type KeyEventLike } from './suggestion-bindings';

const event = (overrides: Partial<KeyEventLike>): KeyEventLike => ({
  key: 'Enter',
  code: 'Enter',
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  isComposing: false,
  keyCode: 13,
  ...overrides,
});

describe('classifySuggestionKey', () => {
  it('classifies the exact request, accept and dismiss bindings', () => {
    expect(
      classifySuggestionKey(event({ ctrlKey: true, altKey: true, shiftKey: true })),
    ).toBe('request');
    expect(classifySuggestionKey(event({ altKey: true }))).toBe('accept');
    expect(classifySuggestionKey(event({ key: 'Escape', code: 'Escape', keyCode: 27 }))).toBe('dismiss');
  });

  it('treats Numpad Enter by its key value for request and accept', () => {
    expect(
      classifySuggestionKey(
        event({ code: 'NumpadEnter', keyCode: 13, ctrlKey: true, altKey: true, shiftKey: true }),
      ),
    ).toBe('request');
    expect(classifySuggestionKey(event({ code: 'NumpadEnter', altKey: true }))).toBe('accept');
  });

  it('rejects near-miss modifier combinations and never maps Alt-Enter to request', () => {
    const cases: Partial<KeyEventLike>[] = [
      {},
      { ctrlKey: true },
      { altKey: true, shiftKey: true },
      { ctrlKey: true, altKey: true },
      { ctrlKey: true, shiftKey: true },
      { altKey: true, shiftKey: true },
      { ctrlKey: true, altKey: true, shiftKey: true, metaKey: true },
      { ctrlKey: true, altKey: true, shiftKey: true, code: 'NumpadEnter', metaKey: true },
      { altKey: true, metaKey: true },
    ];
    for (const modifiers of cases) {
      expect(classifySuggestionKey(event(modifiers)), JSON.stringify(modifiers)).not.toBe('request');
    }
    expect(classifySuggestionKey(event({ altKey: true }))).toBe('accept');
    expect(classifySuggestionKey(event({ ctrlKey: true, altKey: true }))).toBeNull();
    expect(classifySuggestionKey(event({ altKey: true, shiftKey: true }))).toBeNull();
    expect(classifySuggestionKey(event({ altKey: true, ctrlKey: true, shiftKey: true }))).toBe('request');
  });

  it('rejects Escape with any modifier and ignores Ctrl+Right', () => {
    for (const modifiers of [
      { ctrlKey: true },
      { altKey: true },
      { shiftKey: true },
      { metaKey: true },
    ]) {
      expect(
        classifySuggestionKey(event({ key: 'Escape', code: 'Escape', keyCode: 27, ...modifiers })),
      ).toBeNull();
    }
    expect(classifySuggestionKey(event({ key: 'ArrowRight', code: 'ArrowRight', ctrlKey: true }))).toBeNull();
  });

  it('ignores IME composition, Process/Dead keys and AltGraph state', () => {
    expect(
      classifySuggestionKey(
        event({ ctrlKey: true, altKey: true, shiftKey: true, isComposing: true }),
      ),
    ).toBeNull();
    expect(
      classifySuggestionKey(
        event({ ctrlKey: true, altKey: true, shiftKey: true, keyCode: 229 }),
      ),
    ).toBeNull();
    expect(classifySuggestionKey(event({ key: 'Process', keyCode: 229 }))).toBeNull();
    expect(classifySuggestionKey(event({ key: 'Dead', keyCode: 0 }))).toBeNull();
    expect(
      classifySuggestionKey(
        event({
          ctrlKey: true,
          altKey: true,
          shiftKey: true,
          getModifierState: (key) => key === 'AltGraph',
        }),
      ),
    ).toBeNull();
    expect(
      classifySuggestionKey(
        event({ altKey: true, getModifierState: (key) => key === 'AltGraph' }),
      ),
    ).toBeNull();
    expect(
      classifySuggestionKey(
        event({ altKey: true, getModifierState: (key) => key === 'Alt' }),
      ),
    ).toBe('accept');
  });
});
