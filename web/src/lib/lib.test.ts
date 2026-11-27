import { describe, expect, it } from 'vitest';
import { channelLabel, formatBytes, formatDuration, formatMeasured, formatScientific, formatSigned, formatValue } from './format';
import { channelOf, defaultChannel } from './lines';
import { niceTicks, percentile, tickLabel } from './plot';
import { datasetHref, parseHash } from './router';
import { offsetArcsec } from './wcs';

describe('format', () => {
  it('labels channels by wavelength only', () => {
    expect(channelLabel(6563.21, 2741)).toBe('λ 6563.2 Å · ch 2741');
  });
  it('formats sizes and numbers', () => {
    expect(formatBytes(38_872_704)).toBe('39 MB');
    expect(formatBytes(2_500)).toBe('2.5 KB');
    expect(formatMeasured({ value: 12.345, err: 0.5 })).toBe('12.3 ± 0.5');
    expect(formatMeasured({ value: 12.345, err: NaN })).toBe('12.3');
    expect(formatSigned(-1.25)).toBe('−1.3');
    expect(formatScientific(7.1e-16)).toBe('7.10 × 10⁻¹⁶');
    expect(formatScientific(9.999e-16)).toBe('1.00 × 10⁻¹⁵');
    expect(formatScientific(-9.999e-16)).toBe('-1.00 × 10⁻¹⁵');
    expect(formatDuration(119.6)).toBe('2 min 0 s');
    expect(formatDuration(59.2)).toBe('1 min 0 s');
    expect(formatDuration(75)).toBe('1 min 15 s');
    expect(formatValue(NaN)).toBe('no data');
    expect(formatValue(123.456)).toBe('123.5');
  });
});

describe('lines', () => {
  const wave = [6500, 6550, 6600, 6650, 6700];
  it('finds fractional channels', () => {
    expect(channelOf(wave, 6575)).toBeCloseTo(1.5);
    expect(channelOf(wave, 100)).toBe(0);
    expect(channelOf(wave, 9999)).toBe(4);
  });
  it('defaults to redshifted Hα when covered', () => {
    // Hα at z=0.01 is 6630.3 Å → channel ≈ 2.6 → 3.
    expect(defaultChannel(wave, 0.01)).toBe(3);
    expect(defaultChannel(wave, 0.5)).toBe(2);
  });
});

describe('plot helpers', () => {
  it('chooses nice ticks', () => {
    expect(niceTicks(0, 10, 5)).toEqual([0, 2, 4, 6, 8, 10]);
    expect(niceTicks(6312, 6890, 6)).toEqual([6400, 6500, 6600, 6700, 6800]);
    expect(niceTicks(1, 1)).toEqual([]);
    expect(tickLabel(0.25, [0, 0.25, 0.5])).toBe('0.25');
  });
  it('takes percentiles of finite values', () => {
    expect(percentile([NaN, 1, 2, 3, 4, 5], 50)).toBe(3);
    expect(percentile([NaN], 50)).toBeNaN();
  });
});

describe('router', () => {
  it('parses hashes', () => {
    expect(parseHash('')).toEqual({ name: 'browse' });
    expect(parseHash('#/')).toEqual({ name: 'browse' });
    expect(parseHash('#/dataset/8485-1901')).toEqual({ name: 'dataset', id: '8485-1901' });
    expect(parseHash(datasetHref('7443-12703'))).toEqual({ name: 'dataset', id: '7443-12703' });
    expect(parseHash('#/nope')).toEqual({ name: 'browse' });
  });
});

describe('wcs', () => {
  it('matches ifu-core offsets', () => {
    const wcs = { crpix: [3, 3], crval: [150, 30], cd: [[-0.5 / 3600, 0], [0, 0.5 / 3600]] } as const;
    const w = { crpix: [...wcs.crpix], crval: [...wcs.crval], cd: [[...wcs.cd[0]], [...wcs.cd[1]]] } as never;
    expect(offsetArcsec(w, 4, 2)).toEqual([-1, 0]);
    expect(offsetArcsec(w, 2, 3)).toEqual([0, 0.5]);
  });
});
