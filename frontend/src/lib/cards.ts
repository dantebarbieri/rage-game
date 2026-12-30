import { cardLabel, type CalledWild, type RageCard } from '@/components/cards/playing-card';
import { CARD_COLORS } from '@/components/cards/suits';
import type { CardCode, Color, Named } from '@/types';

const LETTERS = 'ROYGBP';
const ACTIONS = ['Wild', 'Change', 'Out', 'Bonus', 'Mad'];

export function parseCard(code: CardCode): RageCard {
  if (ACTIONS.includes(code)) return { kind: code.toLowerCase() as Exclude<RageCard['kind'], 'number'> };
  return { kind: 'number', color: CARD_COLORS[LETTERS.indexOf(code.at(-1)!)], value: Number(code.slice(0, -1)) };
}

export const cardColor = (code: CardCode): Color | null => {
  const card = parseCard(code);
  return card.kind === 'number' ? card.color : null;
};

export const isAction = (code: CardCode) => ACTIONS.includes(code);

/** What a Wild on the table was called. */
export const calledWild = (named: Named | null | undefined): CalledWild | undefined =>
  named?.number === undefined ? undefined : { color: named.color, number: named.number };

/** "Red 7", or "Wild, called blue 16". */
export const cardName = (code: CardCode, named?: Named | null) => cardLabel(parseCard(code), calledWild(named));

/** The same inside a sentence: "red 7", "Change". */
export function cardInText(code: CardCode, named?: Named | null): string {
  const called = calledWild(named);
  if (called) return `a Wild called ${called.color} ${called.number}`;
  return isAction(code) ? `a${code === 'Out' ? 'n' : ''} ${code}` : cardName(code).toLowerCase();
}

/** "+5", "0" or "-5". */
export const change = (n: number) => (n > 0 ? `+${n}` : `${n}`);

const place = (code: CardCode) => {
  const card = parseCard(code);
  return card.kind === 'number'
    ? CARD_COLORS.indexOf(card.color) * 100 - card.value
    : 1000 + ACTIONS.indexOf(code);
};

/** By color, high cards first, action cards last. */
export const sortHand = (hand: CardCode[]) => [...hand].sort((a, b) => place(a) - place(b));

/** What an action card does, in one sentence. */
export function actionHelp(code: CardCode, chooses: boolean): string | null {
  switch (code) {
    case 'Wild':
      return 'You say its color, and whether it is the highest or the lowest of that color.';
    case 'Change':
      return chooses ? 'You pick a new trump color. It counts at once.' : 'Turns up a new trump color. It counts at once.';
    case 'Out':
      return 'No trump for the rest of the round, unless someone plays a Change.';
    case 'Bonus':
      return 'Whoever wins this trick gets 5 extra points.';
    case 'Mad':
      return 'Whoever wins this trick loses 5 points.';
    default:
      return null;
  }
}
