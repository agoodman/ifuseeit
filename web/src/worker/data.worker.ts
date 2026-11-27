import * as Comlink from 'comlink';
import { initWasm, version } from '../wasm';

const api = {
  async version(): Promise<string> {
    await initWasm();
    return version();
  },
};

export type DataWorkerApi = typeof api;

Comlink.expose(api);
