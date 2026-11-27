import { useEffect, useMemo, useRef, useState } from 'react';
import { formatSigned, formatValue } from '../lib/format';
import { cssVar } from '../lib/plot';
import { compass, offsetArcsec } from '../lib/wcs';
import { colormapLut, renderRgba } from '../wasm';
import type { DiskFit, Wcs } from '../worker/types';

export type Colormap = 'inferno' | 'viridis' | 'gray' | 'rdbu';
export type Stretch = 'linear' | 'asinh' | 'log';
export type Limits =
  | { kind: 'percentile'; lo: number; hi: number }
  | { kind: 'symmetric'; pct: number }
  | { kind: 'fixed'; lo: number; hi: number };

export interface RenderOpts {
  colormap: Colormap;
  stretch: Stretch;
  limits: Limits;
}

export interface Overlays {
  center: boolean;
  axis: boolean;
  ellipse: boolean;
}

interface Props {
  nx: number;
  ny: number;
  /** `[y][x]`, row 0 at the bottom (FITS order). */
  values: ArrayLike<number> | null;
  opts: RenderOpts;
  unit: string;
  wcs: Wcs;
  fit: DiskFit | null;
  overlays: Overlays;
  label: string;
}

const MAX_SIZE = 520;

/** The 2D image of one layer of the cube, with hover readout and colorbar. */
export function SliceView({ nx, ny, values, opts, unit, wcs, fit, overlays, label }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(MAX_SIZE);
  const [hover, setHover] = useState<[number, number] | null>(null);

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => e && setWidth(e.contentRect.width));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const scale = Math.max(1, Math.floor(Math.min(width, MAX_SIZE) / Math.max(nx, ny)));
  const cssW = nx * scale;
  const cssH = ny * scale;

  const rendered = useMemo(() => {
    if (!values || values.length !== nx * ny) return null;
    const f32 = values instanceof Float32Array ? values : Float32Array.from(values as ArrayLike<number>);
    const r = renderRgba(f32, nx, ny, opts);
    const out = { rgba: r.rgba, lo: r.lo, hi: r.hi };
    r.free();
    return out;
  }, [values, nx, ny, opts]);

  // Draw image + overlays.
  useEffect(() => {
    const c = canvas.current;
    if (!c) return;
    const dpr = window.devicePixelRatio || 1;
    c.width = Math.round(cssW * dpr);
    c.height = Math.round(cssH * dpr);
    const ctx = c.getContext('2d')!;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, c.width, c.height);
    if (!rendered) return;
    const img = new ImageData(new Uint8ClampedArray(rendered.rgba), nx, ny);
    const off = new OffscreenCanvas(nx, ny);
    off.getContext('2d')!.putImageData(img, 0, 0);
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(off, 0, 0, c.width, c.height);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    // Pixel (0-based, FITS y up) → canvas CSS coordinates.
    const px = (p: [number, number]): [number, number] => [(p[0] + 0.5) * scale, (ny - 1 - p[1] + 0.5) * scale];
    if (fit) {
      const o = fit.overlay;
      ctx.lineWidth = 2;
      if (overlays.ellipse) {
        ctx.strokeStyle = 'rgba(255,255,255,0.85)';
        ctx.setLineDash([5, 4]);
        ctx.beginPath();
        o.ellipsePx.forEach((p, i) => {
          const [x, y] = px(p);
          if (i === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        });
        ctx.stroke();
        ctx.setLineDash([]);
      }
      if (overlays.axis) {
        const [cx, cy] = px(o.centerPx);
        const [rx, ry] = px(o.recedingEndPx);
        const [ax, ay] = px(o.approachingEndPx);
        ctx.strokeStyle = '#ff6b6b';
        ctx.beginPath();
        ctx.moveTo(cx, cy);
        ctx.lineTo(rx, ry);
        ctx.stroke();
        ctx.strokeStyle = '#5aa9ff';
        ctx.beginPath();
        ctx.moveTo(cx, cy);
        ctx.lineTo(ax, ay);
        ctx.stroke();
      }
      if (overlays.center) {
        const [cx, cy] = px(o.centerPx);
        ctx.strokeStyle = '#000';
        ctx.lineWidth = 4;
        cross(ctx, cx, cy, 9);
        ctx.strokeStyle = '#fff';
        ctx.lineWidth = 2;
        cross(ctx, cx, cy, 9);
      }
    }
    // Compass, outlined so it reads on any background.
    const { east, north } = compass(wcs);
    const base: [number, number] = [cssW - 30, cssH - 16];
    ctx.font = '600 11px system-ui, sans-serif';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.lineJoin = 'round';
    for (const [color, width] of [
      ['rgba(0,0,0,0.75)', 4],
      ['#fff', 1.5],
    ] as const) {
      for (const [v, name] of [
        [north, 'N'],
        [east, 'E'],
      ] as const) {
        ctx.strokeStyle = color;
        ctx.lineWidth = width;
        ctx.beginPath();
        ctx.moveTo(base[0], base[1]);
        ctx.lineTo(base[0] + v[0] * 16, base[1] - v[1] * 16);
        ctx.stroke();
        const [tx, ty] = [base[0] + v[0] * 25, base[1] - v[1] * 25];
        if (width > 2) ctx.strokeText(name, tx, ty);
        else {
          ctx.fillStyle = color;
          ctx.fillText(name, tx, ty);
        }
      }
    }
  }, [rendered, cssW, cssH, nx, ny, scale, fit, overlays, wcs]);

  const onMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const x = Math.floor(((e.clientX - r.left) / r.width) * nx);
    const yTop = Math.floor(((e.clientY - r.top) / r.height) * ny);
    if (x >= 0 && x < nx && yTop >= 0 && yTop < ny) setHover([x, ny - 1 - yTop]);
    else setHover(null);
  };

  let readout = 'Hover over the image for values.';
  if (hover && values) {
    const [x, y] = hover;
    const v = values[y * nx + x]!;
    const [e, n] = offsetArcsec(wcs, x, y);
    readout = `x ${x}, y ${y} · ΔE ${formatSigned(e)}″, ΔN ${formatSigned(n)}″ · ${
      Number.isFinite(v) ? `${formatValue(v)} ${unit}` : 'no data'
    }`;
  }

  return (
    <div className="slice-wrap" ref={box}>
      <canvas
        ref={canvas}
        className="slice-canvas"
        style={{ width: cssW, height: cssH }}
        onPointerMove={onMove}
        onPointerLeave={() => setHover(null)}
        role="img"
        aria-label={label}
        data-testid="slice-canvas"
      />
      <div className="readout" aria-live="off">
        {readout}
      </div>
      {rendered && (
        <Colorbar colormap={opts.colormap} stretch={opts.stretch} lo={rendered.lo} hi={rendered.hi} unit={unit} />
      )}
    </div>
  );
}

