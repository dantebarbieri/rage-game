# Online protocol

What travels between the page and `rage-server`. The server decides everything: it checks
every move with the engine and sends each person only what they may see. The page never works
out rules or hides anything itself.

All paths are on the page's own origin. Bodies and messages are JSON. Durations ending in
`_ms` are milliseconds from the moment the message is sent, never clock times.

## Settings

`rules` is always the engine's `RuleOptions` as an object. A missing field has its default,
and an unknown field or value is refused.

```json
{"ruleset": "fair_play", "scoring": "miss_costs_five", "action_cards": "when_cannot_follow", "change_rage": "flip", "action_tricks": "first_card"}
```

Tables that people open may use any combination. Matchmaking and rated games always use the
defaults. For names, descriptions and the bots that can play some settings, ask the engine in
the browser (`game_info` and `rule_info`).

## Endpoints

On its host the page adds `/rage` to these paths, and the proxy removes it again.

Everything marked *sign-in* accepts `Authorization: Bearer <game token>` from accounts. It is
optional except where stated: without the header, people play by the name they give. Anything
in it but a good token gets 401, so nobody loses their account without noticing.

| Endpoint | Does |
|---|---|
| `GET /api/meta` | What this server runs |
| `POST /api/rooms` | Open a table. Sign-in |
| `GET /api/rooms/{code}` | Describe a table |
| `POST /api/rooms/{code}/join` | Take a seat. Sign-in |
| `POST /api/rooms/{code}/spectate` | Watch, at any time. Sign-in |
| `GET /api/rooms/{code}/ws` | The WebSocket |
| `POST /api/party/{party_id}` | Open or join a party's table. Sign-in |
| `GET /api/party/{party_id}` | Describe a party's table |
| `GET /api/me/rooms` | Tables where this account has a seat. Sign-in required |
| `GET /api/replays/{ref}` | A finished game. Sign-in |
| `GET`, `POST`, `DELETE /api/replays/{ref}/share` | Read, make or stop one's own link to a game. Sign-in required |
| `GET /api/shares` | One's own links. Sign-in required |
| `GET /api/shared/{token}` | The public copy of a shared game |
| `POST /api/history/local` | Hand in a game played on the device. Sign-in required |

Errors are a status and a sentence to show, as plain text. `/api/history/local` is the
exception, see below.

| Status | Why |
|---|---|
| 400 | The request cannot be met: the table is full, the game has started, the settings are wrong |
| 401 | The accounts token is not valid |
| 404 | No such table, party or replay |
| 422 | The body is not what the endpoint takes |
| 429 | Too many tries from this address |
| 503 | The text is `updating`: a new version is about to start. Try again shortly |
| 503 | The text is `accounts_unreachable`: tokens cannot be checked right now. That says nothing about the person, so try again shortly |

### `GET /api/meta`

```json
{
  "engine_rev": 1,
  "accounts": {
    "public_url": "https://games.danteb.com",
    "rated_pool": "rage:ffa",
    "casual_pool": "rage:casual",
    "variant": "standard",
    "rules_version": "1"
  }
}
```

`accounts` is missing when the server has no accounts service. Then hide everything about
signing in and matchmaking. `public_url` is who issues the tokens. The page does not need it, as
accounts are at `/accounts` on its own host.

### Taking a seat

`POST /api/rooms`:

```json
{"player_name": "Ann", "num_players": 4, "rules": {"ruleset": "challenges"}}
```

`num_players` is 2 to 8. `rules` may be left out. `POST /api/rooms/{code}/join` and
`/spectate` take `{"player_name": "Bo"}`. Names are cut to 20 characters, an empty one becomes
"Player 2", and a signed-in player always gets the name of their account.

All three answer with:

```json
{"room_code": "K7QX2M", "session_token": "0b3c...", "player_index": 0}
```

`player_index` is missing for someone who watches. Keep `session_token` in the browser. It is
the seat, so never put it in an address. A signed-in player who joins a table where they
already have a seat gets that seat back, even during the game.

Room codes work in upper or lower case. `GET /api/rooms/{code}`:

