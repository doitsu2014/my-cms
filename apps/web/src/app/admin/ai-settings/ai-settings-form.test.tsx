import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { AiApiError, type AiSettings } from '@/domains/ai';

vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: 'token-1' }) }));
vi.mock('@/infrastructure/ai/ai-client', () => ({
  getAiSettings: vi.fn(),
  saveAiSettings: vi.fn(),
  fetchAiModels: vi.fn(),
}));

import { fetchAiModels, getAiSettings, saveAiSettings } from '@/infrastructure/ai/ai-client';
import AiSettingsForm from './ai-settings-form';

const loaded: AiSettings = {
  provider: 'openai',
  endpointUrl: 'https://api.openai.com/v1',
  model: 'gpt-5',
  hasCredential: true,
  credentialKeyId: 'ai-key-1',
  credentialUpdatedAt: '2026-12-28T00:00:00Z',
  keyStorageAvailable: true,
};

const getMock = vi.mocked(getAiSettings);
const saveMock = vi.mocked(saveAiSettings);
const modelsMock = vi.mocked(fetchAiModels);

beforeEach(() => {
  getMock.mockReset().mockResolvedValue(loaded);
  saveMock.mockReset();
  modelsMock.mockReset();
  localStorage.clear();
  sessionStorage.clear();
});

const renderForm = async () => {
  render(<AiSettingsForm />);
  return screen.findByLabelText('Endpoint URL');
};

