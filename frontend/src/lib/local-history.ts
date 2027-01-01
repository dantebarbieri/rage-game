/**
 * Finished games against bots, sent to the signed-in account's history. They
 * wait in this browser until the server has taken them.
 */
import { inspectSave } from '@/lib/engine';
import { BASE } from '@/lib/paths';
import type { GameSeed, PlayerAction, RuleOptions, Seat } from '@/types';

const KEY = 'rage.history-queue';
const OWNER_KEY = 'rage.history-owner';
const REFS = 'rage.history-refs';
const MAX_WAITING = 50;
const BASE_MS = 30_000;
const MAX_MS = 60 * 60_000;

export interface Submission {
  schema: 1;
  client_game_id: string;
  rules_rev: number;
  engine_build: string;
  started_at: string;
  ended_at: string;
  human_seat: number;
  record: { rules: RuleOptions; seed: GameSeed; seats: Seat[]; actions: PlayerAction[] };
}

interface Waiting {
  submission: Submission;
  /** The account it belongs to, or null while nobody has connected yet. */
  owner: string | null;
  tries: number;
  next: number;
}

interface Receipt { id: string; owner: string; ref: string; seat: number }

function receipts(): Receipt[] {
  try {
    const rows = JSON.parse(localStorage.getItem(REFS) ?? '[]');
    return Array.isArray(rows) ? rows : [];
  } catch {
    return [];
  }
}

export function historyReceipt(id: string, owner: string) {
  return receipts().find(row => row?.owner === owner && row.id === id);
}

/** What to send for a finished game, or null for one that has no place in a history. */
export function submissionFor(id: string, save: string, started: number, ended: number): Submission | null {
  const { finished, seats, engine_rev } = inspectSave(save);
  const people = seats.flatMap((s, i) => (s.strategy === null ? [i] : []));
  if (!finished || people.length !== 1 || !/^[0-9a-f-]{36}$/.test(id)) return null;
  const { rules, seed, actions } = JSON.parse(save) as Submission['record'];
  return {
    schema: 1,
    client_game_id: id,
    rules_rev: engine_rev,
    engine_build: `web-${engine_rev}`,
    started_at: new Date(started).toISOString(),
    ended_at: new Date(ended).toISOString(),
    human_seat: people[0],
    record: { rules, seed, seats, actions },
  };
}

export function waiting(): Waiting[] {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? '[]') as Waiting[];
  } catch {
    return [];
  }
}

const listeners = new Set<() => void>();

export function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function store(list: Waiting[]) {
  try {
    localStorage.setItem(KEY, JSON.stringify(list.slice(-MAX_WAITING)));
  } catch {
    // Storage is full: the game itself matters more than its history entry.
  }
  listeners.forEach((listener) => listener());
}

/** Whether a game has yet to reach the history of an account known in this browser. */
export const isWaiting = (id: string) => waiting().some((w) => w.submission.client_game_id === id && w.owner !== null);

interface Player {
  id: string;
  kind: string;
}

/**
 * Keep a finished game for its player's history. If no account is connected, it
 * belongs to whoever was signed in here last. If that is nobody, the next account
 * is asked, as somebody else may have played it. Guests have no history.
 */
export function enqueue(submission: Submission, player: Player | null): void {
  if (player && player.kind !== 'full') return;
  const list = waiting();
  if (list.some((w) => w.submission.client_game_id === submission.client_game_id)) return;
  const owner = player?.id ?? localStorage.getItem(OWNER_KEY);
  store([...list, { submission, owner, tries: 0, next: 0 }]);
}

/** Remember who plays here, for games that end while no account is connected. `null` is someone who is signed out. */
export function remember(player: Player | null): void {
  try {
    if (player?.kind === 'full') localStorage.setItem(OWNER_KEY, player.id);
    else localStorage.removeItem(OWNER_KEY);
  } catch {
    // Without it, those games ask whose they are.
  }
}

/** How many games ended here before anyone was known to play. */
export const unclaimed = () => waiting().filter((w) => w.owner === null).length;

/** Give the unclaimed games to an account, or drop them. */
export function settle(owner: string | null): void {
  store(waiting().flatMap((w) => (w.owner ? [w] : owner ? [{ ...w, owner }] : [])));
}

/** Gets a token, but none of another account's, as someone else may have signed in meanwhile. */
type GetToken = (force: boolean, owner: string) => Promise<string | null>;

/** Whether the server is done with a submission, whatever it decided. */
async function deliver(submission: Submission, owner: string, getToken: GetToken) {
  for (const force of [false, true]) {
    const token = await getToken(force, owner);
    if (!token) return false;
    const res = await fetch(`${BASE}/api/history/local`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` },
      body: JSON.stringify(submission),
    });
    if (res.status === 401) continue;
    if (res.ok) {
      try {
        const { local_ref: ref } = await res.json();
        if (typeof ref === 'string') {
          const row = { id: submission.client_game_id, owner, ref, seat: submission.human_seat };
          localStorage.setItem(REFS, JSON.stringify([row, ...receipts()].slice(0, MAX_WAITING)));
        }
      } catch { /* The game reached history even if its receipt could not be saved. */ }
    }
    return res.ok || res.status === 409 || res.status === 422;
  }
  return false;
}

let running = false;
let again: (() => Promise<void>) | null = null;

/** Send this account's games one at a time: those that are due, or all of them once it has just connected. */
export async function flush(owner: string, getToken: GetToken, all = false): Promise<void> {
  if (running) {
    if (all) again = () => flush(owner, getToken, true);
    return;
  }
  running = true;
  try {
    for (const { submission } of waiting().filter((w) => w.owner === owner && (all || w.next <= Date.now()))) {
      const id = submission.client_game_id;
      const done = await deliver(submission, owner, getToken).catch(() => false);
      store(
        waiting().flatMap((w) => {
          if (w.submission.client_game_id !== id) return [w];
          if (done) return [];
          return [{ ...w, tries: w.tries + 1, next: Date.now() + Math.min(BASE_MS * 2 ** w.tries, MAX_MS) }];
        }),
      );
    }
  } finally {
    running = false;
  }
  const next = again;
  again = null;
  await next?.();
}
