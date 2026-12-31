import { BotBadge, type SeatBot } from './bot-badge';
import type { GameView } from '@/types';

/** The bots under a score sheet, whose columns have no room for a badge. */
export function BotTypes({ view, bots }: { view: GameView; bots: (SeatBot | null)[] }) {
  if (!bots.some((b) => b)) return null;
  return (
    <ul aria-label="Bots at this table" className="mt-2 flex flex-wrap gap-x-5 gap-y-1 text-sm touch:pr-2">
      {bots.map(
        (bot, i) =>
          bot && (
            <li key={i} className="flex min-w-0 items-center gap-1.5 touch:min-h-11">
              <span className="min-w-0 wrap-anywhere">{view.player_names[i]}</span>
              <BotBadge name={view.player_names[i]} bot={bot} rules={view.rules} you={i === view.viewer} />
            </li>
          ),
      )}
    </ul>
  );
}
