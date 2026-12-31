# Bot calibration

How strong each bot is, measured by letting the bots play one another. Steady, the plain
honest bot, is fixed at 1500, so a rating says how a bot compares with Steady.

The ratings are for the default settings, which are Fair Play, and for the pool `rage:ffa`.
Challenges and the other settings are never rated. [design.md](design.md#measurements) has
their win rates.

Ratings are approximate. They come from bots only, never from games against people.

## Results

Engine build `rage-server/0.1.0`, rules version 1. "Ahead of Steady" is the share of games in
which the bot finishes with a higher total than a Steady at the same table, with a tie counted
as half. "Seed spread" is how far five separate measurements lie apart. "Screening wins" is the
share of games won at tables of two to eight.

| Bot | Rating | Ahead of Steady | Seed spread | Screening wins |
|---|---:|---:|---:|---:|
| Mastermind | 1653 | 66% | 10.0 | 36.4% |
| Counter | 1512 | 51% | 6.7 | 22.8% |
| Spoiler | 1506 | 51% | 5.4 | 22.0% |
| Steady | 1500 | 50% | 0.0 | 20.5% |
| Monk | 1484 | 48% | 12.3 | 20.5% |
| Hothead | 1425 | 42% | 8.8 | 16.3% |
| Random | 563 | 2% | 9.4 | 1.1% |

Counter, Spoiler and Steady are practically equal. Fibber and Skeptic play only with
Challenges and have no rating.

## Table sizes

One rating has to cover tables of two to eight. The games are split evenly between the seven
sizes. A larger table compares more pairs of bots per game, so large tables weigh more.
Measured one size at a time:

| Bot | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Mastermind | 1928 | 1761 | 1689 | 1646 | 1635 | 1646 | 1646 |
| Counter | 1495 | 1504 | 1497 | 1509 | 1515 | 1514 | 1513 |
| Spoiler | 1463 | 1495 | 1497 | 1500 | 1503 | 1512 | 1511 |
| Steady | 1500 | 1500 | 1500 | 1500 | 1500 | 1500 | 1500 |
| Monk | 1375 | 1486 | 1503 | 1477 | 1473 | 1484 | 1492 |
| Hothead | 1401 | 1423 | 1400 | 1400 | 1414 | 1433 | 1439 |
| Random | 983 | 930 | 759 | 603 | 523 | 432 | 403 |

**Mastermind is much stronger at small tables.** With two players it is about 275 points better
than its rating says, and with three about 110. From five players up the rating fits.

## Method

`rage-calibrate` uses the shared `game_ratings::calibrate` code.

1. **Screening:** 6,000 games between all bots. One that wins under 1% would be left out.
2. **Five separate fits**, seeds 1 to 5. The number of games doubles until no bot differs by
   more than 25 points between seeds. With 16,000 games each the spread was 34.1, with 32,000
   it was 12.3.
3. **One fit over all 160,000 games**, from every pair of different bots at each table.
4. **Checks**, all required by the accounts service before it accepts a file:

| Check | Result |
|---|---|
| Largest gap between predicted and actual score in 4,000 new games (limit 0.03) | 0.018 |
| Log-loss in those games, against 0.693 for a coin toss | 0.507 |
| Mastermind's rating after 400 games as a new player, against its fitted rating | 1637 ± 31, 1653 |
| Fitting made-up results recovers the ratings they were made from | yes |
| 500 games give the same fingerprint twice | yes |

## Repeating it

The same seeds give the same file for any number of threads. It took 27 minutes on an Apple M5
Max with sixteen threads, nearly all of it for Mastermind.

```bash
cargo run --release -p rage-server --bin rage-calibrate -- --threads 16 --out calibration/standard.json
cargo run --release -p rage-server --bin rage-calibrate -- --write-bots
```

Do this after changing how a bot plays in Fair Play, `ENGINE_REV` or the server's version, then
update the tables here. Two things notice when it was forgotten:

- `rage-server/tests/calibration.rs` fails while the file belongs to another build or rules
  version, or disagrees with `bots.json`.
- `rage-calibrate --check`, which CI runs, plays the 500 fingerprint games again and fails if
  any of them ends differently.

## Importing

In the accounts service, `accounts-admin bots sync --manifest bots.json`, then
`accounts-admin calibration import` for `calibration/standard.json`. The service must know the
pool `rage:ffa`, and be told to expect engine build `rage-server/0.1.0` and rules version `1`
for this game.
