/** One MaNGA cube in the browse catalog (built by `cargo xtask catalog`). */
export interface CatalogEntry {
  plateifu: string;
  mangaid: string;
  plate: number;
  ifu: string;
  /** Degrees. */
  ra: number;
  dec: number;
  z: number;
  /** Fibers in the IFU bundle: 19, 37, 61, 91 or 127. */
  ifuSize: number;
  /** Photometric axis ratio b/a. */
  ba: number | null;
  /** Photometric position angle, degrees E of N. */
  pa: number | null;
  /** r-band half-light radius, arcsec. */
  re: number | null;
  /** log10 stellar mass, M☉. */
  logMass: number | null;
  /** The pipeline flagged non-critical quality warnings. */
  warn: boolean;
}

export interface Catalog {
  source: string;
  count: number;
  entries: CatalogEntry[];
}

export const IFU_SIZES = [19, 37, 61, 91, 127] as const;

export interface Filters {
  query: string;
  ifuSizes: number[];
  zMin: number | null;
  zMax: number | null;
  cachedOnly: boolean;
  /** b/a < 0.8: inclined enough for a rotation fit to be meaningful. */
  likelyDisk: boolean;
}

export const DEFAULT_FILTERS: Filters = {
  query: '',
  ifuSizes: [],
  zMin: null,
  zMax: null,
  cachedOnly: false,
  likelyDisk: false,
};

export type SortKey = 'plateifu' | 'mangaid' | 'ra' | 'dec' | 'z' | 'ifuSize' | 'ba' | 'logMass';

export interface Sort {
  key: SortKey;
  dir: 'asc' | 'desc';
}

export async function loadCatalog(url = '/catalog/manga-dr17.json'): Promise<Catalog> {
  const res = await fetch(url);
  if (!res.ok) {
    throw new Error(
      res.status === 404
        ? 'The catalog file is missing. Run `cargo xtask catalog` from the repository root.'
        : `Could not load the catalog (HTTP ${res.status}).`,
    );
  }
  return (await res.json()) as Catalog;
}

export function filterEntries(
  entries: CatalogEntry[],
  f: Filters,
  isCached: (id: string) => boolean,
): CatalogEntry[] {
  const q = f.query.trim().toLowerCase();
  return entries.filter(
    (e) =>
      (q === '' || e.plateifu.includes(q) || e.mangaid.toLowerCase().includes(q)) &&
      (f.ifuSizes.length === 0 || f.ifuSizes.includes(e.ifuSize)) &&
      (f.zMin === null || e.z >= f.zMin) &&
      (f.zMax === null || e.z <= f.zMax) &&
      (!f.cachedOnly || isCached(e.plateifu)) &&
      (!f.likelyDisk || (e.ba !== null && e.ba < 0.8)),
  );
}

/** Natural order for plate-IFU strings: by plate, then IFU number. */
function plateifuKey(e: CatalogEntry): number {
  return e.plate * 1e6 + Number(e.ifu);
}

export function sortEntries(entries: CatalogEntry[], sort: Sort): CatalogEntry[] {
  const sign = sort.dir === 'asc' ? 1 : -1;
  const value = (e: CatalogEntry): number | string | null => {
    switch (sort.key) {
      case 'plateifu':
        return plateifuKey(e);
      case 'mangaid':
        return e.mangaid;
      default:
        return e[sort.key];
    }
  };
  return [...entries].sort((a, b) => {
    const va = value(a);
    const vb = value(b);
    // Missing values always sort last.
    if (va === null) return vb === null ? 0 : 1;
    if (vb === null) return -1;
    if (typeof va === 'string' || typeof vb === 'string') {
      return sign * String(va).localeCompare(String(vb), undefined, { numeric: true });
    }
    return sign * (va - vb);
  });
}
