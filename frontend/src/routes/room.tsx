import { NextBand } from '@/components/bars';
import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { Link, useNavigate, useParams } from 'react-router-dom';
import { Board } from '@/components/game/board';
import type { SeatBot } from '@/components/game/bot-badge';
import { GameOptions } from '@/components/game/game-options';
import { AccountBar } from '@/components/online/account-bar';
import { Clock } from '@/components/online/clock';
import { Lobby } from '@/components/online/lobby';
import { roomPath, useMatch } from '@/components/online/match';
import { ShareReplay } from '@/components/online/share-replay';
import { SiteFooter, SiteHeader } from '@/components/site-header';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/field';
import { useAccount, useOnline, useWaited } from '@/lib/accounts';
import { errorText } from '@/lib/engine';
import {
  api,
  forgetRoom,
  heldSeat,
  holdRoom,
  savedName,
  saveName,
  type HeldSeat,
  type MyRoom,
  type LobbyPlayer,
  type RoomInfo,
  type RoomState,
  type SeatGrant,
} from '@/lib/server';
import { rulesName } from '@/lib/rules-text';
import { useSettings, type Settings } from '@/lib/settings';
import { isPlaying, listNames as names } from '@/lib/table';
import { useHeldTrick } from '@/lib/use-held-trick';
import { useRoom, type OnlineGame } from '@/lib/use-room';

function Page({ children, account }: { children: ReactNode; account?: boolean }) {
  return (
    <>
      <SiteHeader />
      {account && <AccountBar />}
      <main className="mx-auto max-w-5xl gutter py-6">{children}</main>
      <SiteFooter />
    </>
  );
}

/** `account` also shows who is signed in, for pages where that matters. */
function Message({ title, children, account }: { title: string; children: ReactNode; account?: boolean }) {
  return (
    <Page account={account}>
      <div className="max-w-lg space-y-4">
        <h1 className="title text-3xl">{title}</h1>
        {children}
      </div>
    </Page>
  );
}

/** The seat that whoever is signed in has at this table, wherever they took it. */
async function seatOf(ask: ReturnType<typeof useAccount>['ask'], code: string): Promise<string | undefined> {
  const mine = await ask(async (token) => (token ? await api<MyRoom[]>('/me/rooms', token) : []));
  return mine.find((r) => r.room_code === code)?.session_token;
}

