import { useEffect, useRef, useState } from 'react';
import { Minus, Pause, Play, Plus, Square } from 'lucide-react';
import { useNavigate } from 'react-router-dom';
import { BotOptions } from '@/components/levels';
import { RulePicker } from '@/components/rule-picker';
import { Button } from '@/components/ui/button';
import { Input, NativeSelect } from '@/components/ui/field';
import { gameInfo, randomSeed, ruleInfo } from '@/lib/engine';
import { skill } from '@/lib/ratings';
import { rulesName } from '@/lib/rules-text';
import { setReplay } from '@/lib/saves';
import { listNames } from '@/lib/table';
import { LISTED, Simulation, type Progress } from '@/lib/simulation';
import type { Estimate, SimulationConfig, SimulationSummary, StrategyInfo } from '@/types';

interface Results extends Progress {
  run: SimulationConfig;
}

type Status = 'idle' | 'running' | 'paused' | 'done';

const estimate = (e: Estimate, digits: number, scale = 1) => (
  <>
    {(e.mean * scale).toFixed(digits)}
    <span className="text-muted-foreground"> ±{(e.margin * scale).toFixed(digits)}</span>
  </>
);

function SeatTable({ run, summary }: { run: SimulationConfig; summary: SimulationSummary }) {
  const open = run.rules.ruleset === 'challenges';
  const heads = ['Wins, %', 'Score', 'Lowest to highest', 'Exact bids, %', 'Too many, %', 'Too few, %', 'Bid', 'Won'];
  return (
    <div className="overflow-x-auto rounded-xl border bg-card p-3 sm:p-4" tabIndex={0} role="region" aria-label="Results per bot">
      <table className="w-full min-w-[46rem] text-sm tabular-nums">
        <caption className="mb-2 text-left">
          <span className="title text-xl">{rulesName(run.rules)}</span>
          <span className="block text-muted-foreground">
            {summary.num_games.toLocaleString()} games. {estimate(summary.points_per_round, 2)} points per player and
            round.
          </span>
        </caption>
        <thead>
          <tr className="border-b text-right">
            <th scope="col" className="py-2 text-left font-medium">
              Bot
            </th>
            {[...heads, ...(open ? ['Rules broken', 'Caught', 'Challenges'] : [])].map((head) => (
              <th key={head} scope="col" className="px-2 align-bottom font-medium">
                {head}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {summary.seats.map((seat, i) => (
            <tr key={i} className="border-b text-right last:border-0">
              <th scope="row" className="py-2 text-left font-medium whitespace-nowrap">
                {i + 1}. {run.strategies[i]}
              </th>
              <td className="px-2">{estimate(seat.win_rate, 1, 100)}</td>
              <td className="px-2">{estimate(seat.score, 1)}</td>
              <td className="px-2 whitespace-nowrap">
                {seat.min_score} to {seat.max_score}
              </td>
              <td className="px-2">{estimate(seat.exact_rate, 1, 100)}</td>
              <td className="px-2">{(seat.over_rate * 100).toFixed(1)}</td>
              <td className="px-2">{(seat.under_rate * 100).toFixed(1)}</td>
              <td className="px-2">{seat.bid.toFixed(2)}</td>
              <td className="px-2">{seat.tricks.toFixed(2)}</td>
              {open && (
                <>
                  <td className="px-2">{seat.illegal_plays.toFixed(2)}</td>
                  <td className="px-2">{seat.caught.toFixed(2)}</td>
                  <td className="px-2">{seat.challenges.toFixed(2)}</td>
                </>
              )}
            </tr>
          ))}
        </tbody>
      </table>
      <p className="mt-2 text-xs text-muted-foreground">
        Bid and won are tricks per round.{open && ' Rules broken, caught and challenges are per game.'}
      </p>
    </div>
  );
}

function GameList({ results, onWatch }: { results: Results; onWatch: (index: number) => void }) {
  return (
    <section aria-labelledby="games" className="space-y-3">
      <h2 id="games" className="title text-2xl">
        Games
      </h2>
      <p className="text-sm text-muted-foreground">
        Pick any game to replay it card by card. The first {LISTED} are listed.
      </p>
      <ul className="grid max-h-96 grid-cols-1 gap-1.5 overflow-y-auto rounded-xl border bg-card p-2 sm:grid-cols-2">
        {results.rows[0].map((row) => (
          <li key={row.index}>
            <button
              type="button"
              className="flex w-full cursor-pointer items-baseline gap-2 rounded-md px-2 py-1.5 text-left text-sm tabular-nums hover:bg-accent focus-visible:bg-accent touch:py-3"
              onClick={() => onWatch(row.index)}
            >
              <span className="w-10 shrink-0 text-muted-foreground">{row.index + 1}</span>
              <span className="min-w-0 flex-1">{listNames(row.winners.map((w) => results.run.strategies[w]))} won</span>
              <span className="shrink-0 text-muted-foreground">{row.scores.join(' ')}</span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

function BotGuide({ bots, open }: { bots: StrategyInfo[]; open: boolean }) {
  return (
    <ul className="grid grid-cols-1 items-start gap-3 sm:grid-cols-2 lg:grid-cols-3">
      {bots.map((bot) => (
        <li key={bot.name} className="rounded-xl border bg-card">
          <details>
            <summary className="cursor-pointer p-4">
              <span className="title text-xl">{bot.name}</span>
              <span className="ml-2 text-sm font-medium">{skill(bot)}</span>
              <span className="mt-1 block text-sm">{bot.summary}</span>
            </summary>
            <dl className="space-y-2 border-t p-4 text-sm">
              {[
                ['Bidding', bot.bidding],
                ['Playing', bot.playing],
                ...(open ? [['Honesty', bot.honesty]] : []),
                ['Good at', bot.strengths.join('. ')],
                ['Weak at', bot.weaknesses.join('. ')],
              ].map(([term, text]) => (
                <div key={term}>
                  <dt className="font-medium">{term}</dt>
                  <dd className="text-muted-foreground">{text}</dd>
                </div>
              ))}
            </dl>
          </details>
        </li>
      ))}
    </ul>
  );
}

export default function SimulatorRoute() {
  const navigate = useNavigate();
  const [rules, setRules] = useState(gameInfo().defaults);
  const [bots, setBots] = useState(['Mastermind', 'Counter', 'Steady', 'Monk']);
  const [games, setGames] = useState('1000');
  const [seed, setSeed] = useState(() => String(randomSeed() % 1_000_000));
  const [status, setStatus] = useState<Status>('idle');
  const [results, setResults] = useState<Results | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const simulation = useRef<Simulation | null>(null);

  const { max_players } = gameInfo();
  const { strategies: roster } = ruleInfo(rules);
  const lineup = bots.map((b) => (roster.some((s) => s.name === b) ? b : 'Steady'));

  useEffect(() => {
    const running = new Simulation({
      onProgress: (progress) => {
        setResults((now) => now && { ...now, ...progress });
        if (progress.finished) setStatus('done');
      },
      onGame: (text) => {
        setReplay(text);
        navigate('/replay');
      },
      onError: (message) => {
        setProblem(message);
        setStatus('done');
      },
    });
    simulation.current = running;
    return () => running.close();
  }, [navigate]);

  const count = Math.round(Number(games));
  const valid = count >= 1 && count <= 200_000 && /^\d{1,15}$/.test(seed);

  const start = () => {
    const run = { rules, strategies: lineup, num_games: count, base_seed: Number(seed) };
    setProblem(null);
    setResults({ run, summaries: [], rows: [[]], elapsed: 0, finished: false });
    setStatus('running');
    simulation.current?.start([run]);
  };
  const busy = status === 'running' || status === 'paused';
  const done = results?.summaries[0]?.num_games ?? 0;
  const total = results?.run.num_games ?? 0;
  const ready = done > 0;

  return (
    <main className="mx-auto max-w-6xl space-y-10 gutter py-6">
      <section className="space-y-5" aria-labelledby="simulator">
        <div>
          <h1 id="simulator" className="title text-4xl">
            Simulator
          </h1>
          <p className="mt-1 max-w-prose text-muted-foreground">
            Bots play full games on your device. The ± figures are 95% confidence intervals: more games make them
            narrower.
          </p>
        </div>
        <fieldset disabled={busy} className="max-w-2xl">
          <legend className="sr-only">Settings</legend>
          <RulePicker rules={rules} onChange={setRules} />
        </fieldset>
        <fieldset disabled={busy}>
          <legend className="mb-1.5 text-sm font-medium">Bots</legend>
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-4">
            {lineup.map((bot, i) => (
              <div key={i} className="flex gap-1">
                <NativeSelect
                  aria-label={`Bot ${i + 1}`}
                  value={bot}
                  onChange={(e) => setBots(lineup.map((b, at) => (at === i ? e.target.value : b)))}
                >
                  <BotOptions bots={roster} />
                </NativeSelect>
                {lineup.length > 2 && (
                  <Button
                    variant="ghost"
                    size="icon-lg"
                    aria-label={`Remove bot ${i + 1}`}
                    onClick={() => setBots(lineup.filter((_, at) => at !== i))}
                  >
                    <Minus />
                  </Button>
                )}
              </div>
            ))}
            {lineup.length < max_players && (
              <Button variant="outline" className="h-10 touch:h-11" onClick={() => setBots([...lineup, 'Steady'])}>
                <Plus aria-hidden /> Add a bot
              </Button>
            )}
          </div>
          <Button variant="link" className="px-0" onClick={() => setBots(lineup.map(() => lineup[0]))}>
            Make every seat {lineup[0]}
          </Button>
        </fieldset>
        <div className="flex flex-wrap items-end gap-3">
          <label className="w-32 text-sm font-medium">
            Games
            <Input
              className="mt-1"
              type="number"
              inputMode="numeric"
              min={1}
              max={200000}
              value={games}
              disabled={busy}
              onChange={(e) => setGames(e.target.value)}
            />
          </label>
          <label className="w-36 text-sm font-medium">
            Seed
            <Input
              className="mt-1"
              inputMode="numeric"
              value={seed}
              disabled={busy}
              onChange={(e) => setSeed(e.target.value)}
            />
          </label>
          {!busy && (
            <Button size="lg" data-focus-home disabled={!valid} onClick={start}>
              <Play aria-hidden /> Run
            </Button>
          )}
          {busy && (
            <>
              <Button
                size="lg"
                data-focus-home
                onClick={() => {
                  simulation.current?.control(status === 'paused' ? 'resume' : 'pause');
                  setStatus(status === 'paused' ? 'running' : 'paused');
                }}
              >
                {status === 'paused' ? <Play aria-hidden /> : <Pause aria-hidden />}{' '}
                {status === 'paused' ? 'Resume' : 'Pause'}
              </Button>
              <Button size="lg" variant="outline" onClick={() => simulation.current?.control('stop')}>
                <Square aria-hidden /> Stop
              </Button>
            </>
          )}
        </div>
        {!valid && (
          <p role="alert" className="text-sm text-destructive">
            Enter 1 to 200,000 games and a whole-number seed.
          </p>
        )}
        {problem && (
          <p role="alert" className="text-sm text-destructive">
            {problem}
          </p>
        )}
      </section>

      {results && (
        <section aria-label="Results" className="space-y-5">
          <div>
            <progress
              className="h-2 w-full appearance-none overflow-hidden rounded-full bg-muted [&::-moz-progress-bar]:bg-primary [&::-webkit-progress-bar]:bg-muted [&::-webkit-progress-value]:bg-primary"
              max={total}
              value={done}
              aria-label="Games played"
            />
            <p className="text-sm text-muted-foreground tabular-nums">
              {done.toLocaleString()} of {total.toLocaleString()} games
              {results.elapsed > 0 && `, ${Math.round(done / (results.elapsed / 1000)).toLocaleString()} a second`}
              {status === 'paused' && ', paused'}
              {status === 'done' && done < total && ', stopped early'}
            </p>
          </div>
          {ready && <SeatTable run={results.run} summary={results.summaries[0]} />}
          {ready && (
            <p className="text-sm text-muted-foreground">
              Every game seats the bots in a new random order, so nobody always plays after the same bot.
            </p>
          )}
          {ready && <GameList results={results} onWatch={(index) => simulation.current?.game(0, index)} />}
        </section>
      )}

      <section aria-labelledby="bots" className="space-y-4">
        <h2 id="bots" className="title text-2xl">
          The bots
        </h2>
        <BotGuide bots={roster} open={rules.ruleset === 'challenges'} />
      </section>
    </main>
  );
}
