import { useState } from 'react';
import { Armchair, Bot, Check, Crown, Share2, User, UserX } from 'lucide-react';
import { Link } from 'react-router-dom';
import { BotOptions } from '@/components/levels';
import { RulePicker } from '@/components/rule-picker';
import { Button } from '@/components/ui/button';
import { NativeSelect } from '@/components/ui/field';
import { gameInfo, ruleInfo } from '@/lib/engine';
import { skill } from '@/lib/ratings';
import { rulesName } from '@/lib/rules-text';
import type { ClientMessage, RoomState } from '@/lib/server';
import type { RuleOptions } from '@/types';

/** Good company. With Challenges that takes one who lies and one who doubts. */
const FILL = {
  fair_play: ['Steady', 'Hothead', 'Monk', 'Counter'],
  challenges: ['Steady', 'Fibber', 'Skeptic', 'Counter'],
};
const TIMERS = [null, 30, 60, 90, 120, 180];

function ShareLink({ code }: { code: string }) {
  const [copied, setCopied] = useState(false);
  const url = `${window.location.origin}/rooms/${code}`;
  const share = async () => {
    try {
      if (navigator.share && window.matchMedia('(pointer: coarse)').matches) {
        await navigator.share({ title: 'Rage', text: 'Join my table', url });
      } else {
        await navigator.clipboard.writeText(url);
        setCopied(true);
        setTimeout(() => setCopied(false), 2500);
      }
    } catch {
      // They closed the share sheet, or the browser keeps the clipboard to itself.
    }
  };
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-xl bg-table p-4 text-table-foreground">
      <div className="flex-1">
        <p className="text-sm">Table code</p>
        <p className="font-display text-4xl font-bold tracking-widest select-all">{code}</p>
      </div>
      <Button variant="secondary" size="lg" onClick={() => void share()}>
        {copied ? <Check aria-hidden /> : <Share2 aria-hidden />} {copied ? 'Link copied' : 'Invite people'}
      </Button>
    </div>
  );
}

function Seats({ room, you, host, send }: LobbyProps & { host: boolean }) {
  const bots = ruleInfo(room.rules).strategies;
  const fixed = room.queue !== undefined;
  return (
    <ol className="space-y-2">
      {room.players.map((player) => {
        const { slot, name, player_type: type } = player;
        const human = type.kind === 'Human';
        const about = type.kind === 'Bot' && bots.find((b) => b.name === type.strategy);
        const label = type.kind === 'Empty' ? 'Open seat' : name;
        return (
          <li key={slot} className="flex min-h-15 flex-wrap items-center gap-2 rounded-lg border bg-card p-2.5">
            {human ? (
              <User aria-hidden className="size-5 shrink-0 text-primary" />
            ) : type.kind === 'Bot' ? (
              <Bot aria-hidden className="size-5 shrink-0 text-muted-foreground" />
            ) : (
              <Armchair aria-hidden className="size-5 shrink-0 text-muted-foreground" />
            )}
            <div className="min-w-32 flex-1">
              <p className="font-medium wrap-anywhere">
                {label}
                {slot === you && <span className="font-normal text-muted-foreground"> (you)</span>}
              </p>
              {type.kind === 'Bot' && (
                <p className="text-sm text-muted-foreground">
                  {type.strategy} bot. {about ? skill(about) : ''}
                </p>
              )}
              {human && (slot === room.creator || !player.connected) && (
                <p className="flex items-center gap-1 text-sm text-muted-foreground">
                  {slot === room.creator && (
                    <>
                      <Crown aria-hidden className="size-3.5" /> Host
                    </>
                  )}
                  {!player.connected && <span>Not connected</span>}
                </p>
              )}
            </div>
            {!human && host && !fixed && (
              <NativeSelect
                className="max-sm:order-last max-sm:basis-full sm:w-44 sm:shrink-0"
                aria-label={`Who plays seat ${slot + 1}`}
                value={type.kind === 'Bot' ? type.strategy : ''}
                onChange={(e) =>
                  send({
                    type: 'ConfigureSlot',
                    slot,
                    player_type: e.target.value ? `Bot:${e.target.value}` : 'Empty',
                  })
                }
              >
                <option value="">Open seat</option>
                <BotOptions bots={bots} />
              </NativeSelect>
            )}
            {!human && !fixed && (type.kind === 'Empty' || host || you === null) && (
              <Button
                size="sm"
                variant="outline"
                aria-label={`Sit in seat ${slot + 1}`}
                onClick={() => send({ type: 'TakeSlot', slot })}
              >
                Sit
              </Button>
            )}
            {human && host && slot !== you && !fixed && (
              <>
                <Button
                  size="sm"
                  variant="outline"
                  aria-label={`Make ${name} the host`}
                  onClick={() => send({ type: 'PromoteHost', slot })}
                >
                  Make host
                </Button>
                <Button
                  size="icon-sm"
                  variant="ghost"
                  aria-label={`Remove ${name}`}
                  onClick={() => send({ type: 'KickPlayer', slot })}
                >
                  <UserX />
                </Button>
              </>
            )}
          </li>
        );
      })}
    </ol>
  );
}

interface LobbyProps {
  room: RoomState;
  you: number | null;
  send: (message: ClientMessage) => void;
}

