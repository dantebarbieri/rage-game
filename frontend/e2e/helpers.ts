import { readFileSync } from 'node:fs';
import { expect, test, type Browser, type BrowserContextOptions, type Page } from '@playwright/test';
import { initSync, LocalGame, rule_info } from '../pkg/rage_wasm.js';
import type { GameView, PlayChoice, RuleInfo, RuleOptions } from '../src/types';

export interface TestSeat {
  name: string;
  strategy: string | null;
}

export const YOU: TestSeat = { name: 'You', strategy: null };
export const BOTS: TestSeat[] = ['Mia', 'Leo', 'Zoe', 'Max', 'Eva', 'Sam', 'Ivy'].map((name, i) => ({
  name,
  strategy: ['Steady', 'Hothead', 'Monk', 'Counter', 'Spoiler', 'Steady', 'Monk'][i],
}));
export const CHALLENGES: Partial<RuleOptions> = { ruleset: 'challenges' };
const DEFAULTS: RuleOptions = {
  ruleset: 'fair_play',
  scoring: 'miss_costs_five',
  action_cards: 'when_cannot_follow',
  change_rage: 'flip',
  action_tricks: 'first_card',
};

export const settings = (page: Page, options: object) =>
  page.addInitScript((text) => {
    if (!localStorage.getItem('rage.settings')) localStorage.setItem('rage.settings', text);
  }, JSON.stringify(options));

/** Choose the lineup and speed before the app starts, and the deal, so that no test depends on luck. */
export async function prepare(page: Page, rules: Partial<RuleOptions>, seats: TestSeat[], options: object = { speed: 'instant' }) {
  await settings(page, options);
  await page.addInitScript(
    (setup) => {
      localStorage.setItem('rage.setup', setup);
      // The app asks for exactly this when it picks a seed.
      const random = crypto.getRandomValues.bind(crypto);
      crypto.getRandomValues = <T extends ArrayBufferView>(array: T): T => {
        if (!(array instanceof Uint32Array) || array.length !== 2) return random(array as never) as T;
        array.set([0, 90]);
        return array;
      };
    },
    JSON.stringify({ rules: { ...DEFAULTS, ...rules }, seats }),
  );
}

export async function deal(page: Page) {
  await page.goto('./play');
  // The account bar can push the button away from under the first click.
  await expect(async () => {
    await page.getByRole('button', { name: 'Deal the cards' }).click({ timeout: 5000 });
    await page.waitForURL(/\/play\/.+/, { timeout: 5000 });
  }).toPass();
}

export const hand = (page: Page) => page.getByRole('group', { name: 'Your hand' }).getByRole('button');
export const cardInHand = (page: Page, code: string) => page.locator(`.hand-card[data-card="${code}"]`).first();
/** A number card of the hand that is allowed, or is not. */
export async function numberCard(page: Page, state: 'playable' | 'blocked') {
  const cards = page.locator(`.hand-card[data-state=${state}]:not([data-card=Wild], [data-card=Change], [data-card=Out], [data-card=Bonus], [data-card=Mad])`);
  return (await cards.first().getAttribute('data-card'))!;
}
export const strip = (page: Page) => page.locator('[data-part=status]');
/** A button in the strip that says what to do. */
export const main = (page: Page, name: string | RegExp) => strip(page).getByRole('button', { name, exact: typeof name === 'string' });
export const tapCard = (page: Page, code: string) => cardInHand(page, code).click({ position: { x: 12, y: 24 } });

/** Waits until everything that moves has come to rest, however long this machine takes. */
export async function settled(page: Page) {
  await page.waitForFunction(() => {
    const still = document.getAnimations().every((a) => a.effect?.getComputedTiming().iterations === Infinity);
    const w = window as unknown as { still?: number };
    // Twice in a row, since one move can start the next.
    w.still = still ? (w.still ?? 0) + 1 : 0;
    return w.still > 2;
  });
}

