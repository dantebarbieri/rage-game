import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { ArrowUp, Check, ChevronRight, Crown, Eye, Flag, X } from 'lucide-react';
import { PlayingCard } from '@/components/cards/playing-card';
import { minSeatHeight, seatGrid, SEAT_TEXT } from '@/lib/board-size';
import { calledWild, cardName, parseCard } from '@/lib/cards';
import { flyFrom, prefersReducedMotion } from '@/lib/motion';
import { isPlaying, place, placeWord, possessive, seatOrder, standing, type ShownTrick } from '@/lib/table';
import { cn } from '@/lib/utils';
import type { GameView } from '@/types';
import { BotBadge, type SeatBot } from './bot-badge';

const MARKS = { need: ArrowUp, made: Check, over: X };

/** "2 of 3" with a sign: an arrow for more to win, a check for made, a cross for too many. */
function Bid({ view, player }: { view: GameView; player: number }) {
  const bid = view.bids[player];
  if (view.phase === 'bid') {
    return (
      <p className="text-sm leading-5 font-semibold">
        {bid === null ? <span className="font-normal text-table-muted">No bid</span> : `Bid ${bid}`}
      </p>
    );
  }
  if (bid === null) return null;
  const won = view.tricks_won[player];
  const { kind, text } = standing(bid, won);
  const Mark = MARKS[kind];
  return (
    <p
      data-standing={kind}
      className={cn(
        'inline-flex h-5 items-center gap-1 rounded-full px-1.5 text-sm leading-none font-bold whitespace-nowrap',
        kind === 'made' && 'bg-made text-white dark:text-[#10231a]',
        kind === 'over' && 'bg-over text-white dark:text-[#2d0a10]',
      )}
    >
      <Mark aria-hidden className="size-3.5 shrink-0" strokeWidth={3.5} />
      {won} of {bid}
      <span className="sr-only">, {text}</span>
    </p>
  );
}

/** From this width on a seat has room for the word "Bot", or for a name in its middle beside the sign. */
const WORD_SEAT = 160;
const EVEN_SEAT = 110;

function Thinking() {
  return (
    <span aria-hidden className="thinking flex gap-1">
      {[0, 1, 2].map((i) => (
        <span key={i} className="size-2 rounded-full bg-current" />
      ))}
    </span>
  );
}

export interface SeatsProps {
  view: GameView;
  trick: ShownTrick;
  /** The finished trick moves to its winner. */
  leaving: boolean;
  travelMs: number;
  /** A word about a player, such as "Offline". */
  notes?: (string | null)[];
  /** The bot in each seat, or null for a person. */
  bots?: (SeatBot | null)[];
  /** Players whose card can be challenged from this screen. */
  challenges: number[];
  onChallenge: (target: number) => void;
  /** Players whose shown hand can be opened again. */
  seen: number[];
  onSee: (player: number) => void;
  /** Where the viewer's own card came from. */
  origin: () => DOMRect | null;
  onSkip?: () => void;
  /** Shown below the seats while there are no cards on the table. */
  children?: ReactNode;
}

