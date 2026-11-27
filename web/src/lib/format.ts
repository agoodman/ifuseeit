export function formatWavelength(angstrom: number): string {
  return `λ ${angstrom.toFixed(1)} Å`;
}

/** Hover / cursor label for a spectral channel. */
export function channelLabel(angstrom: number, channel: number): string {
  return `${formatWavelength(angstrom)} · ch ${channel}`;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '–';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let v = bytes;
  let u = 0;
  while (v >= 1000 && u < units.length - 1) {
    v /= 1000;
    u++;
  }
  return `${v.toFixed(u === 0 ? 0 : v < 10 ? 1 : 0)} ${units[u]}`;
}

export function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return '–';
  // Round once, before splitting, so 119.6 s reads "2 min 0 s" rather than "1 min 60 s".
  const total = seconds < 60 ? Math.ceil(seconds) : Math.round(seconds);
  if (total < 60) return `${total} s`;
  return `${Math.floor(total / 60)} min ${total % 60} s`;
}

export function formatNumber(v: number | null | undefined, digits = 2): string {
  return v === null || v === undefined || !Number.isFinite(v) ? '–' : v.toFixed(digits);
}

/** Value ± error with matching precision. */
export function formatMeasured(m: { value: number; err: number }, digits = 1): string {
  const err = Number.isFinite(m.err) && m.err > 0 ? ` ± ${m.err.toFixed(digits)}` : '';
  return `${m.value.toFixed(digits)}${err}`;
}

/** Signed with an explicit + for offsets. */
export function formatSigned(v: number, digits = 1): string {
  return `${v >= 0 ? '+' : '−'}${Math.abs(v).toFixed(digits)}`;
}

/** Compact scientific notation, e.g. 7.1 × 10⁻¹⁶. */
export function formatScientific(v: number, digits = 2): string {
  if (!Number.isFinite(v)) return '–';
  if (v === 0) return '0';
  let exp = Math.floor(Math.log10(Math.abs(v)));
  let mant = (v / 10 ** exp).toFixed(digits);
  // Rounding can carry the mantissa to 10 (9.999 → 10.00); renormalise.
  if (Math.abs(Number(mant)) >= 10) {
    exp += 1;
    mant = (v / 10 ** exp).toFixed(digits);
  }
  const sup = String(exp)
    .split('')
    .map((c) => '⁰¹²³⁴⁵⁶⁷⁸⁹'[Number(c)] ?? '⁻')
    .join('');
  return `${mant} × 10${sup}`;
}

/** Short value for hover readouts: fixed for moderate magnitudes. */
export function formatValue(v: number): string {
  if (!Number.isFinite(v)) return 'no data';
  const a = Math.abs(v);
  if (a !== 0 && (a < 1e-3 || a >= 1e5)) return v.toExponential(2);
  return v.toFixed(a < 1 ? 3 : a < 100 ? 2 : 1);
}
