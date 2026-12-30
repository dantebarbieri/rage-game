import type { ReactNode } from 'react';
import { PALETTE, SuitIcon } from '@/components/cards/suits';
import { cn } from '@/lib/utils';
import type { Color } from '@/types';

/** A color with its mark and its name, so that nobody needs to tell colors apart. */
export function ColorPill({ color, children, className }: { color: Color; children?: ReactNode; className?: string }) {
  const { base, ink } = PALETTE[color];
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-sm font-semibold whitespace-nowrap ring-1 ring-black/40',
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
  return (
    <div className="flex min-h-7 flex-wrap items-center gap-x-2 gap-y-1 min-[375px]:gap-x-3 text-sm text-table-foreground">
      <span className="inline-flex items-center gap-1.5" data-part="trump">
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
        <span className="inline-flex items-center gap-1.5" data-part="led">
          <span className="font-medium">Led</span>
          {led ? <ColorPill color={led} /> : <span className="text-table-muted">none yet</span>}
        </span>
      )}
      {(bonus > 0 || mad > 0) && (
        <span className="rounded-full bg-seat px-2 py-0.5 font-semibold" data-part="stakes">
          {[bonus && `+${5 * bonus}`, mad && `-${5 * mad}`].filter(Boolean).join(' ')}
          <span className="max-[374px]:sr-only"> points</span>
          <span className="sr-only"> for whoever wins this trick</span>
        </span>
      )}
    </div>
  );
}
