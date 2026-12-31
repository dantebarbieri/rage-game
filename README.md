# Rage

A browser version of the trick-taking card game Rage, where you win by predicting
exactly how many tricks you will take. Play against bots without a connection, pass one
device around, or play online.

<p>
  <img src="docs/images/table-phone.png" width="24%" alt="A trick with eight players on a phone">
  <img src="docs/images/bid-phone.png" width="24%" alt="Bidding, with the hand and the trump in sight">
  <img src="docs/images/wild-phone.png" width="24%" alt="A Wild offers its two numbers">
  <img src="docs/images/answer-phone.png" width="24%" alt="Answering a challenge">
</p>

> **This is an unofficial fan project.** Rage is a trademark of its owner, who is not
> involved. All artwork here is original.

The rules this version follows, and where they come from, are in
[docs/rules.md](docs/rules.md).

## How it is built

| Directory | |
|---|---|
| `rage-core` | Rules, bots and simulator, in Rust |
| `rage-wasm` | The same engine for the browser |
| `rage-server` | Online tables, over WebSocket |
| `frontend` | The page, in React |

[docs/design.md](docs/design.md) explains the engine, the server and how strong the bots are.
[docs/protocol.md](docs/protocol.md) is for writing a page or another client.

```bash
cargo test
RAGE_PORT=3103 STATE_DIR=/tmp/rage cargo run -p rage-server
wasm-pack build rage-wasm --target web
```

The page needs Node 24, pnpm and wasm-pack:

```bash
cd frontend
pnpm install
pnpm wasm                  # builds the engine into frontend/pkg
pnpm dev                   # http://localhost:5185/rage/
```

For online play, start the server as above.

The page always lives under `/rage/`, on a host it shares with other games. The proxy in front
removes that from every request, and `docker compose up` works without one.
