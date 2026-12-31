# Design

How the engine is built and why. The rules have their own page, [rules.md](rules.md), and
its Clarifications say how open questions were settled.

## Engine

`rage-core` has one state machine, `Game`, for play, simulation, replay and online rooms.

- **`RuleOptions`** holds the four settings. They are independent, each has a default, and
  unknown names or values are refused. **`Rules`** answers what they allow. Nothing else looks
  at a setting.
- **Every action names its player**, because challenges come out of turn. Only
  `continue_to_next_round` belongs to nobody.
- **Phases**: `bid`, `play`, `challenge_window`, `answer`, `replace`, `round_over`, `game_over`. A
  challenge is possible during `play` too. The window opens after the last card if anyone may
  still challenge, and closes when the last of them has passed. The engine has no clock.
  Whoever runs the game calls `timeout_action` for a player who takes too long.
- **`Strategy`** gets a borrowed `StrategyView` and keeps no state. Each strategy declares
  which settings it supports, `strategies_for(rules)` is the list every picker must use, and
  the engine refuses a mismatch.
- **Determinism.** A seed is a number below 2^53, or a random 256-bit key for online games, so
  nobody can search for the shuffle that dealt their hand. It drives only shuffles. Each bot
  decision gets its own generator from the seed, action number and seat, so a resumed game
  continues identically. `GameHistory::verify` replays a history and compares everything.
- **`ENGINE_REV`** must be raised when an old action log would replay differently.

### Working out a trick

`Round::work_out` starts from the stock and trump as they were before the trick and applies
the cards on the table in order. It runs after every card, challenge and replacement, and
nothing else changes the trump or the stock. So a caught card needs no undo code: it is just
no longer on the table.

The other way would have been to let each Change Rage keep the card it turned up. Then every
caught Change Rage would use up part of the stock, and enough of them could empty it. Putting
the cards back cannot run out, and removing a card never turns up anything new. The price is
that everyone may know the next cards of the stock. The view lists them (`stock_known`), so
that nobody gains by a better memory.

A Wild gets its number when it is played, and keeps it. The number is always past every card
of its color on the table, so two cards are never equal and a trick always has one winner.

### Secrecy

A view holds a player's own hand, everything face up, and cards others took back after being
caught. Four things need care in Challenges:

- `choices` marks a player's own illegal plays. Only they get the list.
- On the table, `legal` is null for everyone but the player until the hand is shown. It is
  never filled in later in the game, even if a later card proves the lie. After a give-in it
  stays null for the card that was taken back, and only an open replay tells
  (`illegal_returned`).
- A hand that was shown is in `seen_hands` of the challenger's view and in no other. It is kept
  apart from `known_cards`, which are public.
- The challenge window opens for every suspicious play, legal or not, so it tells nothing.

A test changes every hidden card and the verdict of every untested play, and requires each view
and each decision of every bot to stay the same.

## Bots

| Bot | Idea | In Challenges |
|---|---|---|
| Random | Random bids and cards | Breaks rules without noticing, challenges at random |
| Hothead | Bids a third too much, best cards first | Honest, challenges fairly easily |
| Monk | Bids close to zero and ducks | Honest, never challenges |
| Steady | Bids what its hand is worth and steers toward it | Honest, never challenges |
| Fibber | Counter that lies when it pays | Liar. Only offered here |
| Skeptic | Counter that trusts nobody | Honest, challenges early. Only offered here |
| Spoiler | Counter that also plays against other bids | Honest, watches the leader |
| Counter | Steady that remembers every card | Honest, challenges at good odds |
| Mastermind | Plays the round out on many guesses at the hidden cards | Lies and challenges when it pays |

**The shared core** (`strategies/common.rs`) gives each number card a chance to win a trick,
from how many higher cards of its color are out, the size of the hands and the number of
players. For each play it works out the chance to win this trick and the likely tricks from the
rest of the hand, then prefers the play most likely to end on the bid, with few cards that
could go either way. Its weights came from a random search over about 100 settings, which
raised exact bids with four Counters from 48% to about 55%. Once a bid is lost, it goes for
points.

