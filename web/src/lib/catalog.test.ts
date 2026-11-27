import { describe, expect, it } from 'vitest';
import { DEFAULT_FILTERS, filterEntries, sortEntries, type CatalogEntry } from './catalog';

const e = (plateifu: string, extra: Partial<CatalogEntry> = {}): CatalogEntry => {
  const [plate, ifu] = plateifu.split('-');
  return {
    plateifu,
    mangaid: `1-${plate}`,
    plate: Number(plate),
    ifu: ifu!,
    ra: 1,
    dec: 2,
    z: 0.03,
    ifuSize: 19,
    ba: 0.5,
    pa: 10,
    re: 3,
    logMass: 10,
    warn: false,
    ...extra,
  };
};

const rows = [
  e('8485-1901'),
  e('7443-12703', { ifuSize: 127, z: 0.04, ba: 0.9, mangaid: '12-193481' }),
  e('7443-3702', { ifuSize: 37, z: 0.1, ba: null, logMass: null }),
  e('10001-12701', { ifuSize: 127, z: 0.01 }),
];

describe('filterEntries', () => {
  const none = () => false;
  it('passes everything with default filters', () => {
    expect(filterEntries(rows, DEFAULT_FILTERS, none)).toHaveLength(4);
  });
  it('searches plate-IFU and MaNGA ID', () => {
    expect(filterEntries(rows, { ...DEFAULT_FILTERS, query: '7443' }, none)).toHaveLength(2);
    expect(filterEntries(rows, { ...DEFAULT_FILTERS, query: '193481' }, none).map((r) => r.plateifu)).toEqual([
      '7443-12703',
    ]);
  });
  it('filters by IFU size, redshift, inclination and cache', () => {
    expect(filterEntries(rows, { ...DEFAULT_FILTERS, ifuSizes: [127] }, none)).toHaveLength(2);
    expect(filterEntries(rows, { ...DEFAULT_FILTERS, zMin: 0.02, zMax: 0.05 }, none)).toHaveLength(2);
    // Missing b/a is excluded from the "inclined" filter.
    expect(filterEntries(rows, { ...DEFAULT_FILTERS, likelyDisk: true }, none)).toHaveLength(2);
    const cached = (id: string) => id === '8485-1901';
    expect(filterEntries(rows, { ...DEFAULT_FILTERS, cachedOnly: true }, cached)).toHaveLength(1);
  });
});

describe('sortEntries', () => {
  it('orders plate-IFUs numerically', () => {
    expect(sortEntries(rows, { key: 'plateifu', dir: 'asc' }).map((r) => r.plateifu)).toEqual([
      '7443-3702',
      '7443-12703',
      '8485-1901',
      '10001-12701',
    ]);
  });
  it('puts missing values last in either direction', () => {
    expect(sortEntries(rows, { key: 'ba', dir: 'asc' }).at(-1)!.plateifu).toBe('7443-3702');
    expect(sortEntries(rows, { key: 'ba', dir: 'desc' }).at(-1)!.plateifu).toBe('7443-3702');
    expect(sortEntries(rows, { key: 'z', dir: 'desc' })[0]!.plateifu).toBe('7443-3702');
  });
});
