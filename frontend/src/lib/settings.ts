import { useCallback, useState } from 'react';

export type Speed = 'slow' | 'normal' | 'fast' | 'instant';

export interface Settings {
  speed: Speed;
  /** Keep every finished trick on the table until it is tapped. */
  wait: boolean;
}

/** Pause before each move of a bot, in milliseconds. */
export const BOT_DELAY: Record<Speed, number> = { slow: 2000, normal: 1100, fast: 450, instant: 0 };
/** How long a finished trick stays, and how long it takes to move to its winner. */
export const TRICK_MS: Record<Speed, number> = { slow: 5000, normal: 3000, fast: 1300, instant: 0 };
export const TRAVEL_MS: Record<Speed, number> = { slow: 600, normal: 420, fast: 220, instant: 0 };

const KEY = 'rage.settings';
const DEFAULTS: Settings = { speed: 'normal', wait: false };

function read(): Settings {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? '{}') };
  } catch {
    return DEFAULTS;
  }
}

export function useSettings() {
  const [settings, setSettings] = useState(read);
  const update = useCallback((change: Partial<Settings>) => {
    setSettings((now) => {
      const next = { ...now, ...change };
      try {
        localStorage.setItem(KEY, JSON.stringify(next));
      } catch {
        // The choice still applies until the page closes.
      }
      return next;
    });
  }, []);
  return [settings, update] as const;
}
