import { useState, type ReactNode } from 'react';
import { RotateCcw } from 'lucide-react';
import { GameBoard } from '@/components/game/game-board';
import { Button } from '@/components/ui/button';
import lessons from '@/fixtures/lessons.json';
import { LocalGame } from '@/lib/engine';
import type { GameView } from '@/types';

/** One short round of the real game, with someone looking over your shoulder. */
export function Lesson({
  name,
  coach,
  ending,
}: {
  name: keyof typeof lessons;
  coach: (view: GameView) => ReactNode;
  ending: (view: GameView) => ReactNode;
}) {
  const [run, setRun] = useState(0);
  const [game, setGame] = useState(() => LocalGame.load(JSON.stringify(lessons[name])));
  const again = () => {
    setGame(LocalGame.load(JSON.stringify(lessons[name])));
    setRun(run + 1);
  };
  return (
    <div data-lesson={name} className="flex overflow-hidden rounded-xl border">
      <GameBoard
        key={run}
        game={game}
        settings={{ speed: 'normal', wait: true }}
        coach={coach}
        lessonEnd={(view) => (
          <div className="space-y-3 pb-2">
            <p className="text-base">{ending(view)}</p>
            <Button variant="secondary" onClick={again}>
              <RotateCcw aria-hidden /> Try again
            </Button>
          </div>
        )}
      />
    </div>
  );
}
