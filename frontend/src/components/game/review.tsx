import { useEffect, useState } from 'react';
import { CircleAlert, CircleCheck, Diamond, Equal, Flame, OctagonX, TriangleAlert, X } from 'lucide-react';
import { useSearchParams } from 'react-router-dom';
import { Button } from '@/components/ui/button';
import { NativeSelect } from '@/components/ui/field';
import { cardInText } from '@/lib/cards';
import type { Replay } from '@/lib/engine';
import type { Forecast, Review } from '@/types';

export interface ReviewProps {
  ownSeat?: number;
  onReview?: (seat: number, review: Review) => void;
}

function choice({ action }: Forecast) {
  if (action.type === 'bid') return `Bid ${action.tricks}`;
  const { named } = action;
  return cardInText(action.card) + (named ? ` as ${named.color} ${named.end ?? ''}` : '');
}

const percent = (n: number) => `${Math.round(n * 100)}%`;

type Decision = Review['decisions'][number];
type Grade = Decision['grade'];
const marks = {
  Brilliant: [Diamond, 'text-teal-700 dark:text-teal-300'],
  Great: [Flame, 'text-blue-700 dark:text-blue-300'],
  Best: [CircleCheck, 'text-green-700 dark:text-green-300'],
  Close: [Equal, 'text-muted-foreground'],
  Inaccuracy: [CircleAlert, 'text-yellow-800 dark:text-yellow-300'],
  Mistake: [TriangleAlert, 'text-orange-700 dark:text-orange-300'],
  Blunder: [OctagonX, 'text-red-700 dark:text-red-300'],
} as const;

function Mark({ grade }: { grade: Grade }) {
  const [Icon, color] = marks[grade];
  return <span className={`inline-flex items-center gap-1 font-semibold ${color}`}><Icon aria-hidden className="size-4" />{grade}</span>;
}

function Comparison({ move }: { move: Decision }) {
  const { actual, alternative, samples, options } = move;
  const gap = actual.margin - alternative.margin;
  return <details>
    <summary className="cursor-pointer py-1">{choice(actual)} · {gap > 0 ? '+' : ''}{gap.toFixed(1)} expected points</summary>
    <p>Best alternative: {choice(alternative)}. Chance of hitting the bid: {percent(actual.exact)} vs. {percent(alternative.exact)}.</p>
    <p className="text-muted-foreground">{options} options · {samples} deals each</p>
  </details>;
}

function Findings({ review, jump, filter, select, shown }: {
  review: Review; jump: (index: number) => void; filter: Grade | null;
  select: (grade: Grade | null) => void; shown: Decision[];
}) {
  const { decisions, estimate } = review;
  return (
    <div className="space-y-3 text-sm">
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="rounded-lg bg-muted p-3">
          <h3 className="font-semibold">Decisions · {decisions.length} reviewed</h3>
          <p>{estimate ? `Single-game Elo ≈ ${estimate.rating} (rough range ${estimate.lower} to ${estimate.upper})` :
            'No Elo estimate. This needs enough decisions under the default rules.'}</p>
          <p>Average missed margin: {review.loss.toFixed(2)} points per choice.</p>
        </div>
        <div className="rounded-lg bg-muted p-3">
          <h3 className="font-semibold">Deal luck · opening trumps and Wilds</h3>
          <p>{review.trumps_and_wilds} dealt across all rounds, compared with {review.expected.toFixed(1)} expected after the opening flips.</p>
        </div>
      </div>
      <div role="group" aria-label="Filter decisions" className="grid grid-cols-2 gap-1.5 sm:grid-cols-4">
        <Button variant={filter ? 'outline' : 'secondary'} aria-pressed={!filter} onClick={() => select(null)}>All {decisions.length}</Button>
        {(Object.keys(marks) as Grade[]).map(grade => {
          const count = decisions.filter(d => d.grade === grade).length;
          return <Button key={grade} variant={filter === grade ? 'secondary' : 'outline'} disabled={!count}
            className="justify-between gap-1 px-1.5 text-xs" aria-label={`${grade} ${count}`}
            aria-pressed={filter === grade} onClick={() => select(filter === grade ? null : grade)}>
            <Mark grade={grade} /><strong>{count}</strong>
          </Button>;
        })}
      </div>
      <details>
        <summary className="cursor-pointer py-2">How to read this review</summary>
        <p>Bots tried every option on the same possible deals using only what this seat knew. Each gain or loss compares round points above the average opponent with the best alternative. The opening cards earn no credit.</p>
        <p>Small or uncertain gaps are Close. A lead earns Best, or Great from three points. Brilliant means a clear lead of at least five points despite at least a ten percentage point drop in the chance of hitting the bid. Shortfalls earn Inaccuracy, Mistake from three points and Blunder from seven.</p>
        <p>Elo compares missed margin with rated bots at this table size. The range covers about 90% of held-out bot games. Human play may vary more. Official ratings are unchanged.</p>
        <p>Includes stand-ins. Skips forced plays, challenges, answers and bluffs ({review.skipped_bluffs} bluffs skipped). Simulated players follow suit when required and never challenge.</p>
      </details>
      <ol className="max-h-80 divide-y overflow-y-auto" aria-label="Decisions in order">
        {shown.map(move => (
          <li key={move.index} className="space-y-1 py-3">
            <div className="flex flex-wrap items-center gap-2">
              <Mark grade={move.grade} /> · Round {move.round + 1}
              <Button variant="outline" size="sm" onClick={() => jump(move.index)}>See move {move.index + 1}</Button>
            </div>
            <Comparison move={move} />
          </li>
        ))}
      </ol>
    </div>
  );
}

