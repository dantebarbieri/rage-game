import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from 'react';
import { useLocation } from 'react-router-dom';
import type { AccountsClient, AccountState } from '@danteb/accounts-client';
import { AccountBusy, api, ServerError, SignedOut, type Meta } from '@/lib/server';

interface Online {
  /** Null until the server has answered. */
  meta: Meta | null;
  /** The server did not answer. */
  unreachable: boolean;
  retry: () => void;
  /** Null while accounts are turned off, or not loaded yet. */
  client: AccountsClient | null;
}

const Context = createContext<Online>({ meta: null, unreachable: false, retry: () => {}, client: null });
/** Nobody needs an account to play, so nobody waits longer than this for one. */
const ACCOUNT_MS = 2000;
/** How often the server is asked again while it cannot check an account, once a second. */
const BUSY_TRIES = 3;
const isShared = (pathname: string) => pathname.startsWith('/shared/') || pathname === '/scorecard/shared';
const NOBODY: AccountState = { status: 'idle', account: null, games: [], matchmaking: null };

/**
 * Asks the server whether shared accounts are on, and loads their code only if
 * they are. Everything else works the same without them.
 */
export function OnlineProvider({ children }: { children: ReactNode }) {
  const [meta, setMeta] = useState<Meta | null>(null);
  const [unreachable, setUnreachable] = useState(false);
  const [client, setClient] = useState<AccountsClient | null>(null);
  const [tries, setTries] = useState(0);
  const retry = useCallback(() => setTries((n) => n + 1), []);

  useEffect(() => {
    let current = true;
    setUnreachable(false);
    api<Meta>('/meta').then(
      (next) => current && setMeta(next),
      () => current && setUnreachable(true),
    );
    return () => {
      current = false;
    };
  }, [tries]);

  // Someone who follows a link to a shared game is not asked who they are, until they go on to the game.
  const { pathname } = useLocation();
  const [watching, setWatching] = useState(() => isShared(pathname));
  if (watching && !isShared(pathname)) setWatching(false);
  const enabled = !watching && !!meta?.accounts;
  useEffect(() => {
    if (!enabled) return;
    let made: AccountsClient | null = null;
    let current = true;
    void import('@danteb/accounts-client').then(({ AccountsClient }) => {
      if (!current) return;
      made = new AccountsClient({ game: 'rage' });
      setClient(made);
      void made.start();
    });
    return () => {
      current = false;
      made?.destroy();
      setClient(null);
    };
  }, [enabled]);

  const value = useMemo(() => ({ meta, unreachable, retry, client }), [meta, unreachable, retry, client]);
  return <Context.Provider value={value}>{children}</Context.Provider>;
}

export const useOnline = () => useContext(Context);

export function useAccount() {
  const { client } = useOnline();
  const state = useSyncExternalStore(
    useCallback((listener: () => void) => client?.subscribe(listener) ?? (() => {}), [client]),
    () => client?.getState() ?? NOBODY,
  );
  /** A token for what only an account can do. With `owner`, for what only that account can. */
  const needToken = useCallback(
    async (force = false, owner?: string) => {
      if (!client) return null;
      let token: string;
      try {
        token = await client.getToken('game', force);
      } catch (error) {
        throw (error as { code?: string }).code === 'signed_out' ? new SignedOut() : new AccountBusy();
      }
      if (owner && client.getState().account?.id !== owner) throw new SignedOut();
      return token;
    },
    [client],
  );
  /** A token for this game's server, or null for someone who plays by name. A known account never becomes one. */
  const getToken = useCallback(
    async (force = false, owner?: string) => {
      if (!client) return null;
      const { account, status } = client.getState();
      if (account) return needToken(force, owner);
      if (status === 'ready') return null;
      const late = new Promise<null>((resolve) => setTimeout(() => resolve(null), ACCOUNT_MS));
      return Promise.race([needToken(force, owner).catch(() => null), late]);
    },
    [client, needToken],
  );
  /**
   * Asks this game's server as whoever is signed in, or as nobody. `request` gets the token and
   * the account it is for. A refused token is replaced once, which fails if the session has ended.
   */
  const ask = useCallback(
    async <T,>(request: (token: string | null, account: string | null) => Promise<T>): Promise<T> => {
      let token = await getToken();
      for (let tries = 0; ; tries += 1) {
        try {
          return await request(token, (token && client?.getState().account?.id) || null);
        } catch (error) {
          const busy = error instanceof AccountBusy;
          const refused = error instanceof ServerError && error.status === 401;
          if (!token || !(busy ? tries < BUSY_TRIES : refused && tries === 0)) throw error;
          if (busy) await new Promise((resolve) => setTimeout(resolve, 1000));
          token = await needToken(true);
        }
      }
    },
    [client, getToken, needToken],
  );
  return { ...state, client, needToken, getToken, ask };
}

/** True once a page has waited as long as it should for an account. */
export function useWaited() {
  const [waited, setWaited] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setWaited(true), ACCOUNT_MS);
    return () => clearTimeout(timer);
  }, []);
  return waited;
}
