import { useVirtualizer } from '@tanstack/react-virtual';
import { useDeferredValue, useEffect, useMemo, useRef, useState } from 'react';
import { useApp } from '../app/store';
import { Thumbnail } from '../components/Thumbnail';
import {
  filterEntries,
  IFU_SIZES,
  sortEntries,
  type CatalogEntry,
  type SortKey,
} from '../lib/catalog';
import { formatNumber } from '../lib/format';
import { datasetHref, markOpenedFromBrowse } from '../lib/router';

const COLUMNS: { key: SortKey; label: string; optional?: boolean; title?: string }[] = [
  { key: 'plateifu', label: 'Plate-IFU' },
  { key: 'mangaid', label: 'MaNGA ID', optional: true },
  { key: 'ra', label: 'RA °', optional: true },
  { key: 'dec', label: 'Dec °', optional: true },
  { key: 'z', label: 'z' },
  { key: 'ifuSize', label: 'Fibers' },
  { key: 'ba', label: 'b/a', title: 'Photometric axis ratio' },
  { key: 'logMass', label: 'log M★', optional: true, title: 'log10 stellar mass (M☉), NSA' },
];

export function BrowseView() {
  const catalog = useApp((s) => s.catalog);
  const filters = useApp((s) => s.filters);
  const sort = useApp((s) => s.sort);
  const layout = useApp((s) => s.layout);
  const cache = useApp((s) => s.cache);
  const setFilters = useApp((s) => s.setFilters);
  const setSort = useApp((s) => s.setSort);
  const setLayout = useApp((s) => s.setLayout);
  const [hovered, setHovered] = useState<CatalogEntry | null>(null);
  const deferredFilters = useDeferredValue(filters);

  const all = catalog.state === 'ready' ? catalog.value.entries : null;
  const rows = useMemo(() => {
    if (!all) return [];
    return sortEntries(filterEntries(all, deferredFilters, (id) => id in cache), sort);
  }, [all, deferredFilters, sort, cache]);

  if (catalog.state === 'error') {
    return (
      <div className="alert alert--error" role="alert">
        <strong>Couldn't load the dataset catalog.</strong> {catalog.message}
      </div>
    );
  }
  if (!all) return <p className="muted">Loading catalog…</p>;
  // With nothing hovered, preview the first row.
  const preview = hovered ?? rows[0] ?? null;

  const toggleSize = (n: number) =>
    setFilters({
      ifuSizes: filters.ifuSizes.includes(n)
        ? filters.ifuSizes.filter((s) => s !== n)
        : [...filters.ifuSizes, n],
    });
  const parseZ = (v: string) => (v.trim() === '' || Number.isNaN(Number(v)) ? null : Number(v));

  return (
    <div className="browse">
      <section aria-label="Datasets">
        <div className="toolbar">
          <label className="toolbar__search">
            <span className="visually-hidden">Search datasets</span>
            <input
              className="input"
              type="search"
              placeholder="Search plate-IFU or MaNGA ID"
              value={filters.query}
              onChange={(e) => setFilters({ query: e.target.value })}
            />
          </label>
          <div className="field" role="group" aria-label="IFU size">
            Fibers
            {IFU_SIZES.map((n) => (
              <button
                key={n}
                type="button"
                className="chip"
                aria-pressed={filters.ifuSizes.includes(n)}
                onClick={() => toggleSize(n)}
              >
                {n}
              </button>
            ))}
          </div>
          <label className="field">
            z from
            <input
              className="input input--narrow"
              inputMode="decimal"
              aria-label="Minimum redshift"
              placeholder="0"
              defaultValue={filters.zMin ?? ''}
              onChange={(e) => setFilters({ zMin: parseZ(e.target.value) })}
            />
            to
            <input
              className="input input--narrow"
              inputMode="decimal"
              aria-label="Maximum redshift"
              placeholder="0.15"
              defaultValue={filters.zMax ?? ''}
              onChange={(e) => setFilters({ zMax: parseZ(e.target.value) })}
            />
          </label>
          <label className="field">
            <input
              type="checkbox"
              checked={filters.likelyDisk}
              onChange={(e) => setFilters({ likelyDisk: e.target.checked })}
            />
            Inclined (b/a &lt; 0.8)
          </label>
          <label className="field">
            <input
              type="checkbox"
              checked={filters.cachedOnly}
              onChange={(e) => setFilters({ cachedOnly: e.target.checked })}
            />
            Cached only
          </label>
          <div className="segmented" role="group" aria-label="Layout">
            <button type="button" aria-pressed={layout === 'table'} onClick={() => setLayout('table')}>
              Table
            </button>
            <button type="button" aria-pressed={layout === 'grid'} onClick={() => setLayout('grid')}>
              Grid
            </button>
          </div>
        </div>
        <p className="result-count" aria-live="polite">
          Showing {rows.length.toLocaleString()} of {all.length.toLocaleString()} MaNGA DR17 galaxies
        </p>
        {rows.length === 0 ? (
          <div className="alert">No datasets match these filters.</div>
        ) : layout === 'table' ? (
          <Table
            rows={rows}
            cache={cache}
            sortKey={sort.key}
            sortDir={sort.dir}
            onSort={(key) =>
              setSort({ key, dir: sort.key === key && sort.dir === 'asc' ? 'desc' : 'asc' })
            }
            onHover={setHovered}
          />
        ) : (
          <Grid rows={rows} cache={cache} onHover={setHovered} />
        )}
      </section>
      <Preview entry={preview} cached={!!preview && preview.plateifu in cache} />
    </div>
  );
}

