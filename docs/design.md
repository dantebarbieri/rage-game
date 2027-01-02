# Design

How the engine is built and why. The rules have their own page, [rules.md](rules.md), and
its Clarifications say how open questions were settled.

## Engine

`rage-core` has one state machine, `Game`, for play, simulation, replay and online rooms.

- **`RuleOptions`** holds the five settings. They are independent, each has a default, and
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
- **A new setting** is left out of `GameSnapshot` while it has its default. Servers store a hash
  of the snapshot after every move, and games from before the setting must still match theirs.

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
of its color on the table, so two cards are never equal and a trick never has two winners. It has
none only if it is all action cards and the settings discard those.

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

**Who starts.** A card that is not trump can win only when its color is led. The player who
starts leads their best such card for sure, and everyone else has one trick fewer in which it
can happen. Every bid counts on that. It matters most in short rounds: with one card each and
two players, whoever started used to hit their bid 42% of the time and the other 85%. Places
after the first differ little from one another, so bids do not tell them apart.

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
the `arena` example in `rage-core`. The tables on habits in Challenges and on tuning
Mastermind are from before bids counted on who starts.

**Default settings**, 6,000 games per column with random lineups and seats. Win percentage,
average score, and share of bids hit exactly. There are only seven bots here, so tables of
eight have one twice.

| Bot | 2 players | 4 players | 8 players |
|---|---|---|---|
| Mastermind | 89.6 ± 1.5, 60, 54% | 50.2 ± 1.7, 60, 64% | 26.9 ± 1.0, 72, 76% |
| Counter | 54.6 ± 2.3, 42, 43% | 28.2 ± 1.5, 46, 55% | 13.2 ± 0.8, 62, 70% |
| Monk | 42.7 ± 2.4, 34, 39% | 27.1 ± 1.5, 47, 57% | 11.4 ± 0.7, 60, 70% |
| Steady | 54.4 ± 2.3, 42, 43% | 26.2 ± 1.5, 46, 54% | 13.3 ± 0.8, 61, 70% |
| Spoiler | 54.1 ± 2.3, 40, 42% | 25.5 ± 1.4, 46, 54% | 13.6 ± 0.8, 62, 70% |
| Hothead | 43.9 ± 2.4, 36, 37% | 17.8 ± 1.3, 40, 50% | 9.3 ± 0.7, 56, 66% |
| Random | 12.2 ± 1.5, 4, 20% | 0.3 ± 0.2, -8, 20% | 0.0 ± 0.0, -13, 20% |

**Challenges**, the same. The last two columns are per game with four players.

| Bot | 2 players | 4 players | 8 players | Lies, caught | Challenges, right |
|---|---|---|---|---|---|
| Mastermind | 92.9 ± 1.4 | 67.5 ± 1.8 | 38.6 ± 1.3 | 3.82, 0.16 | 1.20, 0.97 |
| Fibber | 57.5 ± 2.6 | 30.5 ± 1.7 | 19.9 ± 1.1 | 2.53, 0.15 | 0.26, 0.24 |
| Skeptic | 55.0 ± 2.6 | 25.1 ± 1.6 | 13.2 ± 0.9 | 0 | 1.19, 0.85 |
| Counter | 55.0 ± 2.6 | 22.1 ± 1.6 | 8.3 ± 0.7 | 0 | 0.25, 0.23 |
| Spoiler | 51.1 ± 2.7 | 21.9 ± 1.6 | 8.9 ± 0.8 | 0 | 0.40, 0.32 |
| Steady | 53.7 ± 2.6 | 19.9 ± 1.5 | 7.0 ± 0.7 | 0 | 0 |
| Monk | 40.4 ± 2.7 | 19.4 ± 1.5 | 6.1 ± 0.6 | 0 | 0 |
| Hothead | 41.0 ± 2.7 | 18.4 ± 1.5 | 10.5 ± 0.8 | 0 | 1.94, 1.26 |
| Random | 3.6 ± 1.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 11.13, 3.47 | 9.63, 0.25 |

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
together and with four players, Mastermind wins 57.5 ± 1.6 and Monk only 9.4 ± 1.0, because
an exact zero is worth half. The other bots except Random win 26% to 28%.

**One bot changed.** One bot in a table of others, less the same deals with an ordinary bot in
its seat:

| Change | Players | Points a game | Wins in 100 |
|---|---|---|---|
| Counter for Steady, among Steadys, 6,000 games | 2 | +0.2 ± 0.3 | -0.1 ± 0.6 |
| | 4 | +0.8 ± 0.4 | +0.3 ± 0.9 |
| | 7 | +0.8 ± 0.3 | +0.8 ± 0.7 |
| Mastermind for Counter, among Counters, 2,000 to 3,000 games | 2 | +42.6 ± 1.3 | +39.1 ± 1.9 |
| | 3 | +23.5 ± 1.4 | +29.6 ± 2.6 |