**Mastermind** deals the unseen cards so that they fit what is known: cards seen, colors a
player was out of, and hands that suit each bid. A deal changes by random swaps, each kept as
often as it makes the public facts more likely. It then plays each candidate card or bid out on
the same deals, with the shared core in every seat, and drops the weaker half of them twice on
the way. It values its own points less the average of the others.

**Reading a lie.** From the unseen cards a bot works out how likely an honest player would be
out of the led color. Together with how often it expects lies, this gives the chance that a
play is illegal. It counts lies that came out against the times a player followed, because lies
tend to show later and honest plays leave no trace. Giving in counts as weaker evidence than a
proven lie. All of it is public information.

**Challenges and answers.** Mastermind learns how often each opponent challenges and lies less
near those who do. Before it challenges, it also plays out what a new card in the trick would
change. It weighs the points of an answer against 0.1 for each card it would reveal. An honest
bot may also give in to swap its card, but that is almost never worth it.

Floats use only plain arithmetic, so bots decide the same on a server and in any browser.

## Measurements

Apple M5 Max, engine revision 1. Intervals are 95%, and a tied win is split. Repeat them with
the `arena` example in `rage-core`.

**Default settings**, 6,000 games per column with random lineups and seats. Win percentage,
average score, and share of bids hit exactly. There are only seven bots here, so tables of
eight have one twice.

| Bot | 2 players | 4 players | 8 players |
|---|---|---|---|
| Mastermind | 89.7 ± 1.4, 60, 54% | 52.7 ± 1.7, 61, 65% | 26.8 ± 1.0, 72, 77% |
| Counter | 53.1 ± 2.3, 38, 40% | 26.4 ± 1.5, 45, 54% | 13.5 ± 0.8, 62, 70% |
| Steady | 52.7 ± 2.3, 38, 40% | 25.8 ± 1.4, 45, 54% | 13.4 ± 0.8, 62, 70% |
| Spoiler | 52.9 ± 2.3, 37, 40% | 24.3 ± 1.4, 44, 53% | 13.7 ± 0.8, 62, 70% |
| Monk | 46.2 ± 2.4, 34, 39% | 29.4 ± 1.5, 48, 57% | 11.0 ± 0.7, 60, 70% |
| Hothead | 43.5 ± 2.4, 32, 35% | 16.5 ± 1.3, 37, 48% | 9.2 ± 0.7, 57, 67% |
| Random | 13.6 ± 1.6, 4, 20% | 0.2 ± 0.2, -8, 20% | 0.0 ± 0.0, -13, 20% |

**Challenges**, the same. The last two columns are per game with four players.

| Bot | 2 players | 4 players | 8 players | Lies, caught | Challenges, right |
|---|---|---|---|---|---|
| Mastermind | 94.4 ± 1.2 | 69.5 ± 1.7 | 39.7 ± 1.3 | 3.80, 0.15 | 1.22, 0.98 |
| Fibber | 56.9 ± 2.6 | 29.2 ± 1.7 | 18.6 ± 1.0 | 2.44, 0.14 | 0.27, 0.25 |
| Skeptic | 53.7 ± 2.6 | 24.4 ± 1.6 | 13.5 ± 0.9 | 0 | 1.18, 0.85 |
| Spoiler | 50.7 ± 2.7 | 21.7 ± 1.5 | 8.8 ± 0.8 | 0 | 0.39, 0.31 |
| Counter | 53.7 ± 2.7 | 21.5 ± 1.5 | 8.8 ± 0.8 | 0 | 0.25, 0.23 |
| Monk | 43.7 ± 2.7 | 20.3 ± 1.5 | 5.9 ± 0.6 | 0 | 0 |
| Steady | 52.7 ± 2.6 | 19.7 ± 1.5 | 6.9 ± 0.7 | 0 | 0 |
| Hothead | 40.2 ± 2.7 | 18.6 ± 1.5 | 10.3 ± 0.8 | 0 | 1.95, 1.27 |
| Random | 4.4 ± 1.1 | 0.0 ± 0.0 | 0.0 ± 0.0 | 11.11, 3.47 | 9.54, 0.23 |

### Is every choice in Challenges a real one?

