import { useState } from 'react';
import { useApp } from '../app/store';
import type { CatalogEntry } from '../lib/catalog';
import { formatMeasured, formatNumber, formatScientific, formatSigned } from '../lib/format';
import { useWasmReady } from '../lib/useWasm';
import { inclinationFromAxisRatio } from '../wasm';
import type { DiskFit, RotationOpts, RotationResult, StoredResult, Vec3 } from '../worker/types';
import { OrientationGlyph } from './OrientationGlyph';

type IncMode = 'prior' | 'free' | 'fixed';

/** Parse a number field's text, clamping to [min, max]; empty or invalid text gives `fallback`. */
function parseClamped(text: string, min: number, max: number, fallback: number): number {
  const v = text.trim() === '' ? NaN : Number(text);
  return Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : fallback;
}

export function AnalysisPanel({ entry }: { entry: CatalogEntry }) {
  const rotation = useApp((s) => s.rotation);
  const cube = useApp((s) => s.cube);
  const fitRotation = useApp((s) => s.fitRotation);
  const wasmReady = useWasmReady();
  const [mode, setMode] = useState<IncMode>(entry.ba !== null ? 'prior' : 'free');
  // Raw text, so typing isn't clamped keystroke by keystroke; clamped on blur and when the fit runs.
  const [fixedText, setFixedText] = useState('45');
  const [snrText, setSnrText] = useState('3');
  const fixedDeg = parseClamped(fixedText, 5, 85, 45);
  const snrMin = parseClamped(snrText, 1, 20, 3);

  const photInc = wasmReady && entry.ba !== null ? inclinationFromAxisRatio(entry.ba) : null;
  const busy = rotation.id === entry.plateifu && rotation.state === 'busy';
  const stored = rotation.id === entry.plateifu && rotation.state === 'ready' ? rotation.value : null;
  const error = rotation.id === entry.plateifu && rotation.state === 'error' ? rotation.message : null;
  const loaded = cube.id === entry.plateifu && cube.state === 'ready';

  const run = () => {
    const opts: RotationOpts = {
      z: entry.z,
      snrMin,
      inclination:
        mode === 'prior'
          ? { mode: 'prior', sigmaDeg: 5 }
          : mode === 'fixed'
            ? { mode: 'fixed', deg: fixedDeg }
            : { mode: 'free' },
      axisRatio: entry.ba,
      effectiveRadiusArcsec: entry.re,
      clipSigma: 3,
    };
    void fitRotation(opts);
  };

  return (
    <div>
      <div className="panel-head">
        <h3 id="analysis-title">Rotation analysis</h3>
      </div>
      <p className="muted" style={{ marginTop: 0, fontSize: 13 }}>
        Fits Hα in every spaxel to map the gas's line-of-sight velocity, then fits a thin rotating
        disk to that map. The result is the center of rotation, the orientation of the rotation plane,
        and how fast the gas rotates.
      </p>
      <div className="toolbar">
        <label className="field">
          Inclination
          <select className="select" value={mode} onChange={(e) => setMode(e.target.value as IncMode)}>
            <option value="prior" disabled={entry.ba === null}>
              Photometric prior{photInc !== null ? ` (${photInc.toFixed(0)}° ± 5°)` : ''}
            </option>
            <option value="free">Free (kinematics only)</option>
            <option value="fixed">Fixed</option>
          </select>
        </label>
        {mode === 'fixed' && (
          <label className="field">
            <input
              className="input input--narrow"
              type="number"
              min={5}
              max={85}
              value={fixedText}
              aria-label="Fixed inclination in degrees"
              onChange={(e) => setFixedText(e.target.value)}
              onBlur={() => setFixedText(String(fixedDeg))}
            />
            °
          </label>
        )}
        <label className="field" title="Minimum Hα signal-to-noise for a spaxel to be used">
          Min S/N
          <input
            className="input input--narrow"
            type="number"
            min={1}
            max={20}
            step={0.5}
            value={snrText}
            onChange={(e) => setSnrText(e.target.value)}
            onBlur={() => setSnrText(String(snrMin))}
          />
        </label>
        <button type="button" className="btn btn--primary" disabled={busy || !loaded} onClick={run}>
          {busy ? 'Fitting…' : stored ? 'Run again' : 'Run rotation fit'}
        </button>
      </div>
      {busy && (
        <div className="progress progress--indeterminate" role="progressbar" aria-label="Fitting">
          <div className="progress__bar" />
        </div>
      )}
      {error && (
        <div className="alert alert--error" role="alert">
          {error}
        </div>
      )}
      {stored && !busy && <Results stored={stored} entry={entry} />}
    </div>
  );
}

function StatusLine({ result }: { result: RotationResult }) {
  const cls =
    result.status === 'ok' ? 'status--ok' : result.status === 'lowSnr' ? 'status--bad' : 'status--warn';
  const label = {
    ok: 'Fit succeeded',
    lowSnr: 'Not enough Hα',
    tooFaceOn: 'Nearly face-on',
    notConverged: 'Did not converge',
  }[result.status];
  return (
    <p style={{ margin: '0 0 8px' }} data-testid="fit-status">
      <span className={`status ${cls}`}>{label}.</span> <span className="muted">{result.message}</span>
    </p>
  );
}

function vec(v: Vec3): string {
  return `(${v.map((c) => formatSigned(c, 3)).join(', ')})`;
}

