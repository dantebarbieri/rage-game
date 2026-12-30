import { Choice } from '@/components/ui/field';
import type { Settings, Speed } from '@/lib/settings';

const SPEEDS: { value: Speed; label: string }[] = [
  { value: 'slow', label: 'Slow' },
  { value: 'normal', label: 'Normal' },
  { value: 'fast', label: 'Fast' },
  { value: 'instant', label: 'Instant' },
];

export function GameOptions({
  settings,
  update,
  online,
}: {
  settings: Settings;
  update: (change: Partial<Settings>) => void;
  online?: boolean;
}) {
  return (
    <div className="space-y-4">
      <Choice
        label={online ? 'Card movement' : 'Game speed'}
        value={settings.speed}
        options={SPEEDS}
        onChange={(speed) => update({ speed })}
      />
      <label className="flex cursor-pointer items-start gap-3 touch:min-h-11">
        <input
          type="checkbox"
          className="mt-1 size-5 accent-primary"
          checked={settings.wait}
          onChange={(e) => update({ wait: e.target.checked })}
        />
        <span>
          <span className="block text-sm font-medium">Wait for me after every trick</span>
          <span className="block text-sm text-muted-foreground">
            The cards stay on the table until you tap them.{online && ' The others can go on meanwhile.'}
          </span>
        </span>
      </label>
    </div>
  );
}
