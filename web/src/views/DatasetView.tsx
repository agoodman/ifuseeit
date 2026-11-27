import { useEffect, useState } from 'react';
import { useApp } from '../app/store';
import { AnalysisPanel } from '../components/AnalysisPanel';
import { Explorer } from '../components/Explorer';
import { Thumbnail } from '../components/Thumbnail';
import type { CatalogEntry } from '../lib/catalog';
import { formatBytes, formatDuration, formatNumber } from '../lib/format';
import { cubeUrl, marvinUrl, skyServerUrl, TYPICAL_BYTES } from '../lib/urls';

export function DatasetView({ id }: { id: string }) {
  const catalog = useApp((s) => s.catalog);
  if (catalog.state === 'error') {
    return (
      <div className="alert alert--error" role="alert">
        {catalog.message}
      </div>
    );
  }
  if (catalog.state !== 'ready') return <p className="muted">Loading catalog…</p>;
  const entry = catalog.value.byId.get(id);
  if (!entry) {
    return (
      <div className="alert alert--warn" role="alert">
        No dataset named <span className="mono">{id}</span> is in the catalog.{' '}
        <a href="#/">Browse datasets</a>
      </div>
    );
  }
  return <Dataset entry={entry} />;
}

function Dataset({ entry }: { entry: CatalogEntry }) {
  const id = entry.plateifu;
  // A boolean, so cache refreshes (which create new entry objects) don't re-run the effect.
  const isCached = useApp((s) => id in s.cache);
  const cube = useApp((s) => s.cube);
  const openCube = useApp((s) => s.openCube);
  const loadStoredRotation = useApp((s) => s.loadStoredRotation);

  // Load the cube as soon as it's in the cache.
  useEffect(() => {
    if (isCached) void openCube(id).then(() => loadStoredRotation(id));
  }, [isCached, id, openCube, loadStoredRotation]);

  const info = cube.id === id && cube.state === 'ready' ? cube.value : null;
  return (
    <>
      <HeaderCard entry={entry} />
      <DataCard entry={entry} />
      {info && (
        <>
          <section className="card" aria-labelledby="explorer-title">
            <Explorer key={id} info={info} entry={entry} />
          </section>
          <section className="card" aria-labelledby="analysis-title">
            <AnalysisPanel entry={entry} />
          </section>
        </>
      )}
    </>
  );
}

function HeaderCard({ entry }: { entry: CatalogEntry }) {
  return (
    <section className="card dataset-header" aria-label="Dataset details">
      <Thumbnail entry={entry} />
      <div>
        <h2>{entry.plateifu}</h2>
        <div className="muted">
          MaNGA ID <span className="mono">{entry.mangaid}</span> · {entry.ifuSize}-fiber IFU
          {entry.warn && (
            <>
              {' '}
              ·{' '}
              <span className="badge badge--warn" title="The MaNGA pipeline set non-critical quality flags">
                quality warning
              </span>
            </>
          )}
        </div>
        <dl className="kv">
          <dt>RA, Dec</dt>
          <dd>
            {entry.ra.toFixed(5)}°, {entry.dec >= 0 ? '+' : '−'}
            {Math.abs(entry.dec).toFixed(5)}°
          </dd>
          <dt>Redshift</dt>
          <dd>{entry.z.toFixed(5)}</dd>
          <dt>Axis ratio b/a</dt>
          <dd>{formatNumber(entry.ba, 2)}</dd>
          <dt>Photometric PA</dt>
          <dd>{entry.pa === null ? '–' : `${entry.pa.toFixed(1)}°`}</dd>
          <dt>Half-light radius</dt>
          <dd>{entry.re === null ? '–' : `${entry.re.toFixed(2)}″`}</dd>
          <dt>log M★ / M☉</dt>
          <dd>{formatNumber(entry.logMass, 2)}</dd>
        </dl>
        <div className="links">
          <a href={skyServerUrl(entry)} target="_blank" rel="noreferrer">
            SDSS SkyServer ↗
          </a>
          <a href={marvinUrl(entry)} target="_blank" rel="noreferrer">
            Marvin ↗
          </a>
        </div>
      </div>
    </section>
  );
}

/** Ask the archive for the cube's size before fetching. */
function useRemoteSize(entry: CatalogEntry, skip: boolean): number | null {
  const [size, setSize] = useState<number | null>(null);
  useEffect(() => {
    if (skip) return;
    const ctrl = new AbortController();
    fetch(cubeUrl(entry), { method: 'HEAD', signal: ctrl.signal })
      .then((r) => {
        const n = Number(r.headers.get('content-length'));
        if (r.ok && n > 0) setSize(n);
      })
      .catch(() => undefined);
    return () => ctrl.abort();
  }, [entry, skip]);
  return size;
}