```json
{"room_code": "K7QX2M", "num_players": 4, "rules": {"ruleset": "challenges", "scoring": "miss_costs_five", "action_cards": "when_cannot_follow", "change_rage": "flip", "action_tricks": "first_card"}, "players_joined": 2, "joinable": true, "phase": "lobby"}
```

`phase` is `lobby`, `in_game` or `game_over`.

### Party links

A party link is `/party/{party_id}` on the page, with an ID made by accounts. The first person
opens a table for eight with the default settings and hosts it. Everyone else joins it. The
host removes empty seats before starting.

`POST /api/party/{party_id}` takes the name and, if this browser has one for this party, the
session it already holds:

```json
{"player_name": "Mom", "session_token": "0b3c..."}
```

It answers like a join, with `"created": true` for whoever opened the table. A session that
is still good gets its own place back, so a refresh never takes a second seat. If the table
is full or has started, the answer is the normal error. Then `GET /api/party/{party_id}` gives
the same description as for a room code, and its `room_code` lets the person watch.

A link works as long as its table does, also after a restart of the server. After that the
same link opens a new table.

### `GET /api/me/rooms`

```json
[{"room_code": "K7QX2M", "phase": "in_game", "rules": {"ruleset": "fair_play", "scoring": "miss_costs_five", "action_cards": "when_cannot_follow", "change_rage": "flip", "action_tricks": "first_card"}, "player_index": 2, "session_token": "0b3c..."}]
```

### `GET /api/replays/{ref}`

`ref` is `last_replay_ref` of the room. Only a game that has ended has a replay. If anyone in
it was signed in, only the accounts of its players may see it, and anyone else gets 404. While
tokens cannot be checked, everything that would be 404 is 503 for someone who sends one.

```json
{
  "replay_format": 1,
  "game": "rage",
  "rules_rev": 1,
  "engine_build": "rage-server/0.1.0",
  "rules": {"ruleset": "challenges", "scoring": "miss_costs_five", "action_cards": "when_cannot_follow", "change_rage": "flip", "action_tricks": "first_card"},
  "turn_timer_secs": 60,
  "rated": false,
  "finished": true,
  "seats": [{"seat": 0, "display_name": "Ann", "place": 1, "total": 71}, {"seat": 1, "display_name": "Mia", "bot_strategy": "Counter", "place": 2, "total": 48}],
  "save": {"format": "rage-save"},
  "history": {"engine_rev": 1}
}
```

`save` is a complete save file for the engine's `Replay`. `history` is the engine's
`GameHistory`. A seat may also have `account_id` and `"forfeited": true`. An abandoned game
has `"finished": false` and `"place": null`.

### Decision reviews

Review runs on the device for any finished replay with a current engine revision. When a
signed-in player reviews their own seat in private history, the page may send a best-effort
`PUT /v1/me/reviews/rage/{ref}` to accounts with `seat`, analyzer `version`, `decisions`,
`rating`, `lower` and `upper`. This requires a history UUID and an estimate. Shared links and
device-only saves make no such request. No cards, actions or names are sent by review.

### Shared replays

Someone who played a finished game with an account can share it, also one handed in from a device. `share` answers
`{"url": "/shared/<token>"}`, or `{"url": null}` while it is not shared. For everyone else it
is a 404. `GET /api/shares` answers
`{"shares": {"<ref>": "/shared/<token>"}}`.

`GET /api/shared/{token}` needs no sign-in. It answers like the replay above, with two
differences: `shared_by` is the seat of whoever made the link, and there is no `account_id`. Their
name is kept, and so are names of bots that come with the game. Other bots are "Computer 2" and so
on, and other people are "Player 2" and so on, in `seats`, `save` and
`history` alike. It is 404 once the link has stopped, and 422 if this server cannot read the game.

### `POST /api/history/local`

A signed-in player's finished game against bots on their own device:

