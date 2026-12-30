/**
 * The game's own numerals and capitals, drawn as strokes 20 wide on a cap height of 100.
 * No font is loaded.
 */
const GLYPHS: Record<string, [width: number, d: string]> = {
  '0': [60, 'M22 10H38L50 22V78L38 90H22L10 78V22Z'],
  '1': [38, 'M28 100V0M28 11L3 25'],
  '2': [60, 'M10 35V22L22 10H38L50 22V39L13 76V90H57'],
  '3': [60, 'M7 24L21 10H38L50 22V38L39 49L50 60V78L38 90H21L7 76M22 49H40'],
  '4': [62, 'M42 100V0M44 6L12 60V71H61'],
  '5': [60, 'M52 10H14V44H37L50 57V77L37 90H21L7 76'],
  '6': [60, 'M51 24L37 10H22L10 22V78L22 90H38L50 78V57L38 45H10'],
  '7': [56, 'M2 10H45V24L21 100'],
  '8': [60, 'M22 10H38L48 20V38L37 49H23L12 38V20ZM23 49H37L50 61V78L38 90H22L10 78V61Z'],
  '9': [60, 'M9 76L23 90H38L50 78V22L38 10H22L10 22V43L22 55H50'],
  '+': [56, 'M28 22V78M0 50H56'],
  '-': [50, 'M0 50H50'],
  T: [54, 'M27 100V10M0 10H54'],
  A: [60, 'M10 100V24L24 10H36L50 24V100M10 64H50'],
  B: [60, 'M10 0V100M10 10H37L48 21V38L37 49H10M37 49L50 61V78L38 90H10'],
  C: [58, 'M50 33V22L38 10H22L10 22V78L22 90H38L50 78V67'],
  D: [60, 'M10 10H35L50 25V75L35 90H10Z'],
  E: [52, 'M52 10H10V90H52M10 50H45'],
  G: [60, 'M50 31V22L38 10H22L10 22V78L22 90H38L50 78V54H29'],
  H: [60, 'M10 0V100M50 0V100M10 50H50'],
  I: [20, 'M10 0V100'],
  L: [50, 'M10 0V90H50'],
  M: [80, 'M10 100V0M70 100V0M12 7L40 58L68 7'],
  N: [62, 'M10 100V0M52 0V100M12 8L50 92'],
  O: [60, 'M22 10H38L50 22V78L38 90H22L10 78V22Z'],
  R: [60, 'M10 100V0M10 10H38L50 22V43L38 55H10M28 57L50 100'],
  S: [60, 'M50 30V22L38 10H22L10 22V38L22 50H38L50 62V78L38 90H22L10 78V70'],
  U: [60, 'M10 0V78L22 90H38L50 78V0'],
  W: [84, 'M9 0L24 88L42 34L60 88L75 0'],
};
const GAP = 11;

function textWidth(text: string, height: number): number {
  const units = [...text].reduce((sum, ch) => sum + (GLYPHS[ch]?.[0] ?? 40) + GAP, -GAP);
  return (units * height) / 100;
}

export interface LetteringProps {
  text: string;
  /** Left edge, or the middle with `centered`. */
  x: number;
  /** Top of the capitals. */
  y: number;
  height: number;
  color: string;
  centered?: boolean;
  /** Horizontal squeeze, 1 for none. */
  squeeze?: number;
  /** Leans the letters forward, in degrees. */
  lean?: number;
}

export function Lettering({
  text,
  x,
  y,
  height,
  color,
  centered,
  squeeze = 1,
  lean = 0,
}: LetteringProps) {
  const k = height / 100;
  let at = 0;
  const letters = [...text].map((ch, i) => {
    const [width, d] = GLYPHS[ch] ?? [40, ''];
    const letter = <path key={i} d={d} transform={`translate(${at})`} />;
    at += width + GAP;
    return letter;
  });
  const left = centered ? x - (textWidth(text, height) * squeeze) / 2 : x;
  const middle = `translate(0 50) skewX(${-lean}) translate(0 -50)`;
  return (
    <g
      transform={`translate(${+left.toFixed(2)} ${y}) scale(${+(k * squeeze).toFixed(4)} ${k})${lean ? middle : ''}`}
      fill="none"
      strokeMiterlimit={3}
    >
      <g stroke={color} strokeWidth={20}>
        {letters}
      </g>
    </g>
  );
}