export function GameReview({ replay, ownSeat, onReview, go, position, viewer, pause }: ReviewProps & {
  replay: Replay;
  position: number;
  viewer: number | null;
  pause: () => void;
  go: (index: number, player: number) => void;
}) {
  const [params] = useSearchParams();
  const { seats } = replay.info;
  const requested = Number(params.get('review') || -1);
  const [seat, setSeat] = useState(ownSeat ?? (seats[requested] ? requested : Math.max(0, seats.findIndex(s => !s.strategy))));
  const [open, setOpen] = useState(params.has('review'));
  const [filter, setFilter] = useState<Grade | null>(null);
  const [focused, setFocused] = useState(false);
  const [result, setResult] = useState<{ seat: number; data: Review | null }>();
  const decisions = result?.seat === seat ? result.data?.decisions ?? [] : [];
  const shown = filter ? decisions.filter(d => d.grade === filter) : decisions;
  const before = shown.findLast(d => d.index < position);
  const after = shown.find(d => d.index > position);
  const current = shown.find(d => d.index === position);
  const jump = (index: number) => {
    setOpen(false);
    setFocused(true);
    go(index, seat);
  };
  useEffect(() => { if (viewer !== seat) setFocused(false); }, [viewer, seat]);
  useEffect(() => {
    if (!open || result?.seat === seat) return;
    const timer = setTimeout(() => {
      let data: Review | null = null;
      try { data = replay.review(seat); } catch { /* Keep playback available. */ }
      setResult({ seat, data });
      if (data && seat === ownSeat) onReview?.(seat, data);
    }, 0);
    return () => clearTimeout(timer);
  }, [open, replay, seat, result, ownSeat, onReview]);

  return (
    <section className="space-y-3 rounded-lg border bg-card p-3">
      <div className="flex flex-wrap items-center gap-3">
        <Button aria-expanded={open} onClick={() => { pause(); setOpen(!open); }}>{open ? 'Close review' : 'Review decisions'}</Button>
        {open && <label className="min-w-0 flex-1 text-sm">Review seat
          <NativeSelect value={seat} onChange={e => { setFilter(null); setSeat(Number(e.target.value)); }}>
            {seats.map((s, i) => <option key={i} value={i}>{i + 1}. {s.name}</option>)}
          </NativeSelect>
        </label>}
      </div>
      {open && (result?.seat !== seat ? <p role="status">Comparing decisions…</p> : result.data ?
        <Findings review={result.data} filter={filter} select={setFilter} shown={shown} jump={jump} /> : <p>Review unavailable.</p>)}
      {!open && focused && viewer === seat && <section aria-label="Replay insights" className="text-sm wrap-anywhere">
        <div className="flex flex-wrap items-center gap-2">
          <strong className="mr-auto">{seats[seat].name} · {filter ?? 'Decisions'} ({shown.length})</strong>
          <Button size="sm" variant="outline" disabled={!before} onClick={() => before && jump(before.index)}>Previous insight</Button>
          <Button size="sm" variant="secondary" disabled={!after} onClick={() => after && jump(after.index)}>Next insight</Button>
          <Button size="icon" variant="ghost" aria-label="Hide insights" onClick={() => setFocused(false)}><X /></Button>
        </div>
        <div aria-live="polite">{current ? <><Mark grade={current.grade} /> · Move {position + 1}<Comparison key={position} move={current} /></> : 'Choose an insight to return to a reviewed move.'}</div>
      </section>}
    </section>
  );
}
