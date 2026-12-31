import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import { useLocation, useNavigate, useParams } from 'react-router-dom';
import { ALL_GAMES } from '@/components/site-header';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/field';
import { useAccount, useOnline } from '@/lib/accounts';
import { errorText } from '@/lib/engine';
import {
  api,
  heldSeat,
  holdRoom,
  MAX_NAME,
  savedName,
  saveName,
  ServerError,
  type PartyGrant,
  type RoomInfo,
  type SeatGrant,
} from '@/lib/server';

/** Nobody needs an account, so nobody waits longer than this for one. */
const ACCOUNT_MS = 2000;

/** The name in a link such as `/party/<id>#name=Mom`. */
function nameFrom(hash: string): string {
  const name = new URLSearchParams(hash.slice(1)).get('name') ?? '';
  return [...name.trim()].slice(0, MAX_NAME).join('').trim();
}

/** The party's table, or null while nobody has opened it. */
async function partyTable(id: string): Promise<RoomInfo | null> {
  try {
    return await api<RoomInfo>(`/party/${encodeURIComponent(id)}`);
  } catch (error) {
    if (error instanceof ServerError && error.status === 404) return null;
    throw error;
  }
}

function Party({ id }: { id: string }) {
  const { meta, unreachable } = useOnline();
  const { account, status, ask } = useAccount();
  const { hash } = useLocation();
  const navigate = useNavigate();
  const [waited, setWaited] = useState(false);
  const [asking, setAsking] = useState(false);
  const [name, setName] = useState(() => nameFrom(hash) || savedName());
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  /** A table that has no seat left but can be watched. */
  const [watchable, setWatchable] = useState<string | null>(null);
  const started = useRef(false);
  const player_name = account?.name ?? name.trim();

  useEffect(() => {
    const timer = setTimeout(() => setWaited(true), ACCOUNT_MS);
    return () => clearTimeout(timer);
  }, []);

  const sit = useCallback(
    async (request: (token: string | null) => Promise<SeatGrant | null>) => {
      setBusy(true);
      setProblem(null);
      setWatchable(null);
      try {
        let owner: string | null = null;
        const grant = await (account
          ? ask((token, id) => {
              owner = id;
              return request(token);
            })
          : request(null));
        if (grant) {
          if (!account && player_name) saveName(player_name);
          holdRoom(grant.room_code, grant.session_token, owner);
          navigate(`/rooms/${grant.room_code}`, { replace: true });
          return;
        }
        setAsking(true);
      } catch (error) {
        const table = await partyTable(id).catch(() => null);
        setWatchable(table && !table.joinable ? table.room_code : null);
        setProblem(errorText(error));
      }
      setBusy(false);
    },
    [id, account, player_name, ask, navigate],
  );

  const join = useCallback(
    () =>
      sit(async (token) => {
        const table = await partyTable(id);
        const session_token = table && heldSeat(table.room_code)?.session;
        if (!player_name && !session_token) return null;
        return api<PartyGrant>(`/party/${encodeURIComponent(id)}`, token, { player_name, session_token });
      }),
    [id, player_name, sit],
  );

  const settled =
    waited || unreachable || (meta !== null && (!meta.accounts || status === 'ready' || status === 'unavailable'));
  useEffect(() => {
    if (!settled || started.current) return;
    started.current = true;
    void join();
  }, [settled, join]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    setAsking(false);
    void join();
  };

  return (
    <main className="mx-auto max-w-5xl gutter py-6">
      <div className="max-w-lg space-y-4">
        <h1 className="title text-3xl">
          {problem ? 'You are not at the table yet' : asking ? 'Join the table' : 'Taking you to the table…'}
        </h1>
        {problem ? (
          <>
            <p role="alert">
              {problem}
              {/[.!?]$/.test(problem) ? '' : '.'}
              {watchable && ' You can still watch.'}
            </p>
            <div className="flex flex-wrap gap-2">
              {watchable && (
                <Button
                  size="lg"
                  disabled={busy}
                  onClick={() =>
                    void sit((token) => api<SeatGrant>(`/rooms/${watchable}/spectate`, token, { player_name }))
                  }
                >
                  Just watch
                </Button>
              )}
              <Button size="lg" variant={watchable ? 'outline' : 'default'} disabled={busy} onClick={() => void join()}>
                Try again
              </Button>
              <Button size="lg" variant="outline" asChild>
                <a href={ALL_GAMES}>All games</a>
              </Button>
            </div>
          </>
        ) : (
          asking && (
            <form onSubmit={submit} className="space-y-4">
              {account ? (
                <p>Playing as {account.name}.</p>
              ) : (
                <label className="block text-sm font-medium">
                  Your name
                  <Input
                    className="mt-1.5"
                    value={name}
                    maxLength={MAX_NAME}
                    autoComplete="nickname"
                    onChange={(e) => setName(e.target.value)}
                  />
                </label>
              )}
              <Button size="lg" type="submit" disabled={busy || !player_name}>
                Join
              </Button>
            </form>
          )
        )}
      </div>
    </main>
  );
}

export default function PartyRoute() {
  const { id = '' } = useParams();
  return <Party key={id} id={id} />;
}