interface ListProps {
  rows: CatalogEntry[];
  cache: Record<string, unknown>;
  onHover(e: CatalogEntry | null): void;
}

function Table({
  rows,
  cache,
  sortKey,
  sortDir,
  onSort,
  onHover,
}: ListProps & { sortKey: SortKey; sortDir: 'asc' | 'desc'; onSort(key: SortKey): void }) {
  const parent = useRef<HTMLDivElement>(null);
  // eslint-disable-next-line react-hooks/incompatible-library
  const virt = useVirtualizer({
    count: rows.length,
    getScrollElement: () => parent.current,
    estimateSize: () => 36,
    overscan: 12,
  });
  return (
    <div className="table" role="table" aria-label="MaNGA datasets" aria-rowcount={rows.length + 1}>
      <div className="table__head" role="row">
        {COLUMNS.map((c) => (
          <div
            key={c.key}
            role="columnheader"
            className={c.optional ? 'col-optional' : undefined}
            aria-sort={sortKey === c.key ? (sortDir === 'asc' ? 'ascending' : 'descending') : 'none'}
          >
            <button type="button" title={c.title} onClick={() => onSort(c.key)}>
              {c.label}
              {sortKey === c.key ? (sortDir === 'asc' ? ' ▲' : ' ▼') : ''}
            </button>
          </div>
        ))}
        <div role="columnheader" className="col-optional">
          Status
        </div>
      </div>
      <div className="table__body" ref={parent} onMouseLeave={() => onHover(null)}>
        <div style={{ height: virt.getTotalSize(), position: 'relative' }} role="rowgroup">
          {virt.getVirtualItems().map((item) => {
            const e = rows[item.index]!;
            return (
              <a
                key={e.plateifu}
                role="row"
                aria-rowindex={item.index + 2}
                className="table__row"
                href={datasetHref(e.plateifu)}
                onClick={markOpenedFromBrowse}
                onMouseEnter={() => onHover(e)}
                onFocus={() => onHover(e)}
                style={{ transform: `translateY(${item.start}px)` }}
              >
                <span role="cell" className="mono">
                  {e.plateifu}
                </span>
                <span role="cell" className="mono muted col-optional">
                  {e.mangaid}
                </span>
                <span role="cell" className="col-optional">
                  {e.ra.toFixed(4)}
                </span>
                <span role="cell" className="col-optional">
                  {formatSignedDec(e.dec)}
                </span>
                <span role="cell">{e.z.toFixed(4)}</span>
                <span role="cell">{e.ifuSize}</span>
                <span role="cell">{formatNumber(e.ba, 2)}</span>
                <span role="cell" className="col-optional">
                  {formatNumber(e.logMass, 2)}
                </span>
                <span role="cell" className="col-optional">
                  {e.plateifu in cache && <span className="badge badge--cached">cached</span>}
                </span>
              </a>
            );
          })}
        </div>
      </div>
    </div>
  );
}

