import { byLevel } from '@/lib/ratings';
import type { StrategyInfo } from '@/types';

/** Choices for a picker. The level is the heading, so a closed picker shows only the name. */
export const BotOptions = ({ bots }: { bots: StrategyInfo[] }) =>
  byLevel(bots).map(
    ([level, group]) =>
      group.length > 0 && (
        <optgroup key={level} label={level}>
          {group.map((s) => (
            <option key={s.name}>{s.name}</option>
          ))}
        </optgroup>
      ),
  );
