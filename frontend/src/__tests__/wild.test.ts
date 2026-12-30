import { readFileSync } from 'node:fs';
import { gameInfo, loadEngine, LocalGame } from '@/lib/engine';
import { wildOutcome } from '@/lib/wild';
import type { GameView, RuleOptions, Seat } from '@/types';

beforeAll(() => loadEngine(readFileSync('pkg/rage_wasm_bg.wasm')));

const seats: Seat[] = ['Random', 'Steady', 'Random', 'Monk'].map((strategy, i) => ({ name: `P${i}`, strategy }));

/** The same position with people in every seat, who can be told what to do. */
function copy(game: LocalGame) {
  const save = JSON.parse(game.save());
  return LocalGame.load(JSON.stringify({ ...save, seats: seats.map((s) => ({ ...s, strategy: null })) }));
}

function check(rules: Partial<RuleOptions>, games: number) {
  const seen = new Map<string, number>();
  const count = (kind: string) => seen.set(kind, (seen.get(kind) ?? 0) + 1);
  for (let seed = 0; seed < games; seed += 1) {
    const game = LocalGame.create({ ...gameInfo().defaults, ...rules }, seats, seed);
    for (;;) {
      const { phase, current_player: player } = game.view(null);
      if (phase === 'game_over') break;
      const view = player === null ? null : game.view(player);
      for (const { card, named } of view?.choices ?? []) {
        if (card !== 'Wild' || !named?.end || !view || player === null) continue;
        const { color, end } = named;
        const told = wildOutcome(view, color, end);
        const after = copy(game);
        after.act({ type: phase === 'replace' ? 'replace' : 'play', player, card, named });
        const now = after.view(player);
        const done = now.tricks.length > view.tricks.length;
        const winner = done ? now.tricks.at(-1)!.winner : now.winning;
        expect(told.leads, JSON.stringify({ seed, color, end, trick: view.trick, trump: view.trump })).toBe(winner === player);
        // Only the last card of a trick may be promised anything.
        expect(told.last).toBe(done && view.rules.ruleset === 'fair_play');

        const where = !view.led ? 'leading' : color === view.trump ? 'trump' : color === view.led ? 'led' : 'off';
        count(`${where} ${end} ${told.leads ? 'leads' : 'behind'}`);
        if (!view.trump) count(`no trump, ${where} ${end}`);
        if (view.trick.some((p) => p.card === 'Wild' && p.named?.color === color)) count(`second Wild ${end}`);
        if (phase === 'replace') count('replacement');
      }
      if (!game.botAct()) game.act({ type: 'continue_to_next_round' });
    }
  }
  return seen;
}

test('what a Wild is said to do is what the engine makes of it', () => {
  const seen = check({ action_cards: 'any_time' }, 60);
  const kinds = [
    'leading high leads',
    'leading low leads',
    'trump high leads',
    'trump low leads',
    'trump low behind',
    'led high leads',
    'led high behind',
    'led low behind',
    'off high behind',
    'off low behind',
    'no trump, leading high',
    'no trump, led high',
    'no trump, off high',
    'second Wild high',
    'second Wild low',
  ];
  for (const kind of kinds) expect(seen.get(kind) ?? 0, kind).toBeGreaterThan(0);
  // Whatever the color, Low never beats the led color without being trump.
  expect(seen.has('led low leads')).toBe(false);
  expect(seen.has('off high leads')).toBe(false);
}, 60_000);

test('the same with Challenges, also for a card that replaces another', () => {
  expect(check({ ruleset: 'challenges' }, 60).get('replacement') ?? 0).toBeGreaterThan(0);
}, 60_000);

test('the words fit the position', () => {
  const view = {
    trump: 'red',
    led: 'blue',
    winning: 1,
    player_names: ['You', 'Mia', 'Leo', 'Zoe'],
    rules: { ruleset: 'fair_play' },
    trick: [
      { player: 1, card: '14B', named: null },
      { player: 2, card: '11B', named: null },
    ],
    wild_numbers: ['red', 'blue', 'green'].map((color) => ({ color, low: -1, high: 16 })),
  } as unknown as GameView;
  expect(wildOutcome(view, 'red', 'low')).toMatchObject({
    text: 'Takes the lead for now',
    why: 'Still a trump, so it beats every other color.',
  });
  expect(wildOutcome(view, 'green', 'high')).toMatchObject({
    text: 'Does not take the lead',
    why: 'Blue was led, and green is not trump.',
  });
  const last = { ...view, trick: [...view.trick, { ...view.trick[1], player: 3, card: '2B' }] };
  expect(wildOutcome(last, 'blue', 'high').text).toBe('Wins the trick');
  expect(wildOutcome(last, 'blue', 'low').text).toBe('Will not win');
  const trumped = { ...last, winning: 3, trick: [...view.trick, { ...view.trick[1], player: 3, card: '2R' }] };
  expect(wildOutcome(trumped, 'blue', 'high')).toMatchObject({ text: 'Will not win', why: 'A trump is winning.' });
  expect(wildOutcome({ ...view, led: null, trick: [], winning: null }, 'green', 'low').why).toBe(
    'Every other green beats it, and so does trump.',
  );
});
