import { useEffect, useState } from 'react';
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

function Findings({ review, jump }: { review: Review; jump: (index: number) => void }) {
  const { decisions, estimate } = review;
  return (
    <div className="space-y-3 text-sm">
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="rounded-lg bg-muted p-3">
          <h3 className="font-semibold">Decisions · {decisions.length} reviewed</h3>
          <p>{estimate ? `Single-game Elo ≈ ${estimate.rating} (rough range ${estimate.lower} to ${estimate.upper})` :
            'No Elo estimate. This needs enough decisions under the default rules.'}</p>
          <p>Official ratings are unchanged.</p>
          {estimate && <p>The range uses the 90th percentile of errors on held-out bot games. Human play may vary more.</p>}
        </div>
        <div className="rounded-lg bg-muted p-3">
          <h3 className="font-semibold">Deal luck · opening trumps and Wilds</h3>
          <p>{review.trumps_and_wilds} dealt across all rounds, compared with {review.expected.toFixed(1)} expected after the opening flips.</p>
          <p>More can help high bids and hurt low ones. This count earns no credit.</p>
        </div>
      </div>
      <p>For each choice, bots played out the same possible deals using only what this seat knew. Margin is round points above the average opponent. Small gaps can be noise. A better margin can outweigh a lower chance of hitting the bid.</p>
      <p>Average gap to the best option: {review.loss.toFixed(2)} points per choice. The Elo estimate compares this gap with rated bots at the same table size.</p>
      <p className="text-muted-foreground">Includes stand-ins. Skips forced plays, challenges, answers and bluffs ({review.skipped_bluffs} bluffs skipped). Simulated players follow suit when required and never challenge.</p>
      <ol className="max-h-80 divide-y overflow-y-auto" aria-label="Decisions in order">
        {decisions.map(({ index, round, actual, alternative, options, samples }) => {
          const gap = actual.margin - alternative.margin;
          const verdict = Math.abs(gap) < 1 ? 'Close call' : gap > 0 ? 'Strong choice' : 'Worth reconsidering';
          return (
            <li key={index} className="space-y-1 py-3">
              <p className="font-semibold">Round {round + 1} · {verdict} · {choice(actual)}</p>
              <p>Compared with {choice(alternative)}, the best other option, this {gap >= 0 ? 'gained' : 'gave up'} about {Math.abs(gap).toFixed(1)} points of expected margin. Chance of hitting the bid: {percent(actual.exact)} vs. {percent(alternative.exact)}.</p>
              <div className="flex flex-wrap items-center gap-2">
                <Button variant="outline" size="sm" onClick={() => jump(index)}>See move {index + 1}</Button>
                <span className="text-muted-foreground">{options} options · {samples} deals each</span>
              </div>
            </li>
          );
        })}
      </ol>
    </div>
  );
}

export function GameReview({ replay, ownSeat, onReview, go }: ReviewProps & {
  replay: Replay;
  go: (index: number, player: number) => void;
}) {
  const [params] = useSearchParams();
  const { seats } = replay.info;
  const requested = Number(params.get('review') || -1);
  const [seat, setSeat] = useState(ownSeat ?? (seats[requested] ? requested : Math.max(0, seats.findIndex(s => !s.strategy))));
  const [open, setOpen] = useState(params.has('review'));
  const [result, setResult] = useState<{ seat: number; data: Review | null }>();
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
        <Button aria-expanded={open} onClick={() => setOpen(!open)}>{open ? 'Close review' : 'Review decisions'}</Button>
        {open && <label className="min-w-0 flex-1 text-sm">Review seat
          <NativeSelect value={seat} onChange={e => setSeat(Number(e.target.value))}>
            {seats.map((s, i) => <option key={i} value={i}>{i + 1}. {s.name}</option>)}
          </NativeSelect>
        </label>}
      </div>
      {open && (result?.seat !== seat ? <p role="status">Comparing decisions…</p> : result.data ?
        <Findings review={result.data} jump={index => { setOpen(false); go(index, seat); }} /> : <p>Review unavailable.</p>)}
    </section>
  );
}
