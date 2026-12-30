import type { ReactNode } from 'react';
import { PALETTE, SuitIcon } from '@/components/cards/suits';
import { change } from '@/lib/cards';
import { cn } from '@/lib/utils';
import type { Color } from '@/types';

/** A color with its mark and its name, so that nobody needs to tell colors apart. */
export function ColorPill({ color, children, className }: { color: Color; children?: ReactNode; className?: string }) {
  const { base, ink } = PALETTE[color];
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-sm font-semibold whitespace-nowrap ring-1 ring-black/40 max-[374px]:px-1.5 max-[374px]:text-[0.8125rem]',
        className,
      )}
      style={{ background: base, color: ink }}
    >
      <SuitIcon color={color} decorative className="size-4 shrink-0" />
      {children ?? <span className="capitalize">{color}</span>}
    </span>
  );
}

function NoTrump() {
  return (
    <span className="inline-flex items-center gap-1 rounded-full bg-[#1b1226] px-2 py-0.5 text-sm font-semibold whitespace-nowrap text-white ring-1 ring-white/40">
      <svg viewBox="0 0 24 24" aria-hidden className="size-4 shrink-0" fill="none" stroke="currentColor" strokeWidth={3}>
        <circle cx={12} cy={12} r={9} />
        <path d="M6 6l12 12" />
      </svg>
      No trump
    </span>
  );
}

/** What counts in this trick: trump, the led color, and points that are at stake. */
export function TrickFacts({
  trump,
  led,
  bonus,
  mad,
  waiting,
}: {
  trump: Color | null;
  led: Color | null;
  bonus: number;
  mad: number;
  /** Nobody plays cards yet, so nothing about leading. */
  waiting?: boolean;
}) {
  const worth = 5 * (bonus - mad);
  return (
    <div className="flex min-h-7 flex-wrap items-center gap-x-1.5 gap-y-1 text-sm text-table-foreground max-[374px]:text-[0.8125rem] min-[375px]:gap-x-3">
      <span className="inline-flex items-center gap-1 min-[375px]:gap-1.5" data-part="trump">
        {trump ? (
          <>
            <span className="font-medium">Trump</span>
            <ColorPill color={trump} />
          </>
        ) : (
          <NoTrump />
        )}
      </span>
      {!waiting && (
        <span className="inline-flex items-center gap-1 min-[375px]:gap-1.5" data-part="led">
          <span className="font-medium">Led</span>
          {led ? <ColorPill color={led} /> : <span className="text-table-muted">none yet</span>}
        </span>
      )}
      {(bonus > 0 || mad > 0) && (
        <span
          role="note"
          aria-label={
            worth === 0
              ? 'The Bonus and Mad cards in this trick cancel out'
              : `Whoever wins this trick ${worth > 0 ? 'gets' : 'loses'} ${Math.abs(worth)} points for the cards in it`
          }
          className="rounded-full bg-seat px-2 py-0.5 font-semibold whitespace-nowrap max-[374px]:px-1.5"
          data-part="stakes"
        >
          Trick: {change(worth)}
        </span>
      )}
    </div>
  );
}