```json
{
  "schema": 1,
  "client_game_id": "5e0c3c9e-3d9a-4f0e-9d1c-2f7b8f0f7a11",
  "rules_rev": 1,
  "engine_build": "web-1a2b3c4",
  "started_at": "2026-12-30T18:00:00Z",
  "ended_at": "2026-12-30T18:21:00Z",
  "human_seat": 0,
  "record": {
    "rules": {"ruleset": "fair_play"},
    "seed": 12345,
    "seats": [{"name": "Ann"}, {"name": "Mia", "strategy": "Counter"}],
    "actions": [{"type": "bid", "player": 1, "tricks": 3}]
  }
}
```

`actions` has every action of the save file. Exactly one seat has no `strategy`. The server
plays the game again and refuses it if anything does not fit. Send it again with the same
`client_game_id` until it is accepted:

```json
{"status": "stored", "local_ref": "9b0e...", "replay_url": "/replay/9b0e..."}
```

`status` is `stored`, `duplicate` (already there, also fine) or, for guests, `ignored` with
nothing else. Errors are `{"error": "..."}`:

| Status | `error` | Send again? |
|---|---|---|
| 401 | `unauthorized` | After signing in |
| 404 | `accounts_disabled` | No |
| 409 | `conflict` (same ID, another game) | No |
| 422 | `invalid_record`, `unsupported_rules` | No |
| 429 | `rate_limited` | Later |
| 503 | `updating`, `accounts_unreachable` | Shortly |

## The WebSocket

Connect to `/api/rooms/{code}/ws` and send `Hello` within five seconds:

```json
{"type": "Hello", "session": "0b3c...", "token": "<accounts token>"}
```

`token` is needed only for a seat that belongs to an account, and may be left out or null
otherwise. The server answers with `RoomState`, and `GameState` if there is a game. From then
on it sends a whole new `RoomState` or `GameState` whenever one changes. Several changes may
arrive as one message, so compare states rather than count them.

To stay connected through the usual proxies, nothing is needed: the server sends WebSocket
pings. A page may send `{"type": "Ping"}` to test the line and gets `{"type": "Pong"}`.

### Close codes

| Code | Meaning | Reconnect? |
|---|---|---|
| 1008 | Bad first message, wrong or missing accounts token, or too many messages | Once or twice with a new token |
| 1012 | The server is restarting. The game goes on where it was | Yes, at once and then every few seconds |
| 1013 | The accounts token cannot be checked right now | Yes, with growing pauses |
| 4401 | The accounts session was revoked | After signing in |
| 4404 | This seat or table is gone. A `Kicked` with the reason may come first | No |
| 4409 | The same seat was opened in another tab or device | Only if the person asks |

Reconnect after any other close too, with growing pauses.

## From the server

### `RoomState`

```json
{
  "type": "RoomState",
  "you": 0,
  "state": {
    "room_code": "K7QX2M",
    "phase": "lobby",
    "players": [
      {"slot": 0, "name": "Ann", "player_type": {"kind": "Human"}, "connected": true, "away": false, "forfeited": false},
      {"slot": 1, "name": "Mia", "player_type": {"kind": "Bot", "strategy": "Counter"}, "connected": false, "away": false, "forfeited": false},
      {"slot": 2, "name": "", "player_type": {"kind": "Empty"}, "connected": false, "away": false, "forfeited": false}
    ],
    "spectators": [{"name": "Cy", "connected": true}],
    "num_players": 3,
    "rules": {"ruleset": "challenges", "scoring": "miss_costs_five", "action_cards": "when_cannot_follow", "change_rage": "flip", "action_tricks": "first_card"},
    "creator": 0,
    "turn_timer_secs": 60,
    "last_replay_ref": "9b0e...",
    "ledger": "casual",
    "queue": "waiting",
    "party": "5e0c..."
  }
}
```

- `you` is the receiver's seat, or null for someone watching. It can change in the lobby.
- Every bot has a name of its own at the table; `strategy` says which bot it is. In the lobby a
  bot changes its name if a person with the same one sits down.
- `creator` is the seat of the host. If the host is gone for ten seconds, someone else hosts.
- `turn_timer_secs` is null when the turn timer is off.
- `away`: a bot plays for this person until they are back. `stand_in` then says which one, such
  as `"Steady"`, and is missing otherwise.
