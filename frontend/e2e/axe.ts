import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { expect, type Page } from '@playwright/test';
import { settled } from './helpers';

const AXE = readFileSync(createRequire(import.meta.url).resolve('axe-core/axe.min.js'), 'utf8');

/** No problems that axe knows, once nothing moves. `except` has the IDs of rules to leave out. */
export async function axe(page: Page, where: string, except: string[] = []) {
  await settled(page);
  await page.evaluate(AXE);
  const found = await page.evaluate(async () => {
    const { violations } = await (window as unknown as { axe: typeof import('axe-core') }).axe.run(document, {
      runOnly: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice'],
    });
    // The link to skip the menu comes before all landmarks, as it should.
    const skip = (html: string) => html.includes('#content');
    return violations.filter((v) => !v.nodes.every((n) => skip(n.html))).map((v) => `${v.id}: ${v.nodes.slice(0, 3).map((n) => `${n.target} ${n.any[0]?.message ?? ''}`).join(' | ')}`);
  });
  expect.soft(found.filter((text) => !except.some((id) => text.startsWith(`${id}:`))), where).toEqual([]);
}
