import { expect, test } from 'vitest';
import { BOT_NAMES, nameBots } from '@/lib/bot-names';
import type { Seat } from '@/types';

const bot = (name = ''): Seat => ({ name, strategy: 'Random' });
const person = (name: string): Seat => ({ name, strategy: null });
const names = (seats: Seat[], taken?: string[]) => nameBots(seats, taken).map((s) => s.name);

test('bots of one kind get different names, and keep the ones they have', () => {
  expect(names([person('You'), bot(), bot('Mia'), bot(), bot('Grandpa')])).toEqual(['You', 'Leo', 'Mia', 'Zoe', 'Grandpa']);
  expect(names([bot('Mia'), bot('mia ')])).toEqual(['Mia', 'Leo']);
});

test('people keep their names, whatever the case', () => {
  expect(names([bot('Mia'), person('mia'), bot('You')])).toEqual(['Leo', 'mia', 'Zoe']);
  expect(names([person('You'), bot('Mia')], ['MIA'])).toEqual(['You', 'Leo']);
});

test('a full table has names to spare', () => {
  expect(new Set(BOT_NAMES).size).toBe(BOT_NAMES.length);
  expect(names(Array.from({ length: 8 }, () => bot()))).toEqual(BOT_NAMES.slice(0, 8));
});
