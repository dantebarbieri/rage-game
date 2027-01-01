import { readFileSync } from 'node:fs';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { beforeAll, beforeEach, expect, test, vi } from 'vitest';
import { AccountsError } from '@danteb/accounts-client';
import { gameInfo, loadEngine } from '@/lib/engine';
import { clearRound, createGame, currentRound, getScorecard, listScorecards, saveScorecard, setEntry, sheetView } from '@/lib/scorecard';
import { SavedScorecardRoute, SharedScorecardRoute } from '@/routes/saved-scorecard';
import { ScorecardGameRoute, ScorecardSetupRoute } from '@/routes/scorecard';

const mocks = vi.hoisted(() => ({
  account: null as null | { id: string; kind: string; name: string },
  client: { loginUrl: () => '/accounts/login', getHistoryEntry: vi.fn(), api: vi.fn(), start: vi.fn() },
  sharedScorecard: vi.fn(),
  openScorecardShareDialog: vi.fn(),
}));
vi.mock('@/lib/accounts', () => ({
  useAccount: () => ({ client: mocks.client, account: mocks.account, status: 'ready' }),
  useOnline: () => ({ meta: { accounts: true }, unreachable: false, retry: () => {} }),
}));
vi.mock('@danteb/accounts-client/scorecard-share', () => ({
  sharedScorecard: mocks.sharedScorecard,
  openScorecardShareDialog: mocks.openScorecardShareDialog,
}));

const manual = {
  players: [
    { seatId: 's1', name: 'Ann' },
    { seatId: 's2', name: 'Bo' },
  ],
  rounds: [
    {
      scores: { s1: 10, s2: 2 },
      entries: {
        s1: { bid: 0, tricks: 0, bonus: 0, mad: 0, challenge: 0 },
        s2: { bid: 3, tricks: 2, bonus: 1, mad: 0, challenge: 0 },
      },
    },
  ],
  details: { ruleset: 'challenges', scoring: 'miss_costs_five' },
};

function open(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/scorecard" element={<ScorecardSetupRoute />} />
        <Route path="/scorecard/:id" element={<ScorecardGameRoute />} />
        <Route path="/scorecard/history/:id" element={<SavedScorecardRoute />} />
        <Route path="/scorecard/shared" element={<SharedScorecardRoute />} />
      </Routes>
    </MemoryRouter>,
  );
}

beforeAll(() => loadEngine(readFileSync('pkg/rage_wasm_bg.wasm')));
beforeEach(() => {
  Element.prototype.scrollIntoView = () => {};
  vi.clearAllMocks();
  localStorage.removeItem('rage.scorecards');
  mocks.account = { id: 'ann', kind: 'full', name: 'ann' };
});

test('the engine counts the points, and only once both numbers are in', () => {
  let game = createGame(['Ann', 'Bo'], 0, { ...gameInfo().defaults, scoring: 'classic' });
  game = setEntry(game, 0, 's1', { bid: 0 });
  expect(game.rounds[0].scores).toEqual({});
  game = setEntry(game, 0, 's1', { tricks: 0 });
  expect(game.rounds[0].scores).toEqual({ s1: 5 });
  game = setEntry(game, 0, 's1', { mad: 2, challenge: 5 });
  expect(game.rounds[0].scores).toEqual({ s1: 0 });
  expect(currentRound(game)).toBe(0);
});

test('ten rounds end the game, ties share the win, and a cleared round opens it again', () => {
  let game = createGame(['Ann', 'Bo', 'Cy'], 0, gameInfo().defaults);
  game.rounds.forEach((_, r) => {
    for (const seat of ['s1', 's2']) game = setEntry(game, r, seat, { bid: 1, tricks: 1 });
    game = setEntry(game, r, 's3', { bid: 1, tricks: 0 });
  });
  expect(game.result?.winners).toEqual(['s1', 's2']);
  expect(game.result?.standings.map((s) => [s.seatId, s.total, s.place])).toEqual([
    ['s1', 110, 1],
    ['s2', 110, 1],
    ['s3', -50, 3],
  ]);
  game = clearRound(game, 4);
  expect([game.result, game.finishedAt, currentRound(game)]).toEqual([null, null, 4]);
});

test('a saved sheet becomes the score sheet of a game', () => {
  const view = sheetView(manual.players, manual.rounds);
  expect(view.totals).toEqual([10, 2]);
  expect(view.results[0][1]).toEqual({ bid: 3, tricks: 2, bonus: 1, mad: 0, challenge_points: 0, points: 2 });
});

