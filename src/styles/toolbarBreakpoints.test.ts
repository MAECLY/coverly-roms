/// <reference types="node" />
import { readFileSync } from 'node:fs';
import path from 'node:path';

import { describe, expect, it } from 'vitest';

// Read from disk: Vitest's CSS handling empties a `?raw` .css import.
const css = readFileSync(path.resolve(__dirname, 'globals.css'), 'utf8');

/** Widths of every `@media (<kind>-width: Npx)` block whose body names `selector`. */
function breakpoints(kind: 'min' | 'max', selector: string): number[] {
  const re = new RegExp(
    `@media \\(${kind}-width: (\\d+)px\\) \\{([\\s\\S]*?)\\n\\}`,
    'g',
  );
  return [...css.matchAll(re)]
    .filter((m) => m[2]!.includes(selector))
    .map((m) => Number(m[1]));
}

describe('library toolbar breakpoints', () => {
  // Measured in the browser (E2E, Spanish, Fixture SD): with the six view
  // segments and every label shown the toolbar needs ~1460px for one row.
  const ONE_ROW_WITH_LABELS = 1460;

  it('collapses secondary labels before the toolbar would wrap', () => {
    const [labels] = breakpoints('max', '.toolbar-label');
    expect(labels).toBeGreaterThanOrEqual(ONE_ROW_WITH_LABELS);
  });

  it('shows the icons exactly where the labels hide', () => {
    const [labels] = breakpoints('max', '.toolbar-label');
    const [icons] = breakpoints('min', '.toolbar-icon');
    expect(icons).toBe(labels! + 1);
  });

  it('keeps one row from the 900px minimum window width up', () => {
    // tauri.conf.json minWidth is 900: from there the name truncates
    // instead of the row wrapping (E2E: Spanish, Fixture SD, 900px).
    const [oneRow] = breakpoints('min', 'flex-wrap: nowrap');
    expect(oneRow).toBeLessThanOrEqual(900);
  });

  it('keeps the six view segments wider than the label collapse point', () => {
    const [segments] = breakpoints('max', '.view-switcher__segments');
    const [labels] = breakpoints('max', '.toolbar-label');
    expect(segments).toBeLessThan(labels!);
  });

  // Measured the same way with a library open: «Importar…» and
  // «Almacenamiento» need 1707px, before the name gets any.
  const LIBRARY_ROW_WITH_LABELS = 1707;
  const NAME = 110;

  it('hides the labels of a library until its name fits beside them', () => {
    const [labels] = breakpoints('max', '.toolbar--library .toolbar-label');
    expect(labels).toBeGreaterThanOrEqual(LIBRARY_ROW_WITH_LABELS + NAME);
    const icons = breakpoints('min', '.toolbar-icon');
    expect(icons).toContain(labels! + 1);
  });

  it('keeps room for the name where the six segments come in', () => {
    // 1200px is the default window: the search box gives way, not the name.
    const [tight] = breakpoints('max', '.toolbar-title');
    const [segments] = breakpoints('max', '.view-switcher__segments');
    expect(tight).toBeGreaterThan(1200);
    expect(tight).toBeGreaterThan(segments!);
  });
});
