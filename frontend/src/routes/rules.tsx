import type { ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { PlayingCard } from '@/components/cards/playing-card';
import { ColorPill } from '@/components/game/color-pill';
import { CardsHelp } from '@/components/game/cards-help';
import { Lesson } from '@/components/rules/lesson';
import { TrickQuiz } from '@/components/rules/trick-quiz';
import { CARD_COLORS } from '@/components/cards/suits';
import { Button } from '@/components/ui/button';
import { parseCard } from '@/lib/cards';
import { gameInfo, ruleInfo } from '@/lib/engine';
import { points } from '@/lib/table';
import type { GameView } from '@/types';

function Part({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section id={id} aria-labelledby={`${id}-title`} className="scroll-mt-4 space-y-3">
      <h2 id={`${id}-title`} className="title text-3xl text-balance">
        {title}
      </h2>
      {children}
    </section>
  );
}

function coach(view: GameView): ReactNode {
  const me = view.viewer!;
  if (view.phase === 'bid') {
    if (view.current_player !== me) return 'Everyone says how many tricks they will win. Wait for the others.';
    return `Three cards, so three tricks. Look for high cards and for ${view.trump}, which is trump. A bid of 1 looks right here.`;
  }
  const bid = view.bids[me]!;
  const won = view.tricks_won[me];
  if (view.current_player !== me) return 'The others play their cards. Watch the crown: it marks the card that is winning.';
  if (won > bid) return 'That is one more than you bid. Now it is about the fun of it.';
  if (won === bid) return 'You have what you bid, so now try to lose. Play a card that cannot win.';
  return view.led
    ? `${view.led === view.trump ? 'Trump' : `The color ${view.led}`} was led. If you have it, you must play it. The cards you cannot use are dark.`
    : 'You start this trick. The color you play is the one the others must follow.';
}

const EXAMPLES: [bid: number, won: number, sum: string][] = [
  [2, 2, '10 for the exact bid, and 2 for the tricks: 12 points'],
  [0, 0, '10 for the exact bid: 10 points. Zero counts too!'],
  [1, 3, '3 for the tricks, but -5 for the miss: -2 points'],
];

const QUESTIONS: [string, string][] = [
  ['Who goes first?', 'The first dealer is random. The player after the dealer bids first and starts the first trick. After that, whoever won the last trick starts the next.'],
  ['May I hold on to an action card?', 'Yes. You may play one when you have no number card of the led color. If you do have one, you must follow.'],
  ['What if the first card is an action card?', 'Then no color is led yet. The next number card or Wild sets it. If nobody plays one, the first card wins the trick, unless you choose the setting where nobody does.'],
  ['Can two cards be equal?', 'No. If both Wilds are called the same color and High, the first is 16 and the second 17. In the same way Low is -1 and then -2.'],
  ['What if two players tie at the end?', 'They share the win.'],
];

export default function RulesRoute() {
  const { settings } = gameInfo();
  const { challenge_values: values } = ruleInfo({ ruleset: 'challenges' });
  return (
    <main className="gutter mx-auto max-w-3xl space-y-12 py-6">
      <header className="space-y-3">
        <h1 className="title text-5xl">How to play</h1>
        <p className="text-lg">
          Before each round you say how many tricks you will win. Get exactly that many and you score big. The highest
          total after ten rounds wins.
        </p>
        <p className="rounded-lg border bg-card p-3 text-sm">
          This is an unofficial fan project. Rage is a trademark of its owner, who is not involved with this site.
        </p>
      </header>

      <Part id="cards" title="The cards">
        <p>Six colors, each with the numbers 0 to 15. Every color has its own mark, so you never have to guess.</p>
        <p className="flex flex-wrap gap-2">
          {CARD_COLORS.map((color) => (
            <ColorPill key={color} color={color} />
          ))}
        </p>
        <div aria-hidden className="grid max-w-md grid-cols-6 items-start gap-2">
          {['0R', '4O', '7Y', '10G', '13B', '15P'].map((card) => (
            <PlayingCard key={card} card={parseCard(card)} decorative />
          ))}
        </div>
      </Part>

      <Part id="round" title="A round">
        <ol className="list-decimal space-y-2 pl-5">
          <li>
            <b>Deal.</b> Ten cards each in the first round, then nine, down to one in the last.
          </li>
          <li>
            <b>Trump.</b> A card is turned up. Its color is trump and beats all others.
          </li>
          <li>
            <b>Bid.</b> One after the other, everyone says how many tricks they will win.
          </li>
          <li>
            <b>Play.</b> Everyone puts down one card. That is a trick. If you have the color that was led, you must
            play it. If not, play anything.
          </li>
          <li>
            <b>Win.</b> The highest trump wins. Without trump in the trick, the highest card of the led color wins.
          </li>
        </ol>
        <TrickQuiz />
      </Part>

      <Part id="actions" title="Five special cards">
        <CardsHelp rules={{ change_rage: 'flip' }} />
      </Part>

      <Part id="points" title="Points">
        <ul className="list-disc space-y-1 pl-5">
          <li>1 point for every trick</li>
          <li>10 points if you won exactly what you bid</li>
          <li>-5 points if you did not</li>
          <li>+5 for each Bonus and -5 for each Mad in the tricks you won</li>
        </ul>
        <ul className="grid gap-2 sm:grid-cols-3">
          {EXAMPLES.map(([bid, won, sum]) => (
            <li key={sum} className="rounded-lg border bg-card p-3 text-sm">
              <p className="text-base font-semibold">
                Bid {bid}, won {won}
              </p>
              {sum}
            </li>
          ))}
        </ul>
      </Part>

      <Part id="try" title="Try a short round">
        <p>A real round with three cards. Take your time: nothing goes on without you.</p>
        <Lesson
          name="first_round"
          coach={coach}
          ending={(view) => {
            const mine = view.results.at(-1)![view.viewer!];
            return mine.bid === mine.tricks
              ? `Exactly right, and ${points(mine.points)} for you. You are ready for a real game.`
              : `You bid ${mine.bid} and won ${mine.tricks}. It takes some practice. Try again, or start a real game.`;
          }}
        />
      </Part>

      <Part id="challenges" title="With Challenges">
        <p>
          This is a setting for people who like to bluff. You may play any card, even against the rules. The game tells
          only you when a card is not allowed, and asks if you are sure.
        </p>
        <ul className="list-disc space-y-1 pl-5">
          <li>If a card does not follow the led color, anyone may challenge it until the trick is taken.</li>
          <li>
            The challenged player answers first. They can show their hand to the challenger, and to nobody else, or give
            in and keep it hidden.
          </li>
          <li>
            <b>Shown, and the card broke the rules:</b> they lose {points(values.shown)}, take the card back and play another one. The
            challenger gets {values.right}.
          </li>
          <li>
            <b>Shown, and the card was allowed:</b> the challenger loses {points(values.wrong)}, but has seen the hand.
          </li>
          <li>
            <b>Out of time:</b> online, the hand is shown.
          </li>
          <li>
            <b>Gave in:</b> they lose {points(values.gave_in)} and play another card, and the challenger gets {values.right}. Nobody learns whether
            the card was allowed, so you can give in just to keep good cards secret.
          </li>
        </ul>
      </Part>

      <Part id="settings" title="Other settings">
        <dl className="space-y-3">
          {settings.slice(1).map(({ id, name, choices }) => (
            <div key={id}>
              <dt className="font-semibold">{name}</dt>
              {choices.map((c, i) => (
                <dd key={c.id} className="text-sm">
                  <b>{c.name}</b>
                  {i === 0 && ' (the usual)'}: {c.summary}
                </dd>
              ))}
            </div>
          ))}
        </dl>
      </Part>

      <Part id="questions" title="Questions that come up">
        <div className="divide-y rounded-xl border bg-card">
          {QUESTIONS.map(([question, answer]) => (
            <details key={question} className="px-4 py-1">
              <summary className="cursor-pointer py-3 font-medium">{question}</summary>
              <p className="pb-3 text-muted-foreground">{answer}</p>
            </details>
          ))}
        </div>
        <Button asChild size="lg" className="min-h-12 text-base font-bold">
          <Link to="/play">Play a game</Link>
        </Button>
      </Part>
    </main>
  );
}