/** The table before the cards are dealt. */
export function Lobby(props: LobbyProps) {
  const { room, you, send } = props;
  const host = you !== null && you === room.creator;
  const { settings, min_players, max_players } = gameInfo();
  const open = room.players.filter((p) => p.player_type.kind === 'Empty');
  const taken = room.players.length - open.length;
  const bots = taken - room.players.filter((p) => p.player_type.kind === 'Human').length;
  const timer = room.turn_timer_secs;
  /** The server refuses settings that a bot at the table cannot play. */
  const changeRules = (rules: RuleOptions) => {
    const able = ruleInfo(rules).strategies.map((s) => s.name);
    room.players.forEach(({ slot, player_type: type }) => {
      if (type.kind === 'Bot' && !able.includes(type.strategy)) {
        send({ type: 'ConfigureSlot', slot, player_type: `Bot:${FILL[rules.ruleset][0]}` });
      }
    });
    send({ type: 'SetRules', rules });
  };

  if (room.queue) {
    return (
      <div className="space-y-5">
        <h1 className="title text-4xl">Your match</h1>
        <p role="status">
          {room.queue === 'waiting' ? 'Waiting for everyone to sit down.' : 'Everyone is here. The cards are coming.'}
        </p>
        <Seats {...props} host={false} />
        <p className="text-sm text-muted-foreground">
          {rulesName(room.rules)}, {room.ledger === 'rated' ? 'rated' : 'casual'}
        </p>
      </div>
    );
  }
  return (
    <div className="space-y-6">
      <h1 className="sr-only">Table {room.room_code}</h1>
      <ShareLink code={room.room_code} />
      <div className="grid grid-cols-1 gap-8 md:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
        <section aria-labelledby="seats" className="space-y-3">
          <h2 id="seats" className="title text-2xl">
            Players, in turn order
          </h2>
          <Seats {...props} host={host} />
          {host && open.length > 0 && (
            <div className="flex flex-wrap gap-2">
              <Button
                variant="outline"
                onClick={() =>
                  open.forEach(({ slot }, i) =>
                    send({
                      type: 'ConfigureSlot',
                      slot,
                      player_type: `Bot:${FILL[room.rules.ruleset][(bots + i) % 4]}`,
                    }),
                  )
                }
              >
                <Bot aria-hidden /> Fill open seats with bots
              </Button>
              {taken >= min_players && (
                <Button variant="outline" onClick={() => send({ type: 'SetNumPlayers', num_players: taken })}>
                  <Armchair aria-hidden /> Remove open seats
                </Button>
              )}
            </div>
          )}
          {room.spectators.length > 0 && (
            <p className="text-sm text-muted-foreground">Watching: {room.spectators.map((s) => s.name).join(', ')}</p>
          )}
        </section>
        <section aria-labelledby="settings" className="space-y-4">
          <h2 id="settings" className="title text-2xl">
            Settings
          </h2>
          {host ? (
            <>
              <RulePicker rules={room.rules} onChange={changeRules} />
              <div className="grid grid-cols-2 gap-3">
                <label className="text-sm font-medium">
                  Seats
                  <NativeSelect
                    className="mt-1.5"
                    value={room.num_players}
                    onChange={(e) => send({ type: 'SetNumPlayers', num_players: Number(e.target.value) })}
                  >
                    {Array.from({ length: max_players - min_players + 1 }, (_, i) => (
                      <option key={i}>{min_players + i}</option>
                    ))}
                  </NativeSelect>
                </label>
                <label className="text-sm font-medium">
                  Turn timer
                  <NativeSelect
                    className="mt-1.5"
                    value={timer ?? ''}
                    onChange={(e) => send({ type: 'SetTurnTimer', secs: Number(e.target.value) || null })}
                  >
                    {TIMERS.map((secs) => (
                      <option key={secs} value={secs ?? ''}>
                        {secs ? `${secs} seconds` : 'Off'}
                      </option>
                    ))}
                  </NativeSelect>
                </label>
              </div>
            </>
          ) : (
            <ul className="space-y-1 text-sm">
              {settings.map(({ id, name, choices }) => {
                const chosen = choices.find((c) => c.id === room.rules[id])!;
                return (
                  <li key={id}>
                    <b>
                      {name}: {chosen.name}.
                    </b>{' '}
                    {chosen.summary}
                  </li>
                );
              })}
              <li>{timer ? `${timer} seconds for each bid or card.` : 'No turn timer.'}</li>
            </ul>
          )}
        </section>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {host && (
          <Button size="lg" disabled={open.length > 0} onClick={() => send({ type: 'StartGame' })}>
            Deal the cards
          </Button>
        )}
        {you !== null && (
          <Button size="lg" variant="outline" onClick={() => send({ type: 'BecomeSpectator' })}>
            Just watch
          </Button>
        )}
        <Button size="lg" variant="ghost" asChild>
          <Link to="/online">Leave the table</Link>
        </Button>
        <p className="basis-full text-sm text-muted-foreground" role="status">
          {host
            ? open.length > 0 && 'Every seat needs a person or a bot before you can deal.'
            : `Waiting for ${room.players[room.creator]?.name ?? 'the host'} to deal.`}
        </p>
      </div>
    </div>
  );
}