function DataCard({ entry }: { entry: CatalogEntry }) {
  const id = entry.plateifu;
  const cached = useApp((s) => s.cache[id]);
  const dl = useApp((s) => s.downloads[id]);
  const cube = useApp((s) => s.cube);
  const download = useApp((s) => s.download);
  const cancel = useApp((s) => s.cancelDownload);
  const dismiss = useApp((s) => s.dismissDownloadError);
  const removeCached = useApp((s) => s.removeCached);
  const openCube = useApp((s) => s.openCube);
  const remoteSize = useRemoteSize(entry, !!cached);
  const rate = useRate(dl?.progress?.loaded ?? null);

  let body;
  if (dl && !dl.error) {
    const p = dl.progress;
    const pct = p && p.total > 0 ? (100 * p.loaded) / p.total : null;
    const eta = p && rate > 0 && p.total > 0 ? (p.total - p.loaded) / rate : NaN;
    body = (
      <div className="data-row">
        <span>Downloading…</span>
        <div
          className={`progress ${pct === null ? 'progress--indeterminate' : ''}`}
          role="progressbar"
          aria-label="Download progress"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={pct === null ? undefined : Math.round(pct)}
        >
          <div className="progress__bar" style={pct === null ? undefined : { width: `${pct}%` }} />
        </div>
        <span className="num muted">
          {p ? `${formatBytes(p.loaded)}${p.total ? ` of ${formatBytes(p.total)}` : ''}` : 'starting'}
          {rate > 0 && ` · ${formatBytes(rate)}/s`}
          {Number.isFinite(eta) && ` · ${formatDuration(eta)} left`}
        </span>
        <button type="button" className="btn btn--small" onClick={() => cancel(id)}>
          Cancel
        </button>
      </div>
    );
  } else if (dl?.error) {
    body = (
      <div className="data-row">
        <div className="alert alert--error" role="alert" style={{ flex: 1 }}>
          {dl.error}
        </div>
        <button type="button" className="btn btn--primary" onClick={() => void download(entry)}>
          Retry
        </button>
        <button type="button" className="btn btn--ghost" onClick={() => dismiss(id)}>
          Dismiss
        </button>
      </div>
    );
  } else if (cached) {
    const loading = cube.id === id && cube.state === 'busy' ? cube : null;
    const failed = cube.id === id && cube.state === 'error' ? cube : null;
    const ready = cube.id === id && cube.state === 'ready' ? cube.value : null;
    const pct =
      loading?.progress && loading.progress.total > 0
        ? (100 * loading.progress.loaded) / loading.progress.total
        : 0;
    body = (
      <>
        <div className="data-row">
          <span className="badge badge--cached">cached</span>
          <span className="muted num">
            {formatBytes(cached.bytes)} · fetched {new Date(cached.fetchedAt).toLocaleString()}
          </span>
          {ready && (
            <span className="muted num">
              · {ready.nx} × {ready.ny} spaxels × {ready.nchan} channels · loaded in{' '}
              {ready.loadSeconds.toFixed(1)} s
            </span>
          )}
          <span className="titlebar__spacer" />
          <button type="button" className="btn btn--small btn--danger" onClick={() => void removeCached(id)}>
            Remove from cache
          </button>
        </div>
        {loading && (
          <div className="data-row" style={{ marginTop: 10 }}>
            <span>Loading cube… decompressing and parsing</span>
            <div
              className="progress"
              role="progressbar"
              aria-label="Loading progress"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(pct)}
            >
              <div className="progress__bar" style={{ width: `${pct}%` }} />
            </div>
          </div>
        )}
        {failed && (
          <div className="data-row" style={{ marginTop: 10 }}>
            <div className="alert alert--error" role="alert" style={{ flex: 1 }}>
              {failed.message}
            </div>
            <button type="button" className="btn" onClick={() => void openCube(id)}>
              Try again
            </button>
          </div>
        )}
      </>
    );
  } else {
    const size = remoteSize ?? TYPICAL_BYTES[entry.ifuSize] ?? null;
    body = (
      <div className="data-row">
        <span className="muted">
          This dataset isn't cached yet. Fetch the datacube from the SDSS archive to explore and
          analyze it{size ? ` (${remoteSize ? '' : 'about '}${formatBytes(size)})` : ''}.
        </span>
        <span className="titlebar__spacer" />
        <button type="button" className="btn btn--primary" onClick={() => void download(entry)}>
          Fetch{size ? ` (${formatBytes(size)})` : ''}
        </button>
      </div>
    );
  }
  return (
    <section className="card" aria-label="Data">
      <h3 className="card__title">Datacube</h3>
      {body}
    </section>
  );
}

/** Smoothed byte rate (bytes/s) from successive progress values. */
function useRate(loaded: number | null): number {
  const [state, setState] = useState({ t: 0, loaded: 0, rate: 0 });
  useEffect(() => {
    if (loaded === null) return;
    const now = performance.now();
    // eslint-disable-next-line react-hooks/set-state-in-effect
    setState((s) => {
      if (s.t === 0 || loaded < s.loaded) return { t: now, loaded, rate: 0 };
      const dt = (now - s.t) / 1000;
      if (dt < 0.25) return s;
      const inst = (loaded - s.loaded) / dt;
      return { t: now, loaded, rate: s.rate === 0 ? inst : 0.7 * s.rate + 0.3 * inst };
    });
  }, [loaded]);
  return loaded === null ? 0 : state.rate;
}
