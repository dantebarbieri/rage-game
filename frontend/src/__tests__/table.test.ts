import { readFileSync } from 'node:fs';
import { parts } from '@/components/game/results';
import { TRICKS } from '@/components/rules/trick-quiz';
import { handLayout, minSeatHeight, seatGrid } from '@/lib/board-size';
import { parseCard, sortHand } from '@/lib/cards';
import { caughtCost } from '@/lib/challenge-values';
import { gameInfo, loadEngine, LocalGame, ruleInfo } from '@/lib/engine';
import { newsBetween, oddEnding, placeWord, possessive, seatOrder, shownHands, shownTrick, standing, verdict, whyNot, yourPlace } from '@/lib/table';
import type { GameView, PublicPlay, Seat } from '@/types';

beforeAll(() => loadEngine(readFileSync('pkg/rage_wasm_bg.wasm')));

const bots = (...names: string[]): Seat[] => names.map((strategy, i) => ({ name: `P${i}`, strategy }));
const CHALLENGES = () => ({ ...gameInfo().defaults, ruleset: 'challenges' as const });

/** Every state of a bot game, as one player sees it. */
function* states(game: LocalGame, viewer: number | null) {
  for (;;) {
    const view = game.view(viewer);
    yield view;
    if (view.phase === 'game_over') return;
    if (!game.botAct()) game.act({ type: 'continue_to_next_round' });
  }
}

test('a round’s points are taken apart without a rest', () => {
  for (const scoring of ['miss_costs_five', 'classic'] as const) {
    const game = LocalGame.create({ ...CHALLENGES(), scoring }, bots('Fibber', 'Skeptic', 'Random', 'Steady'), 3);
    const end = [...states(game, null)].at(-1)!;
    const rows = end.results.flat();
    expect(rows).toHaveLength(40);
    expect(rows.some((r) => r.challenge_points !== 0)).toBe(true);
    for (const row of rows) {
      const list = parts(row);
      expect(list.reduce((sum, p) => sum + p.points, 0)).toBe(row.points);
      if (scoring === 'miss_costs_five') expect(list[0].points).toBe(row.bid === row.tricks ? 10 : -5);
    }
  }
});

test('the quiz has the right answers', () => {
  for (const { trump, led, cards, winner } of TRICKS) {
    const strength = cards.map(({ card, named }) => {
      const parsed = parseCard(card);
      const color = named?.color ?? (parsed.kind === 'number' ? parsed.color : null);
      const value = named?.number ?? (parsed.kind === 'number' ? parsed.value : 0);
      return color === null ? -100 : color === trump ? 100 + value : color === led ? value : -100;
    });
    expect(strength.indexOf(Math.max(...strength))).toBe(winner);
  }
});

test('a view never tells others whether a card broke the rules', () => {
  let gaveIn = 0;
  const games = Array.from({ length: 40 }, (_, seed) =>
    LocalGame.create(CHALLENGES(), bots('Fibber', 'Random', 'Skeptic', 'Fibber'), seed),
  );
  for (const view of games.flatMap((game) => [...states(game, 2)])) {
    for (const play of view.trick) {
      if (play.player === 2 || !play.suspicious) continue;
      if (play.answer === null) expect(play.legal).toBeNull();
      if (play.answer !== 'gave_in') continue;
      gaveIn += 1;
      expect(play.returned!.legal).toBeNull();
      const { title, text } = verdict(view, play)!;
      expect(title + text).not.toMatch(/legal|allowed|rules|lie/);
    }
  }
  expect(gaveIn).toBeGreaterThan(0);
});

test('the words for a challenge take every amount from the engine', () => {
  const game = LocalGame.create(CHALLENGES(), bots('Steady', 'Steady', 'Steady'), 1);
  const values = { shown: 11, gave_in: 12, right: 13, wrong: 14 };
  const view: GameView = { ...game.view(0), challenge_values: values };
  const play = {
    player: 1,
    card: '4R',
    named: null,
    challenged_by: 0,
    answer: 'shown',
    returned: { card: '5B', named: null, legal: false },
  } as unknown as PublicPlay;
  expect(verdict(view, play)).toEqual({
    title: 'P1 was caught',
    text: 'Only you saw the hand. You get 13 points. P1 loses 11 and plays another card.',
  });
  expect(verdict(view, { ...play, answer: 'gave_in' })!.text).toContain('P1 loses 12');
  expect(verdict(view, { ...play, returned: null })).toMatchObject({ title: 'You were wrong' });
  expect(verdict(view, { ...play, returned: null })!.text).toContain('You lose 14 points.');
  expect(verdict(view, { ...play, answer: null, returned: null })).toBeNull();
  expect(verdict({ ...view, viewer: 1 }, play)!.title).toBe('You were caught');
  expect(caughtCost(values)).toBe('11 or 12');
  expect(caughtCost({ ...values, gave_in: 11 })).toBe('11');
  expect(ruleInfo(CHALLENGES()).challenge_values.right).toBeGreaterThan(0);
});

test('news is told once, and a shown hand only to the challenger', () => {
  const game = LocalGame.create(CHALLENGES(), bots('Fibber', 'Skeptic', 'Fibber', 'Skeptic'), 8);
  const seen = new Set<string>();
  let before: GameView | null = null;
  let shown = 0;
  for (const view of states(game, 1)) {
    if (before)
      for (const { key } of newsBetween(before, view)) {
        expect(seen.has(key)).toBe(false);
        seen.add(key);
      }
    for (const { challenger, target } of shownHands(view)) {
      shown += 1;
      if (challenger === 1) expect(view.seen_hands[target]).not.toBeNull();
    }
    before = view;
  }
  expect(shown).toBeGreaterThan(0);
  expect([...seen].some((k) => k.endsWith('-challenge'))).toBe(true);
});

