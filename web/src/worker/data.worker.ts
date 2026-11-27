/**
 * The data worker: downloads, the local cache, decompressing and parsing
 * cubes, and running analyses. Everything heavy happens here so the UI
 * thread never blocks.
 */
import * as Comlink from 'comlink';
import { createStore, del, entries, get, set } from 'idb-keyval';
import { Cube, CubeLoader, initWasm, version } from '../wasm';
import { blobStorage } from './storage';
import type {
  CacheEntry,
  CubeInfo,
  Progress,
  RotationOpts,
  RotationResult,
  StorageInfo,
  StoredResult,
} from './types';

const metaStore = createStore('ifu-see-it', 'cache');
const resultStore = createStore('ifu-see-it-results', 'rotation');

type ProgressFn = (p: Progress) => void;

const downloads = new Map<string, AbortController>();
let current: { id: string; cube: Cube } | null = null;
/** Bumped by every `open`; a load that finishes after a newer one started is discarded. */
let openGeneration = 0;

/** Calls `fn` at most every `ms`, plus once at the end via `flush`. */
function throttle(fn: ProgressFn, ms = 100) {
  let last = 0;
  let pending: Progress | null = null;
  return {
    update(p: Progress) {
      pending = p;
      const now = performance.now();
      if (now - last >= ms) {
        last = now;
        fn(p);
        pending = null;
      }
    },
    flush() {
      if (pending) fn(pending);
    },
  };
}

async function readAll(
  stream: ReadableStream<Uint8Array>,
  onChunk: (chunk: Uint8Array) => void | Promise<void>,
): Promise<void> {
  const reader = stream.getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return;
    await onChunk(value);
  }
}

/** The loaded cube, which must be the dataset the caller expects. */
function requireCube(id: string): Cube {
  if (!current) throw new Error('No cube is loaded.');
  if (current.id !== id) throw new Error(`${id} is not the loaded cube (${current.id} is).`);
  return current.cube;
}