/** Do whatever the game asks for next, if it asks: a middling bid, or the first card allowed. */
export async function step(page: Page): Promise<boolean> {
  const go = page.locator('[data-part=status][data-mine]');
  if (!(await go.count())) return false;
  const bid = page.getByRole('group', { name: 'Your bid' });
  const quick = { timeout: 3000 };
  try {
    const shut = page.getByRole('dialog').getByRole('button', { name: 'Go on' });
    const answer = page.getByRole('group', { name: 'Your answer' }).getByRole('button', { name: /^Show/ });
    if (await shut.isVisible()) await shut.click(quick);
    else if (await answer.isVisible()) await answer.click(quick);
    else if (await main(page, 'Pass').isVisible()) await main(page, 'Pass').click(quick);
    else if (await bid.isVisible()) {
      await bid.getByRole('button', { name: 'Bid 1', exact: true }).click(quick);
      await main(page, 'Bid 1').click(quick);
    } else {
      const card = page.locator('.hand-card[data-state=playable]').first();
      if (!(await card.isVisible())) return false;
      await card.click({ position: { x: 12, y: 24 }, ...quick });
      await main(page, /^(Play|Choose)$/).click(quick);
      if (await page.getByRole('dialog').isVisible()) {
        const dialog = page.getByRole('dialog');
        if (await dialog.getByRole('heading', { name: /color|trump/ }).isVisible())
          await dialog.locator('button').filter({ hasText: /Red|Orange|Yellow|Green|Blue|Purple/ }).first().click(quick);
        const high = dialog.getByRole('button', { name: /^High/ });
        if (await high.isVisible()) await high.click(quick);
      }
    }
  } catch (error) {
    // The game moved on by itself, as when a bot challenges. Look again.
    if (!(error instanceof Error) || !/Timeout/.test(error.message)) throw error;
  }
  return true;
}

export const say = (text: string) => console.log(`${new Date().toISOString()} [${test.info().project.name}] ${text}`);

let ready = false;
function engine() {
  if (!ready) initSync({ module: readFileSync(new URL('../pkg/rage_wasm_bg.wasm', import.meta.url)) });
  ready = true;
}

/** What the engine says a challenge costs. */
export function challengeValues() {
  engine();
  return (JSON.parse(rule_info(JSON.stringify(CHALLENGES))) as RuleInfo).challenge_values;
}

/**
 * A save of a moment that fits, found by playing games with the engine itself. Seat 0 bids 1,
 * plays what `play` picks or else its first legal card, and never challenges.
 */
export function moment(
  rules: Partial<RuleOptions>,
  seats: TestSeat[],
  fits: (view: GameView, others: LocalGame) => boolean,
  play: (view: GameView) => PlayChoice | undefined = () => undefined,
): string {
  engine();
  for (let seed = 1; seed < 20_000; seed += 1) {
    const game = new LocalGame(JSON.stringify({ rules, seats, seed }));
    for (;;) {
      const view = JSON.parse(game.view(0)) as GameView;
      if (fits(view, game)) return game.save();
      if (view.phase === 'game_over') break;
      if (view.phase === 'round_over') game.act('{"type":"continue_to_next_round"}');
      else if (view.current_player === 0) {
        if (view.phase === 'answer') game.act('{"type":"answer","player":0,"show":true}');
        else if (view.phase === 'bid') game.act('{"type":"bid","player":0,"tricks":1}');
        else {
          const { card, named } = play(view) ?? view.choices.find((c) => c.legal)!;
          game.act(JSON.stringify({ type: view.phase, player: 0, card, ...(named ? { named } : {}) }));
        }
      } else if (!game.bot_act()) game.act('{"type":"pass","player":0}');
    }
    game.free();
  }
  throw new Error('no game has such a moment');
}

/** Seat 0 can finish a trick in which only action cards were played, by playing one more. */
export const lastOfActions = (rules: Partial<RuleOptions>, seats: TestSeat[]) =>
  moment(
    rules,
    seats,
    (v) =>
      v.phase === 'play' &&
      v.current_player === 0 &&
      v.trick.length === seats.length - 1 &&
      v.led === null &&
      v.hand!.length > 1 &&
      v.choices.some((c) => ['Out', 'Bonus', 'Mad', 'Change'].includes(c.card)),
  );

/** One who lies when it helps, and one who doubts. */
export const LIARS: TestSeat[] = [
  { name: 'Mia', strategy: 'Fibber' },
  { name: 'Leo', strategy: 'Skeptic' },
  { name: 'Zoe', strategy: 'Fibber' },
];

/** Nobody has won or lost anything by a challenge in this round. */
const untouched = (view: GameView) => view.challenge_points.every((p) => p === 0);

