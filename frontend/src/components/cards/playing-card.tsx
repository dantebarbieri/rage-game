import { memo, type CSSProperties } from 'react';
import { ActionPicture, ActionSign, Pinwheel, type ActionKind } from './actions';
import { CardFrame } from './card-frame';
import { Lettering } from './lettering';
import { Scene } from './scenes';
import { COLOR_NAMES, INK, Mark, PALETTE, PAPER, type CardColor } from './suits';

export type RageCard = { kind: 'number'; color: CardColor; value: number } | { kind: ActionKind };

export interface CalledWild {
  color: CardColor;
  /** Just outside 0 to 15, such as -1 or 16. The card has room for two characters. */
  number: number;
}

export interface PlayingCardProps {
  card: RageCard;
  /** What a played Wild was called. Ignored for other cards. */
  called?: CalledWild;
  /** Skip the accessible name when a parent button already gives it. */
  decorative?: boolean;
  /** Set the width here or in `style`. The height follows at 5 to 7. */
  className?: string;
  style?: CSSProperties;
}

export function cardLabel(card: RageCard, called?: CalledWild): string {
  switch (card.kind) {
    case 'number':
      return `${COLOR_NAMES[card.color]} ${card.value}`;
    case 'wild':
      return called ? `Wild, called ${called.color} ${called.number < 0 ? 'minus ' : ''}${Math.abs(called.number)}` : 'Wild';
    case 'change':
      return 'Change';
    case 'out':
      return 'Out';
    case 'bonus':
      return 'Bonus, plus 5';
    case 'mad':
      return 'Mad, minus 5';
  }
}

/** Middle of what stays visible when another card covers all but the left edge. */
const STRIP = 21;

function NumberFace({ color, value }: { color: CardColor; value: number }) {
  const { ink } = PALETTE[color];
  const text = String(value);
  return (
    <>
      <Scene color={color} value={value} />
      <Lettering text={text} x={67} y={70} height={50} color={ink} centered lean={7} squeeze={text.length > 1 ? 0.84 : 1.05} />
      <CornerNumber text={text} color={ink} />
      <Mark color={color} x={STRIP - 11} y={41} size={22} fill={ink} />
    </>
  );
}

/** Keeps the number and mark of a number card, on a card that is otherwise still a Wild. */
function CalledWildFace({ color, number }: CalledWild) {
  const { ink } = PALETTE[color];
  const text = String(number);
  return (
    <>
      <path d="M0 71H38V140H0Z" fill={INK} />
      <path d="M38 71V140" stroke={PAPER} strokeWidth={2.6} />
      <Pinwheel cx={67} cy={50} radius={23} />
      <Lettering text={text} x={67} y={82} height={46} color={ink} centered squeeze={text.length > 1 ? 0.88 : 1.05} />
      <CornerNumber text={text} color={ink} />
      <Mark color={color} x={STRIP - 11} y={42} size={22} fill={ink} />
      <Pinwheel cx={STRIP} cy={84.5} radius={11} />
      <Word text="WILD" from={100} color={PAPER} height={13} />
    </>
  );
}

function CornerNumber({ text, color }: { text: string; color: string }) {
  return <Lettering text={text} x={STRIP} y={8} height={29} color={color} centered squeeze={text.length > 1 ? 0.85 : 1.05} />;
}

function ActionFace({ kind }: { kind: ActionKind }) {
  const ink = kind === 'bonus' ? INK : PAPER;
  const sign = kind === 'bonus' ? '+5' : kind === 'mad' ? '-5' : null;
  return (
    <>
      <ActionPicture kind={kind} />
      {sign ? (
        <Lettering text={sign} x={STRIP} y={10} height={24} color={ink} centered squeeze={0.88} />
      ) : (
        <ActionSign kind={kind as 'wild' | 'change' | 'out'} cx={STRIP} cy={22} />
      )}
      <Word text={kind.toUpperCase()} from={43} color={ink} />
    </>
  );
}

/** Reads downward inside the strip. */
function Word({ text, from, color, height = 15 }: { text: string; from: number; color: string; height?: number }) {
  return (
    <g transform={`translate(${STRIP + height / 2} ${from}) rotate(90)`}>
      <Lettering text={text} x={0} y={0} height={height} color={color} />
    </g>
  );
}

export const PlayingCard = memo(function PlayingCard({
  card,
  called,
  decorative,
  className,
  style,
}: PlayingCardProps) {
  const wild = card.kind === 'wild' ? called : undefined;
  const color = card.kind === 'number' ? card.color : wild?.color;
  const ground = color ? PALETTE[color].base : card.kind === 'bonus' ? PAPER : INK;
  return (
    <CardFrame ground={ground} label={decorative ? undefined : cardLabel(card, wild)} className={className} style={style}>
      {card.kind === 'number' ? (
        <NumberFace color={card.color} value={card.value} />
      ) : wild ? (
        <CalledWildFace {...wild} />
      ) : (
        <ActionFace kind={card.kind} />
      )}
    </CardFrame>
  );
});