function formatSignedDec(d: number): string {
  return `${d >= 0 ? '+' : '−'}${Math.abs(d).toFixed(4)}`;
}

const CARD_MIN = 150;
const CARD_GAP = 12;

function Grid({ rows, cache, onHover }: ListProps) {
  const parent = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(800);
  useEffect(() => {
    const el = parent.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => e && setWidth(e.contentRect.width));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const cols = Math.max(1, Math.floor((width + CARD_GAP) / (CARD_MIN + CARD_GAP)));
  const cardW = (width - CARD_GAP * (cols - 1)) / cols;
  const rowH = cardW + 30 + CARD_GAP;
  // eslint-disable-next-line react-hooks/incompatible-library
  const virt = useVirtualizer({
    count: Math.ceil(rows.length / cols),
    getScrollElement: () => parent.current,
    estimateSize: () => rowH,
    overscan: 3,
  });
  useEffect(() => virt.measure(), [rowH, virt]);
  return (
    <div className="table__body" ref={parent} style={{ border: 0 }} onMouseLeave={() => onHover(null)}>
      <div style={{ height: virt.getTotalSize(), position: 'relative' }}>
        {virt.getVirtualItems().map((item) => (
          <div
            key={item.index}
            className="grid-cards"
            style={{
              position: 'absolute',
              left: 0,
              right: 0,
              transform: `translateY(${item.start}px)`,
              gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))`,
            }}
          >
            {rows.slice(item.index * cols, item.index * cols + cols).map((e) => (
              <a
                key={e.plateifu}
                className="gcard"
                href={datasetHref(e.plateifu)}
                onClick={markOpenedFromBrowse}
                onMouseEnter={() => onHover(e)}
                onFocus={() => onHover(e)}
              >
                <Thumbnail entry={e} />
                <span className="gcard__body">
                  <span className="mono">{e.plateifu}</span>
                  {e.plateifu in cache ? (
                    <span className="badge badge--cached">cached</span>
                  ) : (
                    <span className="muted">z {e.z.toFixed(3)}</span>
                  )}
                </span>
              </a>
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}

function Preview({ entry, cached }: { entry: CatalogEntry | null; cached: boolean }) {
  if (!entry) return <aside className="preview" />;
  return (
    <aside className="preview card" aria-label="Dataset preview">
      <Thumbnail key={entry.plateifu} entry={entry} />
      <dl className="kv">
        <dt>Plate-IFU</dt>
        <dd className="mono">{entry.plateifu}</dd>
        <dt>MaNGA ID</dt>
        <dd className="mono">{entry.mangaid}</dd>
        <dt>Redshift</dt>
        <dd>{entry.z.toFixed(5)}</dd>
        <dt>IFU</dt>
        <dd>{entry.ifuSize} fibers</dd>
        <dt>b/a</dt>
        <dd>{formatNumber(entry.ba, 2)}</dd>
        <dt>R_e</dt>
        <dd>{entry.re === null ? '–' : `${entry.re.toFixed(1)}″`}</dd>
        <dt>log M★</dt>
        <dd>{formatNumber(entry.logMass, 2)}</dd>
      </dl>
      {cached && <p className="badge badge--cached">cached</p>}
    </aside>
  );
}
