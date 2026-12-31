# Rules

What the engine must do. Where published editions disagree, the first choice listed is
the default and the others are table settings.

## Sources

- **A**: [AMIGO rule sheet 00990, version 2.3, 2020](https://blog.amigo-spiele.de/content/ap/rule/00990-DE-AmigoRule.pdf) (German). The base for everything below, except Out Rage, which follows F, and Wild Rage, which follows the owner's rule.
- **A1**: [an older AMIGO sheet](https://www.ggnf.de/spielanleitungen/rage/rage.pdf) (German). Agrees with A.
- **F**: [Fundex manual](https://www.manualslib.com/manual/55521/Fundex-Games-Rage.html) (English).
- **R**: [a write-up with the reneging penalty](https://ourpastimes.com/rage-card-game-rules-6702363.html). The only source found for challenges; A, A1 and the parts of F that were read do not mention them.

## Cards

112 cards (A). 96 number cards: 0 to 15 in red, orange, yellow, green, blue and purple.
16 action cards:

| Card | Count | Effect |
|---|---|---|
| Wild Rage | 2 | The player names a color, and High or Low. It is then a number card of that color, see [Wild Rage](#wild-rage) |
| Change Rage | 4 | New trump at once, for this trick too |
| Out Rage | 4 | No trump from this moment, for this trick and the rest of the round, until a Change Rage is played (F). In A it lasts for one trick, and then a new trump is turned up |
| Bonus Rage | 3 | +5 to whoever wins the trick |
| Mad Rage | 3 | -5 to whoever wins the trick |

## Play

2 to 8 players (A says 3 to 8, F 2 to 6). Ten rounds: 10 cards each, then 9, down to 1. The first dealer is random
and the deal passes left.

1. **Trump.** Turn up cards from the stock until a number card appears. Its color is trump.
   Out Rage puts all the turned-up cards under the stock, face down.
2. **Bids.** Starting left of the dealer, each player says openly how many tricks they
   will win, from 0 to the number of cards in hand. Bids may add up to anything.
3. **Tricks.** The first bidder leads, then the winner of each trick. Any card may be led.
   The first number card or Wild sets the **led color**.
4. **Following.** If you hold a number card of the led color you must follow it. A Wild
   named as the led color also follows, even if you hold that color. If you hold no number
   card of the led color, play anything. Until a color is led, play anything.
   A Wild in the hand has no color, so holding one never obliges you to follow.
5. **Winning.** The highest trump, or with no trump the highest card of the led color. If
   the trick has only action cards and no Wild, the first card played wins it (A, F).

After ten rounds the highest total wins. Ties share the win.

### Wild Rage

The owner's rule. In A and F the player names only a color and the Wild is its highest card.
If both Wilds in a trick have the same color, A says the second is higher and F the first.

- The player names a color and either **High** or **Low**. The app works out the number.
- High is 16 and Low is -1. If the other Wild in the trick has the same color and took 16,
  High is 17. If it took -1, Low is -2. In general High is one above the highest of 15 and
  the Wilds of that color on the table, and Low is one below the lowest of 0 and those Wilds.
  So a Wild never has the number of another card of its color, and a trick is never tied.
- Within a color the higher number wins, whatever the order of play. A Wild named in the
  trump color is a trump, even when it is Low.
- Naming the led color follows, High or Low. Leading a Wild sets the led color.

## Settings

| Setting | Default | Other |
|---|---|---|
| Ruleset | **Fair Play**: only legal plays are possible | **Challenges**, below |
| Scoring | **Miss costs 5**: +1 a trick, +10 for an exact bid (zero too), -5 for a miss, and the ±5 cards (A) | **Classic**: +1 a trick, +10 for an exact bid but +5 for an exact zero, nothing for a miss, and the ±5 cards (F) |
| Action cards | **When you cannot follow** (A, F) | **Any time** (a variant in F). Number cards must still follow |
| Change Rage | **Flip**: turn up cards until a number card appears. It may be the same color again (A) | **Choose**: the player names a color other than the present trump (F) |
| Only action cards in a trick | **First card wins** (A, F) | **Nobody wins**, the owner's rule: the cards are discarded, below |

With **Nobody wins**, a trick without a number card or a Wild counts for nobody. Its Bonus and Mad
Rage cards are discarded with it and move no points. What a Change or Out Rage did to the trump
stays. Whoever led it leads the next trick. So a round has at most as many tricks to win as
there were cards in each hand.

## Challenges

The points and the answer are the owner's rule, as played over the board. R differs: whoever
is wrong loses 10, nobody gains, and the hand is not shown to one player. R does not say what
happens to the card, so the rest is ours.

- A player may play any card. The app tells them, and only them, when a play is illegal,
  and asks before making it.
- A play is **suspicious** when a color was already led and the card does not follow it.
  Only suspicious plays can be challenged, by any other player, once each.
- The chance lasts from the play until the trick is taken away. After the last card there
  is a pause until everyone who may still challenge has passed or run out of time.
- **The answer.** The challenged player answers first, and everything else waits:
  - **Show the hand.** The challenger, and nobody else, sees the player's whole hand. The
    game then judges the play. If it was illegal the player is caught and loses 5 points. If
    it was legal the challenger was wrong.
  - **Give in.** The hand stays hidden and the player counts as caught, but loses 10 points
    instead of 5. An innocent player may do this too. The others see that the player gave
    in, not whether the play was legal.
- **Caught:** the player loses those points and the challenger gains 5, at once. The player
  takes the card back and must put a legal card in its place. Later cards stay. The trick
  is then worked out again from the cards on the table in order, so what the returned card
  did to the trump is undone.
- **Wrong:** the challenger loses 5 points at once and the card stays. The accused player's
  score does not change.
- Legality is judged by the hand at the moment of the play.
- The challenger's view keeps showing the hand they saw for the rest of the round, less the
  cards played since. The others learn only that it was shown, and the verdict.
- A player who runs out of time always shows the hand. That costs the fewest points, and
  running out of time hints at nothing.
- A play nobody challenges stands.
- A replacement card is always legal and cannot be challenged.

## Rated play

Default settings only. Challenges and the other settings are for casual games.

## Clarifications

Where the text above leaves room, the engine does this.

**Cards**

- With an Out Rage the turned-up cards go under the stock, as in A, although the rest of the
  card follows F. It never matters for play, because the stock cannot be used up in a round.
  At least 32 cards are left after the deal, at most 16 of them action cards, and a round
  needs at most five number cards.
- High and Low are worked out for each color apart, because numbers are only compared within
  a color. Two Wilds in different colors can both be 16.
- An action card other than a Wild has no color. It never follows, never wins against a
  number card or Wild, and never sets the led color.
- If an action card is led and a color comes later, the first card cannot win the trick.
- With *Any time*, a Wild is an action card: it may name any color even if its player could
  follow.
- With *Choose*, "the present trump" is the trump at the place of the card in the trick. After
  an Out Rage there is none, so any color may be named.

**Scoring**

- The point for each trick counts whether or not the bid was hit, in both scorings.

**Challenges**

- A play that the settings always allow is not suspicious. With *Any time* that is every
  action card.
- The answer settles a play, so nobody can challenge it again. "Once each" is read as once for
  each play.
- Passing covers the whole trick. Someone who passes can no longer challenge in it, even if a
  caught card is replaced afterward. Nobody has to pass before the last card is down.
- While a player answers or picks another card, nobody can challenge. After that everyone who has
  not passed can go on.
- Someone who gave in with a legal card may put the same card back. What they put down can
  tell the others whether the first card was legal. That is part of the game.
- A hand is shown as it is when the player answers. The card on the table is not part of it.
- A card that is taken back was seen by all, so the app shows that its player still holds it.
- An illegal play that nobody challenged is never revealed during the game, and neither is the
  truth about a play someone gave in on. The replay of a finished game shows both.
- A choice that no hand could make legal is refused, not open to challenge: naming the present
  trump with a Change Rage, or a color for a card that takes none.
- **Working the trick out again.** The trump and the stock go back to how they were before the
  trick, and the cards on the table are applied in order. So a caught Change Rage puts the
  cards it turned up back on top of the stock in the same order, and a later Change Rage in
  the trick turns up those cards instead of its own. A caught Out Rage brings back the trump
  and the turned-up cards. Taking a card back never turns up a new one. Cards put back have
  been seen, and the app keeps showing them. A replacement can turn up new cards if it is a
  Change Rage itself, which only *Any time* allows.
- A trump color chosen with a Change Rage stands, even if undoing an earlier card makes it the
  trump that was there already.
- A Wild keeps its number once it is on the table, even if the other Wild is taken back. A
  replacement Wild gets its number from the Wilds on the table at that moment, without the
  card that was taken back.
