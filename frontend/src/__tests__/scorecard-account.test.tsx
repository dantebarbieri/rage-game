import { readFileSync } from 'node:fs';
import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest';
import { AccountsError } from '@danteb/accounts-client';
import { retryDelays } from '@/components/scorecard-account';
import { ScorecardGameRoute, ScorecardSetupRoute } from '@/routes/scorecard';
import { gameInfo, loadEngine } from '@/lib/engine';
import { createGame, getScorecard, saveScorecard, setEntry, type ManualGame } from '@/lib/scorecard';

const state = vi.hoisted(() => ({
  account: null as null | { id: string; kind: string; name: string },
  status: 'ready',
  client: null as null | Record<string, ReturnType<typeof vi.fn>>,
  unreachable: false,
}));

vi.mock('@/lib/accounts', () => ({
  useAccount: () => ({ client: state.client, account: state.account, status: state.status }),
  useOnline: () => ({ unreachable: state.unreachable }),
}));

function remote(game: ManualGame, statuses: Record<string, string> = {}) {
  return {
    id: 'h1',
    client_id: game.id,
    players: game.players.map((p) => ({
      seat_id: p.seatId,
      name: p.name,
      total: 0,
      place: 1,
      status: statuses[p.seatId] ?? 'open',
      account: null,
      link_expires_at: null,
    })),
  };
}

function makeClient() {
  return {
    loginUrl: vi.fn((op: string) => `/accounts/${op}`),
    saveManualGame: vi.fn(async (sheet: ManualGame) => ({ status: 'stored', game: remote(sheet) })),
    getManualGame: vi.fn(async () => remote(getScorecard(sheetId)!, { s1: 'recorder', s2: 'link_pending' })),
    createClaimLinks: vi.fn(async () => ({
      links: [{ seat_id: 's2', name: 'Bo', url: 'https://games.danteb.com/accounts/manual/claim#t', expires_at: '' }],
    })),
    revokeClaimLinks: vi.fn(async () => ({ revoked: 1 })),
    deleteManualGame: vi.fn(async () => ({ deleted: true })),
  };
}

let sheetId = '';

function finished(): ManualGame {
  let game = createGame(['Ann', 'Bo'], 0, gameInfo().defaults);
  for (let r = 0; r < game.rounds.length; r++) {
    game = setEntry(game, r, 's1', { bid: 1, tricks: 1 });
    game = setEntry(game, r, 's2', { bid: 1, tricks: 0 });
  }
  sheetId = game.id;
  saveScorecard(game);
  return game;
}

function open(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/scorecard" element={<ScorecardSetupRoute />} />
        <Route path="/scorecard/:id" element={<ScorecardGameRoute />} />
      </Routes>
    </MemoryRouter>,
  );
}

beforeAll(() => loadEngine(readFileSync('pkg/rage_wasm_bg.wasm')));
beforeEach(() => {
  localStorage.removeItem('rage.scorecards');
  state.account = { id: 'me', kind: 'full', name: 'dante' };
  state.status = 'ready';
  state.unreachable = false;
  state.client = makeClient();
  retryDelays.ms = [1, 1];
});
afterEach(() => vi.restoreAllMocks());

test('saves a finished sheet with the recorder seat, and again after an edit', async () => {
  const game = finished();
  open(`/scorecard/${game.id}`);
  const user = userEvent.setup();
  await user.selectOptions(screen.getByLabelText('I was'), 's1');
  await user.click(screen.getByRole('button', { name: 'Save to my account' }));
  await screen.findByText(/Saved to your account, as Ann/);
  const [sheet, options] = state.client!.saveManualGame.mock.calls[0];
  expect(options).toEqual({ recorderSeat: 's1' });
  expect(sheet).not.toHaveProperty('account');
  expect(sheet.game).toBe('rage');
  expect(getScorecard(game.id)?.account).toMatchObject({ accountId: 'me', historyId: 'h1', recorderSeat: 's1' });
  expect(getScorecard(game.id)?.account?.pending).toBeUndefined();

  state.client!.saveManualGame.mockResolvedValueOnce({ status: 'updated', game: remote(game) });
  await user.selectOptions(screen.getByLabelText('Ann, tricks won'), '0');
  await waitFor(() => expect(state.client!.saveManualGame).toHaveBeenCalledTimes(2));
  expect(state.client!.saveManualGame.mock.calls[1][0].rounds[9].scores.s1).toBe(-5);
  expect(state.client!.saveManualGame.mock.calls[1][1]).toEqual({ recorderSeat: 's1' });
  await waitFor(() => expect(getScorecard(game.id)?.account?.pending).toBeUndefined());
});

