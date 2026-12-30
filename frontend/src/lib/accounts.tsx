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
import type { AccountsClient, AccountState } from '@danteb/accounts-client';
import { api, type Meta } from '@/lib/server';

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

  const origin = meta?.accounts?.public_url;
  useEffect(() => {
    if (!origin) return;
    let made: AccountsClient | null = null;
    let current = true;
    void import('@danteb/accounts-client').then(({ AccountsClient }) => {
      if (!current) return;
      made = new AccountsClient({ origin });
      setClient(made);
      void made.start();
    });
    return () => {
      current = false;
      made?.destroy();
      setClient(null);
    };
  }, [origin]);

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
  /** A token for this game's server, or null when playing without an account. */
  const getToken = useCallback(
    async (force = false) => {
      if (!client) return null;
      const token = client.getToken('game', force).catch(() => null);
      // Forced once the server has refused a seat without its account.
      if (force || client.getState().account) return token;
      return Promise.race([token, new Promise<null>((resolve) => setTimeout(() => resolve(null), ACCOUNT_MS))]);
    },
    [client],
  );
  return { ...state, client, getToken };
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
