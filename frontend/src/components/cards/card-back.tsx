import type { CSSProperties } from 'react';
import { CardFrame } from './card-frame';
import { PALETTE, PAPER } from './suits';

const GROUND = '#2a1c3d';

const zigzag = (y: number) =>
  `M-6 ${y}` + Array.from({ length: 8 }, (_, i) => `L${8 + i * 14} ${i % 2 ? y : y - 11}`).join('');

/** Looks the same upside down. */
export function CardBack({
  className,
  style,
  decorative,
}: {
  className?: string;
  style?: CSSProperties;
  decorative?: boolean;
}) {
  return (
    <CardFrame ground={GROUND} label={decorative ? undefined : 'Face-down card'} className={className} style={style}>
      <path
        d={Array.from({ length: 13 }, (_, i) => zigzag(4 + i * 13)).join('')}
        fill="none"
        stroke="#3d2a57"
        strokeWidth={4.5}
      />
      <rect x={27} y={39} width={46} height={62} rx={7} fill={PAPER} transform="rotate(-9 50 70)" />
      <path
        d="M65 31L32 75H47L35 109L68 65H53Z"
        fill={PALETTE.yellow.base}
        stroke={GROUND}
        strokeWidth={10}
        strokeLinejoin="round"
        paintOrder="stroke"
      />
    </CardFrame>
  );
}
