import type { Seat } from '@/types';

/** What bots are called, in this order. The server has the same list in `bot_names.rs`. */
export const BOT_NAMES = [
  'Mia', 'Leo', 'Zoe', 'Max', 'Eva', 'Sam', 'Ivy', 'Kai',
  'Ben', 'Ana', 'Theo', 'Nia', 'Finn', 'Lily', 'Omar', 'Ruby',
];

const plain = (name: string) => name.trim().toLowerCase();

/** Give a name of its own to every bot without one. `alsoTaken` is what people at the table are called elsewhere. */
export function nameBots(seats: Seat[], alsoTaken: string[] = []): Seat[] {
  const taken = new Set(['You', ...alsoTaken, ...seats.filter((s) => s.strategy === null).map((s) => s.name)].map(plain));
  const named = seats.map((seat) => {
    if (seat.strategy === null) return seat;
    const own = plain(seat.name) !== '' && !taken.has(plain(seat.name));
    if (own) taken.add(plain(seat.name));
    return own ? seat : { ...seat, name: '' };
  });
  return named.map((seat) => {
    if (seat.strategy === null || seat.name) return seat;
    const name = BOT_NAMES.find((n) => !taken.has(plain(n)))!;
    taken.add(plain(name));
    return { ...seat, name };
  });
}
