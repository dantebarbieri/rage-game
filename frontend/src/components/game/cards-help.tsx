import { PlayingCard } from '@/components/cards/playing-card';
import { actionHelp, parseCard } from '@/lib/cards';
import type { RuleOptions } from '@/types';

/** The five action cards and what each one does. */
export function CardsHelp({ rules }: { rules: Pick<RuleOptions, 'change_rage'> }) {
  return (
    <ul className="grid grid-cols-1 gap-3 sm:grid-cols-2">
      {['Wild', 'Change', 'Out', 'Bonus', 'Mad'].map((card) => (
        <li key={card} className="flex items-start gap-3">
          <PlayingCard card={parseCard(card)} decorative className="shrink-0" style={{ width: 56 }} />
          <div className="text-sm">
            <p className="text-base font-semibold">{card}</p>
            <p>{actionHelp(card, rules.change_rage === 'choose')}</p>
          </div>
        </li>
      ))}
    </ul>
  );
}
