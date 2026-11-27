import { useEffect, useMemo, useRef, useState } from 'react';
import { useApp } from '../app/store';
import type { CatalogEntry } from '../lib/catalog';
import { channelLabel } from '../lib/format';
import { defaultChannel } from '../lib/lines';
import { percentile } from '../lib/plot';
import { useWasmReady } from '../lib/useWasm';
import { dataWorker } from '../worker/client';
import type { CubeInfo } from '../worker/types';
import { SliceView, type Colormap, type Overlays, type RenderOpts, type Stretch } from './SliceView';
import { SpectrumStrip } from './SpectrumStrip';

type Layer = 'flux' | 'velocity' | 'model' | 'residual';

const LAYER_LABELS: Record<Layer, string> = {
  flux: 'Flux',
  velocity: 'Hα velocity',
  model: 'Disk model',
  residual: 'Residual',
};

const CLIPS = [99.5, 99, 98, 95, 100] as const;

/** The vertical stack: 2D slice view on top, spectrum strip below. */
export function Explorer({ info, entry }: { info: CubeInfo; entry: CatalogEntry }) {
  const wasmReady = useWasmReady();
  const rotation = useApp((s) => s.rotation);
  const [channel, setChannel] = useState(() => defaultChannel(info.wave, entry.z));
  const [window, setWindow] = useState(0);
  const [layer, setLayer] = useState<Layer>('flux');
  const [stretch, setStretch] = useState<Stretch>('asinh');
  const [cmap, setCmap] = useState<Exclude<Colormap, 'rdbu'>>('inferno');
  const [clip, setClip] = useState<number>(99.5);
  const [overlays, setOverlays] = useState<Overlays>({ center: true, axis: true, ellipse: true });
  const [slice, setSlice] = useState<{ ch: number; window: number; values: Float32Array } | null>(null);
  const request = useRef(0);

  // Fetch the channel image from the worker; only the latest request wins.
  useEffect(() => {
    const id = ++request.current;
    dataWorker()
      .slice(info.id, channel, window)
      .then((values) => {
        if (id === request.current) setSlice({ ch: channel, window, values });
      })
      // Rejects only when the worker holds a different cube; that view is going away.
      .catch(() => undefined);
  }, [info.id, channel, window]);

  const result = rotation.id === info.id && rotation.state === 'ready' ? rotation.value.result : null;
  const fit = result?.fit ?? null;

  // Show the velocity map when a fit the user just ran completes; fall back
  // to flux when results go away.
  const prevState = useRef(rotation.state);
  useEffect(() => {
    if (rotation.id === info.id && prevState.current === 'busy' && rotation.state === 'ready') {
      setLayer('velocity');
    }
    prevState.current = rotation.state;
  }, [rotation, info.id]);
  const effectiveLayer: Layer = result ? layer : 'flux';

  const velocityLimit = useMemo(() => {
    if (!result) return 1;
    const abs = result.velocity.map(Math.abs);
    return Math.max(1, percentile(abs, 99));
  }, [result]);

  const values: ArrayLike<number> | null =
    effectiveLayer === 'flux'
      ? (slice?.values ?? null)
      : effectiveLayer === 'velocity'
        ? (result?.velocity ?? null)
        : effectiveLayer === 'model'
          ? (fit?.model ?? null)
          : (fit?.residual ?? null);

  const opts = useMemo<RenderOpts>(() => {
    if (effectiveLayer === 'flux') {
      return {
        colormap: cmap,
        stretch,
        limits: { kind: 'percentile', lo: 100 - clip, hi: clip },
      };
    }
    if (effectiveLayer === 'residual') {
      return { colormap: 'rdbu', stretch: 'linear', limits: { kind: 'symmetric', pct: 99 } };
    }
    // Velocity and model share a scale so they can be compared directly.
    return {
      colormap: 'rdbu',
      stretch: 'linear',
      limits: { kind: 'fixed', lo: -velocityLimit, hi: velocityLimit },
    };
  }, [effectiveLayer, cmap, stretch, clip, velocityLimit]);

  const isFlux = effectiveLayer === 'flux';
  const unit = isFlux ? fluxUnit(info.meta.fluxUnit) : 'km/s';
  const sliceLabel = isFlux
    ? `Flux at ${channelLabel(info.wave[channel]!, channel)}${window ? ` ± ${window} channels` : ''}`
    : `${LAYER_LABELS[effectiveLayer]} map`;

  return (
    <div className="explorer">
      <div className="panel-head">
        <h3 id="explorer-title">Explorer</h3>
        <label className="field">
          Layer
          <select className="select" value={effectiveLayer} onChange={(e) => setLayer(e.target.value as Layer)}>
            {(Object.keys(LAYER_LABELS) as Layer[]).map((l) => (
              <option key={l} value={l} disabled={l !== 'flux' && !(l === 'velocity' ? result : fit)}>
                {LAYER_LABELS[l]}
                {l !== 'flux' && !result ? ' (run the rotation fit)' : ''}
              </option>
            ))}
          </select>
        </label>
        {isFlux ? (
          <>
            <label className="field">
              Stretch
              <select className="select" value={stretch} onChange={(e) => setStretch(e.target.value as Stretch)}>
                <option value="asinh">asinh</option>
                <option value="linear">linear</option>
                <option value="log">log</option>
              </select>
            </label>
            <label className="field">
              Colormap
              <select
                className="select"
                value={cmap}
                onChange={(e) => setCmap(e.target.value as Exclude<Colormap, 'rdbu'>)}
              >
                <option value="inferno">inferno</option>
                <option value="viridis">viridis</option>
                <option value="gray">gray</option>
              </select>
            </label>
            <label className="field">
              Clip
              <select className="select" value={clip} onChange={(e) => setClip(Number(e.target.value))}>
                {CLIPS.map((c) => (
                  <option key={c} value={c}>
                    {c === 100 ? 'min–max' : `${(100 - c).toFixed(1)}–${c}%`}
                  </option>
                ))}
              </select>
            </label>
            <label className="field" title="Average neighbouring channels to reduce noise">
              Window ±
              <input
                className="input input--narrow"
                type="number"
                min={0}
                max={20}
                value={window}
                onChange={(e) => setWindow(Math.min(20, Math.max(0, Math.round(Number(e.target.value) || 0))))}
              />
              ch
            </label>
          </>
        ) : (
          <span className="muted" style={{ fontSize: 13 }}>
            Blue approaching · red receding
          </span>
        )}
        {fit && (
          <span className="field" role="group" aria-label="Overlays">
            Overlays
            {(
              [
                ['center', 'center'],
                ['axis', 'major axis'],
                ['ellipse', 'R_e ring'],
              ] as const
            ).map(([k, name]) => (
              <label key={k} className="field">
                <input
                  type="checkbox"
                  checked={overlays[k]}
                  onChange={(e) => setOverlays((o) => ({ ...o, [k]: e.target.checked }))}
                />
                {name}
              </label>
            ))}
          </span>
        )}
      </div>
      {wasmReady ? (
        <>
          <SliceView
            nx={info.nx}
            ny={info.ny}
            values={values}
            opts={opts}
            unit={unit}
            wcs={info.wcs}
            fit={fit}
            overlays={overlays}
            label={sliceLabel}
          />
          <p className="muted" style={{ margin: 0, textAlign: 'center', fontSize: 13 }} data-testid="selected-channel">
            {isFlux ? 'Showing ' : 'Selected channel: '}
            <strong className="num">{channelLabel(info.wave[channel]!, channel)}</strong>
            {window > 0 && isFlux ? ` ± ${window} channels` : ''}
          </p>
          <SpectrumStrip
            wave={info.wave}
            spectrum={info.integrated}
            selected={channel}
            onSelect={(ch) => {
              setChannel(ch);
              setLayer('flux');
            }}
            z={entry.z}
            yLabel="Σ flux"
          />
        </>
      ) : (
        <p className="muted">Starting renderer…</p>
      )}
    </div>
  );
}

/** Tidy the FITS unit string for display. */
function fluxUnit(u: string): string {
  return u
    .replace(/erg\/s\/cm\^2\/Ang(strom)?/, 'erg s⁻¹ cm⁻² Å⁻¹')
    .replace('/spaxel', ' per spaxel')
    .replace(/^1E-17 /i, '10⁻¹⁷ ');
}
