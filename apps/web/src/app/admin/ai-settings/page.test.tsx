import { render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { AdminOnlyRoute } from '@/app/admin/components/admin-only-route';
import { UserRoleEnum } from '@/domains/user';

const auth = vi.hoisted(() => ({
  token: 'token-1',
  userInfo: { roles: [] as string[] },
}));

vi.mock('@/auth/AuthContext', () => ({ useAuth: () => auth }));
vi.mock('@/infrastructure/ai/ai-client', () => ({
  getAiSettings: vi.fn().mockResolvedValue({
    provider: 'openai',
    endpointUrl: 'https://api.openai.com/v1',
    model: '',
    hasCredential: false,
    credentialKeyId: null,
    credentialUpdatedAt: null,
    keyStorageAvailable: true,
  }),
  saveAiSettings: vi.fn(),
  fetchAiModels: vi.fn(),
}));

import { getAiSettings } from '@/infrastructure/ai/ai-client';
import AdminAiSettingsPage from './page';

beforeEach(() => {
  vi.mocked(getAiSettings).mockClear();
  auth.userInfo.roles = [];
});

describe('AdminAiSettingsPage', () => {
  it('renders the AI settings heading and loads the form for an administrator', async () => {
    auth.userInfo.roles = [UserRoleEnum.Administrator];
    render(
      <MemoryRouter>
        <AdminAiSettingsPage />
      </MemoryRouter>,
    );
    expect(screen.getByRole('heading', { level: 1, name: 'AI settings' })).toBeInTheDocument();
    expect(await screen.findByLabelText('Provider')).toBeInTheDocument();
    expect(getAiSettings).toHaveBeenCalledWith('token-1');
  });

  it('blocks a writer from the AI settings screen', () => {
    auth.userInfo.roles = [UserRoleEnum.Writer];
    render(
      <MemoryRouter>
        <AdminOnlyRoute>
          <AdminAiSettingsPage />
        </AdminOnlyRoute>
      </MemoryRouter>,
    );
    expect(screen.getByText('You do not have permission to access this page.')).toBeInTheDocument();
    expect(getAiSettings).not.toHaveBeenCalled();
  });
});
