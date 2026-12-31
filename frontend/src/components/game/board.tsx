import { useEffect, useRef, useState, type ReactNode } from 'react';
import { ListOrdered, ScrollText, Settings2 } from 'lucide-react';
import { PlayingCard } from '@/components/cards/playing-card';
import { COLOR_NAMES, PALETTE, SuitIcon } from '@/components/cards/suits';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { useBoardSize } from '@/lib/board-size';
import { actionHelp, cardInText, cardName, parseCard, sortHand } from '@/lib/cards';
import { caughtCost } from '@/lib/challenge-values';
import { TRAVEL_MS, type Settings } from '@/lib/settings';
import {
  describePlay,
  isPlaying,
  listNames,
  nameOf,
  newsBetween,
  oddEnding,
  playable,
  playAdvice,
  possessive,
  shownHands,
  shownTrick,
  standing,
  tricks,
  tricksToWin,
  verdict,
  whyNot,
  yourPlace,
  type News,
} from '@/lib/table';
import type { HeldTrick } from '@/lib/use-held-trick';
import { cn } from '@/lib/utils';
import type { CardCode, ChallengeValues, GameView, PlayChoice, PlayerAction } from '@/types';
import { BotTypes } from './bot-types';
import { CardsHelp } from './cards-help';
import { TrickFacts } from './color-pill';
import { Hand, SmallHand } from './hand';
import { Log } from './log';
import { Naming } from './naming';
import { RoundResults, ScoreSheet } from './results';
import { Seats } from './seats';

export interface Challenge {
  /** Who would challenge. */
  player: number;
  target: number;
}

export interface BoardProps {
  /** What the person at this screen may see. */
  view: GameView;
  held: HeldTrick;
  settings: Settings;
  act: (action: PlayerAction) => void;
  /** Challenges that people at this screen can make now. */
  challenges: Challenge[];
  onPass: () => void;
  /** Something is open that needs time to read. */
  onBusy?: (busy: boolean) => void;
  problem?: string | null;
  /** The clock of the current step. */
  clock?: ReactNode;
  /** The game does not wait for slow answers. */
  timed?: boolean;
  /** Shown above the table. */
  notice?: ReactNode;
  /** Extra controls, shown in the options dialog. */
  options?: ReactNode;
  /** Shown under the scores of a finished round. */
  between?: ReactNode;
  /** Shown under the final scores. */
  ending?: ReactNode;
  seatNotes?: (string | null)[];
  /** The bot in each seat, or null for a person. */
  strategies?: (string | null)[];
  /** Instructions for a lesson, which ends with the round. */
  coach?: (view: GameView) => ReactNode;
  lessonEnd?: (view: GameView) => ReactNode;
  /** Shown instead of a hand when nobody's may be seen. */
  noHand?: ReactNode;
  /** The viewer's own hand is on screen, but a bot plays it. */
  watching?: boolean;
}

const NEWS_MS = 3200;
type Sheet = 'log' | 'scores' | 'options';

const SHEETS: Record<Sheet, [title: string, text: string]> = {
  log: ['This round so far', 'Everything that was played in the open, newest trick first.'],
  scores: ['Scores', 'The highest total after 10 rounds wins.'],
  options: ['Options', 'Settings, and what the cards do.'],
};

/** Shows what just happened for a moment, and says it to screen readers. */
function useNews(view: GameView, instant: boolean) {
  const before = useRef(view);
  const [news, setNews] = useState<News[]>([]);
  const [spoken, setSpoken] = useState('');
  useEffect(() => {
    const old = before.current;
    before.current = view;
    if (old === view || old.round !== view.round) return setNews([]);
    const plays = (v: GameView) => [...v.tricks.flatMap((t) => t.plays), ...v.trick];
    const fresh = newsBetween(old, view);
    const counted = plays(old).length;
    const said = plays(view)
      .slice(counted)
      .filter((p) => p.player !== view.viewer)
      .map((p) => describePlay(view, p));
    const heard = [...said, ...fresh.map((n) => `${n.title}. ${n.text}`)];
    if (heard.length) setSpoken(heard.join('. '));
    if (fresh.length) setNews(fresh.slice(-2));
  }, [view]);
  useEffect(() => {
    if (!news.length) return;
    const timer = setTimeout(() => setNews([]), instant ? 600 : NEWS_MS + 1200 * (news.length - 1));
    return () => clearTimeout(timer);
  }, [news, instant]);
  return { news, spoken, dismiss: () => setNews([]) };
}

