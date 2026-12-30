/** What a Wild would do to the trick on the table. */
import { COLOR_NAMES } from '@/components/cards/suits';
import { cardColor } from '@/lib/cards';
import type { Color, End, GameView } from '@/types';

export interface WildOutcome {
  /** It would be the winning card as the trick lies. */
  leads: boolean;
  /** Nothing can come after it. */
  last: boolean;
  /** The outcome in a few words. */
  text: string;
  why: string;
}

export function wildOutcome(view: GameView, color: Color, end: End): WildOutcome {
  const { trump, led } = view;
  const number = view.wild_numbers.find((n) => n.color === color)![end];
  const best = view.trick.find((p) => p.player === view.winning);
  const bestColor = best?.card ? (best.named?.color ?? cardColor(best.card)) : null;
  const bestNumber = best?.card ? (best.named?.number ?? parseInt(best.card, 10)) : 0;
  // A color that is neither trump nor led cannot win. Of the same color, the number decides.
  const counts = !led || color === trump || color === led;
  const leads = counts && (bestColor === null || (color === bestColor ? number > bestNumber : bestColor !== trump));

  const played = view.trick.filter((p) => p.card !== null).length;
  // With Challenges the cards on the table can still change after the last one.
  const last = played === view.player_names.length - 1 && view.rules.ruleset === 'fair_play';
  const text = leads ? (last ? 'Wins the trick' : 'Takes the lead for now') : last ? 'Will not win' : 'Does not take the lead';

  return { leads, last, text, why: reason() };

  function reason(): string {
    if (color === trump) {
      return end === 'high' ? 'The highest trump.' : 'Still a trump, so it beats every other color.';
    }
    if (!counts) return `${COLOR_NAMES[led!]} was led, and ${color} is not trump.`;
    if (end === 'low') return `Every other ${color} beats it${trump ? ', and so does trump' : ''}.`;
    if (!leads) return 'A trump is winning.';
    return `The highest ${color}.${trump && !last ? ' Trump can still beat it.' : ''}`;
  }
}
