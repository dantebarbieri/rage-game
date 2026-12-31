import { useEffect, useState, type FormEvent } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import { FindMatch } from '@/components/online/match';
import { PlayTabs } from '@/components/online/play-tabs';
import { RulePicker } from '@/components/rule-picker';
import { Button } from '@/components/ui/button';
import { Input, NativeSelect } from '@/components/ui/field';
import { useAccount, useOnline } from '@/lib/accounts';
import { errorText, gameInfo } from '@/lib/engine';
import { rulesName } from '@/lib/rules-text';
import {
  api,
  forgetRoom,
  heldRooms,
  heldSeat,
  holdRoom,
  savedName,
  saveName,
  ServerError,
  type MyRoom,
  type RoomInfo,
  type SeatGrant,
} from '@/lib/server';

const PHASES: Record<RoomInfo['phase'], string> = {
  lobby: 'waiting to start',
  in_game: 'in progress',
  game_over: 'finished',
};

/** Tables with a place kept for this browser, or for the signed-in account. */
function YourTables() {
  const { account, ask } = useAccount();
  const id = account?.id;
  const [rooms, setRooms] = useState<RoomInfo[]>([]);
  useEffect(() => {
    let current = true;
    void (async () => {
      const mine = id
        ? await ask(async (token) => (token ? await api<MyRoom[]>('/me/rooms', token) : [])).catch(() => [])
        : [];
      for (const { room_code, session_token } of mine) {
        // A seat taken with only a name is not given up unasked. The table's page asks.
        const held = heldSeat(room_code);
        if (!held || held.account) holdRoom(room_code, session_token, id);
      }
      const found = await Promise.all(
        heldRooms().map((code) =>
          api<RoomInfo>(`/rooms/${code}`).catch((error: unknown) => {
            if (error instanceof ServerError && error.status === 404) forgetRoom(code);
            return null;
          }),
        ),
      );
      if (current) setRooms(found.filter((r) => r !== null));
    })();
    return () => {
      current = false;
    };
  }, [id, ask]);
  if (rooms.length === 0) return null;
  return (
    <section aria-labelledby="your-tables" className="space-y-3">
      <h2 id="your-tables" className="title text-2xl">
        Your tables
      </h2>
      <ul className="space-y-2">
        {rooms.map((room) => (
          <li key={room.room_code} className="flex items-center gap-3 rounded-lg border bg-card p-3">
            <div className="flex-1">
              <p className="font-display text-xl font-bold tracking-wider">{room.room_code}</p>
              <p className="text-sm text-muted-foreground">
                {rulesName(room.rules)}, {room.num_players} seats, {PHASES[room.phase]}
              </p>
            </div>
            <Button asChild size="sm" aria-label={`Return to table ${room.room_code}`}>
              <Link to={`/rooms/${room.room_code}`}>Return</Link>
            </Button>
          </li>
        ))}
      </ul>
    </section>
  );
}

export default function OnlineRoute() {
  const { unreachable, retry } = useOnline();
  const { account, ask } = useAccount();
  const navigate = useNavigate();
  const [name, setName] = useState(savedName);
  const [rules, setRules] = useState(gameInfo().defaults);
  const [seats, setSeats] = useState(4);
  const [code, setCode] = useState('');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const { min_players, max_players } = gameInfo();

  const create = async () => {
    setBusy(true);
    setProblem(null);
    try {
      saveName(name);
      const room_code = await ask(async (token, owner) => {
        const body = { player_name: name.trim(), num_players: seats, rules };
        const grant = await api<SeatGrant>('/rooms', token, body);
        holdRoom(grant.room_code, grant.session_token, owner);
        return grant.room_code;
      });
      navigate(`/rooms/${room_code}`);
    } catch (error) {
      setProblem(errorText(error));
      setBusy(false);
    }
  };
  const join = (e: FormEvent) => {
    e.preventDefault();
    saveName(name);
    // People paste the whole link as often as the code.
    const wanted = code.trim().replace(/[?#].*$/, '').replace(/\/+$/, '').split('/').at(-1)!.toUpperCase();
    if (wanted) navigate(`/rooms/${encodeURIComponent(wanted)}`);
  };

  return (
    <main className="mx-auto max-w-6xl space-y-6 gutter py-6">
      <PlayTabs />
      <h1 className="title text-4xl">Play online</h1>
      {unreachable && (
        <div role="alert" className="flex flex-wrap items-center gap-3 rounded-lg border bg-card p-3 text-sm">
          <p className="flex-1">The server cannot be reached. You can still play on this device.</p>
          <Button size="sm" variant="outline" onClick={retry}>
            Try again
          </Button>
        </div>
      )}
      <div className="grid grid-cols-1 gap-8 lg:grid-cols-[3fr_2fr]">
        <div className="space-y-6">
          {!account && (
            <label className="block text-sm font-medium">
              Your name
              <Input
                className="mt-1.5 max-w-xs"
                value={name}
                maxLength={20}
                autoComplete="nickname"
                onChange={(e) => setName(e.target.value)}
              />
            </label>
          )}
          <section aria-labelledby="new-table" className="space-y-4 rounded-xl border bg-card p-4 sm:p-5">
            <h2 id="new-table" className="title text-2xl">
              Start a table
            </h2>
            <RulePicker rules={rules} onChange={setRules} />
            <label className="block text-sm font-medium">
              Seats
              <NativeSelect
                className="mt-1.5 block max-w-24"
                value={seats}
                onChange={(e) => setSeats(Number(e.target.value))}
              >
                {Array.from({ length: max_players - min_players + 1 }, (_, i) => (
                  <option key={i}>{min_players + i}</option>
                ))}
              </NativeSelect>
            </label>
            <p className="text-sm text-muted-foreground">
              You get a link to share. Bots can fill any seat, and you can change all of this before the first deal.
            </p>
            {problem && (
              <p role="alert" className="text-sm text-destructive">
                {problem}
              </p>
            )}
            <Button size="lg" disabled={busy} onClick={() => void create()}>
              Start a table
            </Button>
          </section>
          <form onSubmit={join} className="space-y-3 rounded-xl border bg-card p-4 sm:p-5">
            <h2 className="title text-2xl">Join a table</h2>
            <div className="flex items-end gap-2">
              <label className="flex-1 text-sm font-medium">
                Table code
                <Input
                  className="mt-1.5 uppercase placeholder:normal-case"
                  value={code}
                  autoCapitalize="characters"
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(e) => setCode(e.target.value)}
                />
              </label>
              <Button size="lg" type="submit" disabled={!code.trim()}>
                Join
              </Button>
            </div>
          </form>
        </div>
        <div className="space-y-6">
          <YourTables />
          <FindMatch />
        </div>
      </div>
    </main>
  );
}
