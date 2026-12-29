import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { toast } from 'sonner';
import '@/App.css';
import '@/app/admin/admin.css';
import { ToastProvider } from '@/components/toast-provider';
import type { BackupInstance } from '@/domains/backup';
import RestorePanel from './restore-panel';

const instance: BackupInstance = {
  id: 'sample-local',
  label: 'Sample instance',
  environment: 'local',
  operations: ['backup', 'restore'],
  capabilities: { create: true, upload: true, preflight: true, restore: true, download: true },
};
const uploadedPackage = {
  id: '00000000-0000-4000-8000-000000000001',
  target_instance_id: instance.id,
  bytes: 1024,
  sha256: '0'.repeat(64),
  expires_at: '2027-01-02T00:00:00Z',
  created_at: '2027-01-01T00:00:00Z',
  source: { instance_id: instance.id, label: instance.label, environment: 'local' },
};

const json = (body: unknown, status: number) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

const states = {
  chosen: null,
  uploading: () => new Promise<Response>(() => {}),
  failed: () => Promise.reject(new TypeError('Failed to fetch')),
  done: () => Promise.resolve(json({ package: uploadedPackage }, 201)),
};

/** Answers the backup API; everything else (the test runner itself) still goes out. */
function mockBackupApi(answer: () => Promise<Response>) {
  const realFetch = window.fetch.bind(window);
  vi.spyOn(window, 'fetch').mockImplementation((input, init) =>
    String(input).includes('/backup/') ? answer() : realFetch(input, init));
}

/** Pictures are written only when a folder inside the app is given: `VITE_PROOF_DIR=$PWD/coverage/pictures pnpm test:browser`. */
async function savePicture(name: string) {
  const dir: unknown = import.meta.env.VITE_PROOF_DIR;
  if (typeof dir !== 'string' || !dir) return;
  // Let toasts and button transitions end first.
  await new Promise(requestAnimationFrame);
  await Promise.allSettled(document.getAnimations()
    .filter((animation) => animation.effect?.getComputedTiming().endTime !== Infinity)
    .map((animation) => animation.finished));
  await page.screenshot({ path: `${dir}/${name}.png` });
}

async function openUploadStep() {
  render(
    <main className="p-4">
      <div className="card bg-base-100 border border-base-300"><div className="card-body">
        <RestorePanel token="sample-token" instances={[instance]} />
      </div></div>
      <ToastProvider>{null}</ToastProvider>
    </main>,
  );
  await userEvent.click(screen.getByRole('radio', { name: /Sample instance/ }));
  await userEvent.click(screen.getByRole('button', { name: 'Continue' }));
  await userEvent.upload(
    screen.getByLabelText('Backup package (.zip)'),
    new File(['sample'], 'site-backup-sample.zip', { type: 'application/zip' }),
  );
}

beforeEach(() => {
  document.documentElement.setAttribute('data-theme', 'emerald');
});
afterEach(() => {
  toast.dismiss();
  cleanup();
  vi.restoreAllMocks();
});

const pictures = (['chosen', 'uploading', 'failed', 'done'] as const).flatMap((state) =>
  (['emerald', 'dark'] as const).flatMap((theme) => [1280, 375].map((width) => ({ state, theme, width }))));

it.each(pictures)('before: $state in $theme at $width px', async ({ state, theme, width }) => {
  await page.viewport(width, 800);
  document.documentElement.setAttribute('data-theme', theme);
  const answer = states[state];
  if (answer) mockBackupApi(answer);
  await openUploadStep();
  expect(getComputedStyle(screen.getByRole('button', { name: 'Upload' })).display).toBe('inline-flex');
  if (answer) await userEvent.click(screen.getByRole('button', { name: 'Upload' }));
  if (state === 'failed') await screen.findAllByText(/REQUEST_FAILED/);
  if (state === 'done') await screen.findAllByText(/Package uploaded/);
  await savePicture(`before-${state}-${theme}-${width}`);
});
