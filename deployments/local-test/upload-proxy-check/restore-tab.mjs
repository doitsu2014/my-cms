// Drives the real web app in headless Chromium: sign in, open the Restore tab, upload a package.
import { createRequire } from 'node:module';
import path from 'node:path';

const VIEWPORT = { width: 1280, height: 1150 };

/** Playwright is a development dependency of the web app; no second copy is installed for this check. */
export async function launchBrowser(webApp) {
  const { chromium } = createRequire(path.join(webApp, 'package.json'))('playwright');
  return chromium.launch();
}

async function signIn(page, origin, { email, password }) {
  await page.goto(`${origin}/admin/backup`);
  await page.getByLabel('Email').fill(email);
  await page.getByLabel('Password').fill(password);
  await page.getByRole('button', { name: 'Sign in and continue' }).click();
  await page.getByRole('tab', { name: 'Restore' }).click();
}

/** The success box, or the reason on screen when the upload ended in an error. */
async function uploadEnd(page, timeout) {
  const reference = page.getByText(/^Reference: /);
  const error = page.getByRole('alert');
  await reference.or(error).first().waitFor({ timeout });
  if (await error.isVisible()) throw new Error(`the Restore tab shows: ${await error.innerText()}`);
  return (await reference.innerText()).replace('Reference: ', '');
}

/**
 * Uploads `file` and returns what the page shows. `picture(name)` gives the path of a screenshot.
 */
export async function uploadInRestoreTab({ browser, origin, login, instanceLabel, file, timeout, picture }) {
  const page = await browser.newPage({ viewport: VIEWPORT });
  try {
    await signIn(page, origin, login);
    await page.getByRole('radio', { name: instanceLabel }).check();
    await page.getByRole('button', { name: 'Continue' }).click();
    await page.getByLabel('Backup package (.zip)').setInputFiles(file);
    const startedAt = Date.now();
    await page.getByRole('button', { name: 'Upload', exact: true }).click();
    const progress = page.getByRole('progressbar', { name: 'Package upload' });
    await progress.and(page.locator('[value]:not([value="0"])')).waitFor({ timeout });
    await page.screenshot({ path: picture('uploading') });

    const reference = await uploadEnd(page, timeout);
    const seconds = (Date.now() - startedAt) / 1000;
    await page.screenshot({ path: picture('done') });

    await page.getByRole('button', { name: 'Continue' }).click();
    await page.getByRole('button', { name: 'Preflight' }).click();
    const verdict = page.getByLabel('Preflight verdict').getByRole('paragraph').first();
    const preflight = (await verdict.innerText({ timeout })).replace(/\s+/g, ' ').trim();
    await page.screenshot({ path: picture('preflight') });
    return { reference, seconds, preflight };
  } catch (error) {
    await page.screenshot({ path: picture('failed') });
    throw error;
  } finally {
    await page.close();
  }
}
