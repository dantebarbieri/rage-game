import { useState } from 'react';
import { ArrowLeft } from 'lucide-react';
import { PlayingCard } from '@/components/cards/playing-card';
import { CARD_COLORS, COLOR_NAMES, PALETTE, SuitIcon } from '@/components/cards/suits';
import { ColorPill } from '@/components/game/color-pill';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { whyNot } from '@/lib/table';
import type { Color, GameView, PlayChoice } from '@/types';

/** Asks for the color of a Wild and then its number, or for the new trump of a Change. */
export function Naming({
  view,
  card,
  onChoose,
  onClose,
}: {
  view: GameView;
  card: 'Wild' | 'Change';
  onChoose: (choice: PlayChoice) => void;
  onClose: () => void;
}) {
  const choices = view.choices.filter((c) => c.card === card);
  const colors = CARD_COLORS.filter((color) => choices.some((c) => c.named?.color === color));
  // With one color to choose from there is nothing to ask.
  const only = card === 'Wild' && colors.length === 1 ? colors[0] : null;
  const [picked, setPicked] = useState<Color | null>(only);
  const wild = card === 'Wild';
  const numbers = view.wild_numbers.find((n) => n.color === picked);
  const named = (color: Color, end?: 'high' | 'low') =>
    choices.find((c) => c.named?.color === color && (c.named.end ?? undefined) === end);

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{!wild ? 'Pick the new trump' : picked ? 'High or low?' : 'What color is your Wild?'}</DialogTitle>
          <DialogDescription>
            {!wild
              ? 'It counts at once, for this trick too.'
              : only
                ? whyNot(view).replace(/play (\w+)\.$/, 'make your Wild $1.')
                : picked
                  ? 'High wins against every card of its color. Low loses to them all.'
                  : view.led
                    ? `${COLOR_NAMES[view.led]} was led. A Wild in another color can win only if it is trump.`
                    : 'Your Wild sets the color that others must follow.'}
          </DialogDescription>
        </DialogHeader>
        {wild && (
          <div className="flex flex-wrap items-center gap-2 text-sm">
            {view.trump ? (
              <>
                Trump is <ColorPill color={view.trump} />
              </>
            ) : (
              'There is no trump now.'
            )}
            {picked && !only && (
              <Button variant="outline" className="ml-auto" onClick={() => setPicked(null)}>
                <ArrowLeft aria-hidden /> Back
              </Button>
            )}
          </div>
        )}
        {wild && picked && numbers ? (
          <>
            <div className="grid grid-cols-2 gap-3">
              {(['high', 'low'] as const).map((end) => {
                const choice = named(picked, end);
                return (
                  <button
                    key={end}
                    type="button"
                    disabled={!choice}
                    className="flex cursor-pointer flex-col items-center gap-2 rounded-xl border-2 bg-card p-3 outline-none hover:border-ring focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
                    onClick={() => choice && onChoose(choice)}
                  >
                    <PlayingCard
                      card={{ kind: 'wild' }}
                      called={{ color: picked, number: numbers[end] }}
                      decorative
                      style={{ width: 'min(6.5rem, 18vh)' }}
                    />
                    <span className="text-base font-bold">
                      {end === 'high' ? 'High' : 'Low'}: {picked} {numbers[end]}
                    </span>
                    <span className="text-sm text-muted-foreground">
                      {end === 'high' ? `To win: beats every ${picked}` : `To lose: under every ${picked}`}
                    </span>
                  </button>
                );
              })}
            </div>
          </>
        ) : (
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
            {colors.map((color) => (
              <button
                key={color}
                type="button"
                className="flex min-h-14 cursor-pointer items-center gap-2 rounded-lg px-3 text-left text-base font-bold ring-1 ring-black/50 outline-none focus-visible:ring-4 focus-visible:ring-ring"
                style={{ background: PALETTE[color].base, color: PALETTE[color].ink }}
                onClick={() => {
                  if (wild) return setPicked(color);
                  const choice = named(color);
                  if (choice) onChoose(choice);
                }}
              >
                <SuitIcon color={color} decorative className="size-6 shrink-0" />
                {COLOR_NAMES[color]}
                {color === view.trump && <span className="ml-auto text-sm font-semibold">trump</span>}
              </button>
            ))}
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