Lying, challenging and answering should each depend on the situation. `arena balance` tests
that. One strong bot plays the same deals with a fixed habit and by judging each case, with
15,000 simulated cards a play. The table shows points a game against judging, with four
players and 800 games per column. Opponents are the shipped bots without Random (mixed), or
strong bots who lie whenever it helps (liars), never lie (honest), challenge at four in ten
chances (watchful), never challenge (trusting), or judge as well (strong).

| Habit | Mixed | Liars | Honest | Watchful | Trusting | Strong |
|---|---|---|---|---|---|---|
| Never lie | -13.6 ± 1.7 | -13.3 ± 2.0 | -12.5 ± 2.0 | +0.7 ± 0.5 | -17.1 ± 2.0 | -13.9 ± 2.1 |
| Lie whenever it helps | -16.5 ± 2.0 | -44.6 ± 3.3 | -24.5 ± 2.5 | -53.8 ± 2.7 | +1.7 ± 2.0 | -28.6 ± 2.7 |
| Never challenge | -0.2 ± 0.7 | -38.1 ± 2.7 | +0.6 ± 0.7 | 0.0 ± 0.7 | -5.4 ± 1.8 | -1.6 ± 1.6 |
| Always challenge | -315 ± 3 | -216 ± 4 | -327 ± 3 | -265 ± 4 | -312 ± 3 | -307 ± 3 |
| Lied: always give in | -0.4 ± 0.3 | -0.7 ± 0.7 | -0.6 ± 0.6 | -0.5 ± 0.5 | 0 | -1.4 ± 0.9 |
| Lied: always show | 0 | 0 | 0 | 0 | 0 | 0 |
| Honest: always give in | -2.9 ± 0.7 | -8.3 ± 2.0 | -3.1 ± 0.9 | -272 ± 4 | 0 | -5.0 ± 1.2 |
| Honest: always show | 0.0 | 0 | 0 | +0.1 ± 0.1 | 0 | 0 |

With 2, 3 and 6 players the pattern is the same.

- **Lying is a real choice.** Never lying is right only near people who challenge a lot, and
  lying whenever it helps only near people who never do. When it had an illegal card to play,
  the judging bot lied 4% of the time where opponents challenge often and 43% where they
  rarely do. It lied 39% when behind and 21% when leading.
- **Challenging is a real choice, but a narrow one.** Never challenging costs a lot against
  liars and trusting players and nothing at the mixed, honest and watchful tables. Most
  suspicious plays are honest, so challenging everything is a disaster. The judging bot said
  yes 6.3% of the times it was asked among liars and 0.1% among honest players, and mostly
  with many cards left (8.0% with six or more, 0.1% with two or fewer).
- **Answering is not.** Judging always showed the hand after a lie, and nearly always after an
  honest play. For honest players that is fine.

**Why a caught liar always shows.** Giving in costs 5 points more. What it hides is worth far
less: `arena reveal` shows a hand to one opponent just after its player failed to follow. With
four strong bots who do not lie or challenge, that cost the player 0.1 to 0.7 points and gained
the opponent 0.2 to 0.5. So this comes from the points and not from the bot. Other costs of
giving in, with everything else as it is:

| Points for showing, giving in | Caught liars who showed | Always give in | Always show |
|---|---|---|---|
| **5, 10 (in use)** | 100% | -0.4 to -1.4 | 0 |
| 5, 6 | 100% | -0.1 to +0.3, all within the error | 0 |
| 5, 5 | 11%, when it made no difference | 0 | -0.1 to -1.0 |

(The ranges leave out the trusting table, where nobody is ever caught.) With 6 the two answers
are worth about the same, but the bot found no situation in which to prefer one. With 5 giving
in is the habit instead. No whole number made this a real choice for bots, so the values stay.
People may care more about a hidden hand than bots do. If nobody ever gives in, 6 is the first
value to try.

**Lying pays.** With four players Mastermind is caught in 4% of its lies and Fibber in 6%, and a
strong bot that never lies gives up 12 to 17 points a game unless it is watched. The remedy is
at the table: among players who challenge often, lying stops paying.

**Other settings.** With Classic scoring, action cards at any time and a chosen trump, all
together and with four players, Mastermind wins 57.5 ± 1.6 and Monk only 10.3 ± 1.0, because
an exact zero is worth half. The other bots except Random win 26% to 28%.

