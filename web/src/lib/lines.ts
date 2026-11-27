/** Spectral features marked on the spectrum strip. Vacuum wavelengths, Å. */
export interface SpectralLine {
  name: string;
  rest: number;
  kind: 'emission' | 'absorption';
  /** Lower wins when labels would overlap. */
  priority: number;
}

export const LINES: SpectralLine[] = [
  { name: '[O II]', rest: 3728.48, kind: 'emission', priority: 4 },
  { name: 'Ca K', rest: 3934.78, kind: 'absorption', priority: 7 },
  { name: 'Ca H', rest: 3969.59, kind: 'absorption', priority: 8 },
  { name: 'Hδ', rest: 4102.89, kind: 'emission', priority: 20 },
  { name: 'Hγ', rest: 4341.69, kind: 'emission', priority: 20 },
  { name: 'Hβ', rest: 4862.68, kind: 'emission', priority: 1 },
  { name: '[O III]', rest: 4960.30, kind: 'emission', priority: 20 },
  { name: '[O III]', rest: 5008.24, kind: 'emission', priority: 2 },
  { name: 'Mg b', rest: 5176.7, kind: 'absorption', priority: 9 },
  { name: 'Na D', rest: 5895.6, kind: 'absorption', priority: 6 },
  { name: '[O I]', rest: 6302.05, kind: 'emission', priority: 10 },
  { name: '[N II]', rest: 6549.86, kind: 'emission', priority: 20 },
  { name: 'Hα', rest: 6564.61, kind: 'emission', priority: 0 },
  { name: '[N II]', rest: 6585.27, kind: 'emission', priority: 3 },
  { name: '[S II]', rest: 6718.29, kind: 'emission', priority: 5 },
  { name: '[S II]', rest: 6732.67, kind: 'emission', priority: 20 },
  { name: 'Ca T', rest: 8544.44, kind: 'absorption', priority: 11 },
];

export const HALPHA = 6564.61;

/** Fractional channel index of a wavelength in an increasing grid. */
export function channelOf(wave: ArrayLike<number>, lambda: number): number {
  const n = wave.length;
  if (n === 0) return 0;
  if (lambda <= wave[0]!) return 0;
  if (lambda >= wave[n - 1]!) return n - 1;
  let lo = 0;
  let hi = n - 1;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (wave[mid]! < lambda) lo = mid;
    else hi = mid;
  }
  return lo + (lambda - wave[lo]!) / (wave[hi]! - wave[lo]!);
}

/** Channel to select first: redshifted Hα if covered, else the middle. */
export function defaultChannel(wave: ArrayLike<number>, z: number): number {
  const n = wave.length;
  const ha = HALPHA * (1 + z);
  if (n > 0 && ha > wave[0]! && ha < wave[n - 1]!) return Math.round(channelOf(wave, ha));
  return Math.floor(n / 2);
}