Counting cards alone is worth less than a point a game. Reading hands from bids and
playing them out is what makes the difference.

**Bids that know who starts.** One bot that counts on it when it bids among the same bots that do
not, less the same deals without it. 40,000 games each, 1,500 for Mastermind among Counters.
Points a game:

| Players | Steady | Counter | Spoiler | Hothead | Monk | Mastermind |
|---|---|---|---|---|---|---|
| 2 | +3.4 ± 0.1 | +3.4 ± 0.1 | +3.3 ± 0.1 | +4.5 ± 0.1 | 0.0 ± 0.1 | +0.3 ± 1.1 |
| 3 | +2.2 ± 0.1 | +2.2 ± 0.1 | +2.2 ± 0.1 | +3.7 ± 0.1 | 0.0 ± 0.1 | -0.1 ± 1.2 |
| 4 | +1.5 ± 0.1 | +1.4 ± 0.1 | +1.3 ± 0.1 | +2.1 ± 0.1 | -0.2 ± 0.1 | -0.7 ± 1.0 |
| 5 | +0.5 ± 0.1 | +0.4 ± 0.1 | +0.4 ± 0.1 | +0.7 ± 0.1 | -0.1 ± 0.1 | +0.5 ± 1.0 |
| 6 to 8 | 0.0 to +0.1 | 0.0 | -0.1 to 0.0 | -0.2 to -0.1 | 0.0 | -0.4 to +0.5 |

Counter's exact bids went from 44.1% to 46.8% with two players and from 54.6% to 55.6% with four.
Monk bids so low that it seldom matters. Mastermind already played the round out from whoever
starts.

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

### Finished game review

