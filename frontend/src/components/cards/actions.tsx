import { Lettering } from './lettering';
import { CARD_COLORS, INK, Mark, PALETTE, PAPER } from './suits';

export type ActionKind = 'wild' | 'change' | 'out' | 'bonus' | 'mad';

const r = (n: number) => +n.toFixed(2);
const at = (cx: number, cy: number, radius: number, degrees: number) => {
  const a = ((degrees - 90) * Math.PI) / 180;
  return `${r(cx + radius * Math.cos(a))} ${r(cy + radius * Math.sin(a))}`;
};

/** Six curved blades, one for each color. */
export function Pinwheel({ cx, cy, radius, marks }: { cx: number; cy: number; radius: number; marks?: boolean }) {
  const blade = (i: number) => {
    const p = (part: number, turn: number) => at(cx, cy, radius * part, i * 60 + turn);
    return `M${r(cx)} ${r(cy)}Q${p(0.62, -8)} ${p(1, 14)}Q${p(1, 46)} ${p(0.76, 74)}Q${p(0.5, 54)} ${r(cx)} ${r(cy)}Z`;
  };
  return (
    <>
      <path d={CARD_COLORS.map((_, i) => blade(i)).join('')} fill={PAPER} stroke={PAPER} strokeWidth={radius * 0.16} strokeLinejoin="round" />
      {CARD_COLORS.map((color, i) => {
        const a = i * 60;
        const [mx, my] = at(cx, cy, radius * 0.63, a + 40).split(' ').map(Number) as [number, number];
        const size = radius * 0.31;
        return (
          <g key={color}>
            <path d={blade(i)} fill={PALETTE[color].base} />
            {marks && <Mark color={color} x={mx - size / 2} y={my - size / 2} size={size} fill={PALETTE[color].ink} />}
          </g>
        );
      })}
    </>
  );
}

function Segment({ cx, cy, radius, width, from, to, stroke }: Record<'cx' | 'cy' | 'radius' | 'width' | 'from' | 'to', number> & { stroke: string }) {
  return (
    <path
      d={`M${at(cx, cy, radius, from)}A${radius} ${radius} 0 0 1 ${at(cx, cy, radius, to)}`}
      fill="none"
      stroke={stroke}
      strokeWidth={width}
    />
  );
}

/** Two arrows chasing each other. `colors` runs clockwise, three for each arrow. */
function Arrows({ cx, cy, radius, width, colors }: Record<'cx' | 'cy' | 'radius' | 'width', number> & { colors: string[] }) {
  const head = width * 1.15;
  return (
    <>
      {[0, 180].map((turn) => {
        const set = colors.slice(turn ? 3 : 0, turn ? 6 : 3);
        return (
          <g key={turn} transform={`rotate(${turn} ${cx} ${cy})`}>
            {set.map((stroke, i) => (
              <Segment key={i} {...{ cx, cy, radius, width, stroke }} from={8 + i * 42} to={8 + i * 42 + (i < 2 ? 43 : 42)} />
            ))}
            <path
              d={`M${at(cx, cy, radius - head, 133)}L${at(cx, cy, radius + head, 133)}L${at(cx, cy, radius, 133 + (head / radius) * 78)}Z`}
              fill={set[2]}
            />
          </g>
        );
      })}
    </>
  );
}

/** The small sign in the corner, centered on (cx, cy) and about 27 across. */
export function ActionSign({ kind, cx, cy }: { kind: 'wild' | 'change' | 'out'; cx: number; cy: number }) {
  if (kind === 'wild') {
    return <Pinwheel cx={cx} cy={cy} radius={14} />;
  }
  if (kind === 'change') return <Arrows {...{ cx, cy }} radius={10} width={5} colors={Array(6).fill(PAPER)} />;
  return (
    <g fill="none" stroke={PAPER} strokeWidth={5}>
      <circle cx={cx} cy={cy} r={11} />
      <path d={`M${cx - 7.8} ${cy + 7.8}L${cx + 7.8} ${cy - 7.8}`} />
    </g>
  );
}

const CX = 65;
const CY = 90;
const DRAINED = '#5d5470';

export function ActionPicture({ kind }: { kind: ActionKind }) {
  switch (kind) {
    case 'wild':
      return <Pinwheel cx={CX} cy={CY} radius={29} marks />;
    case 'change':
      return <Arrows cx={CX} cy={CY} radius={20} width={9.5} colors={CARD_COLORS.map((color) => PALETTE[color].base)} />;
    case 'out':
      return (
        <>
          {CARD_COLORS.map((color, i) => {
            const [x, y] = at(CX, CY, 16.5, i * 60 + 15).split(' ').map(Number) as [number, number];
            return <Mark key={color} color={color} x={x - 5.5} y={y - 5.5} size={11} fill={DRAINED} />;
          })}
          <g fill="none" stroke={PAPER} strokeWidth={6}>
            <circle cx={CX} cy={CY} r={26.5} />
            <path d={`M${CX - 18.7} ${CY + 18.7}L${CX + 18.7} ${CY - 18.7}`} stroke={INK} strokeWidth={14} />
            <path d={`M${CX - 18.7} ${CY + 18.7}L${CX + 18.7} ${CY - 18.7}`} />
          </g>
        </>
      );
    case 'bonus':
      return (
        <>
          {CARD_COLORS.map((color, i) => (
            <path
              key={color}
              d={`M${CX - 27 + i * 4} 97V88A${27 - i * 4} ${27 - i * 4} 0 0 1 ${CX + 27 - i * 4} 88V97`}
              fill="none"
              stroke={PALETTE[color].base}
              strokeWidth={4.2}
            />
          ))}
          <Lettering text="+5" x={CX} y={104} height={25} color={INK} centered />
        </>
      );
    case 'mad':
      return (
        <>
          <path transform="translate(-2)" d="M52 86L49 97M64 86L61 97M76 86L73 97M88 86L85 97" stroke="#a79cc0" strokeWidth={3.2} strokeLinecap="round" />
          <path
            transform="translate(-2)"
            d="M50 86C41 86 37 79 39 73C41 67 45 65 50 66C50 55 58 50 66 52C72 44 85 47 86 58C93 59 97 65 96 72C95 81 90 86 83 86Z"
            fill="#7d7199"
          />
          <Lettering text="-5" x={CX} y={104} height={25} color={PAPER} centered />
        </>
      );
  }
}