/** They break rules and answer without a thought, so they do everything sooner or later. */
export const CARELESS: TestSeat[] = ['Mia', 'Leo', 'Zoe'].map((name) => ({ name, strategy: 'Random' }));

/** A moment in which seat 0 can challenge one card, and the bot who played it then answers as asked. */
export const suspicion = (seats: TestSeat[], answer: 'caught' | 'wrong' | 'gave_in') =>
  moment(CHALLENGES, seats, (view, game) => {
    if (view.phase !== 'play' || view.can_challenge.length !== 1 || view.round > 3 || !untouched(view)) return false;
    const [target] = view.can_challenge;
    const twin = LocalGame.load(game.save());
    twin.act(JSON.stringify({ type: 'challenge', player: 0, target }));
    if (JSON.parse(twin.view(0)).phase === 'answer') twin.bot_act();
    const play = (JSON.parse(twin.view(0)) as GameView).trick.find((p) => p.player === target);
    twin.free();
    if (play?.answer === 'gave_in') return answer === 'gave_in';
    return play?.answer === 'shown' && answer === (play.returned ? 'caught' : 'wrong');
  });

/** A moment in which a bot has challenged seat 0, whose card was allowed or not. */
export const accusation = (seats: TestSeat[], legal: boolean) =>
  moment(
    CHALLENGES,
    seats,
    (view) => view.phase === 'answer' && view.current_player === 0 && untouched(view) && view.trick.find((p) => p.player === 0)?.legal === legal,
    (view) => view.choices.find((c) => c.legal === legal && c.suspicious),
  );

export async function openSave(page: Page, text: string) {
  await page.goto('./play');
  const games = page.getByRole('link', { name: 'Continue', exact: true });
  await expect(page.getByRole('heading', { name: 'Saved games' })).toBeVisible();
  const before = await games.count();
  await page
    .getByLabel('Save file')
    .setInputFiles({ name: 'game.json', mimeType: 'application/json', buffer: Buffer.from(text) });
  // The newest comes first, but reading the file takes a moment.
  await expect(games).toHaveCount(before + 1);
  await games.first().click();
  await page.waitForURL(/\/play\/.+/);
}

/** A person with their own browser. */
export async function person(browser: Browser, name: string, options: BrowserContextOptions = {}) {
  const context = await browser.newContext({ reducedMotion: 'reduce', ...options });
  context.setDefaultTimeout(20_000);
  await context.addInitScript((who) => {
    localStorage.setItem('rage.name', who);
    if (!localStorage.getItem('rage.settings')) {
      localStorage.setItem('rage.settings', '{"speed":"instant"}');
    }
  }, name);
  const page = await context.newPage();
  const urls: string[] = [];
  page.on('request', (r) => urls.push(r.url()));
  const sent: string[] = [];
  page.on('websocket', (ws) => {
    urls.push(ws.url());
    ws.on('framesent', (frame) => sent.push(String(frame.payload)));
  });
  return { page, context, urls, sent };
}

export async function openTable(page: Page, rules: string, seats: number) {
  await page.goto('./online');
  await page.getByText(rules, { exact: true }).first().click();
  await page.getByRole('combobox', { name: 'Seats' }).selectOption(String(seats));
  await page.getByRole('button', { name: 'Start a table' }).click();
  await page.waitForURL(/\/rooms\/.+/);
  return page.url().split('/').at(-1)!;
}

export async function sit(page: Page, code: string) {
  await page.goto(`./rooms/${code}`);
  await page.getByRole('button', { name: 'Take a seat' }).click();
  await expect(page.getByText('(you)')).toBeVisible();
}

export const start = (page: Page) => page.getByRole('button', { name: 'Deal the cards' }).click();
export const mine = (page: Page) => page.locator('[data-part=status][data-mine]').count();
const readyButton = (page: Page) => page.getByRole('button', { name: /^Ready for round/ });
export const over = (page: Page) => page.getByRole('heading', { name: /wins?!?$|share the win/ });
/** Everyone does what is asked of them, once. */
export async function round(pages: Page[]) {
  let moved = false;
  for (const page of pages) {
    if (await readyButton(page).isVisible()) {
      await readyButton(page).click({ timeout: 3000 }).catch(() => {});
      moved = true;
    } else if (await step(page)) moved = true;
  }
  if (!moved) await pages[0].waitForTimeout(30);
}
