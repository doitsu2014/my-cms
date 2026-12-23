import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { attackSamples } from '../__fixtures__/attack-samples';
import { renderArticleHtml } from '../render-article';

declare global {
  interface Window {
    attacked?: number;
  }
}

const SCRIPT_PROTOCOLS = ['javascript:', 'data:', 'vbscript:'];

let container: HTMLDivElement;

beforeEach(() => {
  delete window.attacked;
  container = document.createElement('div');
  document.body.append(container);
});

afterEach(() => container.remove());

/** Inserts the HTML as the article wrapper does, then gives handlers and frames time to run. */
const show = async (html: string) => {
  container.innerHTML = html;
  for (const element of container.querySelectorAll<HTMLElement>('a, p, input, button, summary')) {
    // A followed link would leave the test page; links that carry a script are still tried.
    if (!(element instanceof HTMLAnchorElement) || SCRIPT_PROTOCOLS.includes(element.protocol)) element.click();
  }
  await new Promise((resolve) => setTimeout(resolve, 150));
};

describe('attack samples in Chromium', () => {
  it('run when they are trusted, so this test can notice an attack', async () => {
    await show(renderArticleHtml(attackSamples['image with onerror'], 'html'));
    expect(window.attacked).toBe(1);
    delete window.attacked;
    await show(renderArticleHtml(attackSamples['onclick on an allowed element'], 'html'));
    expect(window.attacked).toBe(1);
  });

  it.each(Object.entries(attackSamples))('does not run: %s', async (_name, sample) => {
    for (const format of ['markdown', undefined, 'unknown']) {
      await show(renderArticleHtml(sample, format));
      expect(window.attacked).toBeUndefined();
    }
  });

  it('keeps a YouTube embed as a youtube-nocookie.com frame', async () => {
    container.innerHTML = renderArticleHtml('<iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ"></iframe>', 'markdown');
    expect(container.querySelector('iframe')?.src).toBe('https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ');
  });
});
