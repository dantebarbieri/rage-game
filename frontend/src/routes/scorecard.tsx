import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import { Link, useNavigate, useParams, useSearchParams } from 'react-router-dom';
import { ArrowDown, ArrowUp, Check, Trash2, Undo2, X } from 'lucide-react';
import { ScoreSheet } from '@/components/game/results';
import { RulePicker } from '@/components/rule-picker';
import { ScorecardAccount, useDeleteSheet } from '@/components/scorecard-account';
import { Button } from '@/components/ui/button';
import { Input, NativeSelect } from '@/components/ui/field';
import { change as signed } from '@/lib/cards';
import { gameInfo, ruleInfo } from '@/lib/engine';
import { rulesName } from '@/lib/rules-text';
import {
  clearRound,
  createGame,
  currentRound,
  dealer,
  deleteScorecard,
  edited,
  entryOf,
  getScorecard,
  handSize,
  listScorecards,
  roundComplete,
  saveScorecard,
  setEntry,
  setPoints,
  sheetView,
  standings,
  sumOf,
  type Entry,
  type ManualGame,
  type ManualPlayer,
} from '@/lib/scorecard';
import { cn } from '@/lib/utils';

function ManualBadge() {
  return <span className="rounded-full bg-muted px-2 py-0.5 text-xs font-medium text-muted-foreground">Manual</span>;
}

function when(iso: string): string {
  return new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}

function PastGames() {
  const [games, setGames] = useState(listScorecards);
  const { remove, problem } = useDeleteSheet();
  if (games.length === 0) return null;
  return (
    <section aria-labelledby="past-sheets" className="space-y-3">
      <h2 id="past-sheets" className="title text-2xl">
        Your scorecards
      </h2>
      <ul className="space-y-2">
        {games.map((game) => {
          const round = currentRound(game);
          const winners = game.result?.winners.map((id) => game.players.find((p) => p.seatId === id)?.name);
          return (
            <li key={game.id} className="flex items-center gap-3 rounded-lg border bg-card p-3">
              <div className="min-w-0 flex-1">
                <p className="flex flex-wrap items-center gap-2 font-medium">
                  <span className="truncate">{game.players.map((p) => p.name).join(', ')}</span>
                  <ManualBadge />
                </p>
                <p className="text-sm text-muted-foreground">
                  {when(game.startedAt)}, {round === null ? `won by ${winners?.join(' and ')}` : `round ${round + 1} of ${game.rounds.length}`}
                </p>
              </div>
              <Button asChild size="sm">
                <Link to={`/scorecard/${game.id}`}>{round === null ? 'View' : 'Continue'}</Link>
              </Button>
              <Button
                size="icon-sm"
                variant="ghost"
                aria-label="Delete this scorecard"
                onClick={async () => {
                  if (!(await remove(game))) return;
                  deleteScorecard(game.id);
                  setGames(listScorecards());
                }}
              >
                <Trash2 />
              </Button>
            </li>
          );
        })}
      </ul>
      {problem && (
        <p role="alert" className="text-sm text-destructive">
          {problem}
        </p>
      )}
    </section>
  );
}

