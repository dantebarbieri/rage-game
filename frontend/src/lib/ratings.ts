/** How strong each bot is, in a word. From the measurements in docs/design.md. */
import type { StrategyInfo } from '@/types';

const LEVELS: Record<string, string> = { Random: 'Beginner', Hothead: 'Easy', Mastermind: 'Hard' };

export const levelOf = (bot: string) => LEVELS[bot] ?? 'Medium';

/** "Hard", with the rating once there is one. */
export const skill = ({ name, rating }: StrategyInfo) =>
  rating === null ? levelOf(name) : `${levelOf(name)}, rated about ${rating}`;

/** Bots under their level, easiest first, for a picker. */
export function byLevel(bots: StrategyInfo[]): [string, StrategyInfo[]][] {
  return ['Beginner', 'Easy', 'Medium', 'Hard'].map(
    (level) => [level, bots.filter((b) => levelOf(b.name) === level)] as [string, StrategyInfo[]],
  );
}
