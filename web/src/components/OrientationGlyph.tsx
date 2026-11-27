import type { DiskFit } from '../worker/types';

const C = 120;
const R = 82;

/** Sky (E, N) → SVG coordinates, with East to the left and North up. */
function sky(e: number, n: number, scale = 1): [number, number] {
  return [C - e * scale, C - n * scale];
}

/**
 * The disk as it appears on the sky, with the receding and approaching
 * halves of the major axis, the near side and the projected spin axis.
 */
export function OrientationGlyph({ fit, solution }: { fit: DiskFit; solution: 0 | 1 }) {
  const pa = (fit.paDeg.value * Math.PI) / 180;
  const inc = (fit.inclinationDeg.value * Math.PI) / 180;
  const m: [number, number] = [Math.sin(pa), Math.cos(pa)];
  const [rx, ry] = sky(m[0], m[1], R);
  const [ax, ay] = sky(-m[0], -m[1], R);
  const angle = (Math.atan2(ry - C, rx - C) * 180) / Math.PI;
  const spin = fit.spinCandidates[solution];
  const normal = fit.normalCandidates[solution];
  const [sx, sy] = sky(spin[0], spin[1], R * 1.15);
  // On the line of sight through sky direction u, the disk is at
  // z = −(n·u)/n_z, so the near side (z > 0) lies toward −(n_E, n_N).
  const nearLen = Math.hypot(normal[0], normal[1]);
  const near = nearLen > 0.05 ? sky(-normal[0] / nearLen, -normal[1] / nearLen, Math.max(R * Math.cos(inc) * 0.7, 26)) : null;
  const toward = spin[2] >= 0;
  return (
    <figure className="glyph" style={{ margin: 0 }}>
      <svg viewBox="0 0 240 240" role="img" aria-label="Disk orientation on the sky">
        <defs>
          <marker id="arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
            <path d="M0,0 L10,5 L0,10 z" fill="var(--select)" />
          </marker>
        </defs>
        <rect x="0" y="0" width="240" height="240" rx="8" fill="var(--plot-bg)" />
        <ellipse
          cx={C}
          cy={C}
          rx={R}
          ry={Math.max(1.5, R * Math.cos(inc))}
          transform={`rotate(${angle} ${C} ${C})`}
          fill="var(--accent-soft)"
          stroke="var(--accent)"
          strokeWidth="1.5"
        />
        <line x1={C} y1={C} x2={rx} y2={ry} stroke="#ff6b6b" strokeWidth="2.5" />
        <line x1={C} y1={C} x2={ax} y2={ay} stroke="#5aa9ff" strokeWidth="2.5" />
        <text x={rx + (rx - C) * 0.12} y={ry + (ry - C) * 0.12} fill="#ff6b6b" fontSize="11" textAnchor="middle" dominantBaseline="middle">
          receding
        </text>
        <text x={ax + (ax - C) * 0.12} y={ay + (ay - C) * 0.12} fill="#5aa9ff" fontSize="11" textAnchor="middle" dominantBaseline="middle">
          approaching
        </text>
        {near && (
          <text x={near[0]} y={near[1]} fill="var(--text-muted)" fontSize="10" textAnchor="middle" dominantBaseline="middle">
            near side
          </text>
        )}
        <line x1={C} y1={C} x2={sx} y2={sy} stroke="var(--select)" strokeWidth="2" markerEnd="url(#arrow)" />
        {/* Line-of-sight component: ⊙ toward the observer, ⊗ away. */}
        <circle cx={C} cy={C} r="6" fill="var(--plot-bg)" stroke="var(--select)" strokeWidth="1.5" />
        {toward ? (
          <circle cx={C} cy={C} r="1.8" fill="var(--select)" />
        ) : (
          <path d={`M${C - 3.5},${C - 3.5} L${C + 3.5},${C + 3.5} M${C + 3.5},${C - 3.5} L${C - 3.5},${C + 3.5}`} stroke="var(--select)" strokeWidth="1.5" />
        )}
        <g stroke="var(--text-muted)" strokeWidth="1.2" fill="var(--text-muted)" fontSize="10">
          <line x1="214" y1="226" x2="214" y2="206" />
          <text x="214" y="200" textAnchor="middle" stroke="none">N</text>
          <line x1="214" y1="226" x2="194" y2="226" />
          <text x="187" y="229" textAnchor="middle" stroke="none">E</text>
        </g>
      </svg>
      <figcaption className="muted" style={{ fontSize: 12, marginTop: 6 }}>
        Sky view, North up and East left. The <span style={{ color: 'var(--select)' }}>arrow</span> is the spin
        axis projected on the sky; the center symbol shows it points {toward ? 'toward (⊙)' : 'away from (⊗)'} us.
      </figcaption>
    </figure>
  );
}
