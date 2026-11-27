import { useEffect, useRef, useState } from 'react';
import { useApp } from '../app/store';
import { formatBytes } from '../lib/format';
import { datasetHref } from '../lib/router';

/** Title-bar cache indicator with a "Manage cache" popover. */
export function CacheManager() {
  const cache = useApp((s) => s.cache);
  const storage = useApp((s) => s.storage);
  const removeCached = useApp((s) => s.removeCached);
  const clearCache = useApp((s) => s.clearCache);
  const requestPersistence = useApp((s) => s.requestPersistence);
  const refreshCache = useApp((s) => s.refreshCache);
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  const entries = Object.values(cache).sort((a, b) => b.fetchedAt - a.fetchedAt);
  const total = entries.reduce((n, e) => n + e.bytes, 0);

  useEffect(() => {
    if (!open) return;
    void refreshCache();
    const onDown = (e: PointerEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setOpen(false);
    document.addEventListener('pointerdown', onDown);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('pointerdown', onDown);
      document.removeEventListener('keydown', onKey);
    };
  }, [open, refreshCache]);

  return (
    <div className="popover-anchor" ref={ref}>
      <button
        type="button"
        className="btn btn--small"
        aria-expanded={open}
        aria-haspopup="dialog"
        onClick={() => setOpen((o) => !o)}
      >
        Cache: {entries.length === 0 ? 'empty' : `${entries.length} · ${formatBytes(total)}`}
      </button>
      {open && (
        <div className="popover" role="dialog" aria-label="Manage cache">
          <strong>Local cache</strong>
          <p className="muted" style={{ margin: '4px 0 0', fontSize: 13 }}>
            Datasets are stored in this browser
            {storage ? ` (${storage.backend === 'opfs' ? 'private file system' : 'IndexedDB'})` : ''}.{' '}
            {storage?.usage != null && storage.quota != null && (
              <>
                Using {formatBytes(storage.usage)} of {formatBytes(storage.quota)} available.{' '}
              </>
            )}
            {storage?.persisted ? (
              'Storage is persistent.'
            ) : (
              <>
                The browser may evict it under storage pressure.{' '}
                <button type="button" className="btn btn--small btn--ghost" onClick={() => void requestPersistence()}>
                  Make persistent
                </button>
              </>
            )}
          </p>
          {entries.length === 0 ? (
            <p className="muted">Nothing cached yet. Open a dataset and choose Fetch.</p>
          ) : (
            <ul className="cache-list">
              {entries.map((e) => (
                <li key={e.id}>
                  <a className="cache-list__id" href={datasetHref(e.id)} onClick={() => setOpen(false)}>
                    {e.id}
                  </a>
                  <span className="muted num">{formatBytes(e.bytes)}</span>
                  <button
                    type="button"
                    className="btn btn--small btn--danger"
                    aria-label={`Remove ${e.id} from cache`}
                    onClick={() => void removeCached(e.id)}
                  >
                    Remove
                  </button>
                </li>
              ))}
            </ul>
          )}
          {entries.length > 0 && (
            <button
              type="button"
              className="btn btn--small btn--danger"
              onClick={() => {
                if (window.confirm(`Remove all ${entries.length} cached datasets (${formatBytes(total)})?`)) {
                  void clearCache();
                }
              }}
            >
              Clear all
            </button>
          )}
        </div>
      )}
    </div>
  );
}
