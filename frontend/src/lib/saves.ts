import { inspectSave } from '@/lib/engine';
import type { SaveInfo } from '@/types';

export interface StoredGame {
  id: string;
  /** Absent in games saved before this was recorded. */
  started?: number;
  updated: number;
  text: string;
  info: SaveInfo;
}

const KEY = 'rage.games';
const REPLAY_KEY = 'rage.replay';
const LIMIT = 30;

export function listGames(): StoredGame[] {
  try {
    const games = JSON.parse(localStorage.getItem(KEY) ?? '[]') as StoredGame[];
    return games.sort((a, b) => b.updated - a.updated);
  } catch {
    return [];
  }
}

export function getGame(id: string): StoredGame | undefined {
  return listGames().find((g) => g.id === id);
}

/** Returns false if the browser refused to store it. */
export function storeGame(id: string, text: string): boolean {
  const games = listGames();
  const others = games.filter((g) => g.id !== id);
  const started = games.find((g) => g.id === id)?.started ?? Date.now();
  const game = { id, started, updated: Date.now(), text, info: inspectSave(text) };
  try {
    localStorage.setItem(KEY, JSON.stringify([game, ...others].slice(0, LIMIT)));
    return true;
  } catch {
    return false;
  }
}

export function deleteGame(id: string): void {
  localStorage.setItem(KEY, JSON.stringify(listGames().filter((g) => g.id !== id)));
}

export function newGameId(): string {
  // `crypto.randomUUID` is missing on plain http, such as a phone on the local network.
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  return hex.replace(/^(.{8})(.{4})(.{4})(.{4})/, '$1-$2-$3-$4-');
}

export function exportGame(text: string, names: string[]): void {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
  const slug = names
    .join('-')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .slice(0, 40);
  link.download = `rage-${slug || 'game'}.json`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10_000);
}

/** Hand a save to the replay page without storing it in the list. */
export function setReplay(text: string): void {
  sessionStorage.setItem(REPLAY_KEY, text);
}

export function getReplay(): string | null {
  return sessionStorage.getItem(REPLAY_KEY);
}

export function clearReplay(): void {
  sessionStorage.removeItem(REPLAY_KEY);
}
