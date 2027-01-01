/**
 * Scorecards for games played with real cards. People enter bids and tricks, and the engine
 * counts the points. Nobody sees the cards, so these games have no replay.
 */
import { gameInfo, ruleInfo, scoreHand } from '@/lib/engine';
import type { GameView, RuleOptions } from '@/types';

const KEY = 'rage.scorecards';
const LIMIT = 50;

export interface ManualPlayer {
  seatId: string;
  name: string;
}

/** What one player did in a round. */
export interface Entry {
  /** Null until it is entered. */
  bid: number | null;
  tricks: number | null;
  bonus: number;
  mad: number;
  /** Won and lost with challenges. */
  challenge: number;
}

export interface ManualRound {
  /** A seat is missing until its bid and tricks are in. */
  scores: Record<string, number>;
  entries: Record<string, Entry>;
}

export interface Standing {
  seatId: string;
  name: string;
  total: number;
  /** 1 for the highest total; tied players share a place. */
  place: number;
}

export interface ManualGame {
  version: 1;
  kind: 'manual';
  game: 'rage';
  id: string;
  startedAt: string;
  finishedAt: string | null;
  players: ManualPlayer[];
  /** Index into players of who dealt the first round. */
  firstDealer: number;
  /** One for each round of a game, played or not. */
  rounds: ManualRound[];
  result: { standings: Standing[]; winners: string[] } | null;
  /** The settings it is played with. */
  details: RuleOptions;
  /** Set once the sheet is saved to an account. */
  account?: AccountCopy;
}

/** Where a sheet was saved, and whether the account has its latest scores. */
export interface AccountCopy {
  /** The account it was saved to. */
  accountId: string;
  /** Its id in that account's history. */
  historyId: string;
  /** The recorder's own seat, or null if they only kept score. */
  recorderSeat: string | null;
  savedAt: string;
  /** Edited since it was last saved. */
  pending?: boolean;
}

/** The sheet as Accounts stores it, without what only this device needs. */
export function accountSheet(game: ManualGame) {
  const { account, ...sheet } = game;
  return sheet;
}

/** Marks a saved sheet as needing to be saved again. */
export function edited(game: ManualGame): ManualGame {
  return game.account ? { ...game, account: { ...game.account, pending: true } } : game;
}

export function handSize(game: ManualGame, round: number): number {
  return ruleInfo(game.details).hand_sizes[round];
}

export function dealer(game: ManualGame, round: number): ManualPlayer {
  return game.players[(game.firstDealer + round) % game.players.length];
}

export function createGame(names: string[], firstDealer: number, rules: RuleOptions, now = new Date()): ManualGame {
  const cleaned = names.map((n) => n.trim()).filter(Boolean);
  if (cleaned.length < gameInfo().min_players) throw new Error('A game needs at least two players.');
  return {
    version: 1,
    kind: 'manual',
    game: 'rage',
    id: crypto.randomUUID(),
    startedAt: now.toISOString(),
    finishedAt: null,
    players: cleaned.map((name, i) => ({ seatId: `s${i + 1}`, name })),
    firstDealer: Math.min(Math.max(0, firstDealer), cleaned.length - 1),
    rounds: Array.from({ length: gameInfo().num_rounds }, () => ({ scores: {}, entries: {} })),
    result: null,
    details: rules,
  };
}

export const entryOf = (round: ManualRound, seatId: string): Entry => round.entries[seatId] ?? { bid: null, tricks: null, bonus: 0, mad: 0, challenge: 0 };

export function roundComplete(game: ManualGame, round: number): boolean {
  return game.players.every((p) => typeof game.rounds[round].scores[p.seatId] === 'number');
}

/** The first round still missing something, or null when all are in. */
export function currentRound(game: ManualGame): number | null {
  const at = game.rounds.findIndex((_, r) => !roundComplete(game, r));
  return at < 0 ? null : at;
}

/** The sum of one number over the players, or null until someone has it. */
export function sumOf(game: ManualGame, round: number, what: 'bid' | 'tricks'): number | null {
  const known = game.players.flatMap((p) => entryOf(game.rounds[round], p.seatId)[what] ?? []);
  return known.length ? known.reduce((a, b) => a + b, 0) : null;
}

export function standings(game: ManualGame): Standing[] {
  const all = game.players.map(({ seatId, name }) => ({
    seatId,
    name,
    total: game.rounds.reduce((sum, r) => sum + (r.scores[seatId] ?? 0), 0),
  }));
  return all.map((s) => ({ ...s, place: all.filter((other) => other.total > s.total).length + 1 })).sort((a, b) => a.place - b.place);
}

