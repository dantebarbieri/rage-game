import { useCallback, useMemo, useState, useSyncExternalStore } from 'react';
import { Download, Minus, Play, Plus, Trash2, User } from 'lucide-react';
import { Link, useNavigate, useParams } from 'react-router-dom';
import { GameBoard } from '@/components/game/game-board';
import { GameOptions } from '@/components/game/game-options';
import { PlayTabs } from '@/components/online/play-tabs';
import { NextBand } from '@/components/bars';
import { BotBadge } from '@/components/game/bot-badge';
import { BotOptions } from '@/components/levels';
import { RulePicker } from '@/components/rule-picker';
import { ImportSave } from '@/components/import-save';
import { Button } from '@/components/ui/button';
import { Input, NativeSelect } from '@/components/ui/field';
import { BOT_NAMES, nameBots } from '@/lib/bot-names';
import { errorText, gameInfo, LocalGame, ruleInfo } from '@/lib/engine';
import { deleteGame, exportGame, getGame, listGames, newGameId, setReplay, storeGame } from '@/lib/saves';
import { useSettings } from '@/lib/settings';
import { useAccount, useOnline } from '@/lib/accounts';
import { enqueue, flush, isWaiting, submissionFor, subscribe } from '@/lib/local-history';
import { skill } from '@/lib/ratings';
import { rulesName } from '@/lib/rules-text';
import { listNames } from '@/lib/table';
import type { RuleOptions, Seat } from '@/types';

const SETUP_KEY = 'rage.setup';
/** Company for someone who has just started. */
const PLAIN = 'Steady';

interface Setup {
  rules: RuleOptions;
  seats: Seat[];
}

const lineup = (...bots: string[]): Seat[] => [
  { name: 'You', strategy: null },
  ...bots.map((strategy, i) => ({ name: BOT_NAMES[i], strategy })),
];
/** Challenges are no fun without someone who lies and someone who doubts. */
const LINEUPS = { fair_play: lineup('Steady', 'Hothead', 'Monk'), challenges: lineup('Steady', 'Fibber', 'Skeptic') };

function readSetup(): Setup {
  try {
    const setup = JSON.parse(localStorage.getItem(SETUP_KEY) ?? '') as Setup;
    const { rules } = ruleInfo(setup.rules);
    return { rules, seats: allowed(rules, setup.seats) };
  } catch {
    return { rules: gameInfo().defaults, seats: LINEUPS.fair_play };
  }
}

/** Swap out bots that do not play with these settings. A lineup nobody touched changes with the ruleset. */
function allowed(rules: RuleOptions, seats: Seat[]): Seat[] {
  const same = (list: Seat[]) => JSON.stringify(list) === JSON.stringify(seats);
  if (Object.values(LINEUPS).some(same)) return LINEUPS[rules.ruleset];
  const bots = ruleInfo(rules).strategies.map((s) => s.name);
  return seats.map((s) => (s.strategy && !bots.includes(s.strategy) ? { ...s, strategy: PLAIN } : s));
}

