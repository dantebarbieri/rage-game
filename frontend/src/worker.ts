import { Batch, errorText, loadEngine } from '@/lib/engine';
import type { GameRow, SimulationConfig } from '@/types';

export type WorkerRequest =
  | { type: 'start'; runs: SimulationConfig[]; first: number; step: number; listed: number }
  | { type: 'pause' | 'resume' | 'stop' }
  | { type: 'game'; run: number; index: number };

export type WorkerResponse =
  | { type: 'progress'; tallies: string[]; rows: GameRow[][]; elapsed: number; finished: boolean }
  | { type: 'game'; text: string }
  | { type: 'error'; message: string };

const post = (message: WorkerResponse) => self.postMessage(message);
const ready = loadEngine();

/** Compute this long before looking at messages, so pause and stop feel instant. */
const SLICE_MS = 40;
const REPORT_MS = 150;

let batches: Batch[] = [];
let pending: GameRow[][] = [];
let listed = 0;
let elapsed = 0;
let reported = 0;
let state: 'idle' | 'running' | 'paused' = 'idle';
let ticket = 0;

function report(finished: boolean) {
  reported = performance.now();
  post({ type: 'progress', tallies: batches.map((b) => b.tally()), rows: pending, elapsed, finished });
  pending = batches.map(() => []);
}

function tick(mine: number) {
  if (mine !== ticket || state !== 'running') return;
  try {
    const start = performance.now();
    while (performance.now() - start < SLICE_MS) {
      if (batches.every((b) => b.finished)) break;
      batches.forEach((batch, i) => {
        if (batch.finished) return;
        const row = batch.run();
        if (row.index < listed) pending[i].push(row);
      });
    }
    elapsed += performance.now() - start;
    const finished = batches.every((b) => b.finished);
    if (finished || performance.now() - reported > REPORT_MS) report(finished);
    if (finished) state = 'idle';
    else setTimeout(() => tick(mine), 0);
  } catch (error) {
    state = 'idle';
    post({ type: 'error', message: errorText(error) });
  }
}

self.onmessage = async ({ data }: MessageEvent<WorkerRequest>) => {
  try {
    await ready;
    switch (data.type) {
      case 'start':
        batches.forEach((b) => b.free());
        batches = data.runs.map((config) => new Batch(config, data.first, data.step));
        pending = batches.map(() => []);
        listed = data.listed;
        elapsed = 0;
        reported = performance.now();
        state = 'running';
        ticket += 1;
        tick(ticket);
        break;
      case 'pause':
        if (state === 'running') {
          state = 'paused';
          report(false);
        }
        break;
      case 'resume':
        if (state === 'paused') {
          state = 'running';
          ticket += 1;
          tick(ticket);
        }
        break;
      case 'stop':
        if (state !== 'idle') {
          state = 'idle';
          report(true);
        }
        break;
      case 'game':
        post({ type: 'game', text: batches[data.run].game(data.index) });
        break;
    }
  } catch (error) {
    state = 'idle';
    post({ type: 'error', message: errorText(error) });
  }
};
