import { useCallback, useEffect, useState } from 'react';
import { prefersReducedMotion } from '@/lib/motion';
import { TRAVEL_MS, TRICK_MS, type Settings } from '@/lib/settings';
import type { GameView } from '@/types';

export interface HeldTrick {
  /** Its place among the finished tricks, or null when nothing is held. */
  index: number | null;
  /** It is on its way to the winner. */
  leaving: boolean;
  skip: () => void;
}

/** Keeps a finished trick on the table until everyone could read it. The game has moved on by then. */
export function useHeldTrick(view: GameView, { speed, wait }: Settings): HeldTrick {
  const at = { round: view.round, count: view.tricks.length };
  const [seen, setSeen] = useState(at);
  const [held, setHeld] = useState<{ index: number; leaving: boolean } | null>(null);
  // While rendering, so that the empty table never flashes up in between.
  if (seen.round !== at.round || seen.count !== at.count) {
    setSeen(at);
    const finished = seen.round === at.round && at.count > seen.count;
    setHeld(finished && (wait || TRICK_MS[speed] > 0) ? { index: at.count - 1, leaving: false } : null);
  }

  const travel = prefersReducedMotion() ? 0 : TRAVEL_MS[speed];
  const skip = useCallback(
    () => setHeld((now) => (now && !now.leaving && travel > 0 ? { ...now, leaving: true } : null)),
    [travel],
  );
  useEffect(() => {
    if (!held || (wait && !held.leaving)) return;
    const timer = setTimeout(skip, held.leaving ? travel : TRICK_MS[speed]);
    return () => clearTimeout(timer);
  }, [held, wait, speed, travel, skip]);

  return { index: held?.index ?? null, leaving: !!held?.leaving, skip };
}
