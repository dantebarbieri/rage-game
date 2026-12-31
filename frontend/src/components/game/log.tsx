import { cardInText } from '@/lib/cards';
import { describePlay, effect, nameOf, oddEnding, verdict } from '@/lib/table';
import type { GameView, PublicPlay } from '@/types';

function Play({ view, play }: { view: GameView; play: PublicPlay }) {
  const what = effect(view, play);
  const how = verdict(view, play);
  return (
    <li>
      {play.returned && (
        <span className="block">
          {nameOf(view, play.player)} played {cardInText(play.returned.card, play.returned.named)}.
        </span>
      )}
      {how && <span className="block font-medium">{how.title}. {how.text}</span>}
      {describePlay(view, play)}.{what && play.card !== 'Wild' && ` ${what.title}.`}
    </li>
  );
}

/** Every trick of this round, newest first. */
export function Log({ view }: { view: GameView }) {
  const tricks = [...view.tricks.map((t) => ({ ...t, open: false })), { ...view, plays: view.trick, winner: null, open: true }]
    .map((trick, at) => ({ trick, at }))
    .filter(({ trick }) => trick.plays.length > 0)
    .reverse();
  if (tricks.length === 0) return <p className="text-sm">No cards have been played in this round.</p>;
  return (
    <ol className="space-y-4 text-sm">
      {tricks.map(({ trick, at }) => (
        <li key={at}>
          <h3 className="text-base font-semibold">
            Trick {at + 1}
            {trick.open
              ? ', going on now'
              : trick.winner === null
                ? ', won by nobody'
                : `, won by ${trick.winner === view.viewer ? 'you' : view.player_names[trick.winner]}`}
          </h3>
          {!trick.open && oddEnding(trick) && <p className="font-medium">{oddEnding(trick)}</p>}
          <ol className="mt-1 space-y-1">
            {trick.plays.map((play) => (
              <Play key={play.player} view={view} play={play} />
            ))}
          </ol>
        </li>
      ))}
    </ol>
  );
}
