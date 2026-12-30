import { mergedSummary } from '@/lib/engine';
import type { GameRow, SimulationConfig, SimulationSummary } from '@/types';
import type { WorkerRequest, WorkerResponse } from '@/worker';

/** Games kept for the list. Statistics always cover every game. */
export const LISTED = 200;

export interface Progress {
  summaries: SimulationSummary[];
  /** The first games of each run, in order. */
  rows: GameRow[][];
  /** Milliseconds of play, without pauses. */
  elapsed: number;
  finished: boolean;
}

export interface SimulationEvents {
  onProgress: (progress: Progress) => void;
  onGame: (text: string) => void;
  onError: (message: string) => void;
}

interface Share {
  tallies: string[];
  rows: GameRow[][];
  elapsed: number;
  finished: boolean;
}

/** One core stays free for the page itself. */
const workerCount = () => Math.max(1, Math.min(6, (navigator.hardwareConcurrency || 2) - 1));

/**
 * Splits batches over several workers. Which worker plays a game never changes
 * it, and their sums are exact, so results do not depend on the split.
 */
export class Simulation {
  private workers: Worker[];
  private shares: Share[] = [];
  private queued = false;

  constructor(
    private events: SimulationEvents,
    count = workerCount(),
  ) {
    this.workers = Array.from({ length: count }, (_, i) => {
      const worker = new Worker(new URL('../worker.ts', import.meta.url), { type: 'module' });
      worker.onmessage = ({ data }: MessageEvent<WorkerResponse>) => this.receive(i, data);
      worker.onerror = () => events.onError('The simulator stopped unexpectedly. Reload the page to start again.');
      return worker;
    });
  }

  start(runs: SimulationConfig[]) {
    this.shares = this.workers.map(() => ({ tallies: [], rows: runs.map(() => []), elapsed: 0, finished: false }));
    this.workers.forEach((w, first) =>
      this.send(w, { type: 'start', runs, first, step: this.workers.length, listed: LISTED }),
    );
  }

  control(type: 'pause' | 'resume' | 'stop') {
    this.workers.forEach((w) => this.send(w, { type }));
  }

  /** Ask for one game as a save. Any worker can play any game. */
  game(run: number, index: number) {
    this.send(this.workers[0], { type: 'game', run, index });
  }

  close() {
    this.workers.forEach((w) => w.terminate());
  }

  private send(worker: Worker, message: WorkerRequest) {
    worker.postMessage(message);
  }

  private receive(from: number, data: WorkerResponse) {
    if (data.type === 'game') return this.events.onGame(data.text);
    if (data.type === 'error') {
      this.control('stop');
      return this.events.onError(data.message);
    }
    const share = this.shares[from];
    share.tallies = data.tallies;
    share.elapsed = data.elapsed;
    share.finished = data.finished;
    data.rows.forEach((rows, run) => share.rows[run].push(...rows));
    if (this.queued) return;
    // Reports from several workers arrive together; one update covers them.
    this.queued = true;
    setTimeout(() => {
      this.queued = false;
      this.report();
    }, 50);
  }

  private report() {
    const shares = this.shares.filter((s) => s.tallies.length > 0);
    if (shares.length === 0) return;
    const runs = shares[0].tallies.map((_, i) => i);
    this.events.onProgress({
      summaries: runs.map((i) => mergedSummary(shares.map((s) => s.tallies[i]))),
      rows: runs.map((i) => shares.flatMap((s) => s.rows[i]).sort((a, b) => a.index - b.index)),
      elapsed: Math.max(...shares.map((s) => s.elapsed)),
      finished: this.shares.every((s) => s.finished),
    });
  }
}