function Toast({ news, onDismiss }: { news: News[]; onDismiss: () => void }) {
  if (!news.length) return null;
  return (
    // Over the round and the buttons, so that the table stays in sight.
    // The same is spoken from a live region, so this is for the eyes only.
    <div aria-hidden className="pointer-events-none absolute inset-x-0 top-0.5 z-30 flex flex-col items-center gap-1 px-2">
      {news.map(({ key, title, text, color }) => (
        <div
          key={key}
          data-part="news"
          className="toast pointer-events-auto max-w-md rounded-xl px-4 py-1 text-center shadow-xl ring-2 ring-white"
          style={
            color
              ? { background: PALETTE[color].base, color: PALETTE[color].ink }
              : { background: '#1b1226', color: '#ffffff' }
          }
          onClick={onDismiss}
        >
          <p className="title flex items-center justify-center gap-1.5 text-xl">
            {color && <SuitIcon color={color} decorative className="size-5 shrink-0" />}
            {title}
          </p>
          <p className="text-sm leading-[1.15rem] font-medium">{text}</p>
        </div>
      ))}
    </div>
  );
}

/** The cards turned up for trump, shown while everyone bids. */
function TrumpCard({ view }: { view: GameView }) {
  const card = view.turned_up.at(-1);
  if (!view.trump || !card) return null;
  return (
    <div className="flex min-h-0 flex-1 items-center justify-center gap-4 overflow-hidden px-2 text-table-foreground">
      <div className="h-full max-h-32 min-h-0 shrink-0" style={{ aspectRatio: '5 / 7' }}>
        <PlayingCard card={parseCard(card)} style={{ height: '100%', width: 'auto' }} />
      </div>
      <p className="max-w-52 text-sm">
        <span className="title block text-2xl">{COLOR_NAMES[view.trump]} is trump</span>
        {cardName(card)} was turned up. Any {view.trump} card beats all other colors.
      </p>
    </div>
  );
}

function BidPicker({ max, value, onPick }: { max: number; value: number | null; onPick: (n: number) => void }) {
  return (
    <div
      role="group"
      aria-label="Your bid"
      className="grid gap-1.5"
      style={{ gridTemplateColumns: `repeat(${max < 6 ? max + 1 : Math.ceil((max + 1) / 2)}, minmax(0, 1fr))` }}
    >
      {Array.from({ length: max + 1 }, (_, n) => (
        <button
          key={n}
          type="button"
          aria-pressed={value === n}
          aria-label={`Bid ${n}`}
          className={cn(
            'font-display min-h-11 cursor-pointer roomy:min-h-12 rounded-lg bg-card text-2xl font-bold text-card-foreground ring-1 ring-input outline-none focus-visible:ring-4 focus-visible:ring-ring',
            value === n && 'bg-turn text-turn-foreground ring-3 ring-[#1b1226] dark:ring-white',
          )}
          onClick={() => onPick(n)}
        >
          {n}
        </button>
      ))}
    </div>
  );
}