describe('AiSettingsForm', () => {
  it('loads settings, shows metadata and never exposes the write-only key', async () => {
    await renderForm();
    expect(screen.getByLabelText('Provider')).toHaveValue('openai');
    expect(screen.getByLabelText('Endpoint URL')).toHaveValue('https://api.openai.com/v1');
    expect(screen.getByLabelText('Model')).toHaveValue('gpt-5');
    const apiKey = screen.getByLabelText('API key');
    expect(apiKey).toHaveAttribute('type', 'password');
    expect(apiKey).toHaveAttribute('autocomplete', 'new-password');
    expect(apiKey).toHaveValue('');
    expect(apiKey).toHaveAttribute('placeholder', expect.stringMatching(/Configured/));
    expect(screen.getByText('Credential configured: Yes')).toBeInTheDocument();
    expect(screen.getByText('Key ID: ai-key-1')).toBeInTheDocument();
    expect(getMock).toHaveBeenCalledWith('token-1');
    expect(document.body.textContent).not.toContain('sk-');
  });

  it('saves a new write-only key, clears the field and keeps the key out of storage', async () => {
    saveMock.mockResolvedValue({
      ...loaded,
      credentialKeyId: 'ai-key-2',
      credentialUpdatedAt: '2026-12-28T01:00:00Z',
    });
    await renderForm();
    await userEvent.selectOptions(screen.getByLabelText('Provider'), 'anthropic');
    expect(screen.getByText(/Default for Anthropic API: https:\/\/api\.anthropic\.com/)).toBeInTheDocument();
    await userEvent.clear(screen.getByLabelText('Endpoint URL'));
    await userEvent.type(screen.getByLabelText('Endpoint URL'), 'https://api.anthropic.com');
    await userEvent.clear(screen.getByLabelText('Model'));
    await userEvent.type(screen.getByLabelText('Model'), 'claude-test');
    await userEvent.type(screen.getByLabelText('API key'), 'sk-enter-once');
    await userEvent.click(screen.getByRole('button', { name: 'Save settings' }));

    await waitFor(() =>
      expect(saveMock).toHaveBeenCalledWith('token-1', {
        provider: 'anthropic',
        endpointUrl: 'https://api.anthropic.com',
        model: 'claude-test',
        apiKey: 'sk-enter-once',
      }),
    );
    expect(await screen.findByText('AI settings saved.')).toBeInTheDocument();
    expect(screen.getByLabelText('API key')).toHaveValue('');
    expect(screen.getByLabelText('API key')).toHaveAttribute('placeholder', expect.stringMatching(/Configured/));
    expect(screen.getByText('Key ID: ai-key-2')).toBeInTheDocument();
    expect(localStorage.length).toBe(0);
    expect(sessionStorage.length).toBe(0);
  });

  it('leaves the existing credential when the key is blank', async () => {
    saveMock.mockResolvedValue(loaded);
    await renderForm();
    await userEvent.click(screen.getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(saveMock).toHaveBeenCalledTimes(1));
    const payload = saveMock.mock.calls[0][1];
    expect(payload).toEqual({
      provider: 'openai',
      endpointUrl: 'https://api.openai.com/v1',
      model: 'gpt-5',
    });
    expect(payload).not.toHaveProperty('apiKey');
    expect(screen.getByText('Credential configured: Yes')).toBeInTheDocument();
  });

  it('fetches models into the datalist and saves a manually typed model with a blank key', async () => {
    modelsMock.mockResolvedValue({ models: ['gpt-5', 'custom/model'] });
    saveMock.mockResolvedValue({ ...loaded, model: 'manual-model' });
    await renderForm();
    await userEvent.click(screen.getByRole('button', { name: 'Fetch models' }));
    await waitFor(() => expect(modelsMock).toHaveBeenCalledWith('token-1'));
    await screen.findByText(/Fetched 2 model/);
    const options = Array.from(document.querySelectorAll('#ai-model-options option')).map((option) =>
      option.getAttribute('value'),
    );
    expect(options).toEqual(['gpt-5', 'custom/model']);
    expect(screen.getByLabelText('Model')).toHaveAttribute('list', 'ai-model-options');

    await userEvent.clear(screen.getByLabelText('Model'));
    await userEvent.type(screen.getByLabelText('Model'), 'manual-model');
    await userEvent.click(screen.getByRole('button', { name: 'Save model' }));
    await waitFor(() =>
      expect(saveMock).toHaveBeenCalledWith('token-1', {
        provider: 'openai',
        endpointUrl: 'https://api.openai.com/v1',
        model: 'manual-model',
        apiKey: '',
      }),
    );
    expect(await screen.findByText('Model saved.')).toBeInTheDocument();
  });

  it('validates endpoint and model before sending', async () => {
    await renderForm();
    await userEvent.clear(screen.getByLabelText('Endpoint URL'));
    await userEvent.type(screen.getByLabelText('Model'), ' bad model');
    await userEvent.click(screen.getByRole('button', { name: 'Save settings' }));
    expect(await screen.findByText('Endpoint URL is required')).toBeInTheDocument();
    expect(screen.getByText('Model contains invalid characters')).toBeInTheDocument();
    expect(saveMock).not.toHaveBeenCalled();
  });

  it('shows key-storage and API errors and model-fetch errors safely', async () => {
    getMock.mockResolvedValue({ ...loaded, keyStorageAvailable: false });
    saveMock.mockRejectedValue(
      new AiApiError(
        503,
        'AI_KEY_UNAVAILABLE',
        'The AI encryption key is unavailable. Check the server key configuration.',
      ),
    );
    modelsMock.mockRejectedValue(
      new AiApiError(
        409,
        'AI_NOT_CONFIGURED',
        'AI provider is not configured. Configure a model and API key in AI settings.',
      ),
    );
    await renderForm();
    expect(
      screen.getByText(/AI encryption key is unavailable on the server/),
    ).toBeInTheDocument();
    await userEvent.type(screen.getByLabelText('API key'), 'sk-cannot-save');
    await userEvent.click(screen.getByRole('button', { name: 'Save settings' }));
    expect(
      await screen.findByText('The AI encryption key is unavailable. Check the server key configuration.'),
    ).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Fetch models' }));
    expect(
      await screen.findByText('AI provider is not configured. Configure a model and API key in AI settings.'),
    ).toBeInTheDocument();
  });

  it('shows a load error with retry', async () => {
    getMock.mockReset()
      .mockRejectedValueOnce(new AiApiError(500, undefined, 'Unable to reach the server.'))
      .mockResolvedValueOnce(loaded);
    render(<AiSettingsForm />);
    expect(await screen.findByText('Unable to reach the server.')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(await screen.findByLabelText('Endpoint URL')).toHaveValue('https://api.openai.com/v1');
  });
});
