import { useSyncExternalStore } from 'react';

export type Route = { name: 'browse' } | { name: 'dataset'; id: string };

/** Parse a location hash: `#/` → browse, `#/dataset/8485-1901` → dataset. */
export function parseHash(hash: string): Route {
  const m = /^#\/dataset\/([^/?#]+)\/?$/.exec(hash);
  if (m?.[1]) return { name: 'dataset', id: decodeURIComponent(m[1]) };
  return { name: 'browse' };
}

export function datasetHref(id: string): string {
  return `#/dataset/${encodeURIComponent(id)}`;
}

function subscribe(cb: () => void): () => void {
  window.addEventListener('hashchange', cb);
  return () => window.removeEventListener('hashchange', cb);
}

/** The current route, re-rendering on hash changes (including browser Back). */
export function useRoute(): Route {
  const hash = useSyncExternalStore(subscribe, () => window.location.hash);
  return parseHash(hash);
}

let cameFromBrowse = false;

/** Record that the user opened a dataset from the browse view. */
export function markOpenedFromBrowse(): void {
  cameFromBrowse = true;
}

/**
 * Go back to the browse view. When the dataset was opened from the browse
 * view, use history so the in-app and browser Back buttons agree (and the
 * browse scroll position and filters are kept); after a deep link, replace
 * the hash instead of leaving the app.
 */
export function goBack(): void {
  if (cameFromBrowse) {
    cameFromBrowse = false;
    window.history.back();
  } else {
    window.location.hash = '#/';
  }
}

/** Forget how the current dataset was reached (on returning to browse). */
export function clearOpenedFromBrowse(): void {
  cameFromBrowse = false;
}
