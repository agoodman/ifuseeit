import type { CatalogEntry } from './catalog';

/**
 * Same-origin path to the SDSS Science Archive Server. Vite proxies `/sas/*`
 * to https://data.sdss.org because SAS sends no CORS headers.
 */
const SAS = '/sas/dr17/manga/spectro/redux/v3_1_1';

export function cubeUrl(e: Pick<CatalogEntry, 'plate' | 'ifu'>): string {
  return `${SAS}/${e.plate}/stack/manga-${e.plate}-${e.ifu}-LOGCUBE.fits.gz`;
}

export function thumbnailUrl(e: Pick<CatalogEntry, 'plate' | 'ifu'>): string {
  return `${SAS}/${e.plate}/images/${e.ifu}.png`;
}

export function skyServerUrl(e: Pick<CatalogEntry, 'ra' | 'dec'>): string {
  return `https://skyserver.sdss.org/dr17/VisualTools/explore/summary?ra=${e.ra}&dec=${e.dec}`;
}

export function marvinUrl(e: Pick<CatalogEntry, 'plateifu'>): string {
  return `https://dr17.sdss.org/marvin/galaxy/${e.plateifu}/`;
}

/** Typical compressed LOGCUBE sizes by bundle, for estimates before a HEAD. */
export const TYPICAL_BYTES: Record<number, number> = {
  19: 40e6,
  37: 70e6,
  61: 100e6,
  91: 150e6,
  127: 210e6,
};
