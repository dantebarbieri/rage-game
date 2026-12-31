import { useCallback, useEffect, useRef, useState } from 'react';
import { BASE } from '@/lib/paths';
import { SignedOut, type ClientMessage, type RoomState, type ServerMessage } from '@/lib/server';
import type { GameView, PlayerAction } from '@/types';

/** Close codes the server uses. */
const POLICY = 1008;
const RESTART = 1012;
/** The server cannot check anyone's account right now. */
const TRY_AGAIN = 1013;
const REVOKED = 4401;
const GONE = 4404;
const REPLACED = 4409;

/** A phone that changes networks is not told its connection is dead, so ask. */
const PING_MS = 20_000;
const PONG_MS = 8000;
/** Messages the server may ask for again after an update. */
const RESENT: ClientMessage['type'][] = ['Action', 'Challenge', 'Pass', 'StartGame', 'Ready'];

export interface OnlineGame {
  view: GameView;
  seq: number;
  /** `performance.now()` when the current step is cut short. */
  deadline: number | null;
  ready: number[];
}

export type Link =
  | { state: 'connecting' | 'open' | 'replaced' }
  /** `account` means that the player's account cannot be checked. */
  | { state: 'reconnecting'; account: boolean }
  /** The seat belongs to an account: to another one, or nobody is signed in. */
  | { state: 'refused' | 'signed_out' }
  /** `told` means it happened while they were here. */
  | { state: 'gone'; reason: string; told: boolean };

/** How long to wait before the nth reconnection attempt. */
export function retryDelay(attempt: number): number {
  return Math.min(500 * 2 ** attempt, 15_000);
}

