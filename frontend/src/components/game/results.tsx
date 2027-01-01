import { Check, Crown } from 'lucide-react';
import { change } from '@/lib/cards';
import { listNames, points, tricks } from '@/lib/table';
import { cn } from '@/lib/utils';
import { BotBadge, type SeatBot } from './bot-badge';
import type { GameView, PlayerResult } from '@/types';

/** Points of one Bonus, or lost with one Mad. */
const ACTION = 5;

/** Where the points of a round came from. The engine's sum is taken apart, never worked out again. */
export function parts({ bid, tricks: won, bonus, mad, challenge_points, points: sum }: PlayerResult) {
  const forBid = sum - challenge_points - won - ACTION * (bonus - mad);
  const exact = bid === won;
  return [
    { label: exact ? 'Exact bid' : 'Missed bid', points: forBid, show: true },
    { label: tricks(won), points: won, show: won > 0 },
    { label: bonus > 1 ? `${bonus} Bonus cards` : 'Bonus card', points: ACTION * bonus, show: bonus > 0 },
    { label: mad > 1 ? `${mad} Mad cards` : 'Mad card', points: -ACTION * mad, show: mad > 0 },
    { label: 'Challenges', points: challenge_points, show: challenge_points !== 0 },
  ].filter((p) => p.show);
}

export function bidStory({ bid, tricks: won }: PlayerResult, you: boolean): string {
  const start = `${you ? 'You bid' : 'Bid'} ${bid} and won ${won}`;
  if (won === bid) return `${start}. Exactly right!`;
  return `${start}, ${Math.abs(won - bid)} too ${won > bid ? 'many' : 'few'}.`;
}

