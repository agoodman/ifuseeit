import * as Comlink from 'comlink';
import { create } from 'zustand';
import {
  DEFAULT_FILTERS,
  loadCatalog,
  type CatalogEntry,
  type Filters,
  type Sort,
} from '../lib/catalog';
import { cubeUrl } from '../lib/urls';
import { dataWorker } from '../worker/client';
import type { CacheEntry, CubeInfo, Progress, RotationOpts, StorageInfo, StoredResult } from '../worker/types';

type Status<T> =
  | { state: 'idle' }
  | { state: 'busy'; progress: Progress | null }
  | { state: 'ready'; value: T }
  | { state: 'error'; message: string };

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

interface AppState {
  // Catalog
  catalog: Status<{ entries: CatalogEntry[]; byId: Map<string, CatalogEntry>; source: string }>;
  loadCatalog(): Promise<void>;

  // Browse view state survives navigating to a dataset and back.
  filters: Filters;
  sort: Sort;
  layout: 'table' | 'grid';
  setFilters(patch: Partial<Filters>): void;
  setSort(sort: Sort): void;
  setLayout(layout: 'table' | 'grid'): void;

  // Cache
  cache: Record<string, CacheEntry>;
  storage: StorageInfo | null;
  downloads: Record<string, { progress: Progress | null; error: string | null }>;
  refreshCache(): Promise<void>;
  download(entry: CatalogEntry): Promise<void>;
  cancelDownload(id: string): void;
  dismissDownloadError(id: string): void;
  removeCached(id: string): Promise<void>;
  clearCache(): Promise<void>;
  requestPersistence(): Promise<void>;

  // The cube loaded in the worker (one at a time).
  cube: { id: string } & Status<CubeInfo>;
  openCube(id: string): Promise<void>;

  // Rotation analysis for the loaded cube.
  rotation: { id: string } & Status<StoredResult>;
  loadStoredRotation(id: string): Promise<void>;
  fitRotation(opts: RotationOpts): Promise<void>;
}

// Each openCube call takes a token; only the latest call may update `cube`,
// even when an earlier call was for the same id (A → B → A).
let openToken = 0;

export const useApp = create<AppState>()((setState, getState) => ({
  catalog: { state: 'idle' },
  async loadCatalog() {
    if (getState().catalog.state !== 'idle') return;
    setState({ catalog: { state: 'busy', progress: null } });
    try {
      const c = await loadCatalog();
      const byId = new Map(c.entries.map((e) => [e.plateifu, e]));
      setState({ catalog: { state: 'ready', value: { entries: c.entries, byId, source: c.source } } });
    } catch (e) {
      setState({ catalog: { state: 'error', message: message(e) } });
    }
  },

  filters: DEFAULT_FILTERS,
  sort: { key: 'plateifu', dir: 'asc' },
  layout: 'table',
  setFilters: (patch) => setState((s) => ({ filters: { ...s.filters, ...patch } })),
  setSort: (sort) => setState({ sort }),
  setLayout: (layout) => setState({ layout }),

  cache: {},
  storage: null,
  downloads: {},
  async refreshCache() {
    const w = dataWorker();
    const [list, storage] = await Promise.all([w.listCache(), w.storageInfo()]);
    setState({ cache: Object.fromEntries(list.map((e) => [e.id, e])), storage });
  },
  async download(entry) {
    const id = entry.plateifu;
    const existing = getState().downloads[id];
    if (existing && !existing.error) return;
    setState((s) => ({ downloads: { ...s.downloads, [id]: { progress: null, error: null } } }));
    // Ask once for durable storage so the browser doesn't evict cubes.
    navigator.storage?.persist?.().catch(() => undefined);
    try {
      await dataWorker().download(
        id,
        cubeUrl(entry),
        Comlink.proxy((progress: Progress) =>
          setState((s) => ({ downloads: { ...s.downloads, [id]: { progress, error: null } } })),
        ),
      );
      setState((s) => {
        const { [id]: _, ...rest } = s.downloads;
        return { downloads: rest };
      });
      await getState().refreshCache();
    } catch (e) {
      setState((s) => ({ downloads: { ...s.downloads, [id]: { progress: null, error: message(e) } } }));
    }
  },
  cancelDownload(id) {
    void dataWorker().cancelDownload(id);
  },
  dismissDownloadError(id) {
    setState((s) => {
      const { [id]: _, ...rest } = s.downloads;
      return { downloads: rest };
    });
  },
  async removeCached(id) {
    await dataWorker().removeCached(id);
    setState((s) => ({
      cube: s.cube.id === id ? { id: '', state: 'idle' } : s.cube,
      rotation: s.rotation.id === id ? { id: '', state: 'idle' } : s.rotation,
    }));
    await getState().refreshCache();
  },
  async clearCache() {
    await dataWorker().clearCache();
    setState({ cube: { id: '', state: 'idle' }, rotation: { id: '', state: 'idle' } });
    await getState().refreshCache();
  },
  async requestPersistence() {
    await navigator.storage?.persist?.().catch(() => false);
    await getState().refreshCache();
  },

  cube: { id: '', state: 'idle' },
  async openCube(id) {
    const cur = getState().cube;
    if (cur.id === id && (cur.state === 'busy' || cur.state === 'ready')) return;
    const token = ++openToken;
    const latest = () => token === openToken && getState().cube.id === id;
    setState({ cube: { id, state: 'busy', progress: null } });
    try {
      const info = await dataWorker().open(
        id,
        Comlink.proxy((progress: Progress) => {
          if (latest()) setState({ cube: { id, state: 'busy', progress } });
        }),
      );
      if (latest()) setState({ cube: { id, state: 'ready', value: info } });
    } catch (e) {
      if (latest()) setState({ cube: { id, state: 'error', message: message(e) } });
    }
  },

  rotation: { id: '', state: 'idle' },
  async loadStoredRotation(id) {
    // Don't replace a fit in progress or a result already shown for this cube.
    const keep = () => {
      const r = getState().rotation;
      return r.id === id && (r.state === 'busy' || r.state === 'ready');
    };
    if (keep()) return;
    const stored = await dataWorker().storedResult(id);
    if (getState().cube.id !== id || keep()) return;
    setState({ rotation: stored ? { id, state: 'ready', value: stored } : { id, state: 'idle' } });
  },
  async fitRotation(opts) {
    const id = getState().cube.id;
    setState({ rotation: { id, state: 'busy', progress: null } });
    try {
      const stored = await dataWorker().fitRotation(id, opts);
      if (getState().cube.id === id) setState({ rotation: { id, state: 'ready', value: stored } });
    } catch (e) {
      if (getState().cube.id === id) setState({ rotation: { id, state: 'error', message: message(e) } });
    }
  },
}));