**One bot changed.** One bot in a table of others, less the same deals with an ordinary bot in
its seat:

| Change | Players | Points a game | Wins in 100 |
|---|---|---|---|
| Counter for Steady, among Steadys, 6,000 games | 2 | +0.2 ± 0.3 | +0.2 ± 0.6 |
| | 4 | +0.7 ± 0.4 | +0.4 ± 0.9 |
| | 7 | +0.8 ± 0.3 | +0.4 ± 0.7 |
| Mastermind for Counter, among Counters, 2,000 to 3,000 games | 2 | +47.3 ± 1.4 | +40.8 ± 1.9 |
| | 3 | +26.0 ± 1.5 | +32.6 ± 2.6 |

Counting cards alone is worth less than a point a game. Reading hands from bids and
playing them out is what makes the difference.

**Tuning Mastermind.** Against Counters, 4,000 games each, with 40,000 simulated cards unless
stated. The version in use has 60,000 and counts the others' points in full (1).

| Trial | 4 players, points | 8 players, points |
|---|---|---|
| 10,000 simulated cards | +16.8 ± 0.9 | +9.1 ± 0.7 |
| 40,000 | +18.9 ± 0.9 | +12.0 ± 0.7 |
| 120,000 | +19.7 ± 0.9 | +12.7 ± 0.7 |
| Others' points count 0 | +17.5 ± 0.9 | +11.6 ± 0.7 |
| Others' points count 1 | +19.0 ± 0.9 | +11.9 ± 0.7 |
| Others' points count 2 | +17.4 ± 1.0 | +11.4 ± 0.7 |

**Decision times** in WebAssembly under Node, milliseconds. Every seat the same bot, both
rulesets:

| Bot | Mean | 99% | Longest |
|---|---|---|---|
| Mastermind | 2.1 to 3.3 | 11 to 17 | 21 |
| Counter | 0.002 to 0.004 | 0.01 or less | 0.1 |

The rest are as quick as Counter.

## Browser bindings

`rage-wasm` passes JSON strings and holds no rules.

- `game_info()` gives table sizes and the settings with their names. `rule_info(rules)`
  checks settings, fills in defaults and lists the bots for them.
- `LocalGame` holds every hidden card. The page asks for one player's view at a time.
  `bot_act()` makes one move of any bot, which may be a challenge between two cards. The page
  should leave time between moves for people to challenge.
- **Saves** are a seed, the seats and an action log. They fix every shuffle, so they reveal all
  hidden cards. **A live online game must never send one.**
- `Replay` steps through a save. With no viewer it opens all hands and names the players whose
  card on the table is illegal.
- `SimulationBatch` plays a share of a batch. Shares are exact sums, so the split does not
  change the result. Seats are shuffled for each game, and each game is one observation.

## Online play

`rage-server` (axum) holds up to 100 rooms in memory and writes every action to SQLite before
anyone sees its result, so games resume after a crash or a deploy. It never judges a play: it
passes actions to the engine and sends out views. [protocol.md](protocol.md) has every
endpoint, message and clock.

The accounts client keeps its outbox in the same database file and writes to it in
transactions that need the runtime to finish. A save that waited for one of those on a
runtime worker could stop the only thread able to finish it, until SQLite gave up after five
seconds. So every use of the database goes through `Store::db`, which hands the worker's other
tasks to another thread first (`blocking.rs`). Bots think there too. The room stays locked
meanwhile, so its moves keep their order, and a move that cannot be saved is undone.
`tests/one_worker.rs` checks this with a single worker thread.

### Names of bots

Every bot gets a short name of its own, so three of a kind can be told apart. A name goes to
nobody twice, whatever the case, and people come first: a bot takes another name if someone
with its own sits down, or if a matched player's real name arrives. That happens only before
the deal. During a game names stay as they are, also through a restart and in the replay, and
a seat that a bot takes over keeps the person's name. Ratings and history know bots by their
strategy and bot account, never by these names.

### Secrecy online

- **No message describes a move.** A socket wakes when its room changes and is sent only its
  own `RoomState` and its own `GameView`. There is no broadcast to filter wrongly, and no
  separate news of a challenge, a shown hand or a missed deadline.
