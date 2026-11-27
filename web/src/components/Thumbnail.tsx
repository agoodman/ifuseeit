import { useState } from 'react';
import type { CatalogEntry } from '../lib/catalog';
import { thumbnailUrl } from '../lib/urls';

/** SDSS gri thumbnail of the galaxy with the IFU footprint. */
export function Thumbnail({ entry, className }: { entry: CatalogEntry; className?: string }) {
  const [failed, setFailed] = useState(false);
  if (failed) {
    return (
      <div className={`thumb-fallback ${className ?? ''}`} role="img" aria-label="No thumbnail">
        no image
      </div>
    );
  }
  return (
    <img
      className={className}
      src={thumbnailUrl(entry)}
      alt={`SDSS image of ${entry.plateifu}`}
      loading="lazy"
      onError={() => setFailed(true)}
    />
  );
}
