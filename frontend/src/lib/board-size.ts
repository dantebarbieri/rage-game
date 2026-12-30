import { useEffect, useState } from 'react';

export interface BoardSize {
  /** The window without its notch and bars. */
  width: number;
  height: number;
  /** A phone on its side: the hand goes beside the table. */
  side: boolean;
  /** So little height that every line counts. */
  tight: boolean;
}

function measure(): BoardSize {
  const style = getComputedStyle(document.documentElement);
  const px = (name: string) => parseFloat(style.getPropertyValue(name)) || 0;
  const width = window.innerWidth - Math.max(16, px('--inset-left') + px('--inset-right'));
  const height = window.innerHeight - px('--inset-top') - Math.max(px('--inset-bottom'), px('--bars'));
  return { width, height, side: height < 500 && width > height * 1.2, tight: height < 620 };
}

export function useBoardSize(): BoardSize {
  const [size, setSize] = useState(measure);
  useEffect(() => {
    const update = () =>
      setSize((now) => {
        const next = measure();
        return JSON.stringify(next) === JSON.stringify(now) ? now : next;
      });
    update();
    window.addEventListener('resize', update);
    return () => window.removeEventListener('resize', update);
  }, []);
  return size;
}

/** Height of a seat without its card: the name, the bid and the space around them. */
export const SEAT_TEXT = 48;
const GAP = 6;
const MIN_CARD = 44;
const MAX_CARD = 132;

export interface SeatGrid {
  columns: number;
  card: number;
}

/** The columns that leave the most space for each card. */
export function seatGrid(players: number, width: number, height: number): SeatGrid {
  let best = { columns: Math.min(players, 4), card: 0 };
  for (let columns = 1; columns <= players; columns += 1) {
    const rows = Math.ceil(players / columns);
    const wide = (width - GAP * (columns - 1)) / columns - 8;
    const high = ((height - GAP * (rows - 1)) / rows - SEAT_TEXT) / 1.4;
    // An uneven last row looks like someone is missing.
    const even = players % columns === 0 ? 1 : 0.86;
    const card = Math.min(wide, high, MAX_CARD);
    if (wide >= 60 && card * even > best.card) best = { columns, card };
  }
  return { columns: best.columns, card: Math.floor(Math.max(MIN_CARD, best.card)) };
}

/** What the seats need at the least, so that the page scrolls only when nothing else helps. */
export function minSeatHeight(players: number, width: number): number {
  const columns = Math.min(players, Math.floor((width + GAP) / (66 + GAP)));
  const perRow = players > 4 && width < 640 ? Math.min(4, columns) : columns;
  const rows = Math.ceil(players / perRow);
  return rows * (MIN_CARD * 1.4 + SEAT_TEXT) + GAP * (rows - 1);
}

export interface HandPlace {
  x: number;
  y: number;
}

/** What a finger needs of each card. */
const STRIP = 32;
const SMALL = 66;

/** Fans a hand over one row, or two where fingers need more space. */
export function handLayout(count: number, width: number, maxCard: number, maxHeight = Infinity) {
  const rowOf = (n: number, card: number) => (n < 2 ? 0 : Math.min(card + 6, (width - card) / (n - 1)));
  let card = Math.min(maxCard, width, maxHeight / 1.4);
  let rows = 1;
  // Somewhat smaller cards are better than a second row.
  if (rowOf(count, card) < STRIP) card = Math.max(Math.min(card, SMALL), Math.min(card, width - STRIP * (count - 1)));
  if (rowOf(count, card) < STRIP && count > 1) {
    rows = 2;
    // The second row leaves the number and the mark of the first in sight.
    card = Math.min(maxCard, maxHeight / 2.4);
  }
  const perRow = Math.ceil(count / rows);
  const step = rowOf(perRow, card);
  const drop = rows === 1 ? 0 : Math.min(card * 1.4 + 4, Math.max(card, maxHeight - card * 1.4));
  const places: HandPlace[] = Array.from({ length: count }, (_, i) => {
    const row = Math.floor(i / perRow);
    const inRow = row === rows - 1 ? count - perRow * row : perRow;
    const left = (width - (step * (inRow - 1) + card)) / 2;
    return { x: left + step * (i % perRow), y: row * drop };
  });
  return { card, rows, places, height: card * 1.4 + drop };
}