/** Everyone at the table with their bid and the card they played, in turn order. */
export function Seats({
  view,
  trick,
  leaving,
  travelMs,
  notes,
  bots = [],
  challenges,
  onChallenge,
  seen,
  onSee,
  origin,
  onSkip,
  children,
}: SeatsProps) {
  const ref = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ width: 0, height: 0 });
  useLayoutEffect(() => {
    const el = ref.current!;
    const update = () => setBox({ width: el.clientWidth, height: el.clientHeight });
    update();
    const observer = new ResizeObserver(update);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const players = view.player_names.length;
  const { columns, card } = seatGrid(players, box.width || 374, box.height || 300);
  const widest = Math.max(card + 52, 96);
  const seatWidth = Math.min(widest, ((box.width || 374) - 6 * (columns - 1)) / columns);
  const bidding = view.phase === 'bid' && trick.plays.length === 0;
  // Rows of 64 with 6 between them.
  const bidHeight = Math.ceil(players / columns) * 70 - 6;
  const cards = useRef(new Map<number, HTMLElement>());

  // The viewer's card slides out of the hand.
  const mine = trick.plays.find((p) => p.player === view.viewer)?.card ?? null;
  const before = useRef(mine);
  useLayoutEffect(() => {
    const was = before.current;
    before.current = mine;
    const el = view.viewer === null ? undefined : cards.current.get(view.viewer);
    const from = mine && mine !== was ? origin() : null;
    if (from && el) flyFrom(el, from, { duration: travelMs });
  }, [mine]);

  const { winner } = trick;
  useLayoutEffect(() => {
    if (!leaving || winner === null || prefersReducedMotion()) return;
    const goal = cards.current.get(winner)?.getBoundingClientRect();
    if (!goal) return;
    const moves = [...cards.current.values()].map((el) => {
      const box = el.getBoundingClientRect();
      return el.animate?.(
        [
          { transform: 'none', opacity: 1 },
          { transform: `translate(${goal.left - box.left}px, ${goal.top - box.top}px) scale(0.7)`, opacity: 0 },
        ],
        { duration: travelMs, easing: 'ease-in', fill: 'forwards' },
      );
    });
    return () => moves.forEach((m) => m?.cancel());
  }, [leaving]);

  return (
    <div
      ref={ref}
      data-part="seats"
      className="relative min-h-0 flex-1"
      style={{ minHeight: bidding ? bidHeight : minSeatHeight(players, box.width || 374) }}
    >
      <div className={cn('absolute inset-0 flex flex-col gap-2', !bidding && 'justify-center')} onClick={onSkip}>
        <ol
          aria-label="Players in turn order"
          className="grid justify-center gap-1.5"
          style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, ${widest}px))` }}
        >
          {seatOrder(view).map((player, i) => {
            const play = trick.plays.find((p) => p.player === player);
            const me = player === view.viewer;
            const name = view.player_names[player];
            const active = !trick.done && isPlaying(view) && view.current_player === player;
            const wins = winner === player && trick.plays.length > 0;
            const bot = bots[player];
            const label = play?.card ? cardName(play.card, play.named) : null;
            return (
              <li
                key={player}
                data-seat={player}
                aria-current={active || undefined}
                className={cn(
                  'relative flex min-w-0 flex-col items-center rounded-lg bg-seat px-1 pt-1 pb-1 text-center text-table-foreground',
                  active && 'ring-3 ring-turn dark:ring-turn',
                  me && !active && 'ring-2 ring-table-muted/60',
                )}
              >
                {/* As high as fits over the button for a challenge and the eye. */}
                {bot && (
                  <BotBadge
                    name={name}
                    bot={bot}
                    rules={view.rules}
                    you={me}
                    icon={seatWidth < WORD_SEAT}
                    className="absolute -top-0.5 left-0 z-10 h-6 min-w-6 pt-2 pl-0.5 touch:size-11"
                  />
                )}
                <p className={cn(
                    'w-full truncate leading-5 font-semibold',
                    bot && (seatWidth < EVEN_SEAT ? 'pl-4' : seatWidth < WORD_SEAT ? 'px-4' : 'px-8'),
                    !me && name.length > (bot && seatWidth < EVEN_SEAT ? 6 : 9) ? 'font-display text-[0.9375rem]' : 'text-[0.8125rem]',
                  )}
                  title={name}>
                  {me ? (name === 'You' ? 'You' : <>You<span className="sr-only">, {name}</span></>) : name}
                </p>
                {!bidding && (
                  <div className="relative my-0.5" style={{ width: card, height: card * 1.4 }}>
                    {play?.card ? (
                      <div
                        key={`${play.card}-${view.tricks.length}`}
                        ref={(el) => {
                          if (el) cards.current.set(player, el);
                          else cards.current.delete(player);
                        }}
                        className={cn('rounded-[9%/6.43%]', !me && 'arrive', wins && 'outline-4 outline-turn')}
                      >
                        <PlayingCard card={parseCard(play.card)} called={calledWild(play.named)} />
                        {wins && (
                          <span
                            className="absolute -top-1.5 -right-1.5 grid size-7 place-items-center rounded-full bg-turn text-turn-foreground ring-2 ring-[#1b1226]"
                            title={trick.done ? 'Won the trick' : 'Winning so far'}
                          >
                            <Crown aria-hidden className="size-4" strokeWidth={2.75} />
                            <span className="sr-only">{trick.done ? 'Won the trick' : 'Winning so far'}</span>
                          </span>
                        )}
                      </div>
                    ) : (
                      <div
                        className={cn(
                          'grid h-full place-items-center rounded-[9%/6.43%] border-2 border-dashed border-table-muted/40 text-xs text-table-muted',
                          active && 'border-solid border-turn bg-turn/25 text-table-foreground',
                        )}
                      >
                        {active ? me ? <span className="px-0.5 leading-4 font-bold">Your turn</span> : <Thinking /> : null}
                      </div>
                    )}
                    {label && challenges.includes(player) && (
                      <button
                        type="button"
                        aria-label={`Challenge ${name}, ${label}`}
                        className="absolute -inset-x-2 bottom-0 flex h-11 cursor-pointer items-end outline-none focus-visible:[&>span]:ring-3 focus-visible:[&>span]:ring-ring"
                        onClick={(e) => {
                          e.stopPropagation();
                          onChallenge(player);
                        }}
                      >
                        <span className="font-display flex h-8 w-full items-center justify-center gap-1 rounded-md bg-white text-sm font-bold text-[#1b1226] shadow-md ring-2 ring-[#1b1226]">
                          <Flag aria-hidden className="size-3.5 max-[374px]:hidden" /> Challenge
                        </span>
                      </button>
                    )}
                  </div>
                )}
                {notes?.[player] ? (
                  <p className="h-5 truncate text-sm leading-5 font-semibold text-table-muted">
                    {notes[player]}
                    <span className="sr-only">
                      , {view.tricks_won[player]} of {view.bids[player] ?? 'no bid'}
                    </span>
                  </p>
                ) : (
                  <Bid view={view} player={player} />
                )}
                {bidding && (
                  <p data-part="place" className="h-4 text-xs leading-4 font-bold">
                    <span className={view.leader === player ? 'block rounded-full bg-table-foreground px-2 text-table' : 'sr-only'}>
                      {placeWord(view, player)}
                    </span>
                  </p>
                )}
                {/* On to whoever plays next. Numbers here would look like the standings. */}
                {bidding && place(view, player) < players && (
                  <ChevronRight
                    aria-hidden
                    data-part="next"
                    className={cn('absolute bottom-1 z-10 size-4', (i + 1) % columns && i + 1 < players ? '-right-[11px]' : '-right-1')}
                    strokeWidth={3}
                  />
                )}
                {seen.includes(player) && (
                  <button
                    type="button"
                    aria-label={`See ${possessive(name)} hand again`}
                    className="absolute top-11 -right-1 grid size-11 cursor-pointer place-items-center justify-items-end outline-none focus-visible:[&>span]:ring-3 focus-visible:[&>span]:ring-ring"
                    onClick={(e) => {
                      e.stopPropagation();
                      onSee(player);
                    }}
                  >
                    <span className="grid size-7 place-items-center rounded-full bg-white text-[#1b1226] shadow ring-2 ring-[#1b1226]">
                      <Eye aria-hidden className="size-4" />
                    </span>
                  </button>
                )}
              </li>
            );
          })}
        </ol>
        {bidding && box.height - bidHeight > 104 && children}
      </div>
    </div>
  );
}

export { SEAT_TEXT };