/** The round that just ended, in words. */
export function RoundResults({ view, bots = [] }: { view: GameView; bots?: (SeatBot | null)[] }) {
  const results = view.results.at(-1);
  if (!results) return null;
  const over = view.phase === 'game_over';
  const best = Math.max(...view.totals);
  const order = results.map((_, i) => i).sort((a, b) => (over ? view.totals[b] - view.totals[a] : results[b].points - results[a].points));
  const mine = view.viewer === null ? null : results[view.viewer];
  const won = view.viewer !== null && view.winners.includes(view.viewer);
  return (
    <div className="space-y-3 text-table-foreground">
      <h2 className="title text-3xl outline-none sm:text-4xl" tabIndex={-1} data-focus-home>
        {!over
          ? `Round ${view.round + 1} is over`
          : won && view.winners.length === 1
            ? 'You win!'
            : `${listNames(view.winners.map((w) => (w === view.viewer ? 'You' : view.player_names[w])))} ${view.winners.length > 1 ? 'share the win' : 'wins'}`}
      </h2>
      {mine && (
        <p className="text-base">
          {bidStory(mine, true)} That is {points(mine.points)} for you.
        </p>
      )}
      <ul className="grid grid-cols-1 gap-2 md:grid-cols-2">
        {order.map((player) => {
          const result = results[player];
          const you = player === view.viewer;
          const bot = bots[player];
          return (
            <li key={player} className={cn('rounded-lg bg-seat p-3', you && 'ring-2 ring-turn')}>
              <div className="flex items-baseline justify-between gap-2">
                <div className="flex min-w-0 items-center gap-2">
                  <p className="min-w-0 font-semibold wrap-anywhere">
                    {view.player_names[player]}
                    {you && view.player_names[player] !== 'You' && <span className="font-normal"> (you)</span>}
                  </p>
                  {bot && <BotBadge name={view.player_names[player]} bot={bot} rules={view.rules} you={you} />}
                </div>
                <p className="font-display shrink-0 text-xl leading-5 font-bold tabular-nums">
                  {change(result.points)}
                  <span className="sr-only"> points</span>
                </p>
              </div>
              <p className="flex items-center gap-1 text-sm">
                {result.bid === result.tricks && <Check aria-hidden className="size-4 text-made" strokeWidth={3.5} />}
                {bidStory(result, false)}
              </p>
              <ul className="mt-2 flex flex-wrap gap-1.5 text-sm">
                {parts(result).map((part) => (
                  <li key={part.label} className="flex overflow-hidden rounded-md bg-band whitespace-nowrap">
                    <span className="px-2 py-0.5">{part.label}</span>{' '}
                    <span
                      className={cn(
                        'px-2 py-0.5 font-bold tabular-nums',
                        part.points < 0 ? 'bg-over text-white dark:text-[#2d0a10]' : 'bg-made text-white dark:text-[#10231a]',
                      )}
                    >
                      {change(part.points)}
                    </span>
                  </li>
                ))}
              </ul>
              <p className="mt-2.5 flex items-center gap-1 border-t border-table-muted/30 pt-2 text-sm">
                Total <span className="font-semibold tabular-nums">{view.totals[player]}</span>
                {view.totals[player] === best && (
                  <>
                    <Crown aria-hidden className="size-4" />
                    <span>{over ? 'Highest' : 'In the lead'}</span>
                  </>
                )}
              </p>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/** Points per round and running totals. */
export function ScoreSheet({ view }: { view: import('@/lib/scorecard').SheetView }) {
  const best = Math.max(...view.totals);
  // Eight columns leave no room for the check, so the bold number and its green field have to do.
  const crowded = view.player_names.length > 5;
  const open = view.challenge_points.some((p) => p !== 0) && view.phase !== 'round_over' && view.phase !== 'game_over';
  return (
    <div className="overflow-x-auto">
      <table className="w-full table-fixed text-sm tabular-nums max-[374px]:text-[0.8125rem]">
        <caption className="sr-only">Points by round. The highest total wins.</caption>
        <thead>
          <tr className="border-b">
            <th scope="col" className="w-11 max-[374px]:w-9 py-1.5 text-left align-bottom font-medium sm:w-14">
              <span className="max-[374px]:hidden">Round</span>
              <span className="sr-only min-[375px]:hidden">Round</span>
            </th>
            {view.player_names.map((name, i) => (
              <th
                key={i}
                scope="col"
                className={cn(
                  'font-display px-0.5 py-1.5 text-right align-bottom leading-4 font-semibold wrap-anywhere sm:px-2',
                  i === view.viewer && 'underline decoration-2 underline-offset-4',
                )}
              >
                {name}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {view.results.map((round, at) => (
            <tr key={at} className="border-b border-border/60">
              <th scope="row" className="py-1.5 pr-1 text-left font-normal">
                {at + 1}
              </th>
              {round.map((r, i) =>
                r.bid === null ? (
                  <td key={i} className="py-1.5 text-right sm:px-2">
                    {change(r.points)}
                  </td>
                ) : (
                  <td key={i} className={cn('border-x-2 border-card py-1.5 text-right whitespace-nowrap sm:px-2', r.bid === r.tricks && 'bg-made/15')}>
                    <span className={cn('block', r.bid === r.tricks && 'font-bold')}>{change(r.points)}</span>
                    <span className="flex items-center justify-end gap-0.5 text-xs text-muted-foreground">
                      {r.bid === r.tricks && (
                        <Check aria-label="Exact," className={cn('size-3 shrink-0 text-made', crowded && 'max-sm:hidden')} strokeWidth={4} />
                      )}
                      {/* "10/10" is wider than an eighth of the smallest phone, so it may break. */}
                      <span aria-hidden className="min-w-0 whitespace-normal" title={`Bonus: ${r.bonus}, Mad: ${r.mad}, Challenge: ${r.challenge_points}`}>
                        {r.tricks}/<wbr />
                        {r.bid}
                      </span>
                      <span className="sr-only">
                        won {r.tricks}, bid {r.bid}
                      </span>
                    </span>
                  </td>
                ),
              )}
            </tr>
          ))}
          {open && (
            <tr className="border-b border-border/60">
              <th scope="row" className="py-1.5 pr-1 text-left font-normal">
                Now
              </th>
              {view.challenge_points.map((p, i) => (
                <td key={i} className="px-0.5 py-1.5 text-right sm:px-2">
                  {p === 0 ? '' : change(p)}
                </td>
              ))}
            </tr>
          )}
        </tbody>
        <tfoot>
          <tr className="font-bold">
            <th scope="row" className="py-1.5 text-left align-bottom">
              Total
            </th>
            {view.totals.map((total, i) => (
              <td key={i} className="px-0.5 py-1.5 text-right align-bottom sm:px-2">
                {total === best && view.results.length > 0 && <Crown aria-label="Highest" className="ml-auto block size-4" />}
                {total}
              </td>
            ))}
          </tr>
        </tfoot>
      </table>
      <p className="mt-2 text-xs text-muted-foreground">
        Small numbers: tricks won and bid. Bold on green marks an exact bid.{' '}
        {open && 'The row “Now” is what challenges have changed in this round so far.'}
      </p>
    </div>
  );
}