export function ScorecardSetupRoute() {
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const from = params.get('from');
  const [names, setNames] = useState<string[]>(() => {
    const previous = from ? getScorecard(from) : undefined;
    return previous ? previous.players.map((p) => p.name) : ['', ''];
  });
  const [first, setFirst] = useState(() => {
    const previous = from ? getScorecard(from) : undefined;
    // With the same players, the deal moves on to the next person.
    return previous ? (previous.firstDealer + 1) % previous.players.length : 0;
  });
  const [rules, setRules] = useState(() => (from && getScorecard(from)?.details) || gameInfo().defaults);
  const [problem, setProblem] = useState<string | null>(null);
  const filled = names.map((n) => n.trim()).filter(Boolean);

  const update = (next: string[]) => {
    setNames(next);
    setProblem(null);
    if (first >= next.length) setFirst(0);
  };
  const move = (i: number, by: number) => {
    const next = [...names];
    [next[i], next[i + by]] = [next[i + by], next[i]];
    if (first === i) setFirst(i + by);
    else if (first === i + by) setFirst(i);
    setNames(next);
  };
  const start = (e: FormEvent) => {
    e.preventDefault();
    if (filled.length < 2) return setProblem('Enter at least two names.');
    if (new Set(filled.map((n) => n.toLowerCase())).size !== filled.length) {
      return setProblem('Give each player a different name.');
    }
    // The dealer is picked from the list with blanks in it.
    const dealerName = names[first]?.trim();
    const game = createGame(filled, Math.max(0, filled.indexOf(dealerName)), rules);
    if (!saveScorecard(game)) return setProblem('This browser would not save the sheet. Free some storage and try again.');
    navigate(`/scorecard/${game.id}`);
  };

  return (
    <main className="mx-auto max-w-lg space-y-8 gutter py-6">
      <div className="space-y-2">
        <h1 className="title text-4xl">Score a table game</h1>
        <p className="text-muted-foreground">Enter points or track bids and tricks. Your scorecard works offline and is saved on this device.</p>
      </div>
      <form onSubmit={start} className="space-y-4">
        <fieldset className="space-y-2">
          <legend className="mb-1.5 text-sm font-medium">Players, in seating order</legend>
          {names.map((name, i) => (
            <div key={i} className="flex items-center gap-1">
              <Input
                aria-label={`Player ${i + 1}`}
                placeholder={`Player ${i + 1}`}
                value={name}
                autoComplete="off"
                enterKeyHint="next"
                onChange={(e) => update(names.map((n, at) => (at === i ? e.target.value : n)))}
              />
              <Button type="button" size="icon-sm" variant="ghost" aria-label={`Move player ${i + 1} up`} disabled={i === 0} onClick={() => move(i, -1)}>
                <ArrowUp />
              </Button>
              <Button
                type="button"
                size="icon-sm"
                variant="ghost"
                aria-label={`Move player ${i + 1} down`}
                disabled={i === names.length - 1}
                onClick={() => move(i, 1)}
              >
                <ArrowDown />
              </Button>
              <Button
                type="button"
                size="icon-sm"
                variant="ghost"
                aria-label={`Remove player ${i + 1}`}
                disabled={names.length <= 2}
                onClick={() => update(names.filter((_, at) => at !== i))}
              >
                <X />
              </Button>
            </div>
          ))}
          <Button type="button" variant="outline" size="sm" disabled={names.length >= gameInfo().max_players} onClick={() => update([...names, ''])}>
            Add a player
          </Button>
        </fieldset>
        <label className="block space-y-1.5">
          <span className="text-sm font-medium">First dealer</span>
          <NativeSelect value={first} onChange={(e) => setFirst(Number(e.target.value))}>
            {names.map((name, i) => (
              <option key={i} value={i}>
                {name.trim() || `Player ${i + 1}`}
              </option>
            ))}
          </NativeSelect>
        </label>
        <RulePicker rules={rules} onChange={setRules} />
        {problem && (
          <p role="alert" className="text-sm text-destructive">
            {problem}
          </p>
        )}
        <Button type="submit" size="lg">
          Start the scorecard
        </Button>
      </form>
      <PastGames />
    </main>
  );
}

/** One line of the round: what a player bid and won, and the points for it. */
function PlayerEntry({
  preferred,
  onPoints,
  game,
  round,
  player,
  columns,
  onChange,
}: {
  game: ManualGame;
  round: number;
  player: ManualPlayer;
  columns: string;
  preferred: boolean;
  onPoints: (points: number | null) => void;
  onChange: (part: Partial<Entry>) => void;
}) {
  const entry = entryOf(game.rounds[round], player.seatId);
  const points = game.rounds[round].scores[player.seatId];
  const { bonus_cards, mad_cards } = gameInfo();
  const { has_challenges, challenge_values } = ruleInfo(game.details);
  const step = Math.min(...Object.values(challenge_values));
  const upTo = (n: number) => Array.from({ length: n + 1 }, (_, i) => i);
  const pick = (what: keyof Entry, label: string, options: number[], text: (n: number) => string = String) => (
    <NativeSelect
      aria-label={`${player.name}, ${label}`}
      className={cn('px-1.5 text-center tabular-nums sm:px-3', what !== 'bid' && what !== 'tricks' && !entry[what] && 'text-muted-foreground')}
      value={entry[what] ?? ''}
      onChange={(e) => onChange({ [what]: Number(e.target.value) })}
    >
      {entry[what] === null && <option value="">–</option>}
      {options.map((n) => (
        <option key={n} value={n}>
          {text(n)}
        </option>
      ))}
    </NativeSelect>
  );
  const [override, setOverride] = useState<boolean | null>(null);
  const detailed = override ?? (game.rounds[round].entries[player.seatId] ? true : points === undefined && preferred);
  const exact = points !== undefined && entry.bid !== null && entry.bid === entry.tricks;
  return (
    <li className="space-y-1 py-2">
      <p className="flex items-baseline justify-between gap-2">
        <span className="min-w-0 font-semibold wrap-anywhere">{player.name}</span>
        <span className="flex shrink-0 items-center gap-1 tabular-nums">
          {exact && <Check aria-label="Exact," className="size-4 text-made" strokeWidth={3.5} />}
          {points !== undefined && (
            <>
              <span className={cn(exact && 'font-bold')}>{signed(points)}</span>
              <span className="sr-only"> points</span>
            </>
          )}
        </span>
      </p>
      <button className="min-h-11 text-sm underline" onClick={() => setOverride(!detailed)}>
        {detailed ? 'Quick points' : 'Enter details'}
      </button>
      {!detailed ? (
        <input
          type="number"
          min={-1000000}
          max={1000000}
          aria-label={`${player.name}, points`}
          className="block w-full min-h-11 rounded border p-2 text-base"
          key={String(points)}
          defaultValue={points ?? ''}
          onBlur={(e) => {
            const input = e.currentTarget;
            if (!input.validity.valid) {
              input.value = String(points ?? '');
              return;
            }
            const n = input.value === '' ? null : input.valueAsNumber;
            if (n !== (points ?? null)) onPoints(n);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              const next = e.currentTarget.closest('li')?.nextElementSibling?.querySelector<HTMLElement>('input,select');
              e.currentTarget.blur();
              next?.focus();
            }
          }}
        />
      ) : (
        <div className={cn('grid gap-1.5', columns)}>
          {pick('bid', 'bid', upTo(handSize(game, round)))}
          {pick('tricks', 'tricks won', upTo(handSize(game, round)))}
          {pick('bonus', 'Bonus cards', upTo(bonus_cards))}
          {pick('mad', 'Mad cards', upTo(mad_cards))}
          {has_challenges &&
            pick(
              'challenge',
              'challenge points',
              upTo(20).map((i) => (10 - i) * step),
              (n) => (n ? signed(n) : '0'),
            )}
        </div>
      )}
    </li>
  );
}

