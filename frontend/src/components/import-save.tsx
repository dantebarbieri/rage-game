import { useRef, useState } from 'react';
import { Upload } from 'lucide-react';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { engineRev, errorText, inspectSave } from '@/lib/engine';
import type { SaveInfo } from '@/types';

/** Pick a save file, look inside, and ask before opening anything doubtful. */
export function ImportSave({
  onOpen,
  label = 'Import a save',
}: {
  onOpen: (text: string, info: SaveInfo) => void;
  label?: string;
}) {
  const input = useRef<HTMLInputElement>(null);
  const [pending, setPending] = useState<{ text: string; info: SaveInfo } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const read = async (file: File) => {
    setProblem(null);
    try {
      const text = await file.text();
      const info = inspectSave(text);
      if (info.current && !info.problem) onOpen(text, info);
      else setPending({ text, info });
    } catch (error) {
      setProblem(errorText(error));
    }
  };

  return (
    <div>
      <input
        ref={input}
        type="file"
        accept=".json,application/json"
        className="sr-only"
        aria-label="Save file"
        tabIndex={-1}
        onChange={(e) => {
          const file = e.target.files?.[0];
          e.target.value = '';
          if (file) void read(file);
        }}
      />
      <Button variant="outline" onClick={() => input.current?.click()}>
        <Upload aria-hidden /> {label}
      </Button>
      {problem && (
        <p role="alert" className="mt-2 text-sm text-destructive">
          {problem}
        </p>
      )}
      <Dialog open={pending !== null} onOpenChange={(open) => !open && setPending(null)}>
        <DialogContent>
          {pending && (
            <>
              <DialogHeader>
                <DialogTitle>
                  {pending.info.problem ? 'This save cannot be opened' : 'This save is from another version'}
                </DialogTitle>
                <DialogDescription>
                  {!pending.info.current &&
                    `It was made with engine revision ${pending.info.engine_rev}; this is revision ${engineRev()}. `}
                  {pending.info.problem
                    ? `Its moves do not work with this engine: ${pending.info.problem}.`
                    : 'Its moves are all legal here, but cards may differ from the game you remember.'}
                </DialogDescription>
              </DialogHeader>
              <DialogFooter>
                <Button variant="outline" onClick={() => setPending(null)}>
                  {pending.info.problem ? 'Close' : 'Cancel'}
                </Button>
                {!pending.info.problem && (
                  <Button
                    onClick={() => {
                      onOpen(pending.text, pending.info);
                      setPending(null);
                    }}
                  >
                    Open anyway
                  </Button>
                )}
              </DialogFooter>
            </>
          )}
        </DialogContent>
      </Dialog>
    </div>
  );
}