- Replays exist only after a game ends. If anyone played with an account, only those accounts
  may open it, and everyone else gets the same 404 as for an unknown game.
- Seeds, hands and verdicts are never logged and never sent to accounts during a game.
- The session token is sent in the first WebSocket message, never in a URL.
- Bots wait equally long after a suspicious play whether or not it was legal.
- `tests/secrecy.rs` changes everything hidden under a running server and requires every
  client to receive exactly the same bytes.
- A player whose time to answer runs out shows the hand, legal or not, so the clock tells
  nothing.

### Moves out of turn

An ordinary move carries the `seq` of the state it answers, and any other `seq` is refused.
So a double tap can never play twice. That does not work for challenges: with several people
passing at once, all but the first would be refused. Challenges and passes name the round and
trick instead. A player has one card in a trick and it can be challenged once, so round, trick
and player can only mean one card. Too late is an error that changes nothing.

### Time online

- The server owns the pace. Bots wait longer after a trick has ended or a challenge was
  settled, and long enough for people to challenge a suspicious play. Nobody waits when there
  is nothing to challenge, so Fair Play loses no time.
- States are never held back. When a trick ends, `hold_ms` tells the page how long to leave it
  on the table, and the next player's clock starts after that.
- The challenge window and the answer have clocks of their own, also with the turn timer off,
  because the whole table waits for them.
- A challenge interrupts whoever is thinking. Their time starts over once it is settled. Each
  card can be challenged once, so nobody can stretch a turn for long this way.
- Steady plays for people who are gone, since it is honest and never challenges. In a rated
  game two minutes away on one's own turn is a forfeit.

### Accounts

Accounts are optional and switched on through `ACCOUNTS_*` variables. The page learns of them
from `/api/meta`. The game ID is `rage`, the pools are `rage:ffa` (rated) and `rage:casual`.
Only matchmaking makes rated games, always with the default settings. Casual games with other
settings are reported as the variant `custom`. A finished game against bots in the browser is
sent to the player's history. The server replays it and refuses it if any move was illegal.

[calibration.md](calibration.md) says how the bots got their ratings.

### Deployment

`docker/` builds two images. nginx serves the site and passes `/api/` to `backend:8080`. The
server runs as 65534:65534 and keeps `game.db` in `/data`. It finds the address of a visitor in
`X-Forwarded-For`, so it must sit behind a proxy that sets it.

| Variable | Default in the image | |
|---|---|---|
| `RAGE_PORT` | `8080` | |
| `RAGE_CORS_ORIGIN` | empty | Another origin allowed to call the API |
| `STATE_DIR` | `/data` | Without it, games are lost on a restart. Accounts need it |
| `ADMIN_ADDR` | `127.0.0.1:9090` | Used by `game-admin`. Empty turns it off |
| `RUST_LOG` | `rage_server=info,tower_http=info` | |
| `ACCOUNTS_INTERNAL_URL`, `ACCOUNTS_PUBLIC_URL`, `ACCOUNTS_GAME_ID`, `ACCOUNTS_CREDENTIAL_FILE` | unset | All are needed for accounts |

`game-admin` in the server's image offers `quiesce [--ttl S]`, `release`, `status`,
`drain on|off`, `check-compat [--state-dir DIR] [--json]` and
`export-replays <dir> [--state-dir DIR]`. It exits with 0 for success, 1 for failure and 2 for
wrong usage or when nothing listens at `ADMIN_ADDR`, which deploy scripts accept on a first
deploy.

## Tests

- `rage-server/tests/` plays over real sockets: whole games with eight people, simultaneous
  passes and challenges, late ones, clocks, lost connections, restarts and secrecy.
- `tests/referee.rs` is a second implementation of the rules that shares no code with the
  engine. It works on card text and rebuilds each trick by brute force. Random games for all
  16 settings and 2 to 8 players must agree with it after every move: legal plays, trump, winners, scores,
  penalties, who may challenge, and where all 112 cards are. Now and then it tries every card
  of the pack in every way, and the engine must refuse all that the referee forbids.
- `src/game/tests.rs` plays scripted tricks for each line of the rules, and checks secrecy.
- `tests/engine.rs` covers whole bot games, saves, replays and tampered histories.
