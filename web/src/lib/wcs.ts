import type { Wcs } from '../worker/types';

/** (East, North) offset in arcsec of 0-based pixel (x, y) from CRPIX. */
export function offsetArcsec(wcs: Wcs, x: number, y: number): [number, number] {
  const dx = x + 1 - wcs.crpix[0];
  const dy = y + 1 - wcs.crpix[1];
  return [
    (wcs.cd[0][0] * dx + wcs.cd[0][1] * dy) * 3600,
    (wcs.cd[1][0] * dx + wcs.cd[1][1] * dy) * 3600,
  ];
}

/** Unit vectors (in pixel space, +x right, +y up) pointing East and North. */
export function compass(wcs: Wcs): { east: [number, number]; north: [number, number] } {
  const [[a, b], [c, d]] = wcs.cd;
  const det = a * d - b * c;
  // Inverse CD maps sky offsets to pixel offsets.
  const toPix = (e: number, n: number): [number, number] => {
    const x = (d * e - b * n) / det;
    const y = (-c * e + a * n) / det;
    const len = Math.hypot(x, y) || 1;
    return [x / len, y / len];
  };
  return { east: toPix(1, 0), north: toPix(0, 1) };
}
