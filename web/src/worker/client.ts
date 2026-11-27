import * as Comlink from 'comlink';
import type { DataWorkerApi } from './data.worker';

let remote: Comlink.Remote<DataWorkerApi> | null = null;

/** The shared data worker. Created lazily on first use. */
export function dataWorker(): Comlink.Remote<DataWorkerApi> {
  if (!remote) {
    const worker = new Worker(new URL('./data.worker.ts', import.meta.url), { type: 'module' });
    remote = Comlink.wrap<DataWorkerApi>(worker);
  }
  return remote;
}