function cross(ctx: CanvasRenderingContext2D, x: number, y: number, r: number) {
  ctx.beginPath();
  ctx.moveTo(x - r, y);
  ctx.lineTo(x + r, y);
  ctx.moveTo(x, y - r);
  ctx.lineTo(x, y + r);
  ctx.stroke();
}

function Colorbar({
  colormap,
  stretch,
  lo,
  hi,
  unit,
}: {
  colormap: Colormap;
  stretch: Stretch;
  lo: number;
  hi: number;
  unit: string;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = ref.current;
    if (!c) return;
    const lut = colormapLut(colormap);
    c.width = 256;
    c.height = 1;
    const img = new ImageData(256, 1);
    for (let i = 0; i < 256; i++) {
      img.data.set([lut[i * 3]!, lut[i * 3 + 1]!, lut[i * 3 + 2]!, 255], i * 4);
    }
    c.getContext('2d')!.putImageData(img, 0, 0);
  }, [colormap]);
  return (
    <div className="colorbar" style={{ color: cssVar('--text-muted') }}>
      <span>{formatValue(lo)}</span>
      <canvas ref={ref} aria-hidden="true" />
      <span>{formatValue(hi)}</span>
      <span className="colorbar__unit">
        {unit}
        {stretch !== 'linear' ? ` · ${stretch} stretch` : ''}
      </span>
    </div>
  );
}
