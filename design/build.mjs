// Writes design/index.html, the screenshots in docs/images and the icons in frontend/public.
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { build } from 'esbuild';
import { chromium } from 'playwright';
import { MATRICES } from './vision.mjs';

process.chdir(dirname(fileURLToPath(import.meta.url)));
const CHOSEN = 'struck-card';
const GROUND = '#cb1630';
const PUBLIC = '../frontend/public';
const IMAGES = '../docs/images';
mkdirSync(PUBLIC, { recursive: true });
mkdirSync(IMAGES, { recursive: true });

const bundle = resolve('node_modules/.sheet.mjs');
await build({
  stdin: {
    contents: `export * from './src/sheet.tsx'; export { createElement } from 'react'; export { renderToStaticMarkup } from 'react-dom/server.browser';`,
    resolveDir: '.',
  },
  bundle: true, platform: 'node', format: 'esm', jsx: 'automatic', outfile: bundle, nodePaths: [resolve('node_modules')],
});
const { Sheet, Social, createElement, renderToStaticMarkup } = await import(pathToFileURL(bundle));
const icon = readFileSync(`icons/${CHOSEN}.svg`, 'utf8');
const css = readFileSync('src/sheet.css', 'utf8');
const page = (body) =>
  `<!doctype html>\n<html lang="en">\n<head>\n<meta charset="utf-8">\n<title>Rage: original artwork</title>\n<style>\n${css}</style>\n</head>\n<body>${body}</body>\n</html>\n`;
writeFileSync('index.html', page(renderToStaticMarkup(createElement(Sheet, { matrices: MATRICES }))));

copyFileSync(`icons/${CHOSEN}.svg`, `${PUBLIC}/favicon.svg`);
copyFileSync(`icons/${CHOSEN}.svg`, 'icons/rage.svg');

const browser = await chromium.launch();
const sheet = await browser.newPage({ viewport: { width: 1500, height: 900 }, deviceScaleFactor: 1.5 });
await sheet.goto(pathToFileURL(resolve('index.html')).href);
for (const [id, file] of [
  ['icons', 'icon-concepts'], ['large', 'cards-large'], ['faces', 'cards-all'],
  ['vision', 'color-vision'], ['called', 'called-wilds'], ['marks', 'marks'],
]) await sheet.locator(`#${id}`).screenshot({ path: `${IMAGES}/${file}.png` });
await sheet.close();

const phone = await browser.newPage({ viewport: { width: 1500, height: 900 }, deviceScaleFactor: 3 });
await phone.goto(pathToFileURL(resolve('index.html')).href);
for (const theme of ['light', 'dark']) await phone.locator(`#phone-${theme}`).screenshot({ path: `${IMAGES}/phone-${theme}.png` });
await phone.close();

const shot = async (path, width, height, body, omitBackground = false) => {
  const tab = await browser.newPage({ viewport: { width, height } });
  await tab.setContent(page(body));
  await tab.screenshot({ path, omitBackground });
  await tab.close();
};
for (const [file, size, padding] of [
  ['icon-192.png', 192, 0],
  ['icon-512.png', 512, 0],
  // The system crops these two, so they need full bleed.
  ['icon-maskable-512.png', 512, 0.1],
  ['apple-touch-icon.png', 180, 0.03],
]) {
  await shot(
    `${PUBLIC}/${file}`, size, size,
    `<style>body{background:${padding ? GROUND : 'transparent'}}svg{display:block;width:${size * (1 - 2 * padding)}px;margin:${size * padding}px}</style>${icon}`,
    true,
  );
}
await shot(`${PUBLIC}/social.png`, 1200, 630, renderToStaticMarkup(createElement(Social, { icon })));
await browser.close();
// esbuild's helper process would keep Node alive.
process.exit(0);