function RoundEntry({ game, round, onChange }: { game: ManualGame; round: number; onChange: (game: ManualGame) => void }) {
  const challenges = ruleInfo(game.details).has_challenges;
  const [preferred, setPreferred] = useState(() => localStorage.getItem('rage.detailed') === '1');
  const columns = challenges ? 'grid-cols-5' : 'grid-cols-4';
  const size = handSize(game, round);
  const bids = sumOf(game, round, 'bid');
  const won = sumOf(game, round, 'tricks');
  return (
    <section aria-label="This round" className="space-y-2 rounded-xl border bg-card p-3 sm:p-4">
      <h2 className="title text-2xl">Round {round + 1}</h2>
      <label className="flex min-h-11 items-center gap-2">
        <input
          type="checkbox"
          checked={preferred}
          onChange={(e) => {
            setPreferred(e.target.checked);
            localStorage.setItem('rage.detailed', e.target.checked ? '1' : '0');
          }}
        />{' '}
        Detailed scoring by default
      </label>
      <p className="text-sm text-muted-foreground">
        {size} {size === 1 ? 'card' : 'cards'} each. {dealer(game, round).name} deals.
      </p>
      <div aria-hidden className={cn('grid gap-1.5 text-center text-xs font-medium text-muted-foreground', columns)}>
        <span>Bid</span>
        <span>Won</span>
        <span>Bonus</span>
        <span>Mad</span>
        {challenges && <span>Challenge</span>}
      </div>
      <ul className="divide-y">
        {game.players.map((p) => (
          <PlayerEntry
            key={`${round}:${p.seatId}:${preferred}`}
            preferred={preferred}
            onPoints={(points) => onChange(setPoints(game, round, p.seatId, points))}
            game={game}
            round={round}
            player={p}
            columns={columns}
            onChange={(part) => onChange(setEntry(game, round, p.seatId, part))}
          />
        ))}
      </ul>
      <p role="status" className="text-sm">
        {bids !== null && `Bids add up to ${bids} of ${size}.`} {won !== null && `Tricks won: ${won} of ${size}.`}
        {won !== null && won > size && <span className="font-semibold text-destructive"> That is too many.</span>}
      </p>
      <Button
        size="sm"
        variant="ghost"
        disabled={!Object.keys(game.rounds[round].entries).length && !Object.keys(game.rounds[round].scores).length}
        onClick={() => {
          if (window.confirm(`Clear everything in round ${round + 1}?`)) onChange(clearRound(game, round));
        }}
      >
        Clear round
      </Button>
    </section>
  );
}

function FinalStandings({ game }: { game: ManualGame }) {
  const table = standings(game);
  const winners = table.filter((s) => s.place === 1);
  return (
    <section aria-labelledby="standings" className="space-y-3 rounded-xl bg-table p-5 text-table-foreground">
      <h2 id="standings" className="title text-4xl">
        {winners.length > 1 ? `A tie: ${winners.map((w) => w.name).join(' and ')} win` : `${winners[0].name} wins`}
      </h2>
      <ol className="space-y-1">
        {table.map((s) => (
          <li key={s.seatId} className="flex justify-between gap-4 tabular-nums">
            <span>
              {s.place}. {s.name}
            </span>
            <span className="font-semibold">{s.total}</span>
          </li>
        ))}
      </ol>
      <p className="text-sm opacity-80">Pick a round below to fix it, and the standings follow.</p>
    </section>
  );
}

