import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { beforeAll, expect, test, vi } from 'vitest';
import { gameInfo, loadEngine, LocalGame, Replay } from '@/lib/engine';
import { ReplayViewer } from '@/routes/replay';
import { recordReview } from '@/lib/review';
import type { AccountsClient } from '@danteb/accounts-client';

beforeAll(() => loadEngine(readFileSync(path.resolve(import.meta.dirname, '../../pkg/rage_wasm_bg.wasm'))));

test('review compares real moves, opens the seat view and reports only the owner', async () => {
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  const seats = ['Ann', 'Mia'].map(name => ({ name, strategy: 'Steady' }));
  const game = LocalGame.create(gameInfo().defaults, seats, 7);
  expect(new Replay(game.save()).review(0)).toBeNull();
  while (game.view(null).phase !== 'game_over') {
    if (!game.botAct()) game.act({ type: 'continue_to_next_round' });
  }
  const report = vi.fn();
  render(<MemoryRouter initialEntries={['/replay?review']}>
    <ReplayViewer text={game.save()} ownSeat={1} onReview={report} />
  </MemoryRouter>);
  await screen.findByText(/Single-game Elo/);
  expect(screen.getByText(/Deal luck/)).toBeTruthy();
  expect(report).toHaveBeenCalledWith(1, expect.objectContaining({ estimate: expect.any(Object) }));
  fireEvent.change(screen.getByLabelText(/Review seat/), { target: { value: '0' } });
  const [first] = await screen.findAllByRole('button', { name: /See move/ });
  fireEvent.click(first);
  expect(screen.getByLabelText(/See the game as/)).toHaveValue('0');
  expect(screen.getByText(/Next: Ann bids/)).toBeTruthy();
  expect(report).toHaveBeenCalledTimes(1);

  const api = vi.fn().mockRejectedValue(new Error('offline'));
  const client = { api } as unknown as AccountsClient;
  const id = '5e0c3c9e-3d9a-4f0e-9d1c-2f7b8f0f7a11';
  const review = report.mock.calls[0][1];
  await recordReview(client, id, 1, 0, review);
  await recordReview(client, 'unknown', 1, 1, review);
  await recordReview(client, id, 1, 1, { ...review, estimate: null });
  expect(api).not.toHaveBeenCalled();
  await recordReview(client, id, 1, 1, review);
  expect(api).toHaveBeenCalledWith(`/v1/me/reviews/rage/${id}`, {
    method: 'PUT',
    body: JSON.stringify({ seat: 1, version: 'rage-playout-1', decisions: review.decisions.length, ...review.estimate }),
  });
});
