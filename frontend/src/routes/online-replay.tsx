import { useEffect, useState } from 'react';
import { Link, useParams } from 'react-router-dom';
import { botsIn, type SeatBot } from '@/components/game/bot-badge';
import { ShareReplay } from '@/components/online/share-replay';
import { Button } from '@/components/ui/button';
import { useAccount, useOnline } from '@/lib/accounts';
import { errorText, Replay } from '@/lib/engine';
import { recordReview } from '@/lib/review';
import { api, ServerError, type ReplayBundle } from '@/lib/server';
import { ReplayViewer } from '@/routes/replay';

/** A finished game kept by the server. */
export default function OnlineReplayRoute() {
  const { id = '' } = useParams();
  const { meta, unreachable, retry } = useOnline();
  const { status, account, client, ask } = useAccount();
  const [game, setGame] = useState<{ text: string; bots: (SeatBot | null)[]; ownSeat?: number; id: string; owner?: string } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  /** The server has no such replay for this player. */
  const [missing, setMissing] = useState(false);
  const [tries, setTries] = useState(0);
  const signedOut = status === 'ready' && !account;
  const known = meta !== null && (!meta.accounts || status === 'ready' || status === 'unavailable');

  useEffect(() => {
    if (!known) return;
    let current = true;
    setProblem(null);
    setMissing(false);
    void (async () => {
      try {
        const bundle = await ask((token) => api<ReplayBundle>(`/replays/${encodeURIComponent(id)}`, token));
        const text = JSON.stringify(bundle.save);
        new Replay(text);
        const ownSeat = bundle.finished && account?.kind === 'full'
          ? bundle.seats.find(s => s.account_id === account.id && !s.forfeited && !s.bot_strategy)?.seat
          : undefined;
        if (current) setGame({ text, bots: botsIn(bundle.seats), ownSeat, id, owner: account?.id });
      } catch (error) {
        if (!current) return;
        const none = error instanceof ServerError && error.status === 404;
        setMissing(none);
        setProblem(
          !none
            ? errorText(error)
            : status === 'unavailable'
              ? 'There is no finished game here for you to watch. If you played in it with an account, wait until accounts can be reached again.'
              : `There is no finished game here, or it belongs to other players.${
                  meta?.accounts ? ` If you played in it with ${signedOut ? 'an' : 'another'} account, sign in with that one.` : ''
                }`,
        );
      }
    })();
    return () => {
      current = false;
    };
  }, [id, known, meta?.accounts, status, signedOut, account?.id, ask, tries]);

  return (
    <main className="mx-auto max-w-5xl space-y-6 gutter py-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="title text-4xl">Replay</h1>
        <ShareReplay id={id} variant="outline" />
      </div>
      {game && game.id === id && game.owner === account?.id ? (
        <ReplayViewer key={id} {...game} onReview={(seat, review) => void recordReview(client, id, game.ownSeat, seat, review)} />
      ) : unreachable || problem ? (
        <div className="max-w-lg space-y-4">
          {/* If access changed while sharing, the dialog announces the error. */}
          <p role={game?.id === id ? 'status' : 'alert'}>{problem ?? 'The server cannot be reached.'}</p>
          <div className="flex gap-2">
            {unreachable ? (
              <Button onClick={retry}>Try again</Button>
            ) : missing && signedOut && client ? (
              <Button asChild>
                <a href={client.loginUrl()}>Sign in</a>
              </Button>
            ) : (
              !missing && <Button onClick={() => setTries((n) => n + 1)}>Try again</Button>
            )}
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