/** Show the hand or give in, with what each one costs. Only the player knows whether the card was allowed. */
function AnswerPicker({
  by,
  legal,
  values,
  onPick,
}: {
  /** Left out where a long name has no room. */
  by?: string;
  legal: boolean;
  values: ChallengeValues;
  onPick: (show: boolean) => void;
}) {
  const see = by ? `Only ${by} sees it` : 'Only they see it';
  const answers = [
    {
      show: true,
      title: 'Show my hand',
      text: legal ? `You lose nothing. ${see}, and ${by ? 'loses' : 'lose'} ${values.wrong}.` : `You lose ${values.shown}. ${see}.`,
    },
    {
      show: false,
      title: 'Give in',
      text: `You lose ${values.gave_in}. Your hand stays hidden.`,
    },
  ];
  return (
    <div role="group" aria-label="Your answer" className="grid grid-cols-2 gap-1.5">
      {answers.map(({ show, title, text }) => (
        <button
          key={title}
          type="button"
          className="min-h-20 cursor-pointer rounded-lg bg-card px-2.5 py-2 text-left text-card-foreground ring-2 ring-[#1b1226] outline-none focus-visible:ring-4 focus-visible:ring-ring dark:ring-white"
          onClick={() => onPick(show)}
        >
          <span className="block text-base leading-5 font-bold">{title}</span>
          <span className="mt-1 block text-sm leading-[1.15rem]">{text}</span>
        </button>
      ))}
    </div>
  );
}

const PLAY = 'min-h-12 bg-[#1b1226] px-5 text-base font-bold text-white hover:bg-[#35264a]';

/** What is going on, what the player needs to do, and the one button that does it. */
function Strip({
  mine,
  title,
  text,
  children,
  nudge,
}: {
  mine: boolean;
  title: ReactNode;
  text?: ReactNode;
  children?: ReactNode;
  nudge?: number;
}) {
  return (
    <div
      data-part="status"
      data-mine={mine || undefined}
      className={cn(
        'flex min-h-16 items-center gap-2 rounded-xl px-3 py-1.5',
        mine ? 'bg-turn text-turn-foreground' : 'bg-band text-table-foreground',
      )}
    >
      <div className={cn('min-w-0 flex-1', !!nudge && 'nudge')} key={nudge} role="status">
        <p className="title text-xl text-balance">{title}</p>
        {text && <p className="text-sm leading-[1.15rem]">{text}</p>}
      </div>
      {children}
    </div>
  );
}

const capital = (text: string) => text[0].toUpperCase() + text.slice(1);

/** Who starts, and when the viewer plays. A long name is cut before the words are. */
function Order({ view, brief }: { view: GameView; brief?: boolean }) {
  const { viewer, leader } = view;
  const mine = viewer !== null && !brief && `${yourPlace(view)}.`;
  if (viewer === leader) return mine && <b className="block">{mine}</b>;
  const name = view.player_names[leader];
  return (
    <b className="flex whitespace-pre">
      <span className="truncate" title={name}>
        {name}
      </span>
      <span>
        {' '}
        starts. {mine}
      </span>
    </b>
  );
}

