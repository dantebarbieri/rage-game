import { useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { PlayingCard } from '@/components/cards/playing-card';
import { handLayout } from '@/lib/board-size';
import { cardName, parseCard, sortHand } from '@/lib/cards';
import { useWidth } from '@/lib/use-width';
import { cn } from '@/lib/utils';
import type { CardCode } from '@/types';

interface HandProps {
  hand: CardCode[];
  /** Cards that may be played by the rules, or null when it is not the time to play. */
  playable: ReadonlySet<CardCode> | null;
  selected: string | null;
  /** `again` when a selected card is chosen once more with the keyboard. */
  onPick: (card: CardCode, key: string, again: boolean) => void;
  maxCard: number;
  maxHeight?: number;
  label?: string;
}

/** Room above the cards for the ones that are lifted. */
const LIFT = 12;

/** Tell copies of an action card apart. */
export function keyed(hand: CardCode[]) {
  const seen = new Map<string, number>();
  return sortHand(hand).map((card) => {
    const n = seen.get(card) ?? 0;
    seen.set(card, n + 1);
    return { card, key: `${card}#${n}` };
  });
}

/** The viewer's cards, by color. Tap or press Enter to choose one; arrow keys move along. */
export function Hand({ hand, playable, selected, onPick, maxCard, maxHeight, label = 'Your hand' }: HandProps) {
  const [ref, width] = useWidth();
  const [focus, setFocus] = useState<string | null>(null);
  const buttons = useRef(new Map<string, HTMLButtonElement>());
  const cards = useMemo(() => keyed(hand), [hand]);
  const layout = handLayout(cards.length, width || 360, maxCard, maxHeight && maxHeight - LIFT);
  const stop = cards.some((c) => c.key === focus) ? focus : cards[0]?.key;

  const onKeyDown = (at: number) => (e: KeyboardEvent) => {
    const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    const to = step ? (at + step + cards.length) % cards.length : { Home: 0, End: cards.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    setFocus(cards[to].key);
    buttons.current.get(cards[to].key)?.focus();
  };

  return (
    <div
      ref={ref}
      role="group"
      aria-label={label}
      tabIndex={-1}
      data-focus-home
      // Contained, since Chromium would count where the cards were before the phone was turned.
      className="relative w-full outline-none contain-layout"
      style={{ height: layout.height + LIFT }}
    >
      {width > 0 &&
        cards.map(({ card, key }, i) => {
          const chosen = key === selected;
          const blocked = playable !== null && !playable.has(card);
          const { x, y } = layout.places[i];
          const lift = chosen ? 0 : playable && !blocked ? LIFT - 5 : LIFT;
          return (
            <button
              key={key}
              ref={(el) => {
                if (el) buttons.current.set(key, el);
                else buttons.current.delete(key);
              }}
              type="button"
              data-key={key}
              data-card={card}
              data-state={blocked ? 'blocked' : playable ? 'playable' : undefined}
              aria-pressed={chosen}
              aria-label={`${cardName(card)}${blocked ? ', not allowed now' : ''}`}
              tabIndex={key === stop ? 0 : -1}
              onFocus={() => setFocus(key)}
              onKeyDown={onKeyDown(i)}
              onClick={(e) => onPick(card, key, chosen && e.detail === 0)}
              className={cn(
                'hand-card absolute top-0 left-0 cursor-pointer touch-manipulation rounded-[9%/6.43%] outline-none select-none',
                'focus-visible:z-20 focus-visible:ring-4 focus-visible:ring-ring',
                chosen && 'outline-4 outline-turn',
              )}
              style={{ width: layout.card, zIndex: i, transform: `translate(${x}px, ${y + lift}px)` }}
            >
              <PlayingCard card={parseCard(card)} decorative />
            </button>
          );
        })}
    </div>
  );
}

/** The same cards for a glance, where there is no room to play them and nothing to play. */
export function SmallHand({ hand }: { hand: CardCode[] }) {
  return (
    <ul aria-label="Your hand" className="flex justify-center gap-0.5">
      {keyed(hand).map(({ card, key }) => (
        <li key={key} className="min-w-0 flex-[0_1_2.375rem]">
          <PlayingCard card={parseCard(card)} />
        </li>
      ))}
    </ul>
  );
}
