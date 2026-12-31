# CLAUDE.md

Guidance for coding agents working in this repository.

## Overview

An unofficial Rage: a Rust engine used by a server and, through WebAssembly, by a web page.
[docs/rules.md](docs/rules.md) is the agreed rules,
[docs/design.md](docs/design.md) records how things work and why, and
[docs/protocol.md](docs/protocol.md) is the contract between page and server. Read them before
changing anything, and update them when a decision changes.

```
rage-core/     engine, bots, simulator
rage-wasm/     JSON strings in and out, no game logic
rage-server/   axum + WebSocket rooms, SQLite store, optional shared accounts
calibration/   measured bot ratings
bots.json      bot names, descriptions and ratings
frontend/      React, TypeScript, Tailwind, Vite, pnpm, PWA
```

## Commands

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test                                   # add a name to run one test
wasm-pack build rage-wasm --target web

bash scripts/check-american-spelling.sh      # sees tracked files only: `git add` new ones first
cargo run --release -p rage-core --example arena -- field default 4 3000
cargo run --release -p rage-core --example arena -- pair challenges 4 3000 Mastermind Counter
cargo run --release -p rage-core --example arena -- balance challenges 4 800 5,10,5,5
RAGE_PORT=3103 ADMIN_ADDR= cargo run -p rage-server       # add STATE_DIR to keep games
cargo run --release -p rage-server --bin rage-calibrate -- --check
bash scripts/check-frontend.sh http://localhost:8080      # a running nginx with docker/nginx.conf
```

In `frontend/`:

```bash
pnpm wasm                        # after every change to the engine
pnpm lint && pnpm test && pnpm build
pnpm test:e2e --project=phone-chromium play        # needs a build; starts rage-server too
node scripts/lesson.mjs          # after a change to how cards are dealt
node scripts/shots.mjs 'play8-phone'   # screenshots into shots/, needs `pnpm preview`
```

## Rules of the code

- **Game logic lives in `rage-core`.** Pages and servers ask it for legal cards, Wild
  numbers and scores, and never work them out.
- **Never look at a setting outside `Rules`.** Ask `Rules` what it allows.
- **Challenge points live in `CHALLENGE_VALUES`.** Read them from `Rules`, never write a number.
- **Hidden things stay hidden.** That means cards, and whether an untested play was legal. A
  view holds only what its viewer may know. Bots get the same facts as people. The tests
  change everything hidden and compare; keep them passing. Do not log cards.
- **A trick is worked out from the cards on the table**, in `Round::work_out` and
  `TrickState`. Nothing else may change the trump or the stock.
- **`tests/referee.rs` shares no code with the engine.** Keep it that way: change it from
  `docs/rules.md`, not from the engine.
- **Randomness comes from the game's seed.** Raise `ENGINE_REV` when an old action log would
  replay differently.
- **Bots:** offer only `strategies_for(rules)`. Use only `+ - * /` on floats, so that they
  decide the same in every browser. Judge a stronger bot with `arena pair`, not by a few
  games. After changing a bot's play in Fair Play, `ENGINE_REV` or the server's version,
  recalibrate as in [docs/calibration.md](docs/calibration.md). CI fails until you do.
- **The server decides no rules.** It must never tell anyone that an answer to a challenge came
  from the clock, or log a card, a verdict or a session token.
- **Exit codes of `game-admin` are a contract** with deploy scripts: 0 fine, 1 failed, 2 usage
  error or no server listening.
- **Every field of a shared replay is chosen** in `shared.rs`. Never publish a stored replay as it is.

## Rules of the page

- **Never draw anything from `legal` of a play on the table.** A player's own lies are in it,
  and people look over shoulders. Only the answer to a challenge says it, to its player.
- **Only the replay may use `illegal` and `illegal_returned`.**
- **Every challenge amount comes from `challenge_values`.** No such number goes into text.
- **`Board` draws every game**, local, online and in the lesson. `GameBoard` runs a local one
  and `OnlineTable` an online one.
- **Colors are never the only sign.** Suits have marks, bids have arrows, checks and crosses.
- **The table fits without scrolling** from 320x568 up, also sideways. `e2e/layout.spec.ts`
  measures it with 2, 4 and 8 players.
- **`/party/`, `/shared/` and `/api/` never come from the service worker**, and the token of a
  shared replay never gets into a log.
- **The host is shared with other games.** Everything lives under `/rage/`. The router adds that to
  its own links; every other address starts with `BASE` from `lib/paths.ts`. Names in storage start
  with `rage.`, and caches with `rage-`.
- **Nobody needs an account for a casual game.** Someone signed out plays by name and is never made
  a guest unasked. Someone who is known never becomes a name because accounts are out of reach.

## Style

- American English, plain words, no em dashes in text people read.
- Conventional Commits, lowercase after the colon, no final period.
- Comments explain what the code cannot. Match what is around them.
