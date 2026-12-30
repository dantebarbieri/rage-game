// Finds a round for the lesson on the rules page and writes src/fixtures/lessons.json.
// Run it again after the engine changes how cards are dealt: node scripts/lesson.mjs
import { readFileSync, writeFileSync } from 'node:fs';
import { initSync, LocalGame } from '../pkg/rage_wasm.js';

process.chdir(new URL('..', import.meta.url).pathname);
initSync({ module: readFileSync('pkg/rage_wasm_bg.wasm') });
const ROUND = 7;
const seats = [
  { name: 'You', strategy: null },
  { name: 'Mia', strategy: 'Steady' },
  { name: 'Leo', strategy: 'Monk' },
];
const number = (card) => (/^\d/.test(card) ? parseInt(card) : null);

for (let seed = 1; ; seed += 1) {
  const bots = seats.map((s) => ({ ...s, strategy: s.strategy ?? 'Random' }));
  const game = new LocalGame(JSON.stringify({ rules: {}, seats: bots, seed }));
  const look = () => JSON.parse(game.view(0));
  while (look().round < ROUND) if (!game.bot_act()) game.act('{"type":"continue_to_next_round"}');
  const { hand, trump } = look();
  const isTrump = (card) => card.at(-1) === trump[0].toUpperCase();
  // One sure trick, one card that cannot win, and an action card. The others bid first.
  const fits =
    hand.some((c) => isTrump(c) && number(c) >= 12) &&
    hand.some((c) => !isTrump(c) && number(c) !== null && number(c) <= 4) &&
    hand.includes('Bonus');
  if (fits) {
    while (look().current_player !== 0) game.bot_act();
    if (look().dealer === 0) {
      const save = { ...JSON.parse(game.save()), seats };
      writeFileSync('src/fixtures/lessons.json', `${JSON.stringify({ first_round: save })}\n`);
      console.log(`Seed ${seed}: ${hand.join(' ')}, ${trump} is trump`);
      break;
    }
  }
  game.free();
}
