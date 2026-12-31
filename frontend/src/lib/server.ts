/** The online server's HTTP side, and the seats this browser holds. */
import type { GameView, PlayerAction, RuleOptions } from '@/types';

export interface Meta {
  engine_rev: number;
  /** Missing when shared accounts are off. */
  accounts?: {
    public_url: string;
    rated_pool: string;
    casual_pool: string;
    variant: string;
    rules_version: string;
  };
}

export interface RoomInfo {
  room_code: string;
  num_players: number;
  rules: RuleOptions;
  players_joined: number;
  joinable: boolean;
  phase: 'lobby' | 'in_game' | 'game_over';
}

export interface SeatGrant {
  room_code: string;
  session_token: string;
  /** Absent when only watching. */
  player_index?: number;
}

/** What a party link leads to. */
export interface PartyGrant extends SeatGrant {
  /** This browser opened the table. */
  created: boolean;
}

export interface MyRoom {
  room_code: string;
  phase: RoomInfo['phase'];
  rules: RuleOptions;
  player_index: number;
  session_token: string;
}

/** A finished online game. */
export interface ReplayBundle {
  rules: RuleOptions;
  rules_rev: number;
  finished: boolean;
  rated: boolean;
  seats: { display_name: string; bot_strategy?: string; forfeited?: boolean; place: number | null; total: number }[];
  /** Complete, and only sent once the game has ended. */
  save: object;
}

export interface LobbyPlayer {
  slot: number;
  name: string;
  player_type: { kind: 'Human' } | { kind: 'Empty' } | { kind: 'Bot'; strategy: string };
  connected: boolean;
  /** A bot is playing until this person returns. */
  away: boolean;
  /** The bot that plays while they are away. Older servers leave it out. */
  stand_in?: string;
  forfeited: boolean;
}

export interface RoomState {
  room_code: string;
  phase: RoomInfo['phase'];
  players: LobbyPlayer[];
  spectators: { name: string; connected: boolean }[];
  num_players: number;
  rules: RuleOptions;
  creator: number;
  turn_timer_secs: number | null;
  last_replay_ref?: string;
  ledger?: 'rated' | 'casual';
  /** Set for tables made by matchmaking. */
  queue?: 'waiting' | 'starting' | 'playing';
  /** Set for tables opened by a party link. */
  party?: string;
}

export type ServerMessage =
  | { type: 'RoomState'; you: number | null; state: RoomState }
  | {
      type: 'GameState';
      state: GameView;
      seq: number;
      deadline_ms?: number;
      hold_ms?: number;
      ready: number[];
    }
  | { type: 'Kicked'; reason: string }
  | { type: 'Error'; code: string; message: string }
  | { type: 'Paused'; retry_after_ms: number }
  | { type: 'Pong' };

export type ClientMessage =
  | { type: 'ConfigureSlot'; slot: number; player_type: string }
  | { type: 'SetNumPlayers'; num_players: number }
  | { type: 'SetRules'; rules: RuleOptions }
  | { type: 'SetTurnTimer'; secs: number | null }
  | { type: 'KickPlayer' | 'PromoteHost' | 'TakeSlot'; slot: number }
  | { type: 'StartGame' | 'ReturnToLobby' | 'BecomeSpectator' }
  | { type: 'Action'; seq: number; action: PlayerAction }
  /** These come out of turn, so they say which card they mean instead of which state. */
  | { type: 'Challenge'; round: number; trick: number; target: number }
  | { type: 'Pass'; round: number; trick: number }
  | { type: 'Ready'; round: number };

export class ServerError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

/** Fetch JSON from the server. `token` is an accounts token, if signed in. */
export async function api<T>(path: string, token?: string | null, body?: unknown): Promise<T> {
  let res: Response;
  try {
    res = await fetch(`/api${path}`, {
      method: body === undefined ? 'GET' : 'POST',
      headers: {
        ...(body === undefined ? {} : { 'Content-Type': 'application/json' }),
        ...(token ? { Authorization: `Bearer ${token}` } : {}),
      },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ServerError(0, 'The server cannot be reached. Check your connection and try again.');
  }
  if (!res.ok) {
    const text = (await res.text()).trim();
    const plain = text.length > 0 && text.length < 200 && !text.startsWith('<') && !text.startsWith('{');
    if (text === 'updating') throw new ServerError(503, 'The server is updating. Try again in a minute.');
    throw new ServerError(res.status, plain ? text : 'The server had a problem. Please try again.');
  }
  return (await res.json()) as T;
}

const ROOMS_KEY = 'rage.rooms';
const NAME_KEY = 'rage.name';
const MAX_ROOMS = 12;

type Sessions = [code: string, session: string, partyLink?: string][];

function sessions(): Sessions {
  try {
    return JSON.parse(localStorage.getItem(ROOMS_KEY) ?? '[]') as Sessions;
  } catch {
    return [];
  }
}

function store(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Play goes on; only coming back after closing the tab is lost.
  }
}

/** Codes of the tables this browser has a place at, newest first. */
export const heldRooms = (): string[] => sessions().map(([code]) => code);

export const sessionFor = (code: string): string | null => sessions().find(([c]) => c === code)?.[1] ?? null;

/** The way back to a party's table for someone who lost their seat. */
export const partyLinkFor = (code: string): string | undefined => sessions().find(([c]) => c === code)?.[2];

export function holdRoom(code: string, session: string, partyLink = partyLinkFor(code)): void {
  store(ROOMS_KEY, JSON.stringify([[code, session, partyLink], ...sessions().filter(([c]) => c !== code)].slice(0, MAX_ROOMS)));
}

export function forgetRoom(code: string): void {
  store(ROOMS_KEY, JSON.stringify(sessions().filter(([c]) => c !== code)));
}

/** The longest name the server keeps. */
export const MAX_NAME = 20;
export const savedName = () => localStorage.getItem(NAME_KEY) ?? '';
export const saveName = (name: string) => store(NAME_KEY, name.trim());