const api = {
  async version(): Promise<string> {
    await initWasm();
    return version();
  },

  // ---- cache --------------------------------------------------------------

  async listCache(): Promise<CacheEntry[]> {
    const storage = await blobStorage();
    const [metas, blobs] = await Promise.all([
      entries<string, CacheEntry>(metaStore),
      storage.list(),
    ]);
    const stored = new Set(blobs);
    const out: CacheEntry[] = [];
    for (const [id, entry] of metas) {
      if (stored.has(id)) out.push(entry);
      else await del(id, metaStore); // blob was cleared by the browser
    }
    // Blobs without metadata are interrupted downloads.
    for (const id of blobs) {
      if (!metas.some(([k]) => k === id) && !downloads.has(id)) await storage.remove(id);
    }
    return out;
  },

  async storageInfo(): Promise<StorageInfo> {
    const storage = await blobStorage();
    const est = await navigator.storage?.estimate?.().catch(() => undefined);
    const persisted = (await navigator.storage?.persisted?.().catch(() => false)) ?? false;
    return {
      usage: est?.usage ?? null,
      quota: est?.quota ?? null,
      persisted,
      backend: storage.kind,
    };
  },

  async download(id: string, url: string, onProgress: ProgressFn): Promise<CacheEntry> {
    if (downloads.has(id)) throw new Error(`${id} is already downloading.`);
    const controller = new AbortController();
    downloads.set(id, controller);
    const storage = await blobStorage();
    const progress = throttle(onProgress);
    let writer: Awaited<ReturnType<typeof storage.writer>> | null = null;
    try {
      const res = await fetch(url, { signal: controller.signal });
      if (!res.ok || !res.body) {
        throw new Error(
          res.status === 404 ? 'The archive has no cube at this address.' : `Download failed (HTTP ${res.status}).`,
        );
      }
      const total = Number(res.headers.get('content-length')) || 0;
      writer = await storage.writer(id);
      let loaded = 0;
      await readAll(res.body, async (chunk) => {
        await writer!.write(chunk);
        loaded += chunk.byteLength;
        progress.update({ loaded, total });
      });
      progress.flush();
      await writer.close();
      writer = null;
      const entry: CacheEntry = { id, url, bytes: loaded, fetchedAt: Date.now(), lastOpened: null };
      await set(id, entry, metaStore);
      return entry;
    } catch (e) {
      await writer?.abort();
      if (controller.signal.aborted) throw new Error('Download cancelled.', { cause: e });
      throw e instanceof Error ? e : new Error(String(e), { cause: e });
    } finally {
      downloads.delete(id);
    }
  },

  cancelDownload(id: string): void {
    downloads.get(id)?.abort();
  },

  async removeCached(id: string): Promise<void> {
    const storage = await blobStorage();
    if (current?.id === id) {
      current.cube.free();
      current = null;
    }
    await Promise.all([storage.remove(id), del(id, metaStore), del(id, resultStore)]);
  },

  async clearCache(): Promise<void> {
    const ids = (await api.listCache()).map((e) => e.id);
    for (const id of ids) await api.removeCached(id);
  },

  // ---- cubes --------------------------------------------------------------

  /** Decompress and parse a cached cube; it becomes the current cube. */
  async open(id: string, onProgress: ProgressFn): Promise<CubeInfo> {
    const generation = ++openGeneration;
    const superseded = () => new Error(`Opening ${id} was superseded by a newer open.`);
    await initWasm();
    const entry = await get<CacheEntry>(id, metaStore);
    if (!entry) throw new Error(`${id} is not in the cache.`);
    const start = performance.now();
    const storage = await blobStorage();
    const compressed = await storage.reader(id);
    const progress = throttle(onProgress);
    let read = 0;
    const counter = new TransformStream<Uint8Array, Uint8Array>({
      transform(chunk, ctrl) {
        read += chunk.byteLength;
        progress.update({ loaded: read, total: entry.bytes });
        ctrl.enqueue(chunk);
      },
    });
    const loader = new CubeLoader();
    try {
      const raw = compressed
        .pipeThrough(counter)
        .pipeThrough(new DecompressionStream('gzip') as unknown as TransformStream<Uint8Array, Uint8Array>);
      await readAll(raw, (chunk) => {
        // Stop early rather than decompress a cube nobody will look at.
        if (generation !== openGeneration) throw superseded();
        loader.push(chunk);
      });
    } catch (e) {
      loader.free();
      throw new Error(`Could not read the cube: ${e instanceof Error ? e.message : String(e)}`, { cause: e });
    }
    progress.flush();
    // finish() consumes the loader.
    const cube = loader.finish();
    if (generation !== openGeneration) {
      // The UI has moved on to another dataset; keep the newer cube.
      cube.free();
      throw superseded();
    }
    current?.cube.free();
    current = { id, cube };
    await set(id, { ...entry, lastOpened: Date.now() }, metaStore);
    const wave = new Float64Array(cube.wavelengths());
    const integrated = new Float32Array(cube.integratedSpectrum());
    const image = new Float32Array(cube.image());
    const info: CubeInfo = {
      id,
      nx: cube.nx,
      ny: cube.ny,
      nchan: cube.nchan,
      wave,
      integrated,
      image,
      meta: cube.meta(),
      wcs: cube.wcs(),
      loadSeconds: (performance.now() - start) / 1000,
    };
    return Comlink.transfer(info, [wave.buffer, integrated.buffer, image.buffer]);
  },

  /** Channel image (mean over `ch ± window`), `[y][x]`, NaN where empty. */
  slice(id: string, ch: number, window: number): Float32Array {
    const values = new Float32Array(requireCube(id).slice(ch, window));
    return Comlink.transfer(values, [values.buffer]);
  },

  spaxelSpectrum(id: string, x: number, y: number): Float32Array {
    const values = new Float32Array(requireCube(id).spaxelSpectrum(x, y));
    return Comlink.transfer(values, [values.buffer]);
  },

  // ---- analysis -----------------------------------------------------------

  async fitRotation(id: string, opts: RotationOpts): Promise<StoredResult> {
    const cube = requireCube(id);
    const start = performance.now();
    const result = cube.fitRotation(opts) as RotationResult;
    const stored: StoredResult = {
      id,
      version: version(),
      opts,
      result,
      computedAt: Date.now(),
      seconds: (performance.now() - start) / 1000,
    };
    await set(id, stored, resultStore);
    return stored;
  },

  /** The last rotation result for a dataset, if computed by this library version. */
  async storedResult(id: string): Promise<StoredResult | null> {
    await initWasm();
    const stored = await get<StoredResult>(id, resultStore);
    return stored && stored.version === version() ? stored : null;
  },
};

export type DataWorkerApi = typeof api;

Comlink.expose(api);
