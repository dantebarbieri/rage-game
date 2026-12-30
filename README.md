# Rage

A browser version of the trick-taking card game Rage, where you win by predicting
exactly how many tricks you will take. In development.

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

[docs/design.md](docs/design.md) explains the engine, the server and how strong the bots are.
[docs/protocol.md](docs/protocol.md) is for writing a page or another client.

```bash
cargo test
RAGE_PORT=3103 STATE_DIR=/tmp/rage cargo run -p rage-server
wasm-pack build rage-wasm --target web
```
