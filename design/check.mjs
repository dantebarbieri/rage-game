// Contrast of every ink, and how far apart the six colors stay under each simulation.
import { readFileSync } from 'node:fs';
import { MATRICES } from './vision.mjs';

const source = readFileSync(new URL('../frontend/src/components/cards/suits.tsx', import.meta.url), 'utf8');
const INK = source.match(/INK = '(#\w+)'/)[1];
const PAPER = source.match(/PAPER = '(#\w+)'/)[1];
const palette = [...source.matchAll(/(\w+): \{ base: '(#\w+)', mid: '(#\w+)', far: '(#\w+)', ink: (?:'(#\w+)'|INK) \}/g)]
  .map(([, name, base, mid, far, ink]) => ({ name, tones: [base, mid, far], ink: ink ?? INK }));
if (palette.length !== 6) throw new Error('Could not read the palette');

const linear = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
  .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
const luminance = (hex) => linear(hex).reduce((sum, c, i) => sum + c * [0.2126, 0.7152, 0.0722][i], 0);
const contrast = (a, b) => {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};
const oklab = ([r, g, b]) => {
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
};

let failed = false;
console.log('Lowest contrast of numbers and marks on any tone of the card');
for (const { name, tones, ink } of palette) {
  const low = Math.min(...tones.map((tone) => contrast(tone, ink)));
  failed ||= low < 4.5;
  console.log(`  ${name.padEnd(8)}${low.toFixed(2)}`);
}
console.log(`  action  ${contrast(INK, PAPER).toFixed(2)}`);

console.log('Closest pairs of grounds, distance in OKLab x 100');
const identity = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
for (const [vision, matrix] of Object.entries({ typical: identity, ...MATRICES })) {
  const seen = palette.map(({ name, tones }) => {
    const rgb = linear(tones[0]);
    return [name, oklab(matrix.map((row) => Math.min(1, Math.max(0, row.reduce((sum, k, i) => sum + k * rgb[i], 0)))))];
  });
  const pairs = seen.flatMap(([a, x], i) => seen.slice(i + 1).map(([b, y]) => [`${a}/${b}`, 100 * Math.hypot(...x.map((v, k) => v - y[k]))]));
  pairs.sort((p, q) => p[1] - q[1]);
  console.log(`  ${vision.padEnd(14)}${pairs.slice(0, 3).map(([pair, d]) => `${pair} ${d.toFixed(1)}`).join(', ')}`);
}
if (failed) process.exit(1);
