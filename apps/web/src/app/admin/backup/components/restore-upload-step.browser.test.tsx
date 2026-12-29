import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type {} from '@vitest/browser-playwright'; // types of cdp()
import { cdp, page, userEvent } from 'vitest/browser';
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
  bytes: 15 * 1024 * 1024,
  sha256: '0'.repeat(64),
  expires_at: '2027-01-02T00:00:00Z',
  created_at: '2027-01-01T00:00:00Z',
  source: { instance_id: instance.id, label: instance.label, environment: 'local' },
};

const json = (body: unknown, status: number) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

const MB = 1024 * 1024;
const SAMPLE_PARTS = 15;
type Answer = () => Promise<Response>;
const never: Answer = () => new Promise(() => {});
const offline: Answer = () => Promise.reject(new TypeError('Failed to fetch'));
const refusedZip: Answer = () =>
  Promise.resolve(json({ error_code: 'Unprocessable', errors: [], reason_code: 'ZIP_CORRUPT', correlation_id: '00000000-sample' }, 422));

/** Rejects as the browser does when the request is aborted. */
const orAborted = (answer: Promise<Response>, signal?: AbortSignal | null) => Promise.race([
  answer,
  new Promise<never>((_resolve, reject) => signal?.addEventListener('abort', () => reject(signal.reason))),
]);

/**
 * The upload routes with one session, in the browser. `onPart` and `onComplete` can replace an answer; everything
 * else (the test runner itself) still goes out.
 */
function mockBackupApi() {
  const api = {
    requests: [] as string[],
    received: 0,
    onPart: undefined as ((part: number) => Answer | undefined) | undefined,
    onComplete: undefined as Answer | undefined,
  };
  const upload = (status = 200) => json({
    upload: {
      id: 'sample-upload', target_instance_id: instance.id, bytes: SAMPLE_PARTS * MB, received_bytes: api.received * MB,
      part_size: MB, expires_at: '2027-01-01T02:00:00Z',
    },
  }, status);
  const answer = (method: string, path: string): Promise<Response> => {
    const part = /\/parts\/(\d+)/.exec(path)?.[1];
    if (part !== undefined) {
      const replaced = api.onPart?.(Number(part));
      if (replaced) return replaced();
      api.received = Number(part) + 1;
      return Promise.resolve(upload());
    }
    if (path.endsWith('/complete')) return api.onComplete?.() ?? Promise.resolve(json({ package: uploadedPackage }, 201));
    if (method === 'DELETE') return Promise.resolve(new Response(null, { status: 204 }));
    if (method === 'POST') {
      api.received = 0;
      return Promise.resolve(upload(201));
    }
    return Promise.resolve(upload());
  };
  const realFetch = window.fetch.bind(window);
  vi.spyOn(window, 'fetch').mockImplementation((input, init) => {
    const path = String(input).split('/backup/')[1];
    if (path === undefined) return realFetch(input, init);
    const method = init?.method ?? 'GET';
    api.requests.push(`${method} ${path.split('?')[0]}`);
    return orAborted(answer(method, path), init?.signal);
  });
  return api;
}

/** Pictures are written only when a folder inside the app is given: `VITE_PROOF_DIR=$PWD/coverage/pictures pnpm test:browser`. */
const pictureDir: unknown = import.meta.env.VITE_PROOF_DIR;
async function savePicture(name: string) {
  // Let toasts and button transitions end first.
  await new Promise(requestAnimationFrame);
  await Promise.allSettled(document.getAnimations()
    .filter((animation) => animation.effect?.getComputedTiming().endTime !== Infinity)
    .map((animation) => animation.finished));
  // The bar's own transition is inside the native element, where getAnimations() does not see it.
  await new Promise((resolve) => setTimeout(resolve, 500));
  await page.screenshot({ path: `${String(pictureDir)}/${name}.png` });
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
    new File([new Uint8Array(SAMPLE_PARTS * MB)], 'site-backup-sample.zip', { type: 'application/zip' }),
  );
}