function SavedGames({ version, refresh }: { version: number; refresh: () => void }) {
  const games = useMemo(listGames, [version]);
  const navigate = useNavigate();
  const [confirm, setConfirm] = useState<string | null>(null);
  return (
    <section aria-labelledby="saved" className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="saved" className="title text-2xl">
          Saved games
        </h2>
        <ImportSave
          onOpen={(text) => {
            storeGame(newGameId(), text);
            refresh();
          }}
        />
      </div>
      <p className="text-sm text-muted-foreground">
        Games are kept in this browser. A save file reveals every hidden card, so do not share or open one in the middle
        of a game.
      </p>
      {games.length === 0 && (
        <p className="rounded-lg border border-dashed p-4 text-sm">Games you start will appear here.</p>
      )}
      <ul className="space-y-2">
        {games.map(({ id, info, text, updated }) => (
          <li key={id} className="space-y-2 rounded-lg border bg-card p-3">
            <div>
              <p className="font-medium">{info.seats.map((s) => s.name).join(', ')}</p>
              <p className="text-sm text-muted-foreground">
                {rulesName(info.rules)},{' '}
                {info.finished ? `finished with ${info.totals.join(', ')} points` : `round ${info.round + 1} of ${gameInfo().num_rounds}`},{' '}
                {new Date(updated).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })}
              </p>
            </div>
            <div className="flex flex-wrap gap-2">
              {info.finished ? (
                <Button
                  size="sm"
                  onClick={() => {
                    setReplay(text);
                    navigate('/replay');
                  }}
                >
                  <Play aria-hidden /> Replay
                </Button>
              ) : (
                <Button size="sm" asChild>
                  <Link to={`/play/${id}`}>
                    <Play aria-hidden /> Continue
                  </Link>
                </Button>
              )}
              <Button
                size="sm"
                variant="outline"
                onClick={() =>
                  exportGame(
                    text,
                    info.seats.map((s) => s.name),
                  )
                }
              >
                <Download aria-hidden /> Export
              </Button>
              <Button
                size="sm"
                variant={confirm === id ? 'destructive' : 'ghost'}
                onClick={() => {
                  if (confirm !== id) return setConfirm(id);
                  deleteGame(id);
                  setConfirm(null);
                  refresh();
                }}
              >
                <Trash2 aria-hidden /> {confirm === id ? 'Delete for good' : 'Delete'}
              </Button>
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function PlayRoute() {
  const [setup, setSetup] = useState<Setup>(readSetup);
  const [settings, update] = useSettings();
  const { account } = useAccount();
  const [version, setVersion] = useState(0);
  const [problem, setProblem] = useState<string | null>(null);
  const navigate = useNavigate();
  const { strategies } = ruleInfo(setup.rules);
  const { min_players, max_players } = gameInfo();
  const { seats } = setup;
  const people = seats.filter((s) => s.strategy === null).length;

  const setName = (at: number, name: string) =>
    setSetup({ ...setup, seats: seats.map((s, i) => (i === at ? { ...s, name } : s)) });
  const setPlayer = (at: number, strategy: string | null) =>
    setSetup({ ...setup, seats: nameBots(seats.map((s, i) => (i === at ? { ...s, strategy } : s))) });
  const addSeat = () => setSetup({ ...setup, seats: nameBots([...seats, { name: '', strategy: PLAIN }]) });

  const start = () => {
    try {
      const seated = seats.map((s, i) => (s.strategy ? s : { ...s, name: s.name.trim() || `Player ${i + 1}` }));
      const named = nameBots(seated, account ? [account.name] : []).map((s) => ({ ...s, name: s.name.trim() }));
      const game = LocalGame.create(setup.rules, named);
      const id = newGameId();
      if (!storeGame(id, game.save()))
        throw new Error('This browser would not store the game. Free some space and try again.');
      localStorage.setItem(SETUP_KEY, JSON.stringify(setup));
      navigate(`/play/${id}`);
    } catch (error) {
      setProblem(errorText(error));
    }
  };

  return (
    <main className="mx-auto max-w-6xl space-y-6 gutter py-6">
      <PlayTabs />
      <div className="grid grid-cols-1 gap-10 lg:grid-cols-[3fr_2fr]">
        <section aria-labelledby="new-game" className="space-y-6">
          <h1 id="new-game" className="title text-4xl">
            New game
          </h1>
          <RulePicker rules={setup.rules} onChange={(rules) => setSetup({ rules, seats: allowed(rules, seats) })} />
          <div className="space-y-2">
            <h2 className="text-sm font-medium">Players, in turn order</h2>
            <ol className="space-y-2">
              {seats.map((seat, i) => {
                const info = strategies.find((s) => s.name === seat.strategy);
                return (
                  <li key={i} className="rounded-lg border bg-card p-2.5">
                    <div className="flex items-center gap-2">
                      <div className="grid w-9 shrink-0 place-items-center">
                        {seat.strategy ? (
                          <BotBadge name={seat.name.trim() || `Player ${i + 1}`} bot={{ strategy: seat.strategy }} rules={setup.rules} />
                        ) : (
                          <User aria-hidden className="size-5 text-primary" />
                        )}
                      </div>
                      <div className="flex min-w-0 flex-1 flex-wrap gap-2">
                        <Input
                          className="grow basis-40"
                          aria-label={`Name of player ${i + 1}`}
                          value={seat.name}
                          maxLength={16}
                          onChange={(e) => setName(i, e.target.value)}
                        />
                        <NativeSelect
                          className="grow basis-40"
                          aria-label={`Who plays seat ${i + 1}`}
                          value={seat.strategy ?? ''}
                          onChange={(e) => setPlayer(i, e.target.value || null)}
                        >
                          <option value="">Person</option>
                          <BotOptions bots={strategies} />
                        </NativeSelect>
                      </div>
                      <Button
                        variant="ghost"
                        size="icon"
                        aria-label={`Remove ${seat.name || `player ${i + 1}`}`}
                        disabled={seats.length <= min_players}
                        onClick={() => setSetup({ ...setup, seats: seats.filter((_, at) => at !== i) })}
                      >
                        <Minus />
                      </Button>
                    </div>
                    {info && (
                      <p className="mt-1.5 pl-11 text-sm text-muted-foreground">
                        <span className="font-medium text-foreground">{skill(info)}.</span> {info.summary}
                      </p>
                    )}
                  </li>
                );
              })}
            </ol>
            <Button variant="outline" disabled={seats.length >= max_players} onClick={addSeat}>
              <Plus aria-hidden /> Add a player
            </Button>
            {people > 1 && (
              <p className="text-sm text-muted-foreground">
                Hands are hidden between turns, and the game asks you to pass the device.
              </p>
            )}
          </div>
          <GameOptions settings={settings} update={update} />
          {problem && (
            <p role="alert" className="text-sm text-destructive">
              {problem}
            </p>
          )}
          <NextBand>
            <Button
              size="lg"
              className="min-h-12 flex-1 text-base font-bold sm:flex-none sm:px-8"
              disabled={people === 0}
              onClick={start}
            >
              Deal the cards
            </Button>
            <p className="hidden text-sm sm:block">
              {listNames(seats.map((s) => s.name))}, {rulesName(setup.rules)}
            </p>
          </NextBand>
          {people === 0 && (
            <p className="text-sm">
              At least one person has to play. To watch bots, use the{' '}
              <Link to="/simulator" className="underline underline-offset-4">
                simulator
              </Link>
              .
            </p>
          )}
        </section>
        <SavedGames version={version} refresh={() => setVersion((v) => v + 1)} />
      </div>
    </main>
  );
}

/** Says so when a finished game cannot reach its player's history yet. */
function WaitingNote({ id }: { id: string }) {
  const { account, status } = useAccount();
  const waits = useSyncExternalStore(subscribe, () => isWaiting(id));
  const signedOut = status === 'ready' && !account;
  if (!waits || status === 'connecting' || (status === 'ready' && !signedOut)) return null;
  return (
    <p role="status" className="basis-full text-sm text-table-foreground">
      This game is waiting to be added to your history. It will be sent when{' '}
      {signedOut ? 'you sign in' : 'your account connects'}.
    </p>
  );
}

export function GameRoute() {
  const { id = '' } = useParams();
  const navigate = useNavigate();
  const [settings, update] = useSettings();
  const [unsaved, setUnsaved] = useState(false);
  const loaded = useMemo(() => {
    const stored = getGame(id);
    if (!stored) return { problem: 'This game is not saved in this browser.' };
    try {
      return { game: LocalGame.load(stored.text) };
    } catch (error) {
      return { problem: errorText(error) };
    }
  }, [id]);
  const { game } = loaded;
  const { meta } = useOnline();
  const { account, getToken } = useAccount();
  const accountsOff = meta !== null && !meta.accounts;
  const save = useCallback(() => {
    if (!game) return;
    const text = game.save();
    setUnsaved(!storeGame(id, text));
    if (accountsOff || game.view(null).phase !== 'game_over') return;
    const submission = submissionFor(id, text, getGame(id)?.started ?? Date.now(), Date.now());
    if (!submission) return;
    enqueue(submission, account);
    if (account) void flush(account.id, getToken);
  }, [game, id, accountsOff, account, getToken]);

  if (!game) {
    return (
      <main className="gutter mx-auto max-w-lg space-y-4 py-6">
        <h1 className="title text-3xl">This game will not open</h1>
        <p>{loaded.problem}</p>
        <Button asChild>
          <Link to="/play">Back to your games</Link>
        </Button>
      </main>
    );
  }
  const again = () => {
    const next = newGameId();
    storeGame(next, LocalGame.create(game.view(null).rules, nameBots(game.seats, account ? [account.name] : [])).save());
    navigate(`/play/${next}`);
  };
  return (
    <main className="flex min-h-[calc(100dvh-var(--bars))] flex-col bg-table pt-(--inset-top) pb-[max(0px,var(--inset-bottom)-var(--bars))]">
      <h1 className="sr-only">Rage game</h1>
      {unsaved && (
        <p role="alert" className="bg-[#f7d5d8] px-3 py-2 text-sm text-[#5c0a18]">
          This browser is not saving your game. Export it from the options before you leave.
        </p>
      )}
      <GameBoard
        key={id}
        game={game}
        settings={settings}
        onChange={save}
        options={
          <div className="space-y-5">
            <GameOptions settings={settings} update={update} />
            <div className="flex flex-wrap gap-2 border-t pt-4">
              <Button asChild variant="outline">
                <Link to="/play">Leave the game</Link>
              </Button>
              <Button
                variant="outline"
                onClick={() =>
                  exportGame(
                    game.save(),
                    game.seats.map((s) => s.name),
                  )
                }
              >
                <Download aria-hidden /> Export
              </Button>
            </div>
            <p className="text-sm text-muted-foreground">
              Your game is saved after every move. An exported file reveals every hidden card.
            </p>
          </div>
        }
        ending={
          <div className="flex flex-wrap gap-2 pb-2">
            <WaitingNote id={id} />
            <Button size="lg" className="font-bold" onClick={again}>
              Play again
            </Button>
            <Button
              size="lg"
              variant="secondary"
              onClick={() => {
                setReplay(game.save());
                navigate('/replay');
              }}
            >
              Watch the replay
            </Button>
            <Button size="lg" variant="secondary" onClick={() => {
              setReplay(game.save());
              navigate('/replay?review');
            }}>
              Review decisions
            </Button>
            <Button size="lg" variant="secondary" asChild>
              <Link to="/play">Your games</Link>
            </Button>
          </div>
        }
      />
    </main>
  );
}