test('a game from the history shows its rules and can be shared', async () => {
  mocks.client.getHistoryEntry.mockResolvedValue({
    manual,
    ended_at: '2026-12-01T19:00:00Z',
    recorded_by: { id: 'bo', name: 'bo' },
  });
  open('/scorecard/history/h1');
  expect(await screen.findByText(/scored by bo.*Challenges/)).toBeInTheDocument();
  await userEvent.click(screen.getByRole('button', { name: 'Share' }));
  await waitFor(() => expect(mocks.openScorecardShareDialog).toHaveBeenCalled());
  const { historyId, request } = mocks.openScorecardShareDialog.mock.calls[0][0];
  expect(historyId).toBe('h1');
  await request('/x', { kind: 'view' }, 'POST');
  expect(mocks.client.api).toHaveBeenCalledWith('/x', { method: 'POST', body: '{"kind":"view"}' });
});

test('someone signed out is asked to sign in, and a game of someone else is not found', async () => {
  mocks.account = null;
  const { unmount } = open('/scorecard/history/h1');
  expect(screen.getByRole('link', { name: 'Sign in' })).toBeInTheDocument();
  expect(mocks.client.getHistoryEntry).not.toHaveBeenCalled();
  unmount();
  mocks.account = { id: 'ann', kind: 'full', name: 'ann' };
  mocks.client.getHistoryEntry.mockRejectedValue(new AccountsError('not_found'));
  open('/scorecard/history/h1');
  expect(await screen.findByRole('alert')).toHaveTextContent('not in your history');
});

test('a shared sheet opens from its link, and says when the link has stopped', async () => {
  mocks.sharedScorecard.mockResolvedValue({
    game: 'rage',
    ended_at: '2026-12-01T19:00:00Z',
    shared_by: { name: 'ann', seat_id: 's1' },
    manual,
  });
  const { unmount } = open('/scorecard/shared#secret');
  expect(await screen.findByRole('heading', { name: 'A game shared by ann' })).toBeInTheDocument();
  expect(mocks.sharedScorecard).toHaveBeenCalledWith('secret');
  expect(screen.queryByRole('button', { name: 'Share' })).toBeNull();
  unmount();
  mocks.sharedScorecard.mockRejectedValue(new AccountsError('share_link_invalid'));
  open('/scorecard/shared#old');
  expect(await screen.findByRole('heading', { name: /does not work any more/ })).toBeInTheDocument();
});

test('a round is entered, counted and followed by the next', async () => {
  open('/scorecard');
  await userEvent.type(screen.getByLabelText('Player 1'), 'Ann');
  await userEvent.type(screen.getByLabelText('Player 2'), 'Bo');
  await userEvent.click(screen.getByLabelText('Challenges'));
  await userEvent.click(screen.getByRole('button', { name: 'Start the scorecard' }));
  const { id, details } = listScorecards()[0];
  expect(details).toEqual({ ...gameInfo().defaults, ruleset: 'challenges' });
  await userEvent.click(screen.getByLabelText('Detailed scoring by default'));
  expect(screen.getByLabelText('Ann, challenge points')).toBeInTheDocument();
  for (const [name, bid, tricks] of [
    ['Ann', '4', '4'],
    ['Bo', '3', '6'],
  ]) {
    await userEvent.selectOptions(screen.getByLabelText(`${name}, bid`), bid);
    await userEvent.selectOptions(screen.getByLabelText(`${name}, tricks won`), tricks);
  }
  expect(getScorecard(id)?.rounds[0].scores).toEqual({ s1: 14, s2: 1 });
  await userEvent.click(screen.getByRole('button', { name: 'Go to round 2' }));
  expect(screen.getByRole('heading', { name: 'Round 2' })).toBeInTheDocument();
});

test('the challenge column is left out of Fair Play', async () => {
  const game = createGame(['Ann', 'Bo'], 0, gameInfo().defaults);
  saveScorecard(game);
  open(`/scorecard/${game.id}`);
  if (!screen.queryByLabelText('Ann, Mad cards')) await userEvent.click(screen.getByLabelText('Detailed scoring by default'));
  expect(screen.getByLabelText('Ann, Mad cards')).toBeInTheDocument();
  expect(screen.queryByLabelText('Ann, challenge points')).toBeNull();
});

test('quick scores are signed and show up without a made bid', async () => {
  localStorage.removeItem('rage.detailed');
  const game = createGame(['Ann', 'Bo'], 0, gameInfo().defaults);
  saveScorecard(game);
  open(`/scorecard/${game.id}`);
  await userEvent.type(screen.getByLabelText('Ann, points'), '-5{Enter}');
  await userEvent.type(screen.getByLabelText('Bo, points'), '0{Enter}');
  const saved = getScorecard(game.id)!;
  expect(sheetView(saved.players, saved.rounds).totals).toEqual([-5, 0]);
});
