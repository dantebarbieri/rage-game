import { useEffect, useMemo, useState } from 'react';
import { ChevronFirst, ChevronLast, ChevronLeft, ChevronRight, Pause, Play } from 'lucide-react';
import { useNavigate } from 'react-router-dom';
import { PlayingCard } from '@/components/cards/playing-card';
import { TrickFacts } from '@/components/game/color-pill';
import { BotBadge, botsOf, type SeatBot } from '@/components/game/bot-badge';
import { BotTypes } from '@/components/game/bot-types';
import { RoundResults, ScoreSheet } from '@/components/game/results';
import { GameReview, type ReviewProps } from '@/components/game/review';
import { Seats } from '@/components/game/seats';
import { ImportSave } from '@/components/import-save';
import { Button } from '@/components/ui/button';
import { NativeSelect } from '@/components/ui/field';
import { cardInText, parseCard, sortHand } from '@/lib/cards';
import { errorText, Replay } from '@/lib/engine';
import { useAccount } from '@/lib/accounts';
import { historyReceipt } from '@/lib/local-history';
import { recordReview } from '@/lib/review';
import { rulesName } from '@/lib/rules-text';
import { clearReplay, getReplay, listGames, setReplay } from '@/lib/saves';
import { isPlaying, possessive, shownTrick, tricks } from '@/lib/table';
import type { GameView, PlayerAction, ReplayFrame } from '@/types';

const STEP_MS = { slow: 2400, normal: 1200, fast: 400 } as const;
const nothing = () => {};

/** The coming move in words. */
function describeMove(view: GameView, move: PlayerAction): string {
  if (move.type === 'continue_to_next_round') return 'The next round is dealt';
  const name = view.player_names[move.player];
  switch (move.type) {
    case 'bid':
      return `${name} bids ${tricks(move.tricks)}`;
    case 'challenge':
      return `${name} challenges ${view.player_names[move.target]}`;
    case 'answer':
      return `${name} ${move.show ? 'shows the hand' : 'gives in'}`;
    case 'pass':
      return `${name} does not challenge`;
    default: {
      const { named } = move;
      const called = named && ` as ${named.color}${named.end ? ` ${named.end}` : ''}`;
      return `${name} ${move.type === 'replace' ? 'puts down' : 'plays'} ${cardInText(move.card)}${called ?? ''}`;
    }
  }
}

function OpenHand({ frame, player, cards, bot }: { frame: ReplayFrame; player: number; cards: string[]; bot: SeatBot | null }) {
  const { view } = frame;
  const name = view.player_names[player];
  return (
    <section
      aria-label={`${possessive(name)} hand`}
      className={`space-y-1.5 rounded-lg bg-seat p-2.5 ${view.current_player === player ? 'ring-3 ring-turn' : ''}`}
    >
      <div className="flex items-center gap-2">
        <h2 className="min-w-0 text-sm font-semibold wrap-anywhere">{name}</h2>
        {bot && <BotBadge name={name} bot={bot} rules={view.rules} />}
        {frame.illegal_returned.includes(player) && (
          <span className="rounded-full bg-band px-2 py-0.5 text-xs font-semibold">The card taken back broke the rules</span>
        )}
        {frame.illegal.includes(player) && (
          <span className="rounded-full bg-over px-2 py-0.5 text-xs font-semibold text-white dark:text-[#2d0a10]">Broke the rules</span>
        )}
      </div>
      <div className="flex min-h-14 items-start gap-1">
        {sortHand(cards).map((card, i) => (
          <PlayingCard key={i} card={parseCard(card)} className="min-w-0 shrink" style={{ width: 42 }} />
        ))}
        {cards.length === 0 && <p className="text-sm text-table-muted">No cards left</p>}
      </div>
    </section>
  );
}

