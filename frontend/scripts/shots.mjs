// Screenshots for review: node scripts/shots.mjs [filter] [out-dir]
// Expects `pnpm build && pnpm preview` on port 5185.
import { mkdirSync } from 'node:fs';
import { chromium, webkit } from '@playwright/test';
import { SCENES } from './scenes.mjs';

const only = new RegExp(process.argv[2] ?? '.');
const out = process.argv[3] ?? 'shots';
const WEB = `http://localhost:${process.env.WEB_PORT ?? 5185}/rage/`;
mkdirSync(out, { recursive: true });
const SCREENS = {
  phone: { engine: webkit, width: 390, height: 844, insets: [59, 0, 34, 0], touch: true, scale: 2 },
  safari: { engine: webkit, width: 390, height: 660, touch: true, scale: 2 },
  small: { engine: chromium, width: 320, height: 568, touch: true, scale: 2 },
  side: { engine: chromium, width: 844, height: 390, insets: [0, 59, 21, 59], touch: true, scale: 2 },
  tablet: { engine: chromium, width: 820, height: 1180, touch: true, scale: 1 },
  desktop: { engine: chromium, width: 1440, height: 900, scale: 1 },
};
const browsers = new Map();
for (const [screen, { engine, width, height, insets, touch, scale }] of Object.entries(SCREENS)) {
  for (const [scene, { run, full }] of Object.entries(SCENES)) {
    for (const theme of ['light', 'dark']) {
      const id = `${scene}-${screen}-${theme}`;
      if (!only.test(id)) continue;
      if (!browsers.has(engine)) browsers.set(engine, await engine.launch());
      const context = await browsers.get(engine).newContext({
        baseURL: WEB,
        viewport: { width, height },
        deviceScaleFactor: scale,
        hasTouch: !!touch,
        colorScheme: theme,
        serviceWorkers: 'block',
      });
      const page = await context.newPage();
      page.setDefaultTimeout(12_000);
      page.on('pageerror', (e) => console.error(`${id}: ${e.message}`));
      await page.addInitScript((px) => {
        const set = () =>
          ['top', 'right', 'bottom', 'left'].forEach((side, i) =>
            document.documentElement.style.setProperty(`--inset-${side}`, `${px[i]}px`),
          );
        document.addEventListener('DOMContentLoaded', set);
      }, insets ?? [0, 0, 0, 0]);
      try {
        await run(page);
        await page.waitForTimeout(700);
        await page.screenshot({ path: `${out}/${id}.png`, fullPage: full });
      } catch (error) {
        console.error(`${id}: ${error.message.split('\n').slice(0, 4).join(' ')}`);
        await page.screenshot({ path: `${out}/${id}-failed.png` });
      }
      await context.close();
    }
  }
}
for (const browser of browsers.values()) await browser.close();