test('retries a save that cannot reach accounts, and shows a refusal', async () => {
  const game = finished();
  state.client!.saveManualGame
    .mockRejectedValueOnce(new AccountsError('network'))
    .mockRejectedValueOnce(new AccountsError('unavailable', undefined, 503));
  open(`/scorecard/${game.id}`);
  const user = userEvent.setup();
  await user.click(screen.getByRole('button', { name: 'Save to my account' }));
  await screen.findByText(/Saved to your account/);
  expect(state.client!.saveManualGame).toHaveBeenCalledTimes(3);

  state.client!.saveManualGame.mockReset();
  state.client!.saveManualGame.mockRejectedValue(new AccountsError('invalid_manual_name', undefined, 422));
  await user.selectOptions(screen.getByLabelText('Bo, tricks won'), '1');
  expect(await screen.findByRole('alert')).toHaveTextContent('Player names must be 1 to 40 characters.');
  expect(state.client!.saveManualGame).toHaveBeenCalledTimes(1);
  expect(getScorecard(game.id)?.rounds[9].scores.s2).toBe(11);
  expect(getScorecard(game.id)?.account?.pending).toBe(true);
});

test('sends, shows and turns off claim links', async () => {
  const game = finished();
  saveScorecard({ ...game, account: { accountId: 'me', historyId: 'h1', recorderSeat: 's1', savedAt: '' } });
  open(`/scorecard/${game.id}`);
  const user = userEvent.setup();
  expect(await screen.findByText('Link sent')).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: /Send links to the other players/ }));
  expect(await screen.findByLabelText('Link for Bo')).toHaveValue('https://games.danteb.com/accounts/manual/claim#t');
  expect(state.client!.createClaimLinks).toHaveBeenCalledWith(game.id);
  await user.click(screen.getByRole('button', { name: /Turn off$/ }));
  await waitFor(() => expect(state.client!.revokeClaimLinks).toHaveBeenCalledWith(game.id, ['s2']));
  await waitFor(() => expect(screen.queryByLabelText('Link for Bo')).not.toBeInTheDocument());
});

test('deleting a saved sheet can delete it from the account too', async () => {
  const game = finished();
  saveScorecard({ ...game, account: { accountId: 'me', historyId: 'h1', recorderSeat: null, savedAt: '' } });
  const confirm = vi.spyOn(window, 'confirm').mockReturnValue(true);
  open('/scorecard');
  const user = userEvent.setup();
  await user.click(screen.getByRole('button', { name: 'Delete this scorecard' }));
  await waitFor(() => expect(getScorecard(game.id)).toBeUndefined());
  expect(state.client!.deleteManualGame).toHaveBeenCalledWith(game.id);
  expect(confirm).toHaveBeenCalledTimes(2);
});

test('a refused delete keeps the sheet here', async () => {
  const game = finished();
  saveScorecard({ ...game, account: { accountId: 'me', historyId: 'h1', recorderSeat: null, savedAt: '' } });
  vi.spyOn(window, 'confirm').mockReturnValue(true);
  state.client!.deleteManualGame.mockRejectedValue(new AccountsError('forbidden', undefined, 403));
  open('/scorecard');
  await userEvent.setup().click(screen.getByRole('button', { name: 'Delete this scorecard' }));
  expect(await screen.findByRole('alert')).toBeInTheDocument();
  expect(getScorecard(game.id)).toBeDefined();
});

test('keeping it only in the account deletes just the local copy', async () => {
  const game = finished();
  saveScorecard({ ...game, account: { accountId: 'me', historyId: 'h1', recorderSeat: null, savedAt: '' } });
  vi.spyOn(window, 'confirm').mockReturnValueOnce(true).mockReturnValueOnce(false);
  open('/scorecard');
  await userEvent.setup().click(screen.getByRole('button', { name: 'Delete this scorecard' }));
  await waitFor(() => expect(getScorecard(game.id)).toBeUndefined());
  expect(state.client!.deleteManualGame).not.toHaveBeenCalled();
});

test('guests are asked to save their account first', async () => {
  state.account = { id: 'g', kind: 'guest', name: 'guest' };
  open(`/scorecard/${finished().id}`);
  expect(screen.getByRole('link', { name: 'Save your account first' })).toHaveAttribute('href', '/accounts/upgrade');
  expect(screen.queryByRole('button', { name: 'Save to my account' })).not.toBeInTheDocument();
});

test('signed-out visitors are asked to sign in', () => {
  state.account = null;
  open(`/scorecard/${finished().id}`);
  expect(screen.getByRole('link', { name: 'Sign in' })).toHaveAttribute('href', '/accounts/login');
});

test('without accounts the sheet shows nothing about them', async () => {
  state.client = null;
  const game = finished();
  open(`/scorecard/${game.id}`);
  expect(screen.queryByText('Your account')).not.toBeInTheDocument();
  await act(async () => {});
  state.client = makeClient();
  state.unreachable = true;
  open(`/scorecard/${game.id}`);
  expect(screen.queryByText('Your account')).not.toBeInTheDocument();
});
