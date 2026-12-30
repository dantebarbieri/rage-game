export const CARD_COLORS = ['red', 'orange', 'yellow', 'green', 'blue', 'purple'] as const;
export type CardColor = (typeof CARD_COLORS)[number];

export interface Palette {
  /** The card's ground. */
  base: string;
  /** Two tones of the picture. `ink` keeps a contrast of 4.5 on each. */
  mid: string;
  far: string;
  /** Numbers and marks. */
  ink: string;
}

export const INK = '#1b1226';
export const PAPER = '#fff7e6';

export const PALETTE: Record<CardColor, Palette> = {
  red: { base: '#cb1630', mid: '#a80d24', far: '#89061a', ink: '#ffffff' },
  orange: { base: '#ff8412', mid: '#ff9d3f', far: '#ffb871', ink: INK },
  yellow: { base: '#ffd919', mid: '#fff08c', far: '#fffbe0', ink: INK },
  green: { base: '#06744f', mid: '#045a3d', far: '#02402b', ink: '#ffffff' },
  blue: { base: '#1b70de', mid: '#0a5ab0', far: '#074587', ink: '#ffffff' },
  purple: { base: '#5b2a9d', mid: '#7340b8', far: '#3d1571', ink: '#ffffff' },
};

export const COLOR_NAMES: Record<CardColor, string> = {
  red: 'Red',
  orange: 'Orange',
  yellow: 'Yellow',
  green: 'Green',
  blue: 'Blue',
  purple: 'Purple',
};

/** What each color's mark shows, for legends and help. */
export const MARK_NAMES: Record<CardColor, string> = {
  red: 'flame',
  orange: 'sun',
  yellow: 'lightning',
  green: 'leaf',
  blue: 'wave',
  purple: 'whirlwind',
};

/** Marks in a box of 24 by 24. */
const MARKS: Record<CardColor, string> = {
  red: 'M13 .5C13.5 6 20.5 8.5 20.5 15.300C20.5 20.2 16.8 23.5 12 23.500S3.5 20.2 3.5 15.500C3.5 11.8 5.6 9.8 6.3 6.200C8.2 7.2 9.2 8.7 9.5 10.600C11.7 8 13.3 4.5 13 .5ZM12.3 13C12 15.5 8.8 16.3 8.8 19C8.8 20.7 10.2 21.7 12 21.700S15.3 20.6 15.3 18.700C15.3 16.5 12.9 15.5 12.3 13Z',
  orange:
    'M12 6.4A5.6 5.6 0 1 0 12 17.6A5.6 5.6 0 1 0 12 6.4ZM12.0 0.1L14.6 5.1L9.4 5.1ZM20.4 3.6L18.7 8.9L15.1 5.3ZM23.9 12.0L18.9 14.6L18.9 9.4ZM20.4 20.4L15.1 18.7L18.7 15.1ZM12.0 23.9L9.4 18.9L14.6 18.9ZM3.6 20.4L5.3 15.1L8.9 18.7ZM0.1 12.0L5.1 9.4L5.1 14.6ZM3.6 3.6L8.9 5.3L5.3 8.9Z',
  yellow: 'M15.5 0L3 13.800H10.300L7.5 24L21 9.300H13.300Z',
  green:
    'M2 22.800C-.5 9.5 7 1.5 22.8 1.200C23.3 16.5 16 23.5 5.6 20.800C8.8 15.3 12.5 11.2 17 7.800C11.3 10.6 6.5 15.2 3.7 22.800Z',
  blue: 'M.5 21.500C1.5 10 7.5 2.8 15 2.800C20.5 2.8 23.8 6.8 23.3 11.300C21.5 8.6 17.5 8.7 16.5 11.600C15.3 15.5 18.5 19.5 23.5 21.500Z',
  purple:
    'M3.3 1.500H20.700A2 2 0 0 1 20.7 5.500H3.300A2 2 0 0 1 3.3 1.500ZM6.3 7.400H19.700A2 2 0 0 1 19.7 11.400H6.300A2 2 0 0 1 6.3 7.400ZM7.5 13.300H15.500A2 2 0 0 1 15.5 17.300H7.500A2 2 0 0 1 7.5 13.300ZM11 19.200H13.500A2 2 0 0 1 13.5 23.200H11A2 2 0 0 1 11 19.200Z',
};

/** A mark inside another SVG. */
export function Mark({ color, x, y, size, fill }: { color: CardColor; x: number; y: number; size: number; fill: string }) {
  return (
    <path
      d={MARKS[color]}
      transform={`translate(${+x.toFixed(2)} ${+y.toFixed(2)}) scale(${+(size / 24).toFixed(4)})`}
      fill={fill}
      fillRule="evenodd"
    />
  );
}

/** A color's mark on its own, in the color of the text around it. */
export function SuitIcon({
  color,
  className,
  decorative,
}: {
  color: CardColor;
  className?: string;
  decorative?: boolean;
}) {
  return (
    <svg
      viewBox="0 0 24 24"
      className={className}
      {...(decorative ? { 'aria-hidden': true } : { role: 'img', 'aria-label': COLOR_NAMES[color] })}
    >
      <Mark color={color} x={0} y={0} size={24} fill="currentColor" />
    </svg>
  );
}
