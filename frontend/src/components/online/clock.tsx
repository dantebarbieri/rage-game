import { useEffect, useState } from 'react';
import { Timer } from 'lucide-react';
import { cn } from '@/lib/utils';

const HURRY = 10;

/** Counts down to `deadline`, on the `performance.now()` clock. */
export function Clock({ deadline, mine }: { deadline: number | null; mine: boolean }) {
  const [now, setNow] = useState(() => performance.now());
  useEffect(() => {
    if (deadline === null) return;
    setNow(performance.now());
    const timer = setInterval(() => setNow(performance.now()), 250);
    return () => clearInterval(timer);
  }, [deadline]);
  if (deadline === null) return null;
  const left = Math.max(0, Math.ceil((deadline - now) / 1000));
  const hurry = mine && left <= HURRY;
  return (
    <span
      role="timer"
      aria-label={`${left} seconds left`}
      className={cn(
        'font-display inline-flex items-center gap-1 rounded-md px-1.5 text-base leading-6 whitespace-nowrap tabular-nums',
        'font-semibold',
        hurry && 'bg-white text-[#a30f26] ring-1 ring-current',
      )}
    >
      <Timer aria-hidden className="size-4" />
      {Math.floor(left / 60)}:{String(left % 60).padStart(2, '0')}
      <span className="sr-only" aria-live="assertive">
        {hurry && 'Time is almost up.'}
      </span>
    </span>
  );
}
