/** Types shared between the data worker and the UI. */

export interface CacheEntry {
  id: string;
  url: string;
  bytes: number;
  /** ms since epoch */
  fetchedAt: number;
  lastOpened: number | null;
}

export interface StorageInfo {
  usage: number | null;
  quota: number | null;
  persisted: boolean;
  backend: 'opfs' | 'indexeddb';
}

export interface Progress {
  loaded: number;
  total: number;
}

export interface Wcs {
  crpix: [number, number];
  crval: [number, number];
  cd: [[number, number], [number, number]];
}

export interface CubeMeta {
  plateifu: string;
  mangaid: string;
  objectRa: number | null;
  objectDec: number | null;
  fluxUnit: string;
  drpVersion: string;
}

/** What the UI receives after a cube is loaded in the worker. */
export interface CubeInfo {
  id: string;
  nx: number;
  ny: number;
  nchan: number;
  wave: Float64Array;
  integrated: Float32Array;
  /** Broadband image, [y][x]. */
  image: Float32Array;
  meta: CubeMeta;
  wcs: Wcs;
  loadSeconds: number;
}

export type InclinationMode =
  | { mode: 'prior'; sigmaDeg: number }
  | { mode: 'free' }
  | { mode: 'fixed'; deg: number };

/** Mirrors `RotationOpts` in ifu-core. */
export interface RotationOpts {
  z: number;
  snrMin: number;
  inclination: InclinationMode;
  axisRatio: number | null;
  effectiveRadiusArcsec: number | null;
  clipSigma: number;
}

export interface Measured {
  value: number;
  err: number;
}

export interface AtRadius {
  radiusArcsec: number;
  radiusKpc: number;
  vKms: number;
  omegaKmsPerKpc: number;
  omegaRadPerS: number;
  periodMyr: number;
}

export type Vec2 = [number, number];
export type Vec3 = [number, number, number];

export interface DiskFit {
  centerPx: Vec2;
  centerOffsetArcsec: [Measured, Measured];
  centerRadec: Vec2;
  paDeg: Measured;
  inclinationDeg: Measured;
  inclinationSource: 'prior' | 'free' | 'fixed';
  inclinationPriorDeg: number | null;
  vsysKms: Measured;
  vmaxKms: Measured;
  turnoverRadiusArcsec: Measured;
  turnoverRadiusKpc: number;
  normalCandidates: [Vec3, Vec3];
  spinCandidates: [Vec3, Vec3];
  spinSkyPaDeg: number;
  angularDiameterDistanceMpc: number;
  kpcPerArcsec: number;
  omegaInnerKmsPerKpc: number;
  omegaInnerRadPerS: number;
  atEffectiveRadius: AtRadius | null;
  chi2Red: number;
  residualRmsKms: number;
  nUsed: number;
  nClipped: number;
  converged: boolean;
  maxRadiusArcsec: number;
  curveStillRising: boolean;
  model: number[];
  residual: number[];
  overlay: {
    centerPx: Vec2;
    recedingEndPx: Vec2;
    approachingEndPx: Vec2;
    ellipsePx: Vec2[];
  };
}

export type FitStatus = 'ok' | 'lowSnr' | 'tooFaceOn' | 'notConverged';

/** Mirrors `RotationResult` in ifu-core. */
export interface RotationResult {
  status: FitStatus;
  message: string;
  notes: string[];
  nx: number;
  ny: number;
  velocity: number[];
  nValid: number;
  fit: DiskFit | null;
}

export interface StoredResult {
  id: string;
  version: string;
  opts: RotationOpts;
  result: RotationResult;
  computedAt: number;
  seconds: number;
}