- `forfeited`: they left a rated game, and a bot keeps the seat to the end. `player_type` says
  which one.
- `last_replay_ref` appears when a game has ended, but only for those who may see its replay.
- `ledger` is `rated` or `casual` when the game is reported to accounts.
- `queue` appears for a matched table: `waiting`, `starting` or `playing`.
- `party` is the party link that opened the table.

### `GameState`

```json
{
  "type": "GameState",
  "seq": 284,
  "deadline_ms": 6350,
  "hold_ms": 1900,
  "ready": [],
  "state": {
    "rules": {"ruleset": "challenges", "scoring": "miss_costs_five", "action_cards": "when_cannot_follow", "change_rage": "flip", "action_tricks": "first_card"},
    "viewer": 0,
    "player_names": ["Ann", "Bo", "Mia"],
    "phase": "challenge_window",
    "current_player": null,
    "waiting_for": [0, 1, 2],
    "round": 7, "num_rounds": 10, "hand_size": 3, "dealer": 0,
    "hand": ["4Y"],
    "hand_sizes": [1, 1, 1],
    "bids": [1, 1, 1],
    "tricks_won": [0, 1, 0],
    "bonus_won": [0, 0, 0],
    "mad_won": [0, 0, 0],
    "challenge_points": [0, 0, 0],
    "challenge_values": {"shown": 5, "gave_in": 10, "right": 5, "wrong": 5},
    "trump": "yellow", "led": "green", "leader": 1,
    "trick": [
      {"player": 1, "card": "0G", "named": null, "turned_up": [], "trump_after": "yellow", "suspicious": false, "legal": true, "challenged_by": null, "answer": null, "returned": null},
      {"player": 2, "card": "Wild", "named": {"color": "yellow", "number": 16}, "turned_up": [], "trump_after": "yellow", "suspicious": true, "legal": null, "challenged_by": null, "answer": null, "returned": null},
      {"player": 0, "card": "4P", "named": null, "turned_up": [], "trump_after": "yellow", "suspicious": true, "legal": true, "challenged_by": null, "answer": null, "returned": null}
    ],
    "winning": 2,
    "tricks": [
      {"leader": 1, "led": "blue", "trump": "yellow", "winner": 1, "plays": []}
    ],
    "choices": [],
    "wild_numbers": [{"color": "red", "low": -1, "high": 16}],
    "can_challenge": [2],
    "turned_up": ["3Y"], "stock_known": [], "stock_count": 102,
    "known_cards": [[], [], []],
    "challenge": null,
    "seen_hands": [null, null, null],
    "totals": [5, 54, -10],
    "results": [],
    "winners": []
  }
}
```

`state` is exactly the engine's `GameView`, the same as `LocalGame` gives in the browser (the
example leaves out some list items). `round` counts from 0. A finished trick's `winner` is null
if its cards were discarded, and `winning` is null while nobody would win the trick as it lies.

- `seq` is the number of actions so far. Send it back with an `Action`.
- `deadline_ms` is the time left for whatever the game waits for. It is missing when nothing is
  being timed: while a bot thinks, with the turn timer off, and after the game.
