import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { channelLabel, formatWavelength } from '../lib/format';
import { channelOf, LINES } from '../lib/lines';
import { cssVar, fitCanvas, niceTicks, percentile, tickLabel } from '../lib/plot';
import { spectrumEnvelope } from '../wasm';

const M = { left: 58, right: 14, top: 24, bottom: 26 };
const MIN_SPAN = 8;
const DRAG_THRESHOLD = 4;
const TICK_HIT = 6;

interface Props {
  wave: Float64Array;
  spectrum: Float32Array;
  selected: number;
  onSelect(channel: number): void;
  /** Galaxy redshift, for marking spectral lines. */
  z: number;
  yLabel: string;
}

interface View {
  start: number;
  /** Exclusive. */
  end: number;
}

/**
 * The spectral channels laid out horizontally. Hover shows a cursor with the
 * channel's wavelength; click selects it. Wheel or drag to zoom,
 * double-click to reset, arrow keys to step.
 */
export function SpectrumStrip({ wave, spectrum, selected, onSelect, z, yLabel }: Props) {
  const n = spectrum.length;
  const box = useRef<HTMLDivElement>(null);
  const base = useRef<HTMLCanvasElement>(null);
  const overlay = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ w: 800, h: 190 });
  const [view, setView] = useState<View>({ start: 0, end: n });
  const [hover, setHover] = useState<number | null>(null);
  const [hoverTick, setHoverTick] = useState<number | null>(null);
  const [brush, setBrush] = useState<[number, number] | null>(null);
  const drag = useRef<{ x: number; ch: number; moved: boolean } | null>(null);

  const plotW = Math.max(1, size.w - M.left - M.right);
  const plotH = Math.max(1, size.h - M.top - M.bottom);
  const span = view.end - view.start;
  const xOf = useCallback((ch: number) => M.left + ((ch - view.start) / span) * plotW, [view.start, span, plotW]);
  const chAt = useCallback(
    (x: number) => Math.min(n - 1, Math.max(0, Math.floor(view.start + ((x - M.left) / plotW) * span))),
    [view.start, span, plotW, n],
  );

  const lines = useMemo(
    () =>
      LINES.map((l) => {
        const obs = l.rest * (1 + z);
        return { ...l, obs, ch: channelOf(wave, obs) };
      }).filter((l) => l.obs > wave[0]! && l.obs < wave[n - 1]!),
    [wave, z, n],
  );
  const visibleLines = lines.filter((l) => l.ch >= view.start && l.ch < view.end);

  // Track the container size.
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => {
      if (e) setSize({ w: e.contentRect.width, h: e.contentRect.height });
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const envelope = useMemo(
    () => spectrumEnvelope(spectrum, view.start, view.end, Math.round(plotW)),
    [spectrum, view.start, view.end, plotW],
  );
  const yRange = useMemo(() => {
    const vals: number[] = [];
    for (let i = 0; i < envelope.length; i += 3) {
      vals.push(envelope[i]!, envelope[i + 1]!);
    }
    let lo = percentile(vals, 0.5);
    let hi = percentile(vals, 99.5);
    if (!Number.isFinite(lo) || !Number.isFinite(hi)) return [0, 1] as const;
    if (hi <= lo) {
      lo -= 0.5;
      hi += 0.5;
    }
    const pad = (hi - lo) * 0.06;
    return [lo - pad, hi + pad] as const;
  }, [envelope]);
  const yOf = useCallback(
    (v: number) => M.top + plotH - ((v - yRange[0]) / (yRange[1] - yRange[0])) * plotH,
    [yRange, plotH],
  );

  // Base layer: axes, spectrum, line ticks, selection.
  useEffect(() => {
    const canvas = base.current;
    if (!canvas) return;
    const ctx = fitCanvas(canvas, size.w, size.h);
    const muted = cssVar('--text-muted');
    ctx.clearRect(0, 0, size.w, size.h);
    ctx.fillStyle = cssVar('--plot-bg');
    ctx.fillRect(M.left, M.top, plotW, plotH);

    ctx.font = '11px system-ui, sans-serif';
    ctx.textBaseline = 'middle';
    // Y axis.
    const yTicks = niceTicks(yRange[0], yRange[1], 4);
    ctx.strokeStyle = cssVar('--plot-grid');
    ctx.fillStyle = muted;
    ctx.textAlign = 'right';
    ctx.lineWidth = 1;
    for (const t of yTicks) {
      const y = Math.round(yOf(t)) + 0.5;
      ctx.beginPath();
      ctx.moveTo(M.left, y);
      ctx.lineTo(M.left + plotW, y);
      ctx.stroke();
      ctx.fillText(tickLabel(t, yTicks), M.left - 6, y);
    }
    // X axis in wavelength.
    const lo = wave[view.start]!;
    const hi = wave[view.end - 1]!;
    const xTicks = niceTicks(lo, hi, Math.max(2, Math.floor(plotW / 90)));
    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    for (const t of xTicks) {
      const x = Math.round(xOf(channelOf(wave, t) + 0.5)) + 0.5;
      ctx.beginPath();
      ctx.moveTo(x, M.top);
      ctx.lineTo(x, M.top + plotH);
      ctx.stroke();
      ctx.fillText(`${tickLabel(t, xTicks)}`, x, M.top + plotH + 6);
    }
    ctx.textAlign = 'right';
    ctx.fillText('Å', size.w - 2, M.top + plotH + 6);

    // Spectrum.
    ctx.save();
    ctx.beginPath();
    ctx.rect(M.left, M.top, plotW, plotH);
    ctx.clip();
    const bins = envelope.length / 3;
    const binW = plotW / bins;
    const perPx = span / plotW;
    if (perPx < 0.25) {
      // Zoomed in: draw each channel as a bucket.
      ctx.fillStyle = cssVar('--plot-fill');
      ctx.strokeStyle = cssVar('--plot-line');
      ctx.beginPath();
      let started = false;
      for (let ch = view.start; ch < view.end; ch++) {
        const v = spectrum[ch]!;
        if (!Number.isFinite(v)) {
          started = false;
          continue;
        }
        const x0 = xOf(ch);
        const x1 = xOf(ch + 1);
        const y = yOf(v);
        ctx.fillRect(x0 + 0.5, y, Math.max(1, x1 - x0 - 1), yOf(yRange[0]) - y);
        if (!started) ctx.moveTo(x0, y);
        else ctx.lineTo(x0, y);
        ctx.lineTo(x1, y);
        started = true;
      }
      ctx.stroke();
    } else {
      ctx.fillStyle = cssVar('--plot-fill');
      for (let b = 0; b < bins; b++) {
        const mn = envelope[b * 3]!;
        const mx = envelope[b * 3 + 1]!;
        if (!Number.isFinite(mn)) continue;
        const y0 = yOf(mx);
        ctx.fillRect(M.left + b * binW, y0, Math.max(1, binW), Math.max(1, yOf(mn) - y0));
      }
      ctx.strokeStyle = cssVar('--plot-line');
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      let started = false;
      for (let b = 0; b < bins; b++) {
        const mean = envelope[b * 3 + 2]!;
        if (!Number.isFinite(mean)) {
          started = false;
          continue;
        }
        const x = M.left + (b + 0.5) * binW;
        if (started) ctx.lineTo(x, yOf(mean));
        else ctx.moveTo(x, yOf(mean));
        started = true;
      }
      ctx.stroke();
    }
    ctx.restore();

    // Spectral line ticks along the top; labels placed by priority so the
    // most useful lines (Hα first) win when they crowd each other.
    ctx.textAlign = 'center';
    ctx.textBaseline = 'bottom';
    ctx.font = '10px system-ui, sans-serif';
    const placed: [number, number][] = [];
    const ordered = [...visibleLines].sort((a, b) => a.priority - b.priority);
    for (const l of ordered) {
      const x = Math.round(xOf(l.ch + 0.5)) + 0.5;
      const hot = hoverTick !== null && lines[hoverTick] === l;
      ctx.strokeStyle = hot ? cssVar('--text') : muted;
      ctx.beginPath();
      ctx.moveTo(x, M.top - 6);
      ctx.lineTo(x, M.top);
      ctx.stroke();
      const half = ctx.measureText(l.name).width / 2 + 3;
      const free = placed.every(([a, b]) => x + half < a || x - half > b);
      if (hot || free) {
        ctx.fillStyle = hot ? cssVar('--text') : muted;
        ctx.fillText(l.name, x, M.top - 8);
        placed.push([x - half, x + half]);
      }
    }

    // Selected channel.
    if (selected >= view.start && selected < view.end) {
      const x = xOf(selected);
      const w = Math.max(2, xOf(selected + 1) - x);
      ctx.fillStyle = cssVar('--select');
      ctx.globalAlpha = 0.9;
      ctx.fillRect(Math.round(x + w / 2 - 1), M.top, 2, plotH);
      ctx.globalAlpha = 1;
    }

    // Axis label.
    ctx.save();
    ctx.translate(12, M.top + plotH / 2);
    ctx.rotate(-Math.PI / 2);
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillStyle = muted;
    ctx.font = '10px system-ui, sans-serif';
    ctx.fillText(yLabel, 0, 0);
    ctx.restore();
  }, [
    size, envelope, yRange, yOf, xOf, plotW, plotH, view, span, spectrum, wave,
    visibleLines, lines, hoverTick, selected, yLabel,
  ]);

  // Overlay layer: hover cursor + label, brush.
  useEffect(() => {
    const canvas = overlay.current;
    if (!canvas) return;
    const ctx = fitCanvas(canvas, size.w, size.h);
    ctx.clearRect(0, 0, size.w, size.h);
    if (brush) {
      const [a, b] = [Math.min(...brush), Math.max(...brush)];
      ctx.fillStyle = cssVar('--accent-soft');
      ctx.fillRect(xOf(a), M.top, xOf(b + 1) - xOf(a), plotH);
    }
    if (hover === null || brush) return;
    const x = Math.round(xOf(hover) + Math.max(1, xOf(hover + 1) - xOf(hover)) / 2) + 0.5;
    ctx.strokeStyle = cssVar('--text');
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(x, M.top);
    ctx.lineTo(x, M.top + plotH);
    ctx.stroke();
    ctx.setLineDash([]);
    const label = channelLabel(wave[hover]!, hover);
    ctx.font = '12px system-ui, sans-serif';
    const tw = ctx.measureText(label).width + 12;
    // Flip to the left of the cursor near the right edge.
    const left = x + 8 + tw > M.left + plotW ? x - 8 - tw : x + 8;
    const top = M.top + 6;
    ctx.fillStyle = cssVar('--surface');
    ctx.strokeStyle = cssVar('--border');
    ctx.beginPath();
    ctx.roundRect(left, top, tw, 22, 4);
    ctx.fill();
    ctx.stroke();
    ctx.fillStyle = cssVar('--text');
    ctx.textBaseline = 'middle';
    ctx.textAlign = 'left';
    ctx.fillText(label, left + 6, top + 11);
  }, [hover, brush, size, xOf, plotW, plotH, wave]);

  // Wheel zoom/pan needs a non-passive listener.
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const rect = el.getBoundingClientRect();
      setView((v) => {
        const s = v.end - v.start;
        if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
          const d = Math.round(((e.shiftKey ? e.deltaY : e.deltaX) / plotW) * s);
          const start = Math.min(n - s, Math.max(0, v.start + d));
          return { start, end: start + s };
        }
        const anchor = v.start + ((e.clientX - rect.left - M.left) / plotW) * s;
        const ns = Math.round(Math.min(n, Math.max(MIN_SPAN, s * Math.exp(e.deltaY * 0.0025))));
        const frac = (anchor - v.start) / s;
        const start = Math.round(Math.min(n - ns, Math.max(0, anchor - frac * ns)));
        return { start, end: start + ns };
      });
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [plotW, n]);

  const localX = (e: React.PointerEvent) => e.clientX - e.currentTarget.getBoundingClientRect().left;
  const localY = (e: React.PointerEvent) => e.clientY - e.currentTarget.getBoundingClientRect().top;
  const tickAt = (x: number, y: number): number | null => {
    if (y > M.top + 2) return null;
    let best: number | null = null;
    let bestD = TICK_HIT;
    lines.forEach((l, i) => {
      if (l.ch < view.start || l.ch >= view.end) return;
      const d = Math.abs(xOf(l.ch + 0.5) - x);
      if (d <= bestD) {
        best = i;
        bestD = d;
      }
    });
    return best;
  };
  const inPlot = (x: number) => x >= M.left && x <= M.left + plotW;

  const onPointerDown = (e: React.PointerEvent) => {
    const x = localX(e);
    if (!inPlot(x) || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x, ch: chAt(x), moved: false };
  };
  const onPointerMove = (e: React.PointerEvent) => {
    const x = localX(e);
    const y = localY(e);
    const d = drag.current;
    if (d && (d.moved || Math.abs(x - d.x) > DRAG_THRESHOLD)) {
      d.moved = true;
      setBrush([d.ch, chAt(Math.min(M.left + plotW, Math.max(M.left, x)))]);
      return;
    }
    setHoverTick(tickAt(x, y));
    setHover(inPlot(x) ? chAt(x) : null);
  };
  const onPointerUp = (e: React.PointerEvent) => {
    const d = drag.current;
    drag.current = null;
    if (!d) return;
    if (d.moved && brush) {
      const a = Math.min(...brush);
      const b = Math.max(...brush) + 1;
      if (b - a >= MIN_SPAN) setView({ start: a, end: b });
      else {
        const mid = Math.round((a + b) / 2);
        const start = Math.min(n - MIN_SPAN, Math.max(0, mid - MIN_SPAN / 2));
        setView({ start, end: start + MIN_SPAN });
      }
      setBrush(null);
      return;
    }
    setBrush(null);
    const t = tickAt(localX(e), localY(e));
    onSelect(t !== null ? Math.round(lines[t]!.ch) : d.ch);
  };
  const onKeyDown = (e: React.KeyboardEvent) => {
    const step = e.shiftKey ? 10 : 1;
    let next: number | null = null;
    if (e.key === 'ArrowRight') next = selected + step;
    else if (e.key === 'ArrowLeft') next = selected - step;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = n - 1;
    if (next !== null) {
      e.preventDefault();
      const ch = Math.min(n - 1, Math.max(0, next));
      onSelect(ch);
      // Keep the selection in view.
      if (ch < view.start || ch >= view.end) {
        const start = Math.min(n - span, Math.max(0, ch - Math.floor(span / 2)));
        setView({ start, end: start + span });
      }
    }
  };

  const zoomed = view.start !== 0 || view.end !== n;
  return (
    <div>
      <div
        ref={box}
        className="strip"
        tabIndex={0}
        role="slider"
        aria-label="Spectral channel"
        aria-valuemin={0}
        aria-valuemax={n - 1}
        aria-valuenow={selected}
        aria-valuetext={channelLabel(wave[selected]!, selected)}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerLeave={() => {
          setHover(null);
          setHoverTick(null);
        }}
        onDoubleClick={() => setView({ start: 0, end: n })}
        onKeyDown={onKeyDown}
        style={{ cursor: hoverTick !== null ? 'pointer' : 'crosshair' }}
        data-testid="spectrum-strip"
        data-view-start={view.start}
        data-view-end={view.end}
      >
        <canvas ref={base} aria-hidden="true" />
        <canvas ref={overlay} aria-hidden="true" />
      </div>
      <div className="strip-help">
        Showing {formatWavelength(wave[view.start]!)}–{wave[view.end - 1]!.toFixed(1)} Å ({span} of {n}{' '}
        channels). Click to select · drag or scroll to zoom · shift-scroll to pan · double-click to
        reset · ← → to step
        {zoomed && (
          <>
            {' '}
            ·{' '}
            <button type="button" className="btn btn--small btn--ghost" onClick={() => setView({ start: 0, end: n })}>
              Reset zoom
            </button>
          </>
        )}
      </div>
    </div>
  );
}
