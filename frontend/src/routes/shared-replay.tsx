import { useEffect, useState } from 'react';
import { Link, useParams } from 'react-router-dom';
import { hideFromSearch } from '@danteb/accounts-client/replay-share';
import { botsIn, type SeatBot } from '@/components/game/bot-badge';
import { Button } from '@/components/ui/button';
import { errorText, Replay } from '@/lib/engine';
import { BASE } from '@/lib/paths';
import { api, ServerError, type SharedReplay } from '@/lib/server';
import { ReplayViewer } from '@/routes/replay';

type State =
  | { kind: 'loading' }
  | { kind: 'ready'; text: string; bots: (SeatBot | null)[]; by: string; lies: boolean }
  | { kind: 'stopped' }
  | { kind: 'unplayable'; data: boolean }
  | { kind: 'problem'; text: string };

async function load(token: string): Promise<State> {
  let shared: SharedReplay;
  try {
    shared = await api<SharedReplay>(`/shared/${encodeURIComponent(token)}`);
  } catch (error) {
    const status = error instanceof ServerError ? error.status : 0;
    if (status === 404) return { kind: 'stopped' };
    if (status === 422) return { kind: 'unplayable', data: false };
    return { kind: 'problem', text: errorText(error) };
  }
  const text = JSON.stringify(shared.save);
  try {
    new Replay(text);
  } catch {
    return { kind: 'unplayable', data: true };
  }
  return {
    kind: 'ready',
    text,
    bots: botsIn(shared.seats),
    by: shared.seats[shared.shared_by].display_name,
    lies: shared.rules.ruleset === 'challenges',
  };
}

const TITLES = { stopped: 'This link does not work any more', unplayable: 'This replay cannot be played here' };

/** A finished game someone made public. Needs no account and asks for none. */
export default function SharedReplayRoute() {
  const { token = '' } = useParams();
  const [state, setState] = useState<State>({ kind: 'loading' });
  const [tries, setTries] = useState(0);
  useEffect(hideFromSearch, []);
  useEffect(() => {
    let current = true;
    setState({ kind: 'loading' });
    void load(token).then((next) => current && setState(next));
    return () => {
      current = false;
    };
  }, [token, tries]);

  const data = (
    <a href={`${BASE}/api/shared/${encodeURIComponent(token)}`} rel="nofollow" className="underline underline-offset-4">
      this game as data (JSON)
    </a>
  );
  if (state.kind === 'ready') {
    return (
      <main className="mx-auto max-w-5xl space-y-6 gutter py-6">
        <div className="space-y-2">
          <h1 className="title text-4xl wrap-anywhere">A game shared by {state.by}</h1>
          <p className="max-w-prose text-muted-foreground">
            Press play to watch it, or step through one move at a time. Every hand is open{state.lies && ', and you see who broke the rules without being caught'}. Names of other people are
            hidden.
          </p>
        </div>
        <ReplayViewer text={state.text} bots={state.bots} />
        <p className="text-sm text-muted-foreground">For programs: {data}.</p>
      </main>
    );
  }
  return (
    <main className="mx-auto max-w-5xl gutter py-6">
      <div className="max-w-lg space-y-4">
        <h1 className="title text-3xl">
          {state.kind === 'stopped' || state.kind === 'unplayable' ? TITLES[state.kind] : 'Shared replay'}
        </h1>
        {state.kind === 'loading' && <p role="status">Loading…</p>}
        {state.kind === 'stopped' && (
          <p role="alert">
            The person who shared this replay may have stopped sharing it, or part of the link is missing. Ask them for a
            new link.
          </p>
        )}
        {state.kind === 'unplayable' && (
          <p role="alert">
            This replay was recorded by another version of the game. The link itself is fine.
            {state.data && <> You can still open {data}.</>}
          </p>
        )}
        {state.kind === 'problem' && <p role="alert">{state.text}</p>}
        {state.kind !== 'loading' && (
          <div className="flex flex-wrap gap-2">
            {state.kind === 'problem' && (
              <Button size="lg" onClick={() => setTries((n) => n + 1)}>
                Try again
              </Button>
            )}
            <Button size="lg" variant="outline" asChild>
              <Link to="/">See the game</Link>
            </Button>
          </div>
        )}
      </div>
    </main>
  );
}
