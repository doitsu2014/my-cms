import { describe, expect, it } from 'vitest';
import { suggestionBindingOf } from './suggestion-bindings';

const keyEvent = (
  key: string,
  modifiers: Partial<Pick<KeyboardEvent, 'altKey' | 'ctrlKey' | 'metaKey' | 'shiftKey'>> = {},
) => new KeyboardEvent('keydown', { key, cancelable: true, ...modifiers });

describe('suggestionBindingOf', () => {
  it.each([
    { label: 'Ctrl+Alt+Shift+Enter', event: keyEvent('Enter', { ctrlKey: true, altKey: true, shiftKey: true }), binding: 'request' },
    { label: 'Alt+Enter', event: keyEvent('Enter', { altKey: true }), binding: 'accept' },
    { label: 'Escape', event: keyEvent('Escape'), binding: 'dismiss' },
  ])('maps $label to $binding', ({ event, binding }) => {
    expect(suggestionBindingOf(event)).toBe(binding);
  });

  it.each([
    { label: 'Enter', event: keyEvent('Enter') },
    { label: 'Shift+Enter', event: keyEvent('Enter', { shiftKey: true }) },
    { label: 'Ctrl+Enter', event: keyEvent('Enter', { ctrlKey: true }) },
    { label: 'Ctrl+Alt+Enter', event: keyEvent('Enter', { ctrlKey: true, altKey: true }) },
    { label: 'Alt+Shift+Enter', event: keyEvent('Enter', { altKey: true, shiftKey: true }) },
    { label: 'Meta+Alt+Enter', event: keyEvent('Enter', { altKey: true, metaKey: true }) },
    { label: 'Ctrl+Alt+Shift+Meta+Enter', event: keyEvent('Enter', { ctrlKey: true, altKey: true, shiftKey: true, metaKey: true }) },
    { label: 'Ctrl+Escape', event: keyEvent('Escape', { ctrlKey: true }) },
    { label: 'Alt+Escape', event: keyEvent('Escape', { altKey: true }) },
    { label: 'Shift+Escape', event: keyEvent('Escape', { shiftKey: true }) },
    { label: 'Meta+Escape', event: keyEvent('Escape', { metaKey: true }) },
    { label: 'Alt+x', event: keyEvent('x', { altKey: true }) },
  ])('ignores $label', ({ event }) => {
    expect(suggestionBindingOf(event)).toBeNull();
  });
});