function Results({ stored, entry }: { stored: StoredResult; entry: CatalogEntry }) {
  const { result } = stored;
  const fit = result.fit;
  const [solution, setSolution] = useState<0 | 1>(0);
  return (
    <div style={{ marginTop: 12 }}>
      <StatusLine result={result} />
      {result.notes.length > 0 && (
        <div className="alert alert--warn" style={{ marginBottom: 12 }}>
          {result.notes.map((n) => (
            <p key={n} style={{ margin: 0 }}>
              {n}
            </p>
          ))}
        </div>
      )}
      {fit ? (
        <div className="analysis-grid">
          <ResultTable fit={fit} entry={entry} solution={solution} />
          <div>
            <OrientationGlyph fit={fit} solution={solution} />
            <div className="segmented" role="group" aria-label="Disk orientation solution" style={{ marginTop: 8 }}>
              <button type="button" aria-pressed={solution === 0} onClick={() => setSolution(0)}>
                Solution A
              </button>
              <button type="button" aria-pressed={solution === 1} onClick={() => setSolution(1)}>
                Solution B
              </button>
            </div>
            <p className="muted" style={{ fontSize: 12 }}>
              A velocity map can't tell which side of the disk is nearer to us, so two orientations fit
              equally well. They share the sky-projected spin axis and differ in whether the spin points
              toward or away from us.
            </p>
          </div>
        </div>
      ) : null}
      <p className="muted" style={{ fontSize: 12, marginBottom: 0 }}>
        {result.nValid} spaxels with Hα S/N ≥ {stored.opts.snrMin}. Computed{' '}
        {new Date(stored.computedAt).toLocaleString()} in {stored.seconds.toFixed(1)} s (ifu-core{' '}
        {stored.version}). Distances assume flat ΛCDM (Planck 2018).
      </p>
    </div>
  );
}

function ResultTable({ fit, entry, solution }: { fit: DiskFit; entry: CatalogEntry; solution: 0 | 1 }) {
  const at = fit.atEffectiveRadius;
  const [e, n] = fit.centerOffsetArcsec;
  const spin = fit.spinCandidates[solution];
  const normal = fit.normalCandidates[solution];
  const rows: [string, React.ReactNode][] = [
    [
      'Center of rotation',
      <>
        x {fit.centerPx[0].toFixed(1)}, y {fit.centerPx[1].toFixed(1)} px · ΔE {formatMeasured(e, 2)}″, ΔN{' '}
        {formatMeasured(n, 2)}″
        <br />
        <span className="muted">
          RA {fit.centerRadec[0].toFixed(5)}°, Dec {formatSigned(fit.centerRadec[1], 5)}°
        </span>
      </>,
    ],
    [
      'Kinematic PA (receding side)',
      <>
        {formatMeasured(fit.paDeg, 1)}° E of N
        {entry.pa !== null && <span className="muted"> · photometric {entry.pa.toFixed(0)}°</span>}
      </>,
    ],
    [
      'Inclination',
      <>
        {formatMeasured(fit.inclinationDeg, 1)}°{' '}
        <span className="muted">
          ({fit.inclinationSource}
          {fit.inclinationPriorDeg !== null && fit.inclinationSource === 'prior'
            ? `, prior ${fit.inclinationPriorDeg.toFixed(0)}°`
            : ''}
          )
        </span>
      </>,
    ],
    [
      'Rotation-plane normal',
      <>
        <span className="mono">{vec(normal)}</span>
        <br />
        <span className="muted">unit vector (East, North, toward observer)</span>
      </>,
    ],
    [
      'Spin axis',
      <>
        <span className="mono">{vec(spin)}</span> · {spin[2] >= 0 ? 'tilted toward us' : 'tilted away from us'}
        <br />
        <span className="muted">projected on the sky at {fit.spinSkyPaDeg.toFixed(1)}° E of N</span>
      </>,
    ],
    ['Systemic velocity', <>{formatMeasured(fit.vsysKms, 1)} km/s relative to z = {entry.z.toFixed(5)}</>],
    [
      'Rotation speed V_max',
      <>
        {formatMeasured(fit.vmaxKms, 0)} km/s (deprojected)
        {fit.curveStillRising && <span className="muted"> · extrapolated</span>}
      </>,
    ],
    [
      'Turnover radius',
      <>
        {formatMeasured(fit.turnoverRadiusArcsec, 2)}″ = {fit.turnoverRadiusKpc.toFixed(2)} kpc
      </>,
    ],
    [
      'Inner angular speed',
      <>
        {fit.omegaInnerKmsPerKpc.toFixed(1)} km/s/kpc = {formatScientific(fit.omegaInnerRadPerS)} rad/s
      </>,
    ],
  ];
  if (at) {
    rows.push([
      `At R_e (${at.radiusArcsec.toFixed(1)}″ = ${at.radiusKpc.toFixed(2)} kpc)`,
      <>
        V {at.vKms.toFixed(0)} km/s · ω {at.omegaKmsPerKpc.toFixed(1)} km/s/kpc ·{' '}
        <strong>one rotation every {formatPeriod(at.periodMyr)}</strong>
      </>,
    ]);
  }
  rows.push(
    [
      'Distance scale',
      <>
        D_A {fit.angularDiameterDistanceMpc.toFixed(1)} Mpc · {fit.kpcPerArcsec.toFixed(3)} kpc per arcsec
      </>,
    ],
    [
      'Fit quality',
      <>
        χ²_red {formatNumber(fit.chi2Red, 2)} · residual RMS {fit.residualRmsKms.toFixed(1)} km/s · {fit.nUsed}{' '}
        spaxels ({fit.nClipped} clipped)
      </>,
    ],
  );
  return (
    <table className="results" data-testid="rotation-results">
      <tbody>
        {rows.map(([k, v]) => (
          <tr key={k}>
            <th scope="row">{k}</th>
            <td>{v}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function formatPeriod(myr: number): string {
  return myr >= 1000 ? `${(myr / 1000).toFixed(2)} Gyr` : `${myr.toFixed(0)} Myr`;
}