/** `bots` has what a save leaves out: seats that a bot took over. */
export function ReplayViewer({ text, bots: given, ...review }: ReviewProps & { text: string; bots?: (SeatBot | null)[] }) {
  const replay = useMemo(() => new Replay(text), [text]);
  const { actions, rounds, seats, rules } = replay.info;
  const bots = given ?? botsOf(seats);
  const [index, setIndex] = useState(0);
  const [viewer, setViewer] = useState<number | null>(null);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState<keyof typeof STEP_MS>('normal');
  const frame = useMemo(() => replay.frame(index, viewer), [replay, index, viewer]);
  const { view, hands, next } = frame;
  // The move that ends a trick clears the table, so show what was on it.
  const trick = shownTrick(view, view.trick.length === 0 && view.tricks.length > 0 ? view.tricks.length - 1 : null);

  useEffect(() => {
    if (!playing) return;
    if (index >= actions) return setPlaying(false);
    const timer = setTimeout(() => setIndex(index + 1), STEP_MS[speed]);
    return () => clearTimeout(timer);
  }, [playing, index, actions, speed]);

  const go = (to: number) => {
    setPlaying(false);
    setIndex(Math.max(0, Math.min(actions, to)));
  };

  return (
    <div className="space-y-4">
      {replay.info.reviewable && <GameReview key={text} replay={replay} {...review} position={index} viewer={viewer} pause={() => setPlaying(false)} go={(at, seat) => {
        setViewer(seat);
        go(at);
      }} />}
      <div className="flex flex-wrap items-end gap-3">
        <label className="min-w-[min(10rem,100%)] flex-1 text-sm font-medium sm:flex-none">
          See the game as
          <NativeSelect
            className="mt-1"
            value={viewer ?? ''}
            onChange={(e) => setViewer(e.target.value === '' ? null : Number(e.target.value))}
          >
            <option value="">All hands open</option>
            {seats.map((seat, i) => (
              <option key={i} value={i}>
                {seat.name}
              </option>
            ))}
          </NativeSelect>
        </label>
        <label className="text-sm font-medium">
          Round
          <NativeSelect className="mt-1" value={view.round} onChange={(e) => go(rounds[Number(e.target.value)])}>
            {rounds.map((_, i) => (
              <option key={i} value={i}>
                {i + 1}
              </option>
            ))}
          </NativeSelect>
        </label>
        <label className="text-sm font-medium">
          Speed
          <NativeSelect
            className="mt-1"
            value={speed}
            onChange={(e) => setSpeed(e.target.value as keyof typeof STEP_MS)}
          >
            <option value="slow">Slow</option>
            <option value="normal">Normal</option>
            <option value="fast">Fast</option>
          </NativeSelect>
        </label>
        <p className="text-sm text-muted-foreground">{rulesName(rules)}</p>
      </div>

      <div className="sticky top-(--inset-top) z-30 flex flex-wrap items-center gap-1 rounded-lg border bg-card p-1.5 shadow-sm [&_button]:touch:size-[44px]">
        <Button variant="ghost" size="icon" aria-label="Start" onClick={() => go(0)}>
          <ChevronFirst />
        </Button>
        <Button variant="ghost" size="icon" aria-label="Step back" disabled={index === 0} onClick={() => go(index - 1)}>
          <ChevronLeft />
        </Button>
        <Button
          size="icon"
          aria-label={playing ? 'Pause' : 'Play'}
          disabled={index >= actions}
          onClick={() => setPlaying(!playing)}
        >
          {playing ? <Pause /> : <Play />}
        </Button>
        <Button
          variant="ghost"
          size="icon"
          aria-label="Step forward"
          disabled={index >= actions}
          onClick={() => go(index + 1)}
        >
          <ChevronRight />
        </Button>
        <Button variant="ghost" size="icon" aria-label="End" onClick={() => go(actions)}>
          <ChevronLast />
        </Button>
        <input
          type="range"
          min={0}
          max={actions}
          value={index}
          aria-label="Position in the game"
          aria-valuetext={`Move ${index} of ${actions}`}
          className="mx-1 min-w-0 flex-1 accent-primary touch:h-11 max-sm:order-last max-sm:basis-[calc(100%-0.5rem)]"
          onChange={(e) => go(Number(e.target.value))}
        />
        <span className="font-display min-w-16 text-right max-sm:ml-auto max-sm:pr-1 text-base tabular-nums">
          {index}/{actions}
        </span>
      </div>

      <div className="space-y-3 rounded-xl bg-table p-2 text-table-foreground sm:p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <TrickFacts trump={trick.trump} led={trick.led} bonus={trick.bonus} mad={trick.mad} waiting={view.phase === 'bid'} />
          <p className="min-h-5 text-sm" aria-live="polite">
            {next ? `Next: ${describeMove(view, next)}.` : 'The end.'}
          </p>
        </div>
        <div className="flex h-88 flex-col sm:h-96">
          <Seats
            view={view}
            trick={trick}
            leaving={false}
            bots={bots}
            travelMs={0}
            challenges={[]}
            onChallenge={nothing}
            seen={[]}
            onSee={nothing}
            origin={() => null}
          />
        </div>
        {isPlaying(view) ? (
          <div className="grid grid-cols-1 gap-2 lg:grid-cols-2">
            {hands.map(({ player, cards }) => (
              <OpenHand key={player} frame={frame} player={player} cards={cards} bot={bots[player]} />
            ))}
          </div>
        ) : (
          <RoundResults view={view} bots={bots} />
        )}
      </div>
      <details className="rounded-lg border bg-card p-3 touch:py-0">
        <summary className="cursor-pointer font-medium touch:py-3">Scores so far</summary>
        <ScoreSheet view={view} />
        <BotTypes view={view} bots={bots} />
      </details>
    </div>
  );
}