export function ScorecardGameRoute() {
  const { id = '' } = useParams();
  const navigate = useNavigate();
  const [game, setGame] = useState(() => getScorecard(id));
  const [history, setHistory] = useState<ManualGame[]>([]);
  const [saved, setSaved] = useState(true);
  const [picked, setPicked] = useState<number | null>(() => (game ? currentRound(game) : null));
  const { remove, problem } = useDeleteSheet();
  const latest = useRef(game);
  latest.current = game;
  // Account updates are not edits, so they skip the undo list.
  const store = useCallback((update: (game: ManualGame) => ManualGame) => {
    if (!latest.current) return;
    const next = update(latest.current);
    latest.current = next;
    setGame(next);
    setSaved(saveScorecard(next));
  }, []);

  useEffect(() => {
    setGame(getScorecard(id));
    setHistory([]);
    const opened = getScorecard(id);
    setPicked(opened ? currentRound(opened) : null);
  }, [id]);

  if (!game) {
    return (
      <main className="gutter mx-auto max-w-lg py-6">
        <h1 className="title text-4xl">There is no scorecard here</h1>
        <p className="mt-2">
          It may have been deleted, or saved in another browser.{' '}
          <Link to="/scorecard" className="underline underline-offset-4">
            Start a new one
          </Link>
        </p>
      </main>
    );
  }

  const change = (next: ManualGame) => {
    if (next === game) return;
    next = edited(next);
    setHistory((h) => [...h.slice(-99), game]);
    setGame(next);
    setSaved(saveScorecard(next));
  };
  const undo = () => {
    const previous = history.at(-1);
    if (!previous) return;
    // The account copy is whatever was saved last, not what it was then.
    const restored = edited({ ...previous, account: game.account });
    setHistory(history.slice(0, -1));
    setGame(restored);
    setSaved(saveScorecard(restored));
  };

  const live = currentRound(game);
  // Stays on a round that was just completed, so it can be checked before going on.
  const active = Math.min(picked ?? live ?? game.rounds.length - 1, live ?? game.rounds.length - 1);
  const finished = live === null;
  const sheet = sheetView(game.players, game.rounds);

  return (
    <main className="mx-auto max-w-3xl space-y-5 gutter py-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="flex items-center gap-2 title text-4xl">
            Scorecard <ManualBadge />
          </h1>
          <p className="text-sm text-muted-foreground">
            Started {when(game.startedAt)}. {rulesName(game.details)}.
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button variant="outline" size="sm" onClick={undo} disabled={history.length === 0}>
            <Undo2 /> Undo
          </Button>
          <Button asChild variant="outline" size="sm">
            <Link to={`/scorecard?from=${game.id}`}>New game, same players</Link>
          </Button>
        </div>
      </div>
      {!saved && (
        <p role="alert" className="text-sm text-destructive">
          This browser would not save the sheet. Keep the page open, or free some storage.
        </p>
      )}

      {finished && <FinalStandings game={game} />}
      <ScorecardAccount game={game} onStore={store} />

      <nav aria-label="Rounds" className="grid grid-cols-5 gap-1.5 sm:grid-cols-10">
        {game.rounds.map((_, r) => (
          <Button
            key={r}
            className="w-full"
            variant={r === active ? 'default' : 'outline'}
            aria-label={`Round ${r + 1}${roundComplete(game, r) ? ', done' : ''}`}
            aria-current={r === active || undefined}
            disabled={live !== null && r > live}
            onClick={() => setPicked(r)}
          >
            {r + 1}
          </Button>
        ))}
      </nav>
      <RoundEntry game={game} round={active} onChange={change} />
      {roundComplete(game, active) && active + 1 < game.rounds.length && (
        <Button
          size="lg"
          className="w-full"
          onClick={() => {
            setPicked(active + 1);
            document.querySelector('nav[aria-label="Rounds"]')?.scrollIntoView();
          }}
        >
          Go to round {active + 2}
        </Button>
      )}

      {sheet.results.length > 0 && (
        <section aria-label="All rounds" className="rounded-xl border bg-card p-3 max-[374px]:p-1.5 sm:p-4">
          <ScoreSheet view={sheet} />
        </section>
      )}
      <div className="flex flex-wrap gap-2">
        <Button asChild variant="outline">
          <Link to="/scorecard">All scorecards</Link>
        </Button>
        <Button
          variant="ghost"
          onClick={async () => {
            if (!(await remove(game))) return;
            deleteScorecard(game.id);
            navigate('/scorecard');
          }}
        >
          <Trash2 /> Delete
        </Button>
      </div>
      {problem && (
        <p role="alert" className="text-sm text-destructive">
          {problem}
        </p>
      )}
    </main>
  );
}
