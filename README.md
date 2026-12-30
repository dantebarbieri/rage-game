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

[docs/design.md](docs/design.md) explains the engine and how strong the bots are.

```bash
cargo test
wasm-pack build rage-wasm --target web
```