export default function ReplayRoute() {
  const { account, client } = useAccount();
  const [text, setText] = useState(getReplay);
  const navigate = useNavigate();
  const finished = useMemo(() => listGames().filter((g) => g.info.finished), []);
  const stored = finished.find(g => g.text === text);
  const receipt = stored && account?.kind === 'full' ? historyReceipt(stored.id, account.id) : undefined;
  const open = (next: string) => {
    setReplay(next);
    setText(next);
  };
  const problem = useMemo(() => {
    if (!text) return null;
    try {
      new Replay(text);
      return null;
    } catch (error) {
      return errorText(error);
    }
  }, [text]);

  return (
    <main className="mx-auto max-w-5xl space-y-6 gutter py-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="title text-4xl">{text ? 'Replay' : 'Replays'}</h1>
        {text && (
          <Button
            variant="outline"
            onClick={() => {
              clearReplay();
              setText(null);
            }}
          >
            Choose another game
          </Button>
        )}
      </div>
      {problem && <p role="alert">This game cannot be replayed: {problem}</p>}
      {text && !problem && <ReplayViewer key={text} text={text} ownSeat={receipt?.seat} onReview={(seat, review) => {
        if (receipt) void recordReview(client, receipt.ref, receipt.seat, seat, review);
      }} />}
      {!text && (
        <div className="space-y-4">
          <p className="max-w-prose text-muted-foreground">
            Step through a finished game from one player’s side or with every hand open. With Challenges, it also shows
            who broke the rules without being caught.
          </p>
          <ul className="space-y-2">
            {finished.map((g) => (
              <li key={g.id}>
                <button
                  type="button"
                  onClick={() => open(g.text)}
                  className="w-full cursor-pointer rounded-lg border bg-card p-3 text-left hover:border-ring"
                >
                  <span className="block font-medium">
                    {g.info.seats.map((s, i) => `${s.name} ${g.info.totals[i]}`).join(', ')}
                  </span>
                  <span className="text-sm text-muted-foreground">
                    {rulesName(g.info.rules)}, {new Date(g.updated).toLocaleDateString()}
                  </span>
                </button>
              </li>
            ))}
          </ul>
          {finished.length === 0 && (
            <p className="rounded-lg border border-dashed p-4 text-sm">
              Finish a game, run a simulation or import a save to watch it here.
            </p>
          )}
          <div className="flex flex-wrap gap-2">
            <ImportSave label="Open a save file" onOpen={open} />
            <Button variant="outline" onClick={() => navigate('/simulator')}>
              Simulate some games
            </Button>
          </div>
          <p className="text-sm text-muted-foreground">
            Opening a save shows every hidden card, even in a game you have not finished.
          </p>
        </div>
      )}
    </main>
  );
}
