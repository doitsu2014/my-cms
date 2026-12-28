import { createEvent, fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { AiSuggestionPanel, type AiSuggestionPanelProps } from './ai-suggestion-panel';

const props = (overrides: Partial<AiSuggestionPanelProps> = {}): AiSuggestionPanelProps => ({
  suggestionEnabled: false,
  onSuggestionEnabledChange: vi.fn(),
  consent: false,
  onConsentChange: vi.fn(),
  preview: null,
  phase: 'off',
  errorMessage: null,
  rateLimit: null,
  onAccept: vi.fn(),
  onDismiss: vi.fn(),
  ...overrides,
});

describe('AiSuggestionPanel', () => {
  it('renders accessible switch and consent controls that call their handlers', async () => {
    const onToggle = vi.fn();
    const onConsent = vi.fn();
    render(
      <AiSuggestionPanel
        {...props({ onSuggestionEnabledChange: onToggle, onConsentChange: onConsent })}
      />,
    );
    const toggle = screen.getByRole('switch', { name: 'AI suggestions' });
    const consent = screen.getByRole('checkbox', {
      name: 'Allow sending this draft body to the AI provider',
    });
    expect(toggle).not.toBeChecked();
    expect(consent).not.toBeChecked();
    await userEvent.click(toggle);
    await userEvent.click(consent);
    expect(onToggle).toHaveBeenCalledWith(true);
    expect(onConsent).toHaveBeenCalledWith(true);
    expect(screen.queryByRole('region', { name: 'AI suggestion preview' })).not.toBeInTheDocument();
  });

  it('shows the exact preview sentence and keeps focus out and its buttons clickable', async () => {
    const onAccept = vi.fn();
    const onDismiss = vi.fn();
    const { rerender } = render(<AiSuggestionPanel {...props()} />);
    const outsideButton = document.createElement('button');
    document.body.appendChild(outsideButton);
    outsideButton.focus();
    const view = render(
      <AiSuggestionPanel
        {...props({
          preview: 'Exact sentence preview.',
          phase: 'preview',
          onAccept,
          onDismiss,
        })}
      />,
    );
    const region = screen.getByRole('region', { name: 'AI suggestion preview' });
    expect(region).toHaveAttribute('aria-live', 'polite');
    expect(region).toHaveTextContent('Exact sentence preview.');
    expect(outsideButton).toHaveFocus();
    expect(document.activeElement).not.toBe(region);

    const insert = screen.getByRole('button', { name: 'Insert suggestion' });
    const dismiss = screen.getByRole('button', { name: 'Dismiss suggestion' });
    for (const button of [insert, dismiss]) {
      const mouseDown = createEvent.mouseDown(button);
      fireEvent(button, mouseDown);
      expect(mouseDown.defaultPrevented).toBe(true);
    }
    await userEvent.click(insert);
    await userEvent.click(dismiss);
    expect(onAccept).toHaveBeenCalledTimes(1);
    expect(onDismiss).toHaveBeenCalledTimes(1);
    view.unmount();
    rerender(<AiSuggestionPanel {...props()} />);
    outsideButton.remove();
  });

  it('announces loading, error and rate-limit states', () => {
    const view = render(<AiSuggestionPanel {...props({ phase: 'loading' })} />);
    expect(screen.getByRole('status')).toHaveTextContent('Generating a suggestion');
    view.rerender(
      <AiSuggestionPanel
        {...props({ phase: 'error', errorMessage: 'The AI provider request failed.' })}
      />,
    );
    expect(screen.getByRole('alert')).toHaveTextContent('The AI provider request failed.');
    view.rerender(
      <AiSuggestionPanel
        {...props({
          phase: 'rateLimited',
          rateLimit: {
            message: 'Too many AI suggestion requests. Try again in 37 seconds.',
            retryAfterSeconds: 37,
          },
        })}
      />,
    );
    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('Too many AI suggestion requests. Try again in 37 seconds.');
    expect(alert).toHaveTextContent('Retry after 37 seconds.');
    expect(screen.queryByRole('button', { name: 'Insert suggestion' })).not.toBeInTheDocument();
  });
});
