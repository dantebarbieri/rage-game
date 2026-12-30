import type { ChallengeValues } from '@/types';

/** What a caught player loses, "5 or 10", or one number if both answers cost the same. */
export function caughtCost({ shown, gave_in }: ChallengeValues): string {
  return shown === gave_in ? `${shown}` : `${Math.min(shown, gave_in)} or ${Math.max(shown, gave_in)}`;
}
