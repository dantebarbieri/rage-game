import { Link } from 'react-router-dom';
import { PlayingCard } from '@/components/cards/playing-card';
import { Button } from '@/components/ui/button';
import { parseCard } from '@/lib/cards';
import { listGames } from '@/lib/saves';

const FAN = ['14R', '9O', 'Wild', '3Y', '11G', '15B', '7P'];

const PAGES = [
  {
    to: '/play',
    title: 'Play on this device',
    text: 'Against bots, or pass one device around. Two to eight players, saved as you go.',
  },
  { to: '/online', title: 'Play online', text: 'Send your friends a link. Bots can fill the empty seats.' },
  { to: '/rules', title: 'Learn the rules', text: 'Two minutes to read, with a round to try it out.' },
  { to: '/scorecard', title: 'Score a table game', text: 'Playing with real cards? Enter bids and tricks, and the points add up.' },
  { to: '/simulator', title: 'Let the bots fight', text: 'Run thousands of games and watch any of them.' },
];

export default function HomeRoute() {
  const latest = listGames().find((g) => !g.info.finished);
  return (
    <main className="gutter mx-auto max-w-6xl space-y-8 py-6 sm:py-10">
      <section className="grid grid-cols-1 items-center gap-6 overflow-hidden rounded-2xl bg-table p-5 text-table-foreground sm:p-10 lg:grid-cols-2">
        <div className="space-y-4">
          <h1 className="title text-5xl text-balance sm:text-7xl">Say how many tricks you will win. Then be right.</h1>
          <p className="max-w-prose text-base">
            Rage is a card game in six colors and ten rounds. Bid high or bid zero: hitting your number exactly is what
            counts.
          </p>
          <div className="flex flex-wrap gap-2">
            {latest && (
              <Button asChild size="lg" className="min-h-12 text-base font-bold">
                <Link to={`/play/${latest.id}`}>Continue round {latest.info.round + 1}</Link>
              </Button>
            )}
            <Button asChild size="lg" variant={latest ? 'secondary' : 'default'} className="min-h-12 text-base font-bold">
              <Link to="/play">Play against bots</Link>
            </Button>
            <Button asChild size="lg" variant="secondary" className="min-h-12 text-base font-bold">
              <Link to="/online">Play online</Link>
            </Button>
          </div>
        </div>
        {/* Shares of the width, so the fan fits any screen. */}
        <div aria-hidden className="mx-auto flex w-full max-w-[30rem] items-start justify-center pt-3 pb-8">
          {FAN.map((card, i) => (
            <PlayingCard
              key={card}
              card={parseCard(card)}
              decorative
              className="shrink-0"
              style={{
                width: '23%',
                marginLeft: i ? '-11%' : 0,
                transform: `translateY(${(i - 3) ** 2 * 4}px) rotate(${(i - 3) * 6}deg)`,
              }}
            />
          ))}
        </div>
      </section>
      <section className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-5">
        {PAGES.map(({ to, title, text }) => (
          <Link key={to} to={to} className="group rounded-xl border bg-card p-5 hover:border-ring">
            <h2 className="title text-2xl group-hover:underline">{title}</h2>
            <p className="mt-1 text-sm text-muted-foreground">{text}</p>
          </Link>
        ))}
      </section>
    </main>
  );
}
