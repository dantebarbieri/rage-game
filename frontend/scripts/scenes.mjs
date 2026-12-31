// The moments worth looking at, reached with real games.
import { accusation, BOTS, CHALLENGES, CARELESS, lastOfActions, main, moment, openSave, settings, suspicion, tapCard, YOU } from '../e2e/helpers.ts';

const table = (n) => [YOU, ...BOTS.slice(0, n - 1)];
const turn = (v) => v.phase === 'play' && v.current_player === 0;
const cache = new Map();
const at = (rules, n, fits, play) => {
  const key = `${n}${fits}`;
  return () => {
    if (!cache.has(key)) cache.set(key, moment(rules, table(n), fits, play));
    return cache.get(key);
  };
};
const once = (find) => {
  let save;
  return () => (save ??= find());
};
const suspected = once(() => suspicion(table(4), 'wrong'));
const gaveIn = once(() => suspicion([YOU, ...CARELESS], 'gave_in'));
const accused = once(() => accusation(table(4), false));
const accused8 = once(() => accusation(table(8), true));
const slow = { speed: 'slow', wait: true };
const open = async (page, save, options = slow) => {
  await settings(page, options);
  await openSave(page, save());
};
const follow = (n) => at({}, n, (v) => turn(v) && v.round === 0 && v.tricks.length === 1 && v.trick.length === n - 1 && v.choices.length > 0 && v.choices.length < v.hand.length - 2);
const wild = at({}, 4, (v) => turn(v) && v.round < 3 && v.led && v.trump && v.trump !== v.led && v.hand.includes('Wild') && v.choices.some((c) => c.card === 'Wild' && c.named.color !== v.led));
const lie = at(CHALLENGES, 4, (v) => turn(v) && v.round < 2 && v.led && v.choices.some((c) => !c.legal && /^\d/.test(c.card)));
const suspect = at(CHALLENGES, 4, (v) => v.round < 2 && v.phase === 'play' && v.can_challenge.length === 1);
const window_ = at(CHALLENGES, 8, (v) => v.round < 2 && v.phase === 'challenge_window' && v.can_challenge.length > 1);
const last = (n) => at({}, n, (v) => turn(v) && v.round === 1 && v.trick.length === n - 1 && v.tricks.length === 2);
const ending = at({}, 8, (v) => turn(v) && v.round === 9 && v.trick.length === 7);
const roundEnd = at({}, 4, (v) => turn(v) && v.round === 3 && v.hand.length === 1 && v.trick.length === 3);

const playFirst = async (page) => {
  await page.locator('.hand-card[data-state=playable]').first().click({ position: { x: 12, y: 24 } });
  await main(page, /^(Play|Choose)$/).click();
};
const goto = (path) => async (page) => {
  await page.goto(path);
  await page.getByRole('heading', { level: 1 }).waitFor();
};

const stakes = at({}, 4, (v) => turn(v) && v.trump === 'purple' && v.led === 'orange' && v.trick.some((p) => p.card === 'Mad' || p.card === 'Bonus'));
const call = async (page, part) => {
  await open(page, wild);
  await tapCard(page, 'Wild');
  await main(page, 'Choose').click();
  const colors = page.getByRole('dialog').locator('button').filter({ hasText: /^(Red|Blue|Green|Yellow|Orange|Purple)/ });
  await (part ? colors.filter({ hasText: part }) : colors.filter({ hasNotText: /trump|led/ })).first().click();
};

const blank = (action_tricks) => async (page) => {
  await open(page, () => lastOfActions({ action_tricks }, table(4)));
  await page.locator('.hand-card[data-card=Out], .hand-card[data-card=Bonus], .hand-card[data-card=Mad], .hand-card[data-card=Change]').first().click({ position: { x: 12, y: 24 } });
  await main(page, 'Play').click();
  await page.getByRole('button', { name: 'Go on' }).waitFor();
};

