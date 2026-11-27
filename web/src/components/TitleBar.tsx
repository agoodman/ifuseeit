import type { Route } from '../lib/router';
import { goBack } from '../lib/router';
import { CacheManager } from './CacheManager';

export function TitleBar({ route }: { route: Route }) {
  return (
    <header className="titlebar">
      {route.name === 'dataset' && (
        <button type="button" className="btn btn--ghost" onClick={goBack} aria-label="Back to datasets">
          ← Back
        </button>
      )}
      <h1 className="titlebar__title">
        <a href="#/">IFU See It</a>
      </h1>
      {route.name === 'dataset' && (
        <span className="titlebar__crumb" aria-label="Current dataset">
          / {route.id}
        </span>
      )}
      <span className="titlebar__spacer" />
      <CacheManager />
    </header>
  );
}
