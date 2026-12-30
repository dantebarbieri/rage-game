import type { ReactElement } from 'react';
import { PALETTE, type CardColor } from './suits';

/**
 * The picture behind a number. Each color is a force of nature that builds from calm at 0
 * to full strength at 15. Drawn in the card's box of 100 by 140.
 */
type Scene = (value: number, mid: string, far: string) => ReactElement;

const r = (n: number) => +n.toFixed(1);

const flame = (x: number, w: number, h: number) =>
  `M${r(x)} 142C${r(x - w * 0.15)} ${r(142 - h * 0.45)} ${r(x + w * 0.75)} ${r(142 - h * 0.55)} ${r(x + w * 0.45)} ${r(142 - h)}` +
  `C${r(x + w * 1.05)} ${r(142 - h * 0.78)} ${r(x + w * 1.2)} ${r(142 - h * 0.35)} ${r(x + w)} 142Z`;

const fire: Scene = (value, mid, far) => {
  const row = (heights: number[], w: number, from: number, k: number) =>
    heights.map((h, i) => flame(from + i * w * 0.8, w, h * k)).join('');
  const k = 0.2 + (value / 15) * 0.8;
  return (
    <>
      <path d={row([62, 88, 108, 128, 96], 29, -10, k)} fill={mid} />
      <path d={row([40, 58, 46, 74, 62, 44], 23, -6, k)} fill={far} />
    </>
  );
};

const sunrise: Scene = (value, mid, far) => {
  const [cx, cy] = [60, 146 - value * 2.2];
  const rays = 9 + value;
  const reach = 40 + value * 9;
  const step = (Math.PI * 2) / rays;
  let d = '';
  for (let i = 0; i < rays; i++) {
    const a = -Math.PI / 2 + i * step;
    const at = (angle: number) => `${r(cx + reach * Math.cos(angle))} ${r(cy + reach * Math.sin(angle))}`;
    d += `M${r(cx)} ${r(cy)}L${at(a - step / 4)}L${at(a + step / 4)}Z`;
  }
  return (
    <>
      <path d={d} fill={mid} />
      <circle cx={cx} cy={r(cy)} r={r(20 + value * 1.4)} fill={far} />
    </>
  );
};

const bolt = (x: number, length: number, w: number) => {
  const y = (part: number) => r(-4 + length * part);
  return (
    `M${r(x)} -4L${r(x - w * 1.1)} ${y(0.42)}H${r(x - w * 0.1)}L${r(x - w * 1.3)} ${y(1)}` +
    `L${r(x + w * 1.5)} ${y(0.33)}H${r(x + w * 0.5)}L${r(x + w * 1.4)} -4Z`
  );
};

const lightning: Scene = (value, mid, far) => {
  const k = 0.35 + (value / 15) * 0.65;
  const back = [82, 50, 98, 66].slice(0, 1 + Math.floor(value / 4));
  const front = [66, 90, 40].slice(0, Math.floor((value + 2) / 5));
  return (
    <>
      <path d={back.map((x, i) => bolt(x, (150 - i * 16) * k, 13)).join('')} fill={mid} />
      <path d={front.map((x, i) => bolt(x, (132 - i * 22) * k, 9)).join('')} fill={far} />
    </>
  );
};

const leaf = (x: number, y: number, size: number, turn: number) => (
  <path
    key={`${x},${y}`}
    d="M0 0C2-9 14-13 27-7C20 5 8 8 0 0Z"
    transform={`translate(${r(x)} ${r(y)}) rotate(${r(turn)}) scale(${r(size)})`}
  />
);

const thicket: Scene = (value, mid, far) => {
  const vine = (count: number, x0: number, lean: number, size: number, tone: string) => {
    const height = 14 + count * 8;
    const point = (t: number) => [x0 + Math.sin(t * 5 + lean) * 5 + lean * 22 * t, 144 - height * t] as const;
    const path = Array.from({ length: 13 }, (_, i) => point(i / 12).map(r).join(' ')).join('L');
    return (
      <g fill={tone}>
        <path d={`M${path}`} fill="none" stroke={tone} strokeWidth={2.6} strokeLinecap="round" />
        {Array.from({ length: count }, (_, i) => {
          const [x, y] = point((i + 1) / count);
          return leaf(x, y, size, i % 2 ? -28 : 208);
        })}
      </g>
    );
  };
  return (
    <>
      {vine(1 + value, 78, 0.35, 1.1, mid)}
      {value > 2 && vine(Math.round(value * 0.7), 24, -0.2, 1, mid)}
      {vine(1 + Math.round(value * 0.6), 52, 0.15, 1.2, far)}
    </>
  );
};

const swell = (x0: number, y: number, w: number, h: number) => {
  let d = `M${r(x0)} 144V${r(y)}`;
  for (let x = x0; x < 104; x += w) {
    d +=
      `C${r(x + w * 0.3)} ${r(y)} ${r(x + w * 0.35)} ${r(y - h)} ${r(x + w * 0.72)} ${r(y - h)}` +
      `C${r(x + w * 0.98)} ${r(y - h)} ${r(x + w * 1.05)} ${r(y - h * 0.62)} ${r(x + w * 0.93)} ${r(y - h * 0.42)}` +
      `C${r(x + w * 0.84)} ${r(y - h * 0.7)} ${r(x + w * 0.62)} ${r(y - h * 0.5)} ${r(x + w * 0.7)} ${r(y - h * 0.22)}` +
      `C${r(x + w * 0.76)} ${r(y - h * 0.04)} ${r(x + w * 0.9)} ${r(y)} ${r(x + w)} ${r(y)}`;
  }
  return `${d}V144Z`;
};

const sea: Scene = (value, mid, far) => {
  const t = value / 15;
  const w = 36 + t * 20;
  const h = 7 + t * 34;
  const top = 126 - t * 42;
  return (
    <>
      <path d={swell(-20, top, w, h)} fill={mid} />
      <path d={swell(-20 - w / 2, top + 10 + t * 14, w, h * 0.85)} fill={far} />
    </>
  );
};

const whirlwind: Scene = (value, mid, far) => {
  const bands = 2 + Math.round(value * 0.4);
  return (
    <g strokeLinecap="round" fill="none">
      {Array.from({ length: bands }, (_, i) => {
        const y = 129 - i * 8.6;
        const half = 6 + i * 5.8;
        const cx = 58 + Math.sin(i * 0.75) * 6;
        return (
          <path
            key={i}
            d={`M${r(cx - half)} ${r(y - 2)}Q${r(cx)} ${r(y + Math.min(5, half * 0.25))} ${r(cx + half)} ${r(y - 2)}`}
            stroke={i % 2 ? far : mid}
            strokeWidth={5.6}
          />
        );
      })}
    </g>
  );
};

const SCENES: Record<CardColor, Scene> = {
  red: fire,
  orange: sunrise,
  yellow: lightning,
  green: thicket,
  blue: sea,
  purple: whirlwind,
};

export function Scene({ color, value }: { color: CardColor; value: number }) {
  const { mid, far } = PALETTE[color];
  return SCENES[color](value, mid, far);
}