const button = (name: string) => screen.getByRole('button', { name });
const hasNoSidewaysScroll = () => document.documentElement.scrollWidth <= document.documentElement.clientWidth;

async function setReducedMotion(value: 'reduce' | 'no-preference') {
  await cdp().send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value }] });
  expect(window.matchMedia('(prefers-reduced-motion: reduce)').matches).toBe(value === 'reduce');
}

beforeEach(async () => {
  document.documentElement.setAttribute('data-theme', 'emerald');
  await page.viewport(1280, 900);
});
afterEach(() => {
  toast.dismiss();
  cleanup();
  vi.restoreAllMocks();
});

// AC18
it('the spinner is visible and moves', async () => {
  await setReducedMotion('no-preference');
  mockBackupApi().onPart = () => never;
  await openUploadStep();
  await userEvent.click(button('Upload'));
  const spinner = await waitFor(() => {
    const element = document.querySelector<HTMLElement>('.loading-spinner');
    if (!element) throw new Error('no spinner yet');
    return element;
  });
  const { width, height } = spinner.getBoundingClientRect();
  expect(Math.min(width, height)).toBeGreaterThanOrEqual(16);
  const { backgroundColor, opacity } = getComputedStyle(spinner);
  expect(backgroundColor).toBe(getComputedStyle(document.querySelector('.card') ?? document.body).color);
  expect(opacity).toBe('1');

  const picture = () => page.elementLocator(spinner).screenshot({ save: false });
  const first = await picture();
  await new Promise((resolve) => setTimeout(resolve, 250));
  expect(await picture()).not.toBe(first);
});

// AC18
it('with reduced motion, percent and MB still change after each part', async () => {
  await setReducedMotion('reduce');
  const api = mockBackupApi();
  let answerPart = () => {};
  api.onPart = (part) => () => new Promise((resolve) => {
    answerPart = () => resolve(json({
      upload: { id: 'sample-upload', target_instance_id: instance.id, bytes: 15 * MB, received_bytes: (part + 1) * MB, part_size: MB, expires_at: 'e' },
    }, 200));
  });
  await openUploadStep();
  await userEvent.click(button('Upload'));
  const bar = screen.getByRole('progressbar', { name: 'Package upload' });
  for (const [sent, percent] of [[0, 0], [1, 6], [2, 13], [3, 20]]) {
    await screen.findByText(`${sent}.0 MB of 15.0 MB`);
    expect(screen.getByText(`${percent}%`)).toBeVisible();
    expect(bar).toHaveAttribute('aria-valuetext', `${percent} percent`);
    await waitFor(() => expect(api.requests).toContain(`PUT uploads/sample-upload/parts/${sent}`));
    answerPart();
  }
  await setReducedMotion('no-preference');
});

// AC19
it.each([
  ['two clicks', () => userEvent.dblClick(button('Upload'))],
  ['Enter twice', async () => {
    button('Upload').focus();
    await userEvent.keyboard('{Enter}{Enter}');
  }],
])('%s start one upload', async (_name, activate) => {
  const api = mockBackupApi();
  api.onPart = () => never;
  await openUploadStep();
  await activate();
  await waitFor(() => expect(api.requests).toContain('PUT uploads/sample-upload/parts/0'));
  expect(api.requests).toEqual(['POST uploads', 'PUT uploads/sample-upload/parts/0']);
  for (const control of [button('Uploading…'), button('Back'), screen.getByLabelText('Backup package (.zip)')]) expect(control).toBeDisabled();
});