/** The table, the hand and the scores: everything a game looks like, wherever it runs. */
export function Board({
  view,
  held,
  settings,
  act,
  challenges,
  onPass,
  onBusy,
  problem,
  clock,
  timed,
  notice,
  options,
  between,
  ending,
  seatNotes,
  strategies = [],
  coach,
  lessonEnd,
  noHand,
  watching,
}: BoardProps) {
  const root = useRef<HTMLDivElement>(null);
  const size = useBoardSize();
  const [sheet, setSheet] = useState<Sheet | null>(null);
  const [picked, setPicked] = useState<{ card: CardCode; key: string } | null>(null);
  const [bid, setBid] = useState<number | null>(null);
  const [naming, setNaming] = useState<'Wild' | 'Change' | null>(null);
  const [breaking, setBreaking] = useState<PlayChoice | null>(null);
  const [accusing, setAccusing] = useState<number | null>(null);
  const [looking, setLooking] = useState<number | null>(null);
  const [reason, setReason] = useState<{ text: string; n: number } | null>(null);
  const safe = useRef<HTMLButtonElement>(null);
  const from = useRef<DOMRect | null>(null);
  const { news, spoken, dismiss } = useNews(view, settings.speed === 'instant');

  const { viewer, phase } = view;
  const values = view.challenge_values;
  const trick = shownTrick(view, held.index);
  const holding = held.index !== null;
  const over = !isPlaying(view) && !holding;
  const mine = !watching && !holding && viewer !== null && view.current_player === viewer;
  const choosing = mine && (phase === 'play' || phase === 'replace');
  const legal = choosing ? playable(view) : null;
  const card = choosing && picked && view.hand?.includes(picked.card) ? picked : null;
  const options_ = card ? view.choices.filter((c) => c.card === card.card) : [];
  const asks = options_.some((c) => c.named);
  const breaks = options_.length > 0 && !options_.some((c) => c.legal);
  const current = view.current_player === null ? null : view.player_names[view.current_player];
  const accused = accusing !== null && challenges.some((c) => c.target === accusing) ? accusing : null;

  // The challenger sees a shown hand at once, and can open it again from that player's place.
  const looked = useRef(new Set<string>());
  useEffect(() => {
    for (const { key, challenger, target } of shownHands(view)) {
      if (challenger !== viewer || looked.current.has(key)) continue;
      looked.current.add(key);
      if (view.seen_hands[target]) setLooking(target);
    }
  }, [view, viewer]);
  const lookedAt = looking === null ? null : view.seen_hands[looking];

  // Whatever was chosen belongs to the moment it was chosen in.
  const moment = `${view.round}-${view.tricks.length}-${view.trick.length}-${phase}-${viewer}`;
  useEffect(() => {
    setPicked(null);
    setNaming(null);
    setBreaking(null);
    setReason(null);
    setBid(null);
  }, [moment]);

  const busy = accused !== null || breaking !== null || naming !== null || sheet !== null || !!lookedAt;
  useEffect(() => onBusy?.(busy), [busy, onBusy]);

  const play = (choice: PlayChoice) => {
    if (viewer === null) return;
    if (!choice.legal && breaking !== choice) {
      setNaming(null);
      setBreaking(choice);
      return;
    }
    const key = picked?.key;
    const el = [...(root.current?.querySelectorAll('.hand-card') ?? [])].find((c) => c.getAttribute('data-key') === key);
    from.current = el?.getBoundingClientRect() ?? null;
    act({
      type: phase === 'replace' ? 'replace' : 'play',
      player: viewer,
      card: choice.card,
      ...(choice.named ? { named: choice.named } : {}),
    });
    setBreaking(null);
    setNaming(null);
  };
  const playPicked = () => {
    if (!card) return;
    if (asks) setNaming(card.card as 'Wild' | 'Change');
    else if (options_[0]) play(options_[0]);
  };

  const say = (text: string) => setReason((now) => ({ text, n: (now?.n ?? 0) + 1 }));
  const pick = (code: CardCode, key: string, again: boolean) => {
    if (holding) held.skip();
    if (watching) return;
    if (!choosing) {
      if (holding) return;
      return say(mine ? (phase === 'answer' ? 'Answer the challenge first.' : 'Bid first. Then you play your cards.') : current ? `Wait for your turn. ${current} is next.` : 'Wait a moment.');
    }
    if (again && card) return playPicked();
    setPicked(null);
    // Cards that cannot be played at all have no choice to offer.
    if (!view.choices.some((c) => c.card === code)) return say(whyNot(view));
    setReason(null);
    setPicked((now) => (now?.key === key ? null : { card: code, key }));
  };

  const winner = trick.winner === null ? '' : nameOf(view, trick.winner);
  const strip = () => {
    if (holding) {
      const extra = [...Array(trick.bonus).fill('+5'), ...Array(trick.mad).fill('-5')].join(' and ');
      const why = oddEnding(trick);
      const at = trick.winner;
      if (at === null) {
        return (
          <Strip mine={false} title="Nobody wins the trick" text={`${why} ${nameOf(view, view.leader)} ${view.leader === viewer ? 'start' : 'starts'} again.`}>
            <Button className={PLAY} onClick={held.skip}>
              Go on
            </Button>
          </Strip>
        );
      }
      const you = at === viewer;
      const bidWas = view.bids[at];
      const stand = bidWas === null ? null : standing(bidWas, view.tricks_won[at]);
      return (
        <Strip
          mine={false}
          title={`${winner} ${you ? 'win' : 'wins'} the trick`}
          text={
            <>
              {why && <b className="block">{why}</b>}
              {extra && `It comes with ${extra} points. `}
              {stand && `${you ? 'You have' : `${winner} has`} won ${view.tricks_won[at]} and bid ${bidWas}.`}
            </>
          }
        >
          <Button className={PLAY} onClick={held.skip}>
            Go on
          </Button>
        </Strip>
      );
    }
    if (reason) {
      return (
        <Strip mine={mine} nudge={reason.n} title={choosing ? 'Not that card' : 'Not yet'} text={reason.text}>
          {clock}
        </Strip>
      );
    }
    if (phase === 'challenge_window') {
      const waits = view.waiting_for.filter((p) => p !== viewer).map((p) => view.player_names[p]);
      const ask = challenges.length > 0;
      return (
        <Strip
          mine={ask}
          title={ask ? 'Challenge a card?' : 'Last chance to challenge'}
          text={
            ask
              ? `If nobody does, ${winner === 'You' ? 'you win' : `${winner} wins`} the trick.`
              : `Waiting for ${waits.length > 3 ? `${waits.length} players` : listNames(waits)}.`
          }
        >
          {clock}
          {ask && (
            <Button className={PLAY} onClick={onPass}>
              Pass
            </Button>
          )}
        </Strip>
      );
    }
    if (phase === 'answer' && view.challenge) {
      const { challenger, target } = view.challenge;
      const by = view.player_names[challenger];
      const who = view.player_names[target];
      const card = view.trick.find((p) => p.player === target);
      return (
        <Strip
          mine={mine}
          title={mine ? `${by} challenges ${size.tight ? 'you' : 'your card'}` : `${who} is deciding`}
          text={
            mine
              ? `${size.tight ? '' : `You played ${cardInText(card!.card!, card!.named)} on ${view.led}. `}${card!.legal ? 'That was allowed.' : 'That broke the rules.'}`
              : `${challenger === viewer ? 'You challenge' : `${by} challenges`} the card. ${who} can show the hand or give in.`
          }
        >
          {clock}
        </Strip>
      );
    }
    if (!mine) {
      const doing = phase === 'bid' ? 'is choosing a bid' : phase === 'replace' ? 'must play another card' : 'is choosing a card';
      const waiting =
        phase === 'bid' ? (
          <>
            <Order view={view} />
            {noHand}
          </>
        ) : (
          (noHand ?? 'Your turn comes when your place lights up.')
        );
      return (
        <Strip mine={false} title={current ? `${current} ${doing}` : 'One moment'} text={waiting}>
          {clock}
        </Strip>
      );
    }
    if (phase === 'bid') {
      const made = view.bids.filter((b) => b !== null);
      const sum = made.reduce((a, b) => a + b, 0);
      const all = tricksToWin(view);
      const progress = made.length
        ? size.tight
          ? `Others bid ${sum}${view.rules.action_tricks === 'nobody' ? '' : ' so far,'} of ${all.replace(/ tricks?/, '')}.`
          : `${capital(all)} to win. The others bid ${sum} so far.`
        : size.tight
          ? `${capital(all)} in this round.`
          : `There ${view.hand_size === 1 ? 'is' : 'are'} ${all} in this round.`;
      return (
        <Strip
          mine
          title={size.tight ? yourPlace(view) : 'How many tricks will you win?'}
          text={
            <>
              <Order view={view} brief={size.tight} />
              {progress}
            </>
          }
        >
          {clock}
          <Button
            className={PLAY}
            disabled={bid === null}
            onClick={() => bid !== null && act({ type: 'bid', player: viewer!, tricks: bid })}
          >
            {bid === null ? 'Bid' : `Bid ${bid}`}
          </Button>
        </Strip>
      );
    }
    if (card) {
      return (
        <Strip
          mine
          title={cardName(card.card).replace(/,.*/, '')}
          text={breaks ? `Against the rules: you have ${view.led}.` : (actionHelp(card.card, view.rules.change_rage === 'choose') ?? 'Tap Play, or pick another card.')}
        >
          {clock}
          <Button className={PLAY} onClick={playPicked}>
            {asks ? 'Choose' : 'Play'}
          </Button>
        </Strip>
      );
    }
    return (
      <Strip mine title={phase === 'replace' ? 'Pick another card' : 'Your turn'} text={phase === 'replace' ? `${view.trick.find((p) => p.player === viewer)?.answer === 'gave_in' ? 'You gave in' : 'You were caught'}. ${playAdvice(view)}` : playAdvice(view)}>
        {clock}
      </Strip>
    );
  };

  const goal = () => {
    if (viewer === null || phase === 'bid') return null;
    const wanted = view.bids[viewer];
    if (wanted === null) return null;
    const won = view.tricks_won[viewer];
    const { kind } = standing(wanted, won);
    return (
      <p className="text-center text-sm text-table-foreground" data-part="goal">
        You bid <b>{wanted}</b> and have won <b>{won}</b>.{' '}
        <b>
          {kind === 'need' ? `Win ${wanted - won} more.` : kind === 'made' ? 'Win no more!' : `That is ${won - wanted} too many.`}
        </b>
      </p>
    );
  };

  const coached = coach?.(view);
  const bidding = mine && phase === 'bid';
  const answering = mine && phase === 'answer' && view.challenge;
  // What is left for the hand beside the table, after the header, the strip and the bids.
  const sideHand = size.height - 44 - 72 - (bidding ? 112 : 0) - 38;
  const maxCard = size.side ? 84 : size.tight ? 66 : Math.max(66, Math.min(118, size.height * 0.128));
  const buttons = !coach && (
    <div className="ml-auto flex">
      {(
        [
          ['log', 'This round so far', ScrollText],
          ['scores', 'Scores', ListOrdered],
          ['options', 'Options', Settings2],
        ] as const
      ).map(([id, label, Icon]) => (
        <Button key={id} variant="ghost" size="icon" className="hover:bg-seat" aria-label={label} onClick={() => setSheet(id)}>
          <Icon className="size-5!" />
        </Button>
      ))}
    </div>
  );
  const facts = (
    <TrickFacts trump={trick.trump} led={trick.led} bonus={trick.bonus} mad={trick.mad} waiting={phase === 'bid'} />
  );

  return (
    <div
      ref={root}
      className="relative flex min-w-0 flex-1 flex-col gap-1.5 bg-table px-[max(0.5rem,var(--inset-right))] pt-1 pb-2 pl-[max(0.5rem,var(--inset-left))] text-table-foreground roomy:gap-3 roomy:p-4"
    >
      <Toast news={news} onDismiss={dismiss} />
      <header className="mx-auto flex min-h-11 w-full max-w-5xl items-center gap-3">
        <p className="font-display text-lg font-bold whitespace-nowrap">
          Round {view.round + 1}
          <span className="font-semibold text-table-muted"> of {view.num_rounds}</span>
        </p>
        {size.side && !over && facts}
        {buttons}
      </header>
      <p className="sr-only" aria-live="polite">
        {spoken}
      </p>
      {problem && (
        <p role="alert" className="rounded-lg bg-[#f7d5d8] px-3 py-2 text-sm text-[#5c0a18]">
          {problem}
        </p>
      )}
      {notice}

      {over ? (
        <div className="mx-auto w-full max-w-4xl flex-1 space-y-4">
          <RoundResults view={view} />
          {coach ? (
            lessonEnd?.(view)
          ) : (
            <>
              <div className="rounded-lg bg-card p-3 text-card-foreground">
                <ScoreSheet view={view} />
                <BotTypes names={view.player_names} strategies={strategies} />
              </div>
              {phase === 'round_over' ? between : ending}
            </>
          )}
        </div>
      ) : (
        <>
          {!size.side && <div className="mx-auto w-full max-w-5xl">{facts}</div>}
          <div
            className={cn(
              'mx-auto flex w-full max-w-5xl min-w-0 flex-1 gap-2',
              size.side ? 'flex-row items-stretch' : 'flex-col roomy:gap-3',
            )}
          >
            <div className={cn('relative flex min-w-0 flex-1 flex-col', size.side && 'basis-[54%]')}>
              <Seats
                view={view}
                trick={trick}
                leaving={held.leaving}
                travelMs={TRAVEL_MS[settings.speed]}
                notes={seatNotes}
                challenges={holding ? [] : [...new Set(challenges.map((c) => c.target))]}
                onChallenge={setAccusing}
                seen={view.seen_hands.flatMap((cards, player) => (cards ? [player] : []))}
                onSee={setLooking}
                origin={() => {
                  const rect = from.current;
                  from.current = null;
                  return rect;
                }}
                onSkip={holding ? held.skip : undefined}
              >
                {!size.side && <TrumpCard view={view} />}
              </Seats>
            </div>
            <div className={cn('flex min-w-0 flex-col gap-1.5 roomy:gap-3', size.side && 'flex-1 basis-[46%] justify-end')}>
              {coached && (
                <p className="rounded-lg border-l-4 border-primary bg-card px-3 py-2 text-sm text-card-foreground" data-part="coach">
                  {coached}
                </p>
              )}
              {strip()}
              {bidding && <BidPicker max={view.hand_size} value={bid} onPick={setBid} />}
              {answering && (
                <AnswerPicker
                  by={size.tight ? undefined : view.player_names[answering.challenger]}
                  values={values}
                  legal={!!view.trick.find((p) => p.player === viewer)?.legal}
                  onPick={(show) => act({ type: 'answer', player: viewer!, show })}
                />
              )}
              {answering ? timed && <p className="text-center text-sm">If time runs out, you show your hand.</p> : !size.tight && goal()}
              {view.hand && ((answering && (size.tight || size.side)) || (bidding && size.side && sideHand < 80)) ? (
                <SmallHand hand={view.hand} />
              ) : view.hand && (
                <Hand
                  hand={view.hand}
                  playable={legal}
                  selected={card?.key ?? null}
                  onPick={pick}
                  maxCard={maxCard}
                  maxHeight={size.side ? Math.max(96, sideHand) : size.tight ? (bidding ? 146 : 166) : undefined}
                />
              )}
            </div>
          </div>
        </>
      )}

      {naming && card && <Naming view={view} card={naming} onChoose={play} onClose={() => setNaming(null)} />}

      <Dialog open={breaking !== null} onOpenChange={(open) => !open && setBreaking(null)}>
        <DialogContent
          onOpenAutoFocus={(e) => {
            // One Enter too many must not break a rule.
            e.preventDefault();
            safe.current?.focus();
          }}
        >
          <DialogHeader>
            <DialogTitle>This breaks the rules</DialogTitle>
            <DialogDescription className="text-base text-foreground">
              You have {view.led}, so you should play {view.led}. If someone challenges, you lose {caughtCost(values)} points. Nobody else
              sees this message.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button size="lg" variant="outline" onClick={() => breaking && play(breaking)}>
              Play it anyway
            </Button>
            <Button size="lg" ref={safe} onClick={() => setBreaking(null)}>
              Pick another card
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={accused !== null} onOpenChange={(open) => !open && setAccusing(null)}>
        <DialogContent>
          {accused !== null && (
            <>
              <DialogHeader>
                <DialogTitle>Challenge {view.player_names[accused]}?</DialogTitle>
                <DialogDescription className="text-base text-foreground">
                  {(() => {
                    const p = view.trick.find((t) => t.player === accused);
                    return p?.card
                      ? `${view.player_names[accused]} played ${cardInText(p.card, p.named)}, but ${view.led} was led. That breaks the rules if they have ${view.led}.`
                      : '';
                  })()}
                </DialogDescription>
              </DialogHeader>
              <ul className="space-y-1 text-base">
                <li>
                  <b>Right: +{values.right}</b> for you, and {view.player_names[accused]} loses {caughtCost(values)}.
                </li>
                <li>
                  <b>Wrong: -{values.wrong}</b> for you, but you have seen the hand.
                </li>
              </ul>
              <p className="text-sm text-muted-foreground">
                {view.player_names[accused]} can show the hand to you alone, or give in. Giving in counts as right for
                you, but the hand stays hidden.
              </p>
              <DialogFooter>
                <Button size="lg" variant="outline" onClick={() => setAccusing(null)}>
                  Not now
                </Button>
                {challenges
                  .filter((c) => c.target === accused)
                  .map(({ player, target }) => (
                    <Button
                      key={player}
                      size="lg"
                      onClick={() => {
                        setAccusing(null);
                        act({ type: 'challenge', player, target });
                      }}
                    >
                      {player === viewer ? 'Challenge' : `${view.player_names[player]} challenges`}
                    </Button>
                  ))}
              </DialogFooter>
            </>
          )}
        </DialogContent>
      </Dialog>

      <Dialog open={!!lookedAt} onOpenChange={(open) => !open && setLooking(null)}>
        <DialogContent>
          {lookedAt && looking !== null && (
            <>
              <DialogHeader>
                <DialogTitle>{possessive(view.player_names[looking])} hand</DialogTitle>
                <DialogDescription className="text-base text-foreground">
                  {(() => {
                    // The trick may be over by now, so look through the whole round.
                    const play = [...view.tricks.flatMap((t) => t.plays), ...view.trick].findLast(
                      (p) => p.player === looking && p.answer === 'shown' && p.challenged_by === viewer,
                    );
                    const how = play && verdict(view, play);
                    return how ? `${how.title}. ${how.text}` : 'Only you have seen this hand.';
                  })()}
                </DialogDescription>
              </DialogHeader>
              <ul aria-label="Cards" className="grid grid-cols-5 gap-1.5 sm:grid-cols-8 [@media(max-height:480px)]:grid-cols-10">
                {sortHand(lookedAt).map((code, i) => (
                  <li key={i}>
                    <PlayingCard card={parseCard(code)} />
                  </li>
                ))}
              </ul>
              {lookedAt.length === 0 && <p>No cards are left.</p>}
              <p className="text-sm text-muted-foreground">
                Tap the eye at {possessive(view.player_names[looking])} place to see it again in this round.
              </p>
              <DialogFooter>
                <Button size="lg" onClick={() => setLooking(null)}>
                  Go on
                </Button>
              </DialogFooter>
            </>
          )}
        </DialogContent>
      </Dialog>

      <Dialog open={sheet !== null} onOpenChange={(open) => !open && setSheet(null)}>
        <DialogContent className={cn(sheet === 'scores' && 'sm:max-w-2xl')}>
          <DialogHeader>
            <DialogTitle>{SHEETS[sheet ?? 'log'][0]}</DialogTitle>
            <DialogDescription>{SHEETS[sheet ?? 'log'][1]}</DialogDescription>
          </DialogHeader>
          {sheet === 'log' && <Log view={view} />}
          {sheet === 'scores' && (
            <div className="min-w-0">
              <ScoreSheet view={view} />
              <BotTypes names={view.player_names} strategies={strategies} />
            </div>
          )}
          {sheet === 'options' && (
            <div className="space-y-5">
              {options}
              <section className="space-y-3 border-t pt-4">
                <h3 className="font-semibold">What the action cards do</h3>
                <CardsHelp rules={view.rules} />
              </section>
            </div>
          )}
        </DialogContent>
      </Dialog>
    </div>
  );
}
