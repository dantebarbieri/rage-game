import { gameInfo } from '@/lib/engine';
import type { RuleOptions } from '@/types';

/** "Fair Play", or "Challenges, Classic scoring" with what differs from the defaults. */
export function rulesName(rules: RuleOptions): string {
  return gameInfo()
    .settings.flatMap(({ id, name, choices }) => {
      const at = choices.findIndex((c) => c.id === rules[id]);
      if (id === 'ruleset') return [choices[at].name];
      return at > 0 ? [`${name}: ${choices[at].name.toLowerCase()}`] : [];
    })
    .join(', ');
}
