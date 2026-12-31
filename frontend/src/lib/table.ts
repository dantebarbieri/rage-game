/** What a table looks like in words. Rules and scores come from the engine. */
import { cardColor, cardInText } from '@/lib/cards';
import type { Color, GameView, PublicPlay } from '@/types';

/** Everyone in turn order, starting after the viewer, who comes last. */
export function seatOrder(view: GameView): number[] {
  const players = view.player_names.length;
  const first = view.viewer === null ? 0 : view.viewer + 1;
  return Array.from({ length: players }, (_, i) => (first + i) % players);
}

export const isPlaying = (view: GameView) => view.phase !== 'round_over' && view.phase !== 'game_over';

export const possessive = (name: string) =>
  name === 'You' ? 'Your' : name.endsWith('s') ? `${name}'` : `${name}'s`;

export const listNames = (names: string[]) =>
  names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;

export const nameOf = (view: GameView, player: number) => (player === view.viewer ? 'You' : view.player_names[player]);

/** A player's place in the order of the first trick, from 1. */
export const place = (view: GameView, player: number) => {
  const players = view.player_names.length;
  return ((player - view.leader + players) % players) + 1;
};

/** What the viewer does in the first trick, such as "You play 3rd". */
export function yourPlace(view: GameView): string {
  const players = view.player_names.length;
  const at = place(view, view.viewer!);
  if (at === 1) return 'You start';
  if (at === players) return 'You play last';
  return at > 2 && at === players - 1 ? 'You play second to last' : `You play ${ordinal(at)}`;
}

/** The same for a seat. */
export function placeWord(view: GameView, player: number): string {
  const at = place(view, player);
  return at === 1 ? 'Starts' : `Plays ${at === view.player_names.length ? 'last' : ordinal(at)}`;
}

