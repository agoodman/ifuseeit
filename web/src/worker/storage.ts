/**
 * Blob storage for cached cubes. Prefers the Origin Private File System
 * (streamed writes through sync access handles, worker-only); falls back to
 * Blobs in IndexedDB where OPFS isn't available.
 */
import { createStore, del, get, keys, set } from 'idb-keyval';

export interface BlobWriter {
  write(chunk: Uint8Array): void | Promise<void>;
  close(): Promise<void>;
  abort(): Promise<void>;
}

export interface BlobStorage {
  readonly kind: 'opfs' | 'indexeddb';
  writer(id: string): Promise<BlobWriter>;
  reader(id: string): Promise<ReadableStream<Uint8Array>>;
  remove(id: string): Promise<void>;
  list(): Promise<string[]>;
}

const fileName = (id: string) => `${id}.fits.gz`;

class OpfsStorage implements BlobStorage {
  readonly kind = 'opfs';
  private dir: Promise<FileSystemDirectoryHandle>;

  constructor() {
    this.dir = navigator.storage
      .getDirectory()
      .then((root) => root.getDirectoryHandle('cubes', { create: true }));
  }

  async writer(id: string): Promise<BlobWriter> {
    const dir = await this.dir;
    const handle = await dir.getFileHandle(fileName(id), { create: true });
    const access = await handle.createSyncAccessHandle();
    access.truncate(0);
    let offset = 0;
    return {
      write(chunk) {
        offset += access.write(chunk, { at: offset });
      },
      async close() {
        access.flush();
        access.close();
      },
      async abort() {
        access.close();
        await dir.removeEntry(fileName(id)).catch(() => undefined);
      },
    };
  }

  async reader(id: string): Promise<ReadableStream<Uint8Array>> {
    const dir = await this.dir;
    const file = await (await dir.getFileHandle(fileName(id))).getFile();
    return file.stream();
  }

  async remove(id: string): Promise<void> {
    const dir = await this.dir;
    await dir.removeEntry(fileName(id)).catch(() => undefined);
  }

  async list(): Promise<string[]> {
    const dir = await this.dir;
    const ids: string[] = [];
    // `keys()` is available on directory handles in all OPFS browsers.
    for await (const name of (dir as unknown as { keys(): AsyncIterable<string> }).keys()) {
      if (name.endsWith('.fits.gz')) ids.push(name.slice(0, -'.fits.gz'.length));
    }
    return ids;
  }
}

class IdbStorage implements BlobStorage {
  readonly kind = 'indexeddb';
  private store = createStore('ifu-see-it-blobs', 'cubes');

  async writer(id: string): Promise<BlobWriter> {
    const parts: Uint8Array[] = [];
    return {
      write: (chunk) => {
        parts.push(chunk);
      },
      close: async () => {
        await set(id, new Blob(parts as BlobPart[]), this.store);
      },
      abort: async () => {
        parts.length = 0;
      },
    };
  }

  async reader(id: string): Promise<ReadableStream<Uint8Array>> {
    const blob = await get<Blob>(id, this.store);
    if (!blob) throw new Error(`${id} is not in the cache`);
    return blob.stream();
  }

  async remove(id: string): Promise<void> {
    await del(id, this.store);
  }

  async list(): Promise<string[]> {
    return (await keys(this.store)).map(String);
  }
}

async function opfsWorks(): Promise<boolean> {
  try {
    if (!navigator.storage?.getDirectory) return false;
    const root = await navigator.storage.getDirectory();
    const probe = await root.getFileHandle('.probe', { create: true });
    if (typeof probe.createSyncAccessHandle !== 'function') return false;
    const h = await probe.createSyncAccessHandle();
    h.close();
    await root.removeEntry('.probe');
    return true;
  } catch {
    return false;
  }
}

let storage: Promise<BlobStorage> | null = null;

export function blobStorage(): Promise<BlobStorage> {
  storage ??= opfsWorks().then((ok) => (ok ? new OpfsStorage() : new IdbStorage()));
  return storage;
}
