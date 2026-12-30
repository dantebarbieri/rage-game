import { useState } from 'react';
import { Check, X } from 'lucide-react';
import { PlayingCard } from '@/components/cards/playing-card';
import { TrickFacts } from '@/components/game/color-pill';
import { Button } from '@/components/ui/button';
import { calledWild, cardName, parseCard } from '@/lib/cards';
import { cn } from '@/lib/utils';
import type { CardCode, Color, Named } from '@/types';

export interface QuizTrick {
  trump: Color | null;
  led: Color;
  cards: { card: CardCode; named?: Named }[];
  /** Its place among the cards. The tests ask the engine whether that is so. */
  winner: number;
  why: string;
  bonus?: number;
}

export const TRICKS: QuizTrick[] = [
  {
    trump: 'purple',
    led: 'red',
    cards: [{ card: '6R' }, { card: '13R' }, { card: '9R' }, { card: '15Y' }],
    winner: 1,
    why: 'Red was led, so the highest red wins. The yellow 15 is higher, but it is the wrong color.',
  },
  {
    trump: 'purple',
    led: 'red',
    cards: [{ card: '6R' }, { card: '13R' }, { card: '2P' }, { card: '14R' }],
    winner: 2,
    why: 'Purple is trump. Even a small trump beats every card of another color.',
  },
  {
    trump: null,
    led: 'green',
    cards: [{ card: '4G' }, { card: '15P' }, { card: '10G' }, { card: '12B' }],
    winner: 2,
    why: 'Someone played an Out, so there is no trump. The highest card of the led color wins.',
  },
  {
    trump: 'blue',
    led: 'orange',
    cards: [{ card: '15O' }, { card: 'Wild', named: { color: 'orange', number: 16 } }, { card: 'Bonus' }, { card: '3O' }],
    winner: 1,
    why: 'The Wild was called orange 16, just above the 15. Its player also gets 5 points for the Bonus.',
    bonus: 1,
  },
];

/** Four tricks to look at: tap the card that wins. */
export function TrickQuiz() {
  const [at, setAt] = useState(0);
  const [picked, setPicked] = useState<number | null>(null);
  const trick = TRICKS[at];
  const right = picked === trick.winner;
  return (
    <div className="space-y-3 rounded-xl bg-table p-3 text-table-foreground sm:p-5" data-lesson="tricks">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="font-semibold">
          Trick {at + 1} of {TRICKS.length}: which card wins?
        </h3>
        <TrickFacts trump={trick.trump} led={trick.led} bonus={trick.bonus ?? 0} mad={0} />
      </div>
      <ul className="mx-auto grid max-w-lg grid-cols-4 gap-2 sm:gap-4">
        {trick.cards.map(({ card, named }, i) => (
          <li key={i}>
            <button
              type="button"
              aria-label={cardName(card, named)}
              aria-pressed={picked === i}
              className={cn(
                'relative block w-full cursor-pointer rounded-[9%/6.43%] outline-none focus-visible:ring-4 focus-visible:ring-ring',
                picked !== null && i === trick.winner && 'outline-4 outline-turn',
              )}
              onClick={() => setPicked(i)}
            >
              <PlayingCard card={parseCard(card)} called={calledWild(named)} decorative />
              {picked === i && (
                <span
                  aria-hidden
                  className={cn(
                    'absolute -top-2 -right-2 grid size-7 place-items-center rounded-full text-white ring-2 ring-white',
                    right ? 'bg-[#06613f]' : 'bg-[#a30f26]',
                  )}
                >
                  {right ? <Check className="size-4" strokeWidth={3.5} /> : <X className="size-4" strokeWidth={3.5} />}
                </span>
              )}
            </button>
            <p className="mt-1 text-center text-sm">{i === 0 ? '1st' : ['2nd', '3rd', '4th'][i - 1]}</p>
          </li>
        ))}
      </ul>
      <div className="flex min-h-16 flex-wrap items-center gap-3" role="status">
        <p className="min-w-0 flex-1 basis-56">
          {picked === null ? (
            'Tap the winning card.'
          ) : (
            <>
              <b>{right ? 'Right! ' : 'Not that one. '}</b>
              {trick.why}
            </>
          )}
        </p>
        {right && (
          <Button
            onClick={() => {
              setPicked(null);
              setAt((at + 1) % TRICKS.length);
            }}
          >
            {at + 1 < TRICKS.length ? 'Next trick' : 'Start over'}
          </Button>
        )}
      </div>
    </div>
  );
}
