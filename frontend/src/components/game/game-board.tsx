import { useCallback, useEffect, useMemo, useReducer, useRef, useState, type ReactNode } from 'react';
import { NextBand } from '@/components/bars';
import { Clock } from '@/components/online/clock';
import { Button } from '@/components/ui/button';
import { isAction } from '@/lib/cards';
import { errorText, type LocalGame } from '@/lib/engine';
import { BOT_DELAY, type Settings } from '@/lib/settings';
import { useHeldTrick } from '@/lib/use-held-trick';
import { shownHands } from '@/lib/table';
import type { GameView } from '@/types';
import { Board, type BoardProps } from './board';
import { botsOf } from './bot-badge';

/** Long enough to find the button without hurrying. */
const WINDOW_MS = 20_000;

export interface GameBoardProps extends Pick<BoardProps, 'coach' | 'lessonEnd' | 'options' | 'ending'> {
  game: LocalGame;
  settings: Settings;
  /** Called after every move, for saving. */
  onChange?: () => void;
}

/** How many ordinary waits the bots allow for what was just played to sink in. */
function patience(view: GameView, before: GameView | null, canChallenge: boolean): number {
  const last = view.trick.at(-1);
  if (canChallenge && view.phase !== 'challenge_window') return 3;
  if (before && view.trick.some((p, i) => p.answer !== null && before.trick[i]?.answer !== p.answer)) return 3;
  return last?.card && isAction(last.card) ? 2 : 1;
}

/** One game on one device: people, bots or both. */
export function GameBoard({ game, settings, onChange, ...rest }: GameBoardProps) {
  const people = useMemo(() => game.seats.flatMap((s, i) => (s.strategy === null ? [i] : [])), [game]);
  const [version, bump] = useReducer((n: number) => n + 1, 0);
  /** Whose hand may be on screen. With several people, nobody's until they say so. */
  const [holder, setHolder] = useState<number | null>(people.length === 1 ? people[0] : null);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const table = useMemo(() => game.view(null), [game, version]);
  const held = useHeldTrick(table, settings);
  const resting = held.index !== null;
  const turn = table.current_player;
  const looked = useRef(new Set<string>());
  /** Someone else at this device was shown a hand, which only they may see. */
  const due =
    people.length > 1
      ? shownHands(table).find((s) => people.includes(s.challenger) && s.challenger !== holder && !looked.current.has(s.key))
      : undefined;
  useEffect(() => {
    for (const s of shownHands(table)) if (s.challenger === holder) looked.current.add(s.key);
  }, [table, holder]);
  const next = due ? due.challenger : !resting && turn !== null && people.includes(turn) && turn !== holder ? turn : null;
  const handOver = next !== null;
  const viewer = handOver ? null : holder;
  const view = useMemo(() => game.view(viewer), [game, version, viewer]);
  const challenges = useMemo(
    () => people.flatMap((player) => game.view(player).can_challenge.map((target) => ({ player, target }))),
    [game, people, version],
  );

  const run = useCallback(
    (move: () => void) => {
      try {
        move();
        setProblem(null);
      } catch (error) {
        setProblem(errorText(error));
      }
      onChange?.();
      bump();
    },
    [onChange],
  );

  const before = useRef<GameView | null>(null);
  const last = useRef(table);
  if (last.current !== table) {
    before.current = last.current;
    last.current = table;
  }
  useEffect(() => {
    if (resting || busy || problem || handOver) return;
    // Even on a person's turn, a bot may want to challenge the newest card.
    const delay = BOT_DELAY[settings.speed] * patience(table, before.current, challenges.length > 0);
    const timer = setTimeout(() => {
      try {
        if (!game.botAct()) return;
      } catch (error) {
        return setProblem(errorText(error));
      }
      onChange?.();
      bump();
    }, delay);
    return () => clearTimeout(timer);
  }, [table, resting, busy, problem, handOver, settings.speed, challenges, game, onChange]);

  const pass = useCallback(
    () =>
      run(() => {
        for (const player of people) {
          if (game.view(player).can_challenge.length > 0) game.act({ type: 'pass', player });
        }
      }),
    [game, people, run],
  );
  const open = table.phase === 'challenge_window' && challenges.length > 0 && !resting && !busy;
  const [deadline, setDeadline] = useState<number | null>(null);
  useEffect(() => {
    if (!open) return setDeadline(null);
    setDeadline(performance.now() + WINDOW_MS);
    const timer = setTimeout(pass, WINDOW_MS);
    return () => clearTimeout(timer);
  }, [open, pass]);

  const waiting = view.current_player === null ? null : view.player_names[view.current_player];
  return (
    <>
      <Board
        {...rest}
        view={view}
        bots={botsOf(game.seats)}
        held={held}
        settings={settings}
        act={(action) => run(() => game.act(action))}
        challenges={challenges}
        onPass={pass}
        onBusy={setBusy}
        problem={problem}
        clock={deadline !== null && <Clock deadline={deadline} mine />}
        noHand={
          people.length > 1 && waiting ? 'Hands stay hidden until the next person takes the device.' : undefined
        }
        between={
          <NextBand>
            <Button
              size="lg"
              className="min-h-12 flex-1 text-base font-bold whitespace-normal sm:flex-none sm:px-8"
              onClick={() => {
                if (people.length > 1) setHolder(null);
                run(() => game.act({ type: 'continue_to_next_round' }));
              }}
            >
              Deal round {view.round + 2}
            </Button>
          </NextBand>
        }
      />
      {next !== null && (
        <HandOver name={table.player_names[next]} onTake={() => setHolder(next)}>
          {due ? (
            <p>{table.player_names[due.target]} shows a hand that only you may see.</p>
          ) : (
            table.phase === 'answer' &&
            table.challenge && <p>{table.player_names[table.challenge.challenger]} challenges your card.</p>
          )}
        </HandOver>
      )}
    </>
  );
}

function HandOver({ name, onTake, children }: { name: string; onTake: () => void; children?: ReactNode }) {
  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="hand-over"
      className="fixed inset-0 z-50 grid place-items-center overflow-y-auto bg-band pt-[max(1.5rem,var(--inset-top))] pr-[max(1.5rem,var(--inset-right))] pb-[max(1.5rem,var(--inset-bottom))] pl-[max(1.5rem,var(--inset-left))] text-center text-table-foreground"
    >
      <div className="max-w-full min-w-0 space-y-5">
        <h2 id="hand-over" className="title text-4xl text-balance wrap-anywhere">
          Pass the device to {name}
        </h2>
        {children}
        <p>Everyone else, look away.</p>
        <Button autoFocus size="lg" className="min-h-12 text-base font-bold" onClick={onTake}>
          I’m {name}. Show my cards
        </Button>
      </div>
    </div>
  );
}
