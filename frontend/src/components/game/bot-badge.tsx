import { useEffect, useId, useRef, useState, type PointerEvent } from 'react';
import { Bot } from 'lucide-react';
import { Popover } from 'radix-ui';
import { ruleInfo } from '@/lib/engine';
import { skill } from '@/lib/ratings';
import { cn } from '@/lib/utils';
import type { ReplaySeat } from '@/lib/server';
import type { RuleOptions } from '@/types';

/** Who plays a seat that no person plays now. */
export interface SeatBot {
  /** Null if the server did not say which bot it is. */
  strategy: string | null;
  /** Set if it plays for a person: one who left for good, or one who may come back. */
  standsIn?: 'left' | 'away';
}

/** The bots of a game on this device. */
export const botsOf = (seats: { strategy: string | null }[]): (SeatBot | null)[] =>
  seats.map(({ strategy }) => (strategy ? { strategy } : null));

/** The bots of a finished online game. Someone who only was away for a while is not marked there. */
export const botsIn = (seats: ReplaySeat[]): (SeatBot | null)[] =>
  seats.map(({ bot_strategy: strategy = null, forfeited }) =>
    forfeited ? { strategy, standsIn: 'left' } : strategy ? { strategy } : null,
  );

/** What the button is called. */
export function badgeName(name: string, { strategy, standsIn }: SeatBot, you = false): string {
  const start = standsIn ? `A bot is playing for ${you ? 'you' : name}` : `${name} is a bot`;
  return strategy ? `${start}: ${strategy}` : start;
}

/** Closes the bubble that is open now, since there is never more than one. */
let closeOther: (() => void) | null = null;

/** Space to leave at each side of the window, clear of a notch and the bars. */
function edges() {
  const style = getComputedStyle(document.documentElement);
  const px = (name: string) => parseFloat(style.getPropertyValue(name)) || 0;
  return {
    top: px('--inset-top') + 8,
    right: px('--inset-right') + 8,
    bottom: Math.max(px('--inset-bottom'), px('--bars')) + 8,
    left: px('--inset-left') + 8,
  };
}

/** Marks a bot. A tap, a click, Enter or a mouse on it tells which one it is. */
export function BotBadge({
  name,
  bot,
  rules,
  you,
  icon,
  className,
}: {
  name: string;
  bot: SeatBot;
  rules: RuleOptions;
  /** It plays the seat of the person looking. */
  you?: boolean;
  /** The sign in place of the word, where there is no room for it. */
  icon?: boolean;
  /** With `absolute`, the button is the space to tap, and the badge sits in its top left corner. */
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  /** Opened on purpose, so it stays when the mouse goes. */
  const pinned = useRef(false);
  /** Just closed under the mouse, which has to leave before it opens it again. */
  const quiet = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const button = useRef<HTMLButtonElement>(null);
  const bubble = useRef<HTMLDivElement>(null);
  const id = useId();

  const stay = () => clearTimeout(timer.current);
  const show = (pin: boolean) => {
    stay();
    pinned.current = pin;
    setOpen(true);
  };
  const hide = () => {
    stay();
    quiet.current = true;
    setOpen(false);
  };
  const enter = (e: PointerEvent) => {
    quiet.current = false;
    if (e.pointerType === 'mouse' && open) stay();
  };
  // A page that scrolls under a still mouse, or under where a finger was, is nobody pointing at anything.
  const move = (e: PointerEvent) => {
    if (e.pointerType === 'mouse' && !open && !quiet.current && (e.movementX || e.movementY)) show(false);
  };
  const leave = (e: PointerEvent) => {
    if (e.pointerType !== 'mouse' || pinned.current) return;
    stay();
    timer.current = setTimeout(hide, 150);
  };
  useEffect(() => stay, []);

  useEffect(() => {
    if (!open) return;
    closeOther?.();
    closeOther = hide;
    const start = button.current!.getBoundingClientRect();
    const onScroll = () => {
      const now = button.current?.getBoundingClientRect();
      if (!now || Math.hypot(now.left - start.left, now.top - start.top) > 8) hide();
    };
    // Radix waits for the click after a touch, and controls on the table keep theirs to themselves.
    const onDown = ({ target }: Event) => {
      if (!button.current?.contains(target as Node) && !bubble.current?.contains(target as Node)) hide();
    };
    window.addEventListener('scroll', onScroll, true);
    document.addEventListener('pointerdown', onDown, true);
    return () => {
      if (closeOther === hide) closeOther = null;
      window.removeEventListener('scroll', onScroll, true);
      document.removeEventListener('pointerdown', onDown, true);
    };
  }, [open]);

  const info = open && bot.strategy ? ruleInfo(rules).strategies.find((s) => s.name === bot.strategy) : undefined;
  return (
    <Popover.Root open={open} onOpenChange={(next) => !next && hide()}>
      <Popover.Trigger
        ref={button}
        aria-haspopup={undefined}
        aria-label={badgeName(name, bot, you)}
        aria-controls={open ? id : undefined}
        aria-describedby={open ? id : undefined}
        data-part="bot"
        className={cn(
          'group flex shrink-0 cursor-pointer items-start outline-none',
          className ??
            'relative touch:before:absolute touch:before:-inset-x-2 touch:before:-inset-y-4',
        )}
        onPointerEnter={enter}
        onPointerMove={move}
        onPointerLeave={leave}
        onClick={(e) => {
          // The table under it skips an animation when tapped.
          e.stopPropagation();
          e.preventDefault();
          if (open && pinned.current) hide();
          else show(true);
        }}
      >
        <Popover.Anchor asChild>
          <span
            className={cn(
              'grid place-items-center rounded-sm text-xs leading-4 font-semibold ring-1 ring-current/60 group-hover:bg-current/15 group-focus-visible:ring-3 group-focus-visible:ring-ring group-data-[state=open]:bg-current/15',
              icon ? 'size-4' : 'px-1.5',
            )}
          >
            {/* The background takes its tint from the text, so the text keeps its own color. */}
            {icon ? <Bot aria-hidden className="size-3.5" strokeWidth={2.25} /> : 'Bot'}
          </span>
        </Popover.Anchor>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          ref={bubble}
          id={id}
          role="status"
          data-part="bot-bubble"
          side="top"
          sideOffset={6}
          collisionPadding={open ? edges() : 8}
          updatePositionStrategy="always"
          className="z-50 max-h-[calc(100dvh-1rem)] w-max max-w-[min(18rem,calc(100vw-1rem))] overflow-y-auto rounded-lg border border-input bg-popover px-3 py-2 text-left text-sm text-popover-foreground shadow-lg outline-none"
          // The focus stays on the badge, or wherever it was when a mouse came by.
          onOpenAutoFocus={(e) => e.preventDefault()}
          onCloseAutoFocus={(e) => e.preventDefault()}
          onPointerEnter={stay}
          onPointerLeave={leave}
          onClick={(e) => e.stopPropagation()}
        >
          <p className="text-base leading-5 font-bold">{bot.strategy ?? 'Bot'}</p>
          {bot.standsIn && (
            <p className="mt-0.5 font-medium wrap-anywhere">
              {bot.standsIn === 'away'
                ? `Playing for ${you ? 'you while you' : `${name} while they`} are away.`
                : you
                  ? 'Playing for you, because you left.'
                  : `Playing for ${name}, who left.`}
            </p>
          )}
          {info && (
            <>
              <p className="mt-0.5 font-medium">{skill(info)}.</p>
              <p className="mt-0.5">{info.summary}</p>
            </>
          )}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