export const SCENES = {
  'blank-first': { run: blank('first_card') },
  'blank-nobody': { run: blank('nobody') },
  'bid-nobody': { run: (page) => open(page, () => moment({ action_tricks: 'nobody' }, table(4), (v) => v.phase === 'bid' && v.current_player === 0 && v.leader === 2)) },
  home: { run: goto('./'), full: true },
  setup: { run: goto('./play') },
  'setup-full': { run: async (page) => { await goto('./play')(page); await page.getByText('More options').click(); }, full: true },
  rules: { run: goto('./rules'), full: true },
  simulator: { run: goto('./simulator'), full: true },
  online: { run: goto('./online'), full: true },
  bid4: { run: async (page) => { await open(page, at({}, 4, (v) => v.phase === 'bid' && v.current_player === 0 && v.trick.length === 0 && v.bids[3] !== null)); await page.getByRole('button', { name: 'Bid 3', exact: true }).click(); } },
  bid8: { run: async (page) => open(page, at({}, 8, (v) => v.phase === 'bid' && v.current_player === 0 && v.bids[5] !== null)) },
  play2: { run: (page) => open(page, follow(2)) },
  play4: { run: (page) => open(page, follow(4)) },
  play8: { run: (page) => open(page, follow(8)) },
  blocked: { run: async (page) => { await open(page, follow(4)); await page.locator('.hand-card[data-state=blocked]').first().click({ position: { x: 12, y: 24 } }); } },
  won8: { run: async (page) => { await open(page, last(8)); await playFirst(page); await page.getByRole('button', { name: 'Go on' }).waitFor(); } },
  won2: { run: async (page) => { await open(page, last(2)); await playFirst(page); await page.getByRole('button', { name: 'Go on' }).waitFor(); } },
  wild: { run: async (page) => { await open(page, wild); await tapCard(page, 'Wild'); await main(page, 'Choose').click(); } },
  numbers: { run: (page) => call(page, 'trump') },
  'numbers-led': { run: (page) => call(page, 'led') },
  'numbers-off': { run: (page) => call(page, null) },
  stakes: { run: (page) => open(page, stakes) },
  lie: { run: async (page) => { await open(page, lie); await page.locator('.hand-card[data-state=blocked]').first().click({ position: { x: 12, y: 24 } }); await main(page, 'Play').click(); } },
  suspect: { run: (page) => open(page, suspect) },
  accuse: { run: async (page) => { await open(page, suspect); await page.getByRole('button', { name: /^Challenge / }).click(); } },
  asked: { run: (page) => open(page, accused) },
  asked8: { run: (page) => open(page, accused8) },
  deciding: { run: async (page) => { await open(page, suspected); await page.getByRole('button', { name: /^Challenge / }).click(); await page.getByRole('dialog').getByRole('button', { name: 'Challenge' }).click(); } },
  seen: { run: async (page) => { await SCENES.deciding.run(page); await page.getByRole('dialog', { name: /hand/ }).waitFor(); } },
  verdict: { run: async (page) => { await open(page, gaveIn); await page.getByRole('button', { name: /^Challenge / }).click(); await page.getByRole('dialog').getByRole('button', { name: 'Challenge' }).click(); await page.getByText(/gave in/).first().waitFor(); } },
  window: { run: (page) => open(page, window_) },
  round: { run: async (page) => { await open(page, roundEnd); await playFirst(page); await page.getByRole('button', { name: 'Go on' }).click(); await page.getByRole('heading', { name: /is over/ }).waitFor(); }, full: true },
  over: { run: async (page) => { await open(page, ending); await playFirst(page); await page.getByRole('button', { name: 'Go on' }).click(); await page.getByRole('heading', { name: /win/ }).waitFor(); }, full: true },
  scores: { run: async (page) => { await open(page, ending); await page.getByRole('button', { name: 'Scores' }).click(); } },
  options: { run: async (page) => { await open(page, ending); await page.getByRole('button', { name: 'Options' }).click(); } },
  news: { run: async (page) => { await open(page, at({}, 4, (v) => turn(v) && v.round < 2 && v.choices.some((c) => c.card === 'Change' && c.legal))); await tapCard(page, 'Change'); await main(page, 'Play').click(); await page.locator('[data-part=news]').waitFor(); } },
  replay: { run: async (page) => { await open(page, ending); await playFirst(page); await page.getByRole('button', { name: 'Go on' }).click(); await page.getByRole('button', { name: 'Watch the replay' }).click(); await page.getByRole('slider').fill('40'); }, full: true },
};