const ordinal = (n: number) => `${n}${['th', 'st', 'nd', 'rd'][n] ?? 'th'}`;
const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? '' : 's'}`;
export const tricks = (n: number) => plural(n, 'trick');
export const points = (n: number) => `${n} ${Math.abs(n) === 1 ? 'point' : 'points'}`;

export type Standing = 'need' | 'made' | 'over';

/** Where a player is with their bid, and the same in two or three words. */
export function standing(bid: number, won: number): { kind: Standing; text: string } {
  if (won === bid) return { kind: 'made', text: 'made it' };
  return won < bid ? { kind: 'need', text: `needs ${bid - won}` } : { kind: 'over', text: `${won - bid} over` };
}

/** The cards on the table, or the finished trick that is still shown. */
export interface ShownTrick {
  plays: PublicPlay[];
  led: Color | null;
  trump: Color | null;
  /** Who wins as it lies, or who won. */
  winner: number | null;
  done: boolean;
  bonus: number;
  mad: number;
}

export function shownTrick(view: GameView, held: number | null): ShownTrick {
  const old = held === null ? undefined : view.tricks[held];
  const { plays, led, trump, winner } = old ?? { ...view, plays: view.trick, winner: view.winning };
  const count = (card: string) => plays.filter((p) => p.card === card).length;
  return { plays, led, trump, winner, done: !!old, bonus: count('Bonus'), mad: count('Mad') };
}

/** Why a finished trick went to its first card or to nobody, or null for any other trick. */
export function oddEnding({ led, winner }: { led: Color | null; winner: number | null }): string | null {
  if (led) return null;
  return winner === null ? 'Only action cards, so they are discarded.' : 'Only action cards, so the first card wins.';
}

/** The tricks of the round: "10 tricks", or "at most 10 tricks" where some may be discarded. */
export const tricksToWin = (view: GameView) =>
  view.rules.action_tricks === 'nobody' ? `at most ${tricks(view.hand_size)}` : tricks(view.hand_size);

/** Cards of the hand that may be played now. */
export const playable = (view: GameView): Set<string> =>
  new Set(view.choices.filter((c) => c.legal).map((c) => c.card));

/** Why a card cannot be played by the rules. */
export function whyNot(view: GameView): string {
  return view.led ? `You have ${view.led}, so you must play ${view.led}.` : 'You cannot play this card now.';
}

/** What to do on one's turn to play. */
export function playAdvice(view: GameView): string {
  const may = playable(view);
  const free = view.hand?.every((card) => may.has(card));
  if (!view.led) return view.trick.length === 0 ? 'You go first. Play any card.' : 'No color was led yet. Play any card.';
  if (!free) return [...may].some((c) => cardColor(c) === null) ? `Play ${view.led}, or an action card that is lit.` : `You must play ${view.led}.`;
  const has = view.hand?.some((card) => cardColor(card) === view.led);
  return has ? `Play ${view.led}.` : `You have no ${view.led}. Play any card.`;
}

export const describePlay = (view: GameView, play: PublicPlay) =>
  play.card === null
    ? `${nameOf(view, play.player)} took a card back`
    : `${nameOf(view, play.player)} played ${cardInText(play.card, play.named)}`;

export interface News {
  key: string;
  /** The short version, in big letters. */
  title: string;
  text: string;
  color?: Color | null;
}

const trumpNow = (trump: Color | null) => (trump ? `Trump is ${trump}` : 'No trump');

/** What a card did to the table, if anything. */
export function effect(view: GameView, play: PublicPlay): Omit<News, 'key'> | null {
  const who = nameOf(view, play.player);
  switch (play.card) {
    case 'Change':
      return { title: `Trump is now ${play.trump_after}`, text: `${who} played a Change.`, color: play.trump_after };
    case 'Out':
      return { title: 'No trump', text: `${who} played an Out. No trump until a Change.`, color: null };
    case 'Bonus':
      return { title: '+5 for this trick', text: `${who} played a Bonus. The winner of this trick gets 5 points.` };
    case 'Mad':
      return { title: '-5 for this trick', text: `${who} played a Mad. The winner of this trick loses 5 points.` };
    case 'Wild':
      return play.named
        ? {
            title: `Wild: ${play.named.color} ${play.named.number}`,
            text: `${who} made the Wild the ${play.named.number! > 0 ? 'highest' : 'lowest'} ${play.named.color} card.`,
            color: play.named.color,
          }
        : null;
    default:
      return null;
  }
}

/** How a challenge came out, for anyone to know. */
export function verdict(view: GameView, play: PublicPlay, trump?: Color | null): Omit<News, 'key'> | null {
  if (play.challenged_by === null || play.answer === null) return null;
  const { viewer } = view;
  const by = play.challenged_by;
  const mine = by === viewer;
  const caught = play.player === viewer;
  const accuser = nameOf(view, by);
  const accused = nameOf(view, play.player);
  const values = view.challenge_values;
  const pays = `${accuser} ${mine ? 'get' : 'gets'} ${points(values.right)}. ${accused} ${caught ? 'lose' : 'loses'} ${values[play.answer]} and ${caught ? 'play' : 'plays'} another card.`;
  const undone = trump === undefined ? '' : ` ${trumpNow(trump)} again.`;
  if (play.answer === 'gave_in') {
    return { title: `${accused} gave in`, text: `${caught ? 'Your' : 'The'} hand stays hidden. ${pays}${undone}` };
  }
  const seen = caught ? `Only ${accuser} saw your hand.` : mine ? 'Only you saw the hand.' : `Only ${accuser} saw the hand.`;
  if (play.returned) {
    return { title: `${accused} ${caught ? 'were' : 'was'} caught`, text: `${seen} ${pays}${undone}` };
  }
  return {
    title: `${accuser} ${mine ? 'were' : 'was'} wrong`,
    text: `${caught ? 'Your card' : `${possessive(accused)} card`} was allowed. ${seen} ${accuser} ${mine ? 'lose' : 'loses'} ${points(values.wrong)}.`,
  };
}

/** Challenges of the present trick, or of the one before if this has not started, in which a hand was shown. */
export function shownHands(view: GameView): { key: string; challenger: number; target: number }[] {
  const at = view.trick.length > 0 ? view.tricks.length : view.tricks.length - 1;
  const plays = view.trick.length > 0 ? view.trick : (view.tricks.at(-1)?.plays ?? []);
  return plays.flatMap((p) =>
    p.answer === 'shown' && p.challenged_by !== null
      ? [{ key: `${view.round}-${at}-${p.player}`, challenger: p.challenged_by, target: p.player }]
      : [],
  );
}

const placed = (view: GameView) => {
  const plays = new Map<string, PublicPlay>();
  [...view.tricks.map((t) => t.plays), view.trick].forEach((trick, at) =>
    trick.forEach((play) => plays.set(`${view.round}-${at}-${play.player}`, play)),
  );
  return plays;
};

/** What changed between two looks at the same round that deserves a mention, oldest first. */
export function newsBetween(before: GameView, now: GameView): News[] {
  if (before.round !== now.round) return [];
  const old = placed(before);
  const news: News[] = [];
  for (const [key, play] of placed(now)) {
    const was = old.get(key);
    if (play.challenged_by !== null && play.answer === null && (was?.challenged_by ?? null) === null) {
      // The two of them read it in the strip.
      if (play.player === now.viewer || play.challenged_by === now.viewer) continue;
      news.push({
        key: `${key}-asked`,
        title: `${now.player_names[play.challenged_by]} challenges ${now.player_names[play.player]}`,
        text: 'Show the hand, or give in?',
      });
    }
    // Whoever is shown a hand reads the verdict beside it.
    const beside = play.answer === 'shown' && play.challenged_by === now.viewer;
    if (play.answer !== null && (was?.answer ?? null) === null && !beside) {
      const undone = play.returned && before.trump !== now.trump && now.trick.length > 0 ? now.trump : undefined;
      news.push({ key: `${key}-challenge`, ...verdict(now, play, undone)! });
    }
    if (play.card !== null && play.card !== was?.card) {
      const what = effect(now, play);
      if (what) news.push({ key: `${key}-${play.card}${play.returned ? '-2' : ''}`, ...what });
    }
  }
  return news;
}