For each bid, legal play or replacement with a choice, `SavedGame::review` rebuilds the
seat's `StrategyView` before the action. Mastermind's dealer samples 32 to 128 worlds from
that view, using a separate fixed stream per action and seat. Every legal option plays out on
every sample with the quick bots. They never bluff or challenge. We skip those decisions,
answers, passes and forced moves. A seat includes any stand-in or timed move. This compares
round margin (points minus the opponents' mean) and exact bids. It cannot predict the final
standings, and the best of many noisy estimates tends to look too good.

Replay grades compare the played option with the strongest other mean margin. Gaps under
one point or within two paired standard errors are Close. A lead earns Best, Great at
three points, or Brilliant at five if it exceeds three paired standard errors and gives
up at least ten percentage points of exact-bid probability. A loss earns Inaccuracy,
Mistake from three points and Blunder from seven. These are display thresholds, with no
adjustment for multiple comparisons. The estimate still uses the original ungraded losses.
Grade filters and replay arrows visit this seat's positions just before each decision.

Deal luck counts opening trumps and Wilds across rounds. For each round, multiply the hand
size by their fraction of the pack after removing the opening flips. The count is independent
of how people played. It captures only one aspect of luck and has no direct weight in the estimate.

For a rough one-game Elo equivalent we average the shortfall in expected margin from the best
choice, including zeros. Default settings only, at least 25 decisions. Reproduce with:

```sh
cargo run -j2 --release -p rage-core --example review | uv run --no-project python scripts/review-calibration.py
```

For each table size, rotate the rated bots for 42 games. Sort seat losses into seven equal
groups and interpolate between their mean losses and mean display ratings from `bots.json`,
pooling adjacent groups where a higher loss had a higher mean rating and
clamping at either end. The range uses the 90th percentile absolute error in 14 further games
per size. These are small bot samples, with correlated seats and limited playing styles. The
range has no guaranteed coverage for people. No results go into matchmaking or official ratings.

### Engine interface

`rage-wasm` passes JSON strings and holds no rules.

- `game_info()` gives table sizes and the settings with their names. `rule_info(rules)`
  checks settings, fills in defaults and lists the bots for them.
- `score_hand(rules, hand)` counts a round that was played with real cards.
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

Next to the name is a badge (`bot-badge.tsx`), also in a seat that a bot plays for a person. Its
bubble says which bot it is and how it plays, so the type is written nowhere else unless someone
is choosing it. Score sheets have no room in their columns, so their bots are listed below.
On the table the space to tap is 44 by 44 px and ends just above the buttons for a challenge
and for a hand that was shown.

### Secrecy online

- **No message describes a move.** A socket wakes when its room changes and is sent only its
  own `RoomState` and its own `GameView`. There is no broadcast to filter wrongly, and no
  separate news of a challenge, a shown hand or a missed deadline.
- Replays exist only after a game ends. If anyone played with an account, only those accounts
  may open it, and everyone else gets the same 404 as for an unknown game. The table offers it
  only to them.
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

Accounts live at `/accounts` on the same host, and the page asks there who is signed in. Someone
who is not plays casual games by name, and only becomes a guest by choosing to. Matchmaking,
history and the list of one's tables need an account. A seat taken with one can only be opened by
it; the browser remembers whose it is and asks for that sign-in. If accounts or the check of a
token is out of reach, the page waits and tries again. It never falls back to a name for someone
it knows.

[calibration.md](calibration.md) says how the bots got their ratings.

### Scorecards

`/scorecard` keeps score for a game played with real cards. Quick scores have points only, with no
entry or bid accuracy claim. In detailed mode people enter each bid, the tricks won,
the Bonus and Mad cards and, with Challenges, what challenges moved. The engine counts the points by
the chosen settings. Totals that cannot be right are pointed out but never refused: the people at
the table know better. Sheets stay in `rage.scorecards` on the device, signed out and offline too.

A finished sheet saved to an account opens from its history at `/scorecard/history/:id` and from a
public link at `/scorecard/shared#<token>`, both with the score sheet every game has. The public page
starts no account, and its token comes after the `#` so that it reaches no server's log. Links and
what Accounts keeps are in
[`manual-games.md`](https://github.com/dantebarbieri/game-accounts/blob/main/docs/manual-games.md).

### Shared replays

Anyone who played a finished game with an account can make a link to it,
`/rage/shared/<token>`. The rules, the endpoints and how a deleted account ends its links are in
[`replay-links.md`](https://github.com/dantebarbieri/game-accounts/blob/main/docs/replay-links.md)
of game-accounts, and the dialog comes from there too. The links are in the `replay_shares` table
of `game.db`, which older versions ignore.

`shared.rs` builds the public copy. It takes every stored struct apart field by field, so a new
field does not compile until someone decides whether to publish it. Names are replaced in all
three places a bundle has them: its seats, its save and its history. A person who forfeited to a
bot stays hidden. Every hand and the seed are in it, and so is who broke the rules without being
caught. The page asks for no account and does not load that code.

That goes for every game in a player's history, also one played on a device. People name the bots
there as they like, so a bot keeps its name only if it is one of ours or that of a strategy.
Otherwise it is "Computer 2" and so on, by seat. Games that are only in the browser cannot be
shared.

One address may change 120 links and open 300 shared replays in 10 minutes.

### Deployment

The page lives at `/rage/` on a host it shares with other games and with accounts. The proxy in
front removes `/rage` from every request, so nginx and the server see paths from the root. nginx
also takes them with the prefix, for `docker compose` without that proxy. Its log leaves out
whatever may be private in an address: queries, referrers and the tokens of shared replays.
`scripts/check-frontend.sh` checks a running nginx.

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
| `ACCOUNTS_INTERNAL_URL`, `ACCOUNTS_PUBLIC_URL`, `ACCOUNTS_GAME_ID`, `ACCOUNTS_CREDENTIAL_FILE` | unset | All are needed for accounts. The public one is the bare address of the host, without a path |

`game-admin` in the server's image offers `quiesce [--ttl S]`, `release`, `status`,
`drain on|off`, `check-compat [--state-dir DIR] [--json]` and
`export-replays <dir> [--state-dir DIR]`. It exits with 0 for success, 1 for failure and 2 for
wrong usage or when nothing listens at `ADMIN_ADDR`, which deploy scripts accept on a first
deploy.

## Tests

- `rage-server/tests/` plays over real sockets: whole games with eight people, simultaneous
  passes and challenges, late ones, clocks, lost connections, restarts and secrecy.
- `examples/share-server.rs` is a server whose accounts exist only in memory. The browser tests run
  it on port 3203 behind its own copy of the site on 5285, and make real links there.
  `SHARE_WEB_PORT` and `SHARE_API_PORT` move them, as `WEB_PORT` and `API_PORT` do the first pair.
- `tests/referee.rs` is a second implementation of the rules that shares no code with the
  engine. It works on card text and rebuilds each trick by brute force. Random games for all
  32 settings and 2 to 8 players must agree with it after every move: legal plays, trump, winners, scores,
  penalties, who may challenge, and where all 112 cards are. Now and then it tries every card
  of the pack in every way, and the engine must refuse all that the referee forbids.
- `src/game/tests.rs` plays scripted tricks for each line of the rules, and checks secrecy.
- `tests/engine.rs` covers whole bot games, saves, replays and tampered histories.