// AC24
it('works with the keyboard on a narrow screen: upload, cancel, upload, resume', async () => {
  await page.viewport(375, 800);
  const api = mockBackupApi();
  const expectVisibleFocus = (element: HTMLElement) => {
    expect(element).toHaveFocus();
    const { outlineStyle, outlineWidth } = getComputedStyle(element);
    expect(outlineStyle).not.toBe('none');
    expect(parseFloat(outlineWidth)).toBeGreaterThan(0);
  };
  const expectFitsAndIsLargeEnough = () => {
    expect(hasNoSidewaysScroll()).toBe(true);
    for (const control of [...screen.getAllByRole('button'), screen.getByLabelText('Backup package (.zip)')]) {
      expect(control.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
    }
  };
  await openUploadStep();
  screen.getByLabelText('Backup package (.zip)').focus();
  await userEvent.keyboard('{Tab}');
  expectVisibleFocus(button('Upload'));
  expectFitsAndIsLargeEnough();

  api.onPart = () => never;
  await userEvent.keyboard('{Enter}');
  expectVisibleFocus(screen.getByText('Uploading'));
  await waitFor(() => expect(api.requests).toContain('PUT uploads/sample-upload/parts/0'));
  await userEvent.keyboard('{Tab}');
  expectVisibleFocus(button('Cancel upload'));
  expectFitsAndIsLargeEnough();
  await userEvent.keyboard('{Enter}');
  expect(screen.getByRole('status')).toHaveTextContent('Upload cancelled');
  expect(api.requests).toContain('DELETE uploads/sample-upload');
  expectVisibleFocus(button('Upload'));

  api.onPart = (part) => (part === 6 ? offline : undefined);
  await userEvent.keyboard('{Enter}');
  // Real waits of 1, 2 and 4 seconds.
  expect(await screen.findByRole('alert', undefined, { timeout: 12_000 })).toHaveTextContent('The upload stopped at 40%');
  expectFitsAndIsLargeEnough();
  await userEvent.keyboard('{Tab}');
  expectVisibleFocus(button('Resume upload'));

  api.onPart = undefined;
  api.requests = [];
  await userEvent.keyboard('{Enter}');
  await screen.findByText(`Reference: ${uploadedPackage.id}`);
  expect(api.requests.slice(0, 2)).toEqual(['GET uploads/sample-upload', 'PUT uploads/sample-upload/parts/6']);
  expect(screen.getByRole('status')).toHaveTextContent('Package uploaded');
  expectFitsAndIsLargeEnough();
  await userEvent.keyboard('{Tab}{Tab}');
  expectVisibleFocus(button('Continue'));
}, 30_000);

/** Brings the opened step into one state of the mockup. */
const states = {
  chosen: async () => {},
  uploading: async () => {
    mockBackupApi().onPart = (part) => (part === 6 ? never : undefined);
    await userEvent.click(button('Upload'));
    await screen.findByText('40%');
  },
  retrying: async () => {
    mockBackupApi().onPart = (part) => (part === 6 ? offline : undefined);
    await userEvent.click(button('Upload'));
    await screen.findByText(/Retrying \(2 of 4\)/);
  },
  checking: async () => {
    mockBackupApi().onComplete = never;
    await userEvent.click(button('Upload'));
    await screen.findByText('Checking…');
  },
  failed: async () => {
    mockBackupApi().onPart = (part) => (part === 6 ? offline : undefined);
    await userEvent.click(button('Upload'));
    await screen.findByRole('alert', undefined, { timeout: 12_000 });
  },
  rejected: async () => {
    mockBackupApi().onComplete = refusedZip;
    await userEvent.click(button('Upload'));
    await screen.findByRole('alert');
  },
  done: async () => {
    mockBackupApi();
    await userEvent.click(button('Upload'));
    await screen.findByText(`Reference: ${uploadedPackage.id}`);
  },
};

// AC23. Slow, so only on request.
const pictures = (Object.keys(states) as (keyof typeof states)[]).flatMap((state) =>
  (['emerald', 'dark'] as const).flatMap((theme) => [1280, 375].map((width) => ({ state, theme, width }))));

it.runIf(pictureDir).each(pictures)('after: $state in $theme at $width px', async ({ state, theme, width }) => {
  await page.viewport(width, 1100);
  document.documentElement.setAttribute('data-theme', theme);
  await openUploadStep();
  await states[state]();
  expect(hasNoSidewaysScroll()).toBe(true);
  await savePicture(`after-${state}-${theme}-${width}`);
}, 30_000);