/** One seat (or a spectator's place) at an online table, kept connected. */
export function useRoom(
  code: string,
  session: string | null,
  /** Null for a seat without an account. Fails while there is no token for one with an account. */
  getToken: (force?: boolean) => Promise<string | null>,
  /** False until it is known whether accounts are on. */
  enabled: boolean,
) {
  const [link, setLink] = useState<Link>({ state: 'connecting' });
  const [room, setRoom] = useState<RoomState | null>(null);
  const [you, setYou] = useState<number | null>(null);
  const [game, setGame] = useState<OnlineGame | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [updating, setUpdating] = useState(false);
  const [round, restart] = useState(0);
  const socket = useRef<WebSocket | null>(null);
  const last = useRef<ClientMessage | null>(null);
  /** The state the last action was sent for, so a double tap sends one. */
  const acted = useRef<number | null>(null);
  const seq = game?.seq ?? null;

  const send = useCallback((message: ClientMessage) => {
    const ws = socket.current;
    if (ws?.readyState !== WebSocket.OPEN) return false;
    if (RESENT.includes(message.type)) last.current = message;
    ws.send(JSON.stringify(message));
    return true;
  }, []);

  useEffect(() => {
    if (!session || !enabled) return;
    let over = false;
    let attempt = 0;
    let refusals = 0;
    /** The account could not be checked the last time. */
    let unsure = false;
    let waiting = 0;
    let resend = 0;
    let silence = 0;
    let farewell = '';
    /** The next game state is the first of its connection. */
    let fresh = false;

    const again = (delay: number) => {
      setLink({ state: 'reconnecting', account: unsure });
      clearTimeout(waiting);
      waiting = window.setTimeout(() => void connect(), delay);
    };
    const connect = async () => {
      clearTimeout(waiting);
      waiting = 0;
      let token: string | null;
      try {
        token = await getToken(refusals > 0 || unsure);
      } catch (error) {
        if (over) return;
        if (error instanceof SignedOut) return setLink({ state: 'signed_out' });
        unsure = true;
        again(retryDelay(attempt));
        attempt += 1;
        return;
      }
      if (over) return;
      const scheme = window.location.protocol === 'https:' ? 'wss' : 'ws';
      const ws = new WebSocket(`${scheme}://${window.location.host}${BASE}/api/rooms/${encodeURIComponent(code)}/ws`);
      socket.current = ws;
      fresh = true;
      // The session goes in the first message, so it never appears in a URL.
      ws.onopen = () => ws.send(JSON.stringify({ type: 'Hello', session, ...(token ? { token } : {}) }));
      ws.onmessage = ({ data }) => receive(ws, JSON.parse(data as string) as ServerMessage);
      ws.onclose = ({ code: why }) => lost(ws, why);
    };
    const lost = (ws: WebSocket, why: number) => {
      if (over || socket.current !== ws) return;
      socket.current = null;
      acted.current = null;
      clearTimeout(resend);
      clearTimeout(silence);
      setUpdating(false);
      if (why === GONE) {
        return setLink({ state: 'gone', reason: farewell || 'This table is no longer open.', told: farewell !== '' });
      }
      if (why === REPLACED) return setLink({ state: 'replaced' });
      unsure = why === TRY_AGAIN;
      if (why === POLICY || why === REVOKED) {
        refusals += 1;
        // A new token may do, or it turns out that nobody is signed in anymore.
        if (refusals < 3) return again(retryDelay(refusals));
        return setLink({ state: 'refused' });
      }
      again(why === RESTART ? 1000 : retryDelay(attempt));
      attempt += 1;
    };
    const receive = (ws: WebSocket, message: ServerMessage) => {
      if (over || socket.current !== ws) return;
      clearTimeout(silence);
      switch (message.type) {
        case 'RoomState':
          attempt = 0;
          refusals = 0;
          unsure = false;
          setLink({ state: 'open' });
          setRoom(message.state);
          setYou(message.you);
          setUpdating(false);
          if (message.state.phase === 'lobby') setGame(null);
          break;
        case 'GameState': {
          // A move cut off by a lost connection is sent again if it still fits.
          const cut = last.current;
          if (fresh && cut?.type === 'Action' && cut.seq === message.seq) {
            acted.current = message.seq;
            ws.send(JSON.stringify(cut));
          }
          fresh = false;
          if (cut?.type === 'Action' && cut.seq !== message.seq) last.current = null;
          setProblem(null);
          setUpdating(false);
          setGame((now) => ({
            // The same state again only brings news of the clock or of who is ready.
            view: now?.seq === message.seq && now.view.viewer === message.state.viewer ? now.view : message.state,
            seq: message.seq,
            deadline: message.deadline_ms === undefined ? null : performance.now() + message.deadline_ms,
            ready: message.ready,
          }));
          break;
        }
        case 'Kicked':
          farewell = message.reason;
          break;
        case 'Error':
          setUpdating(false);
          acted.current = null;
          last.current = null;
          // A second tap that lost the race is not worth mentioning.
          if (message.code !== 'stale') setProblem(message.message);
          break;
        case 'Paused':
          setUpdating(true);
          clearTimeout(resend);
          resend = window.setTimeout(() => {
            if (last.current && ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify(last.current));
          }, message.retry_after_ms);
          break;
        case 'Pong':
          break;
      }
    };
    const check = () => {
      const ws = socket.current;
      if (ws?.readyState !== WebSocket.OPEN) return;
      ws.send(JSON.stringify({ type: 'Ping' }));
      clearTimeout(silence);
      silence = window.setTimeout(() => {
        ws.close();
        lost(ws, 0);
      }, PONG_MS);
    };
    const heartbeat = window.setInterval(check, PING_MS);
    const wake = () => {
      if (document.visibilityState !== 'visible') return;
      if (waiting) again(0);
      else check();
    };
    setLink({ state: 'connecting' });
    void connect();
    window.addEventListener('online', wake);
    document.addEventListener('visibilitychange', wake);
    return () => {
      over = true;
      clearTimeout(waiting);
      clearTimeout(resend);
      clearTimeout(silence);
      clearInterval(heartbeat);
      window.removeEventListener('online', wake);
      document.removeEventListener('visibilitychange', wake);
      socket.current?.close();
      socket.current = null;
    };
  }, [code, session, enabled, getToken, round]);

  const deal = game?.view.round ?? 0;
  const trick = game?.view.tricks.length ?? 0;
  const act = useCallback(
    (action: PlayerAction) => {
      const lost = () => setProblem('You are not connected. Your move was not sent.');
      if (action.type === 'challenge' || action.type === 'pass') {
        const at = { round: deal, trick };
        const sent = send(
          action.type === 'pass' ? { type: 'Pass', ...at } : { type: 'Challenge', ...at, target: action.target },
        );
        return sent ? undefined : lost();
      }
      if (seq === null || acted.current === seq) return;
      if (send({ type: 'Action', seq, action })) acted.current = seq;
      else lost();
    },
    [seq, deal, trick, send],
  );

  return {
    link,
    room,
    you,
    game,
    problem,
    updating,
    send,
    act,
    dismiss: useCallback(() => setProblem(null), []),
    reconnect: useCallback(() => restart((n) => n + 1), []),
  };
}
