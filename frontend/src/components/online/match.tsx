import { useEffect, useRef, useState } from 'react';
import { Link, useLocation, useNavigate } from 'react-router-dom';
import { Button } from '@/components/ui/button';
import { Choice } from '@/components/ui/field';
import { useAccount, useOnline } from '@/lib/accounts';
import { BASE } from '@/lib/paths';

/** What the accounts service says about this player's search for a game. */
interface MatchState {
  state: 'none' | 'queued' | 'reserved' | 'creating' | 'assigned' | 'playing';
  request_id?: string;
  url?: string;
}

/** The path of a table of this game, as the router wants it, or null if the address points elsewhere. */
export function roomPath(url: string | undefined): string | null {
  if (!url) return null;
  try {
    const { origin, pathname } = new URL(url, window.location.origin);
    if (origin !== window.location.origin || !pathname.startsWith(`${BASE}/`)) return null;
    const path = pathname.slice(BASE.length);
    return /^\/rooms\/[A-Za-z0-9_-]{1,32}$/.test(path) ? path : null;
  } catch {
    return null;
  }
}

export function useMatch() {
  const { client, matchmaking } = useAccount();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const state = (matchmaking ?? { state: 'none' }) as MatchState;
  const send = async (path: string, method: string, body?: unknown) => {
    if (!client) return false;
    setBusy(true);
    setProblem(null);
    try {
      await client.api(`/v1/matchmaking/${path}`, {
        method,
        body: body === undefined ? undefined : JSON.stringify(body),
      });
      await client.resync();
      return true;
    } catch (error) {
      const { accountErrorMessage, AccountsError } = await import('@danteb/accounts-client');
      const refused = error instanceof AccountsError && error.code === 'forbidden';
      const rated = (body as { rated?: boolean } | undefined)?.rated;
      setProblem(
        refused && rated
          ? 'This account cannot play rated games. They need a saved account in good standing.'
          : accountErrorMessage(error),
      );
      return false;
    } finally {
      setBusy(false);
    }
  };
  return { state, busy, problem, send };
}

/** Follows a search for a game on every page, so nobody misses their table. */
export function MatchBar() {
  const { state, busy, problem, send } = useMatch();
  const [accepted, setAccepted] = useState<string | null>(null);
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const taken = useRef<string | null>(null);

  useEffect(() => {
    if (state.state !== 'assigned' || !state.url || taken.current === state.url) return;
    taken.current = state.url;
    const path = roomPath(state.url);
    if (path) navigate(path);
    else window.location.assign(state.url);
  }, [state.state, state.url, navigate]);

  if (state.state === 'none' || state.state === 'playing' || pathname.startsWith('/rooms/')) return null;
  const waiting = accepted === state.request_id;
  return (
    <div
      role="status"
      className="flex w-full flex-wrap items-center gap-2 rounded-lg border bg-card px-3 py-2 shadow-lg sm:w-96"
    >
      <p className="min-w-24 flex-1 text-sm">
        {problem ??
          (state.state === 'queued'
            ? 'Looking for players…'
            : state.state !== 'reserved'
              ? 'Setting up your table…'
              : waiting
                ? 'Waiting for the others to accept…'
                : 'Your table is ready.')}
      </p>
      {state.state === 'reserved' && !waiting && (
        <Button
          size="sm"
          disabled={busy}
          onClick={async () => {
            if (await send(`requests/${state.request_id}/accept`, 'POST')) setAccepted(state.request_id ?? null);
          }}
        >
          Accept
        </Button>
      )}
      {(state.state === 'queued' || state.state === 'reserved') && (
        <Button size="sm" variant="outline" disabled={busy} onClick={() => void send('queue', 'DELETE')}>
          {state.state === 'reserved' && !waiting ? 'Decline' : 'Stop'}
        </Button>
      )}
    </div>
  );
}

/** Ask to be seated with strangers. Only shown when accounts are on. */
export function FindMatch() {
  const { meta } = useOnline();
  const { account, client, status } = useAccount();
  const { state, busy, problem, send } = useMatch();
  const [kind, setKind] = useState<'casual' | 'rated'>('casual');
  const accounts = meta?.accounts;
  if (!accounts || !client || (!account && status !== 'ready' && status !== 'unavailable')) return null;
  const unsaved = kind === 'rated' && account?.kind !== 'full';
  const back = state.state === 'playing' ? roomPath(state.url) : null;
  return (
    <section aria-labelledby="find-match" className="space-y-4 rounded-xl border bg-card p-4 sm:p-5">
      <h2 id="find-match" className="title text-2xl">
        Find a match
      </h2>
      {!account ? (
        status === 'ready' ? (
          <>
            <p className="text-sm">To be matched with other players, you need an account.</p>
            <Button asChild>
              <a href={client.loginUrl()}>Sign in</a>
            </Button>
          </>
        ) : (
          <p className="text-sm">Accounts cannot be reached right now, so nobody can be matched.</p>
        )
      ) : back ? (
        <>
          <p className="text-sm">You are in a matched game.</p>
          <Button asChild>
            <Link to={back}>Return to the game</Link>
          </Button>
        </>
      ) : (
        <>
          <Choice
            label="Stakes"
            value={kind}
            options={[
              { value: 'casual', label: 'Casual' },
              { value: 'rated', label: 'Rated' },
            ]}
            onChange={setKind}
          />
          <p className="text-sm text-muted-foreground">
            {kind === 'rated'
              ? 'If you leave a rated game, a bot keeps your seat for good.'
              : 'Casual games do not change your rating.'}{' '}
            Matched games always use the usual rules.
          </p>
          {unsaved && (
            <p role="status" className="text-sm font-medium">
              Rated games need a saved account, and yours is not saved yet.
            </p>
          )}
          {problem && !unsaved && (
            <p role="alert" className="text-sm text-destructive">
              {problem}
            </p>
          )}
          {unsaved ? (
            <Button asChild>
              <a href={client.loginUrl('upgrade')}>Save account</a>
            </Button>
          ) : (
            <Button
              disabled={busy || state.state !== 'none'}
              onClick={() =>
                void send('queue', 'POST', {
                  game: 'rage',
                  variant: accounts.variant,
                  pool: kind === 'rated' ? accounts.rated_pool : accounts.casual_pool,
                  rated: kind === 'rated',
                  rules_version: accounts.rules_version,
                })
              }
            >
              Find players
            </Button>
          )}
        </>
      )}
    </section>
  );
}
