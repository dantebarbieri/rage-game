import { useEffect, useState } from 'react';
import { Link, useParams } from 'react-router-dom';
import type { SeatBot } from '@/components/game/bot-badge';
import { Button } from '@/components/ui/button';
import { useAccount, useOnline } from '@/lib/accounts';
import { errorText, Replay } from '@/lib/engine';
import { api, ServerError, type ReplayBundle } from '@/lib/server';
import { ReplayViewer } from '@/routes/replay';

/** A finished game kept by the server. */
export default function OnlineReplayRoute() {
  const { id = '' } = useParams();
  const { meta, unreachable, retry } = useOnline();
  const { status, account, getToken } = useAccount();
  const [game, setGame] = useState<{ text: string; bots: (SeatBot | null)[] } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const known = meta !== null && (!meta.accounts || status === 'ready' || status === 'unavailable');

  useEffect(() => {
    if (!known) return;
    let current = true;
    setProblem(null);
    void (async () => {
      try {
        const bundle = await api<ReplayBundle>(`/replays/${encodeURIComponent(id)}`, await getToken());
        const text = JSON.stringify(bundle.save);
        new Replay(text);
        const bots = bundle.seats.map(({ bot_strategy: strategy = null, forfeited }) =>
          forfeited ? { strategy, standsIn: 'left' as const } : strategy ? { strategy } : null,
        );
        if (current) setGame({ text, bots });
      } catch (error) {
        if (!current) return;
        const missing = error instanceof ServerError && error.status === 404;
        setProblem(
          missing
            ? 'There is no finished game here, or it belongs to other players. If you played in it with an account, connect that account first.'
            : errorText(error),
        );
      }
    })();
    return () => {
      current = false;
    };
  }, [id, known, account?.id, getToken]);

  return (
    <main className="mx-auto max-w-5xl space-y-6 gutter py-6">
      <h1 className="title text-4xl">Replay</h1>
      {game ? (
        <ReplayViewer {...game} />
      ) : unreachable || problem ? (
        <div className="max-w-lg space-y-4">
          <p role="alert">{problem ?? 'The server cannot be reached.'}</p>
          <div className="flex gap-2">
            {unreachable && <Button onClick={retry}>Try again</Button>}
            <Button variant="outline" asChild>
              <Link to="/replay">Replays on this device</Link>
            </Button>
          </div>
        </div>
      ) : (
        <p>Loading…</p>
      )}
    </main>
  );
}