/** Ask for a seat, or take the one this account already has. */
function Join({ code, onSeat }: { code: string; onSeat: () => void }) {
  const { meta, unreachable } = useOnline();
  const { account, status, client, ask } = useAccount();
  const { state: match } = useMatch();
  const [info, setInfo] = useState<RoomInfo | null>(null);
  const [name, setName] = useState(savedName);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** The account that is known to have no seat here, or could not be asked about. */
  const [checked, setChecked] = useState<string | null>(null);
  const [tries, setTries] = useState(0);
  const waited = useWaited();
  const accountId = account?.id;
  const matched = roomPath(match.url)?.toUpperCase() === `/ROOMS/${code}`;
  const accountsOn = meta === null ? !unreachable : !!meta.accounts;
  const pending = account
    ? checked !== account.id
    : accountsOn && !waited && (status === 'idle' || status === 'connecting');

  const enter = useCallback(
    async (how: 'join' | 'spectate', player_name: string) => {
      setBusy(true);
      setProblem(null);
      try {
        await ask(async (token, owner) => {
          const grant = await api<SeatGrant>(`/rooms/${encodeURIComponent(code)}/${how}`, token, { player_name });
          holdRoom(code, grant.session_token, owner);
        });
        onSeat();
      } catch (error) {
        setProblem(errorText(error));
        setBusy(false);
      }
    },
    [code, ask, onSeat],
  );

  useEffect(() => {
    let current = true;
    api<RoomInfo>(`/rooms/${encodeURIComponent(code)}`).then(
      (next) => current && setInfo(next),
      (error) => current && setProblem(errorText(error)),
    );
    return () => {
      current = false;
    };
  }, [code]);

  useEffect(() => {
    if (!accountId) return;
    let current = true;
    let timer = 0;
    seatOf(ask, code).then(
      (seat) => {
        if (!current) return;
        setProblem(null);
        if (seat) {
          holdRoom(code, seat, accountId);
          onSeat();
        } else {
          if (matched) void enter('join', '');
          setChecked(accountId);
        }
      },
      (error) => {
        if (!current) return;
        setProblem(errorText(error));
        setChecked(accountId);
        timer = window.setTimeout(() => setTries((n) => n + 1), 5000);
      },
    );
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [accountId, matched, code, ask, enter, onSeat, tries]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    saveName(name);
    void enter('join', name.trim());
  };

  if (!info || pending) {
    return (
      <Message title={problem ? 'This table will not open' : `Table ${code}`}>
        {problem ? (
          <>
            <p role="alert">{problem}</p>
            <Button asChild>
              <Link to="/online">Find another table</Link>
            </Button>
          </>
        ) : (
          <p>Loading…</p>
        )}
      </Message>
    );
  }
  return (
    <Message title={`Join table ${code}`} account>
      <p>
        {rulesName(info.rules)}, {info.players_joined} of {info.num_players} seats taken.{' '}
        {!info.joinable &&
          (info.phase === 'lobby' ? 'You can still watch.' : 'The game has already started, but you can watch.')}
      </p>
      {client && status === 'ready' && !account && (
        <p>
          Do you have a seat here already?{' '}
          <a href={client.loginUrl()} className="inline-flex items-center underline underline-offset-4 touch:min-h-11">
            Sign in to get back to it
          </a>
        </p>
      )}
      <form onSubmit={submit} className="space-y-4">
        {account ? (
          <p>Playing as {account.name}.</p>
        ) : (
          <label className="block text-sm font-medium">
            Your name
            <Input
              className="mt-1.5"
              value={name}
              maxLength={20}
              autoComplete="nickname"
              onChange={(e) => setName(e.target.value)}
            />
          </label>
        )}
        {problem && (
          <p role="alert" className="text-sm text-destructive">
            {problem}
          </p>
        )}
        <div className="flex flex-wrap gap-2">
          {info.joinable && (
            <Button size="lg" type="submit" disabled={busy}>
              Take a seat
            </Button>
          )}
          <Button
            size="lg"
            type="button"
            variant="outline"
            disabled={busy}
            onClick={() => {
              saveName(name);
              void enter('spectate', name.trim());
            }}
          >
            Just watch
          </Button>
        </div>
      </form>
    </Message>
  );
}

/** Reading the scores between rounds, until everyone is done. */
function Between({
  room,
  you,
  game,
  onReady,
}: {
  room: RoomState;
  you: number | null;
  game: OnlineGame;
  onReady: () => void;
}) {
  const waiting = room.players.filter(
    (p) => p.player_type.kind === 'Human' && p.connected && !p.away && !p.forfeited && !game.ready.includes(p.slot),
  );
  const ready = you === null || game.ready.includes(you) || room.players[you].forfeited;
  return (
    <NextBand>
      {!ready && (
        <Button size="lg" className="min-h-12 text-base font-bold max-sm:grow" onClick={onReady}>
          Ready for round {game.view.round + 2}
        </Button>
      )}
      <p className="flex-1 px-1 text-sm max-sm:basis-2/3" role="status">
        {ready && waiting.length > 0
          ? `Waiting for ${names(waiting.map((p) => p.name))}.`
          : ready
            ? 'Dealing…'
            : 'The next round starts when everyone is ready.'}
      </p>
      <Clock deadline={game.deadline} mine={false} />
    </NextBand>
  );
}

function Notices({ notes }: { notes: (string | false | null)[] }) {
  const shown = notes.filter((n) => typeof n === 'string');
  if (shown.length === 0) return null;
  return (
    <div role="status" className="rounded-lg bg-[#ffe9ad] px-3 py-1.5 text-sm text-[#4a2d00]">
      {shown.map((note) => (
        <p key={note}>{note}</p>
      ))}
    </div>
  );
}

/** The token for a seat that belongs to no account. */
const nobody = async () => null;

/** Set while someone is on their way back through a party link, until a table lets them in. */
let returning = false;

function Seated({ code, held, onLost }: { code: string; held: HeldSeat; onLost: () => void }) {
  const { session, account: owner } = held;
  const { meta, unreachable, retry } = useOnline();
  const { account, client, needToken } = useAccount();
  const [settings, update] = useSettings();
  const known = meta !== null && (!owner || !meta.accounts || client !== null);
  const { link, room, you, game, problem, updating, send, act, reconnect } = useRoom(
    code,
    session,
    owner ? needToken : nobody,
    known,
  );
  useEffect(() => {
    if (!unreachable) return;
    const timer = setTimeout(retry, 5000);
    return () => clearTimeout(timer);
  }, [unreachable, retry]);
  const navigate = useNavigate();
  const [partyLink, setPartyLink] = useState(held.partyLink);
  const [returned, setReturned] = useState(returning);
  const party = room?.party;
  const myName = you === null ? undefined : room?.players[you]?.name;
  useEffect(() => {
    if (!party) return;
    const path = `/party/${party}${myName ? `#name=${encodeURIComponent(myName)}` : ''}`;
    setPartyLink(path);
    holdRoom(code, session, owner, path);
  }, [party, myName, code, session, owner]);
  useEffect(() => {
    if (link.state === 'gone') forgetRoom(code);
    if (link.state !== 'open') return;
    returning = false;
    setReturned(false);
  }, [link.state, code]);
  // Their seat was freed while they were away. Once only, or two broken answers would go around forever.
  const goBack = link.state === 'gone' && !link.told && !returned ? partyLink : undefined;
  useEffect(() => {
    if (!goBack) return;
    const go = () => {
      if (document.visibilityState !== 'visible') return;
      returning = true;
      navigate(goBack, { replace: true });
    };
    go();
    document.addEventListener('visibilitychange', go);
    return () => document.removeEventListener('visibilitychange', go);
  }, [goBack, navigate]);

  // Back at once when the owner of the seat signs in, in this tab or another.
  const shut = useRef(false);
  shut.current = link.state === 'refused' || link.state === 'signed_out';
  const mine = !!account && account.id === owner;
  useEffect(() => {
    if (mine && shut.current) reconnect();
  }, [mine, reconnect]);

  if (link.state === 'gone' && !goBack) {
    return (
      <Message title="You are not at this table">
        <p role="alert">{link.reason}</p>
        <div className="flex gap-2">
          <Button asChild>
            <Link to="/online">Other tables</Link>
          </Button>
          <Button variant="outline" onClick={() => (partyLink ? navigate(partyLink, { replace: true }) : onLost())}>
            Try to join again
          </Button>
        </div>
      </Message>
    );
  }
  if (link.state === 'signed_out') {
    return (
      <Message title="Sign in to get back to your seat">
        <p role="alert">It belongs to your account and is kept for you.</p>
        <div className="flex flex-wrap gap-2">
          {client && (
            <Button asChild>
              <a href={client.loginUrl()}>Sign in</a>
            </Button>
          )}
          <Button variant="outline" onClick={onLost}>
            Join without it
          </Button>
        </div>
      </Message>
    );
  }
  if (link.state === 'refused') {
    return (
      <Message title="This seat is not yours to open" account>
        <p role="alert">
          {mine ? 'Your account was not accepted.' : 'This seat belongs to another account. Sign in with that one to get back to it.'}
        </p>
        <div className="flex flex-wrap gap-2">
          <Button onClick={reconnect}>Try again</Button>
          <Button variant="outline" onClick={onLost}>
            Join without it
          </Button>
        </div>
      </Message>
    );
  }
  if (link.state === 'replaced') {
    return (
      <Message title="This table is open somewhere else">
        <p role="alert">You opened it in another tab or on another device. Only one can play at a time.</p>
        <Button onClick={reconnect}>Play here instead</Button>
      </Message>
    );
  }
  const unsure = link.state === 'reconnecting' && link.account;
  if (!room) {
    return (
      <Message title={`Table ${code}`}>
        <p role="status">
          {unsure
            ? 'Your account cannot be checked right now, and your seat belongs to it. Trying again…'
            : unreachable || link.state === 'reconnecting'
              ? 'The server cannot be reached. Trying again…'
              : 'Taking you to the table…'}
        </p>
      </Message>
    );
  }
  const offline =
    link.state !== 'open' &&
    (unsure ? 'Your account cannot be checked right now. Trying again…' : 'You are offline. Reconnecting…');
  const lobbyNotice = (
    <Notices
      notes={[offline, updating && 'The server is updating. One moment…', problem]}
    />
  );
  if (room.phase === 'lobby' || !game) {
    return (
      <Page>
        <div className="space-y-4">
          {lobbyNotice}
          <Lobby room={room} you={you} send={send} />
        </div>
      </Page>
    );
  }

  return (
    <OnlineTable
      key={you ?? 'watching'}
      {...{ code, room, you, game, problem, updating, offline, send, act, settings, update }}
    />
  );
}

/** The bot that plays for a seat now, if any. */
function botIn({ player_type: type, away, forfeited, stand_in }: LobbyPlayer): SeatBot | null {
  if (type.kind === 'Bot') return { strategy: type.strategy, standsIn: forfeited ? 'left' : undefined };
  return away ? { strategy: stand_in ?? null, standsIn: 'away' } : null;
}

/** A game that has been dealt. */
function OnlineTable({
  code,
  room,
  you,
  game,
  problem,
  updating,
  offline,
  send,
  act,
  settings,
  update,
}: {
  code: string;
  room: RoomState;
  you: number | null;
  game: OnlineGame;
  problem: string | null;
  updating: boolean;
  /** What to say while there is no connection. */
  offline: string | false;
  settings: Settings;
  update: (change: Partial<Settings>) => void;
} & Pick<ReturnType<typeof useRoom>, 'send' | 'act'>) {
  const { view } = game;
  const held = useHeldTrick(view, settings);
  const playing = isPlaying(view);
  const seat = you === null ? null : room.players[you];
  const current = view.current_player === null ? null : room.players[view.current_player];
  const gone =
    playing && current && view.current_player !== you && current.player_type.kind === 'Human' && !current.connected;
  const host = you !== null && you === room.creator;
  const mine = you !== null && view.waiting_for.includes(you);
  const challenges = useMemo(
    () =>
      you === null || seat?.forfeited ? [] : view.can_challenge.map((target) => ({ player: you, target })),
    [view, you, seat?.forfeited],
  );
  return (
    <main className="flex min-h-[calc(100dvh-var(--bars))] flex-col bg-table pt-(--inset-top) pb-[max(0px,var(--inset-bottom)-var(--bars))]">
      <h1 className="sr-only">Rage, table {code}</h1>
      <Board
        view={view}
        held={held}
        settings={settings}
        act={act}
        challenges={challenges}
        onPass={() => you !== null && act({ type: 'pass', player: you })}
        problem={problem}
        timed={game.deadline !== null}
        watching={seat?.forfeited}
        bots={room.players.map(botIn)}
        seatNotes={room.players.map((p) =>
          p.forfeited ? 'Left' : p.away ? 'Away' : p.player_type.kind === 'Human' && !p.connected ? 'Offline' : null,
        )}
        clock={playing && <Clock deadline={game.deadline} mine={mine} />}
        notice={
          <Notices
            notes={[
              offline,
              updating && 'The server is updating. Your move goes through in a moment.',
              you === null && 'You are watching. Everyone’s hand stays hidden.',
              !!seat?.forfeited && 'You were away too long, so a bot plays your seat for the rest of this game.',
              gone &&
                !current.forfeited &&
                (current.away
                  ? `A bot is playing for ${current.name} until they return.`
                  : `${current.name} lost their connection. A bot steps in if they do not return.`),
            ]}
          />
        }
        between={<Between room={room} you={you} game={game} onReady={() => send({ type: 'Ready', round: view.round })} />}
        ending={
          <div className="flex flex-wrap items-center gap-2 pb-2">
            {host && (
              <Button size="lg" className="font-bold" onClick={() => send({ type: 'ReturnToLobby' })}>
                Play again
              </Button>
            )}
            {room.last_replay_ref && (
              <Button size="lg" variant="secondary" asChild>
                <Link to={`/replay/${room.last_replay_ref}`}>Watch the replay</Link>
              </Button>
            )}
            {room.last_replay_ref && (
              <Button size="lg" variant="secondary" asChild>
                <Link to={`/replay/${room.last_replay_ref}?review=${you ?? ''}`}>Review decisions</Link>
              </Button>
            )}
            {room.last_replay_ref && you !== null && (
              <ShareReplay id={room.last_replay_ref} size="lg" variant="secondary" />
            )}
            <Button size="lg" variant="secondary" asChild>
              <Link to="/online">Leave the table</Link>
            </Button>
            {!host && !room.queue && (
              <p className="basis-full text-sm">
                {room.players[room.creator]?.name} can deal another game. Stay here to join it.
              </p>
            )}
          </div>
        }
        options={
          <div className="space-y-5">
            <GameOptions settings={settings} update={update} online />
            <div className="space-y-3 border-t pt-4">
              <p className="text-sm text-muted-foreground">
                Table {code}, {rulesName(room.rules)}
                {room.ledger === 'rated' ? ', rated' : ''}.{' '}
                {you === null
                  ? ''
                  : room.ledger === 'rated'
                    ? 'If you leave, a bot takes your seat for good.'
                    : 'If you leave, a bot plays for you until you return.'}
              </p>
              <Button asChild variant="outline">
                <Link to="/online">Leave the game</Link>
              </Button>
            </div>
          </div>
        }
      />
    </main>
  );
}

export default function RoomRoute() {
  const code = (useParams().code ?? '').toUpperCase();
  return <Table key={code} code={code} />;
}

/** The seat of whoever is signed in, if this browser holds a different one at this table. */
function useOtherSeat(code: string, held: HeldSeat | null): string | null {
  const { account, ask } = useAccount();
  const id = account?.id;
  const [found, setFound] = useState<{ id: string; session: string } | null>(null);
  const foreign = held !== null && id !== undefined && held.account !== id;
  useEffect(() => {
    if (!foreign) return;
    let current = true;
    // Without an answer they go on with the seat they hold.
    seatOf(ask, code).then((session) => current && session && setFound({ id, session }), () => {});
    return () => {
      current = false;
    };
  }, [code, foreign, id, ask]);
  return foreign && found?.id === id ? found.session : null;
}

function Table({ code }: { code: string }) {
  const { account } = useAccount();
  const id = account?.id ?? null;
  const [held, setHeld] = useState(() => heldSeat(code));
  const [kept, setKept] = useState(false);
  const other = useOtherSeat(code, held);
  const look = useCallback(() => setHeld(heldSeat(code)), [code]);
  const change = useCallback(() => {
    if (!other) return;
    holdRoom(code, other, id);
    look();
  }, [other, code, id, look]);
  // The seat of another account is no use to them, and that account can always get it back.
  const useless = other !== null && !!held?.account;
  useEffect(() => {
    if (useless) change();
  }, [useless, change]);

  if (!held) return <Join code={code} onSeat={look} />;
  if (other && !held.account && !kept) {
    return (
      <Message title="Which seat do you want?">
        <p>
          Your account has a seat at this table. This browser has another one, taken without an account. If you change
          seats, the other one is given up here.
        </p>
        <div className="flex flex-wrap gap-2">
          <Button onClick={change}>Play as {account?.name}</Button>
          <Button variant="outline" onClick={() => setKept(true)}>
            Keep the other seat
          </Button>
        </div>
      </Message>
    );
  }
  return <Seated key={held.session} code={code} held={held} onLost={() => setHeld(null)} />;
}