/** Sets finishedAt and result when every round is in, and clears them when not. */
function settle(game: ManualGame, now: Date): ManualGame {
  if (currentRound(game) !== null) return { ...game, finishedAt: null, result: null };
  const table = standings(game);
  return {
    ...game,
    finishedAt: game.finishedAt ?? now.toISOString(),
    result: { standings: table, winners: table.filter((s) => s.place === 1).map((s) => s.seatId) },
  };
}

function withRound(game: ManualGame, round: number, next: ManualRound, now: Date): ManualGame {
  return settle({ ...game, rounds: game.rounds.map((r, i) => (i === round ? next : r)) }, now);
}

/** Changes part of what a player did, and has the engine count it again. */
export function setEntry(game: ManualGame, round: number, seatId: string, part: Partial<Entry>, now = new Date()): ManualGame {
  const old = game.rounds[round];
  const entry = { ...entryOf(old, seatId), ...part };
  const scores = { ...old.scores };
  const { bid, tricks } = entry;
  if (bid === null || tricks === null) delete scores[seatId];
  else scores[seatId] = scoreHand(game.details, { ...entry, bid, tricks });
  return withRound(game, round, { scores, entries: { ...old.entries, [seatId]: entry } }, now);
}

export function setPoints(game: ManualGame, round: number, seatId: string, points: number | null, now = new Date()) {
  if (points !== null && (!Number.isInteger(points) || Math.abs(points) > 1000000)) return game;
  const old = game.rounds[round];
  const entries = { ...old.entries };
  const scores = { ...old.scores };
  delete entries[seatId];
  if (points === null) delete scores[seatId];
  else scores[seatId] = points;
  return withRound(game, round, { entries, scores }, now);
}

export function clearRound(game: ManualGame, round: number, now = new Date()): ManualGame {
  return withRound(game, round, { scores: {}, entries: {} }, now);
}

type SheetResult = GameView['results'][number][number] | { points: number; bid: null; tricks: null };
export type SheetView = Pick<GameView, 'player_names' | 'viewer' | 'phase' | 'totals' | 'challenge_points'> & { results: SheetResult[][] };

/** What the score sheet of a game shows, from the rounds that are complete. */
export function sheetView(players: ManualPlayer[], rounds: { scores?: unknown; entries?: unknown }[]): SheetView {
  const results = rounds.flatMap((round) => {
    const scores = (round.scores ?? {}) as Record<string, number>;
    const entries = (round.entries ?? {}) as Record<string, Entry>;
    const row = players.flatMap<SheetResult>(({ seatId }) => {
      const { bid, tricks, bonus, mad, challenge } = entries[seatId] ?? {};
      const points = scores[seatId];
      if (typeof points !== 'number') return [];
      if (typeof bid !== 'number' || typeof tricks !== 'number') return [{ points, bid: null, tricks: null }];
      return [{ bid, tricks, bonus: bonus ?? 0, mad: mad ?? 0, challenge_points: challenge ?? 0, points }];
    });
    return row.length === players.length ? [row] : [];
  });
  return {
    player_names: players.map((p) => p.name),
    viewer: null,
    phase: 'round_over',
    challenge_points: [],
    results,
    totals: players.map((_, i) => results.reduce((sum, row) => sum + row[i].points, 0)),
  };
}

export function isManualGame(value: unknown): value is ManualGame {
  const g = value as ManualGame;
  return (
    !!g &&
    g.version === 1 &&
    g.kind === 'manual' &&
    g.game === 'rage' &&
    typeof g.id === 'string' &&
    !!g.details &&
    Array.isArray(g.players) &&
    Array.isArray(g.rounds)
  );
}

export function listScorecards(): ManualGame[] {
  try {
    const all = JSON.parse(localStorage.getItem(KEY) ?? '[]') as unknown[];
    return all.filter(isManualGame).sort((a, b) => b.startedAt.localeCompare(a.startedAt));
  } catch {
    return [];
  }
}

export function getScorecard(id: string): ManualGame | undefined {
  return listScorecards().find((g) => g.id === id);
}

/** Returns false if the browser refused to store it. */
export function saveScorecard(game: ManualGame): boolean {
  const others = listScorecards().filter((g) => g.id !== game.id);
  try {
    localStorage.setItem(KEY, JSON.stringify([game, ...others].slice(0, LIMIT)));
    return true;
  } catch {
    return false;
  }
}

export function deleteScorecard(id: string): void {
  const rest = listScorecards().filter((g) => g.id !== id);
  try {
    localStorage.setItem(KEY, JSON.stringify(rest));
  } catch {
    // Nothing to do; the sheet stays.
  }
}
