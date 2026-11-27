// Fails fast when the generated MaNGA catalog is missing. The catalog is
// gitignored and built once per machine (docs/plans/phase-1.md §5.2).
import { existsSync } from 'node:fs';

const path = new URL('../public/catalog/manga-dr17.json', import.meta.url);
if (!existsSync(path)) {
  console.error(
    '\n  The dataset catalog is missing (web/public/catalog/manga-dr17.json).\n' +
      '  Build it once with:\n\n' +
      '      cargo xtask catalog\n\n' +
      '  from the repository root. It downloads the 75 MB SDSS drpall file into .cache/.\n',
  );
  process.exit(1);
}