- `hold_ms` appears when a trick has just ended. See [Pace](#pace).
- `ready` lists the seats that are done with the scores, during `round_over`.

**What it never says.** Until a play is judged, `legal` is null for everyone except the
player who made it, even if a later card proves the lie. Nobody gets the order of the stock or
the seed. After the game all of it is in the replay.

**Shown hands.** `seen_hands` holds the hands that others showed the receiver when challenged.
Only the challenger ever gets one, and gets it again after reconnecting. If a player gives in
instead, nobody is told whether the play really was illegal, and `legal` stays null for
everyone else. The replay tells after the game. A shown hand stays in `seen_hands` until the
round ends, less the cards played since.

**Challenge points.** `challenge_points` is what each player has gained or lost by challenges
this round, with its sign. The same number is in each round's `results`. It counts in `totals`
at once. Show these numbers rather than working them out.

`challenge_values` is what a challenge moves, for texts and buttons. A player caught after
showing their hand loses `shown`, and one who gives in loses `gave_in`. The challenger gains
`right` either way, or loses `wrong` if the play was legal. They are part of the rules, not a
setting, but may change, so do not write the numbers into the page.

### Other messages

```json
{"type": "Error", "code": "stale", "message": "The game has moved on since then"}
{"type": "Kicked", "reason": "The host removed you from the table"}
{"type": "Paused", "retry_after_ms": 1000}
{"type": "Pong"}
```

`Paused` means the server is about to be updated and did **not** do what was asked. Send the
same message again after `retry_after_ms`, unless the game has moved on. All clocks stand
still meanwhile.

| `code` | Meaning |
|---|---|
| `invalid_message` | Not a message this server knows. Unknown fields count too |
| `stale` | The move was for an earlier state and nothing happened. The new state is on its way or already there. Usually no reason to bother anyone |
| `refused` | The engine or the table said no. `message` says why |
| `not_host` | Only the host may do that |
| `spectator_only` | Someone watching tried to do more |
| `queue_room` | A matched table cannot be changed |

An `Error` goes only to whoever sent the message.

## From the page

### In the lobby

Only the host may send these, except the last two.

```json
{"type": "ConfigureSlot", "slot": 1, "player_type": "Bot:Counter"}
{"type": "ConfigureSlot", "slot": 1, "player_type": "Empty"}
{"type": "SetNumPlayers", "num_players": 5}
{"type": "SetRules", "rules": {"ruleset": "challenges", "scoring": "classic"}}
{"type": "SetTurnTimer", "secs": 90}
{"type": "SetTurnTimer", "secs": null}
{"type": "KickPlayer", "slot": 2}
{"type": "PromoteHost", "slot": 2}
{"type": "StartGame"}
{"type": "ReturnToLobby"}
{"type": "TakeSlot", "slot": 3}
{"type": "BecomeSpectator"}
```

`SetRules` replaces all settings, so send the complete object. It is refused if a bot at the
table cannot play them. The turn timer takes 10 to 600 seconds. `PromoteHost` works at any
time, `ReturnToLobby` only after a game. `StartGame` needs every seat filled. Someone watching
may send `TakeSlot` to sit down.

### Moves on your turn

```json
{"type": "Action", "seq": 112, "action": {"type": "bid", "player": 0, "tricks": 3}}
{"type": "Action", "seq": 118, "action": {"type": "play", "player": 0, "card": "12R"}}
{"type": "Action", "seq": 118, "action": {"type": "play", "player": 0, "card": "Wild", "named": {"color": "red", "end": "high"}}}
{"type": "Action", "seq": 121, "action": {"type": "replace", "player": 0, "card": "4G"}}
```

`action` is the engine's `PlayerAction`, and `player` must be your own seat. Take plays from
`choices`, which has a ready `card` and `named` for each. `seq` must be that of the state the
player was looking at. If anything happened since, such as a challenge or a double click, the
answer is `stale` and nothing is played. Let them decide again.

### Challenges

These come out of turn, and several people may send them at once. So they do not carry `seq`.
They say what they are about instead:

```json
{"type": "Challenge", "round": 7, "trick": 1, "target": 2}
{"type": "Pass", "round": 7, "trick": 1}
```

`round` is `state.round` and `trick` is `state.tricks.length`, both from the state the player
was looking at. `target` is a seat from `can_challenge`.

- A player's card in a trick can be challenged once. So round, trick and target can only mean
  one card. If someone else was faster, or that trick is over, the answer is `stale`, and no
  other card is ever hit.
- While a challenge is being settled (phases `answer` and `replace`), other challenges get
  `stale` too. They are possible again after that, if `can_challenge` says so.
- `Pass` gives up challenging in this trick. It is only needed in the challenge window. A
  second pass, or one for a trick that is over, is accepted and does nothing.

### Answering a challenge

A challenge starts the phase `answer`. The challenged player shows their hand to the
challenger alone, and the play is judged, or gives in and counts as caught:

```json
{"type": "Action", "seq": 285, "action": {"type": "answer", "player": 2, "show": true}}
```

Meanwhile `current_player` is the challenged player, `challenge` says who asks, and nobody
else can do anything:

```json
{"phase": "answer", "current_player": 2, "waiting_for": [2], "challenge": {"challenger": 0, "target": 2}}
```

After it, the play in `trick` says what happened, in `challenged_by` and `answer`:

| `answer` | `legal` | `returned` | Next |
|---|---|---|---|
| `"shown"` | true | null | The play stands and the game goes on where it was |
| `"shown"` | null until the card is replaced | `{"card": "8P", "named": null, "legal": false}` | `replace` |
| `"gave_in"` | null until the card is replaced | `{"card": "8P", "named": null, "legal": null}` | `replace` |

After giving in, `returned.legal` is null for everyone but the player themselves. While the
card is missing, `card` is null.

If the time runs out, the hand is shown, whether or not the play was legal. No message says
that an answer came from the clock.

### Between rounds

```json
{"type": "Ready", "round": 7}
```

Done reading the scores of that round. The next one starts when everyone who is connected is
ready, or after 60 seconds. A late one is accepted and does nothing.

## Clocks

| Phase | Time | When it runs out |
|---|---|---|
| `bid`, `play`, `replace` | The turn timer, 60 seconds unless the host changed it | Steady, a plain honest bot, makes this one move |
| `answer` | 15 seconds, even with the turn timer off | The hand is shown |
| `challenge_window` | 8 seconds for everyone together, even with the turn timer off | Everyone left passes |
| `round_over` | 60 seconds | The next round starts |

- Every step gets its full time when it starts. A challenge interrupts the step it comes in.
  Once it is settled, the player whose turn it was starts again with their full time, and so
  does a challenge window that still has something to challenge.
- The challenge window keeps its one deadline while people pass.
- If someone who is not connected runs out of time on their turn, a bot plays for them (`away`)
  until they are back. With the turn timer off that takes two minutes.
- In a rated game, someone who is gone for two minutes on their own turn forfeits.
- A restart of the server gives the current step its full time again.

## Pace

**The server sets the pace, and the page only has to show it.** The server never holds back a
state: each `GameState` is the truth when it is sent. What it does is wait before a bot moves:

| Before a bot moves | Wait |
|---|---|
| Normally | 0.9 seconds |
| The trick has just ended | 2.5 seconds |
| A challenge has just been settled | 2.5 seconds |
| A person may still challenge the newest play | 3 seconds |

The last one happens only with Challenges, and a bot's own challenge waits just as long, so
people get the first chance. In the challenge window bots pass or challenge after the same
wait, or sooner once every person who could challenge has passed.

**A finished trick.** When the last card is settled the state jumps straight to the next trick:
`trick` is empty, and the finished one is the last of `tricks`. With it comes `hold_ms`, what
is left of the 2.5 seconds. The page should keep the finished trick and its winner on the
table for that long, or until the person taps, and then show the state. That goes for the last
trick of a round or game too: hold it, then show the scores. Without `hold_ms`, for example
after reconnecting later, show the state at once.

A person who leads the next trick may do so at once. Then others get a state without
`hold_ms` and with a card in `trick`. The page should still show the finished trick for a
second or so, and then catch up. The turn clock includes the 2.5 seconds, so holding costs
nobody any time.

## Matchmaking

The page talks to accounts directly, with the accounts client, and names `rated_pool` or
`casual_pool`, `variant` and `rules_version` from `/api/meta`. When accounts finds a group it
asks this server for a table and gives every player the room code.

1. Ask `GET /api/me/rooms` with the game token, find the room code, and take its
   `session_token`. (`POST /api/rooms/{code}/join` gives the same seat.)
2. Connect. `queue` is `waiting` until everyone is connected, then `starting`, then `playing`.
3. If someone does not come in time, or the match is called off, everyone gets `Kicked` with
   the reason and the table closes.

A matched table has the default settings and a 60 second turn timer. Nothing can be changed
until the game is over. Then the host may send `ReturnToLobby`, and it becomes an ordinary
table. A game started there is casual.

A table that people open themselves is reported as casual if everyone at it has an account or
is a bot. Only matchmaking makes rated games.
