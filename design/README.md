# Artwork

Everything here is original, hand-written SVG, lettering included. Open `index.html` to
review it; the same pictures are in `docs/images`.

- `icons/rage.svg` is the chosen app icon, ready for the accounts site. The other files in
  `icons/` are the concepts it was picked from, and `icons/siblings` the games it sits beside.
- The cards are React components in `frontend/src/components/cards`.

```sh
pnpm install
pnpm check   # types, contrast and color-blind distances
pnpm build   # index.html, docs/images and the icons in frontend/public
```

## Cards

Each color is a force of nature with its own mark: flame, sun, lightning, leaf, wave and
whirlwind. The picture builds from calm at 0 to full strength at 15.

- The left 39% holds everything needed to identify a card, which is 28 px on a card 72 px wide.
- The top right corner of number cards is free for a badge. Put rings around the card, not on it.
- Set only the width. In a flex row, add `items-start` so that cards are not stretched.
- A called Wild keeps the pinwheel and the word WILD on a black panel.
- Out drains every color, because there is no trump until the next Change.