test('a finished trick can still be shown, with what it was worth', () => {
  const game = LocalGame.create(gameInfo().defaults, bots('Steady', 'Steady', 'Steady'), 2);
  const view = [...states(game, 0)].find((v) => v.tricks.length === 1)!;
  expect(shownTrick(view, null)).toMatchObject({ done: false, plays: view.trick });
  const held = shownTrick(view, 0);
  expect(held).toMatchObject({ done: true, winner: view.tricks[0].winner });
  expect(held.plays).toHaveLength(3);
});

test('the order shown while bidding is the order of play', () => {
  const words = ['You start', 'You play 2nd', 'You play second to last', 'You play last'];
  const game = LocalGame.create(gameInfo().defaults, bots('Steady', 'Steady', 'Steady', 'Steady'), 4);
  const seen = new Set<number>();
  let said: string[] = [];
  let mine = '';
  for (const view of states(game, 1)) {
    if (view.phase === 'bid') {
      said = view.player_names.map((_, player) => placeWord(view, player));
      mine = yourPlace(view);
    }
    if (view.tricks.length === 1 && view.trick.length === 0) {
      const order = view.tricks[0].plays.map((p) => p.player);
      expect(order.map((player) => said[player])).toEqual(['Starts', 'Plays 2nd', 'Plays 3rd', 'Plays last']);
      expect(mine).toBe(words[order.indexOf(1)]);
      seen.add(order.indexOf(1));
    }
  }
  expect(seen.size).toBe(4);
  const view = { viewer: 1, leader: 0, player_names: ['a', 'b', 'c'] } as unknown as GameView;
  expect(yourPlace(view)).toBe('You play 2nd');
  expect(yourPlace({ ...view, player_names: ['a', 'b'] })).toBe('You play last');
});

test('a trick of action cards is explained, and can go to nobody', () => {
  for (const action_tricks of ['first_card', 'nobody'] as const) {
    let odd = 0;
    for (let seed = 0; seed < 12; seed += 1) {
      const game = LocalGame.create({ ...gameInfo().defaults, action_tricks }, bots('Steady', 'Counter'), seed);
      for (const view of states(game, 0)) {
        if (view.phase !== 'round_over' && view.phase !== 'game_over') continue;
        for (const trick of view.tricks) {
          const blank = trick.plays.every((p) => ['Out', 'Change', 'Bonus', 'Mad'].includes(p.card!));
          expect(oddEnding(trick) !== null).toBe(blank);
          if (blank) expect(trick.winner).toBe(action_tricks === 'nobody' ? null : trick.leader);
          odd += Number(blank);
        }
        const won = view.tricks_won.reduce((a, b) => a + b, 0);
        expect(won).toBe(view.tricks.filter((t) => t.winner !== null).length);
      }
    }
    expect(odd).toBeGreaterThan(3);
  }
});

test('words', () => {
  expect(standing(3, 2)).toEqual({ kind: 'need', text: 'needs 1' });
  expect(standing(3, 3).kind).toBe('made');
  expect(standing(0, 2)).toEqual({ kind: 'over', text: '2 over' });
  expect([possessive('You'), possessive('Bo'), possessive('Chris')]).toEqual(['Your', "Bo's", "Chris'"]);
  const view = { viewer: 2, player_names: ['a', 'b', 'c', 'd'], led: 'green' } as unknown as GameView;
  expect(seatOrder(view)).toEqual([3, 0, 1, 2]);
  expect(whyNot(view)).toBe('You have green, so you must play green.');
});

test('a hand is sorted by color, action cards last', () => {
  expect(sortHand(['Wild', '3P', '7R', '12R', '0Y'])).toEqual(['12R', '7R', '0Y', '3P', 'Wild']);
});

test('ten cards leave a finger its space, in one row where that is possible', () => {
  for (const width of [304, 374, 414, 800]) {
    const { rows, places, card } = handLayout(10, width, 96);
    expect(rows).toBe(width < 354 ? 2 : 1);
    const row = places.filter((p) => p.y === 0);
    for (let i = 1; i < row.length; i += 1) expect(row[i].x - row[i - 1].x).toBeGreaterThanOrEqual(32);
    for (const { x } of places) {
      expect(x).toBeGreaterThanOrEqual(0);
      expect(x + card).toBeLessThanOrEqual(width + 0.01);
    }
  }
});

test('the seats fill the space without outgrowing it', () => {
  for (const [players, width, height] of [[2, 374, 300], [4, 374, 320], [8, 374, 340], [8, 304, 230], [8, 430, 300], [8, 1000, 460]]) {
    const { columns, card } = seatGrid(players, width, Math.max(height, minSeatHeight(players, width)));
    const rows = Math.ceil(players / columns);
    expect(card).toBeGreaterThanOrEqual(44);
    expect(columns * (card + 8) + 6 * (columns - 1)).toBeLessThanOrEqual(width + 1);
    expect(rows * (card * 1.4 + 48) + 6 * (rows - 1)).toBeLessThanOrEqual(Math.max(height, minSeatHeight(players, width)) + 1);
  }
});
