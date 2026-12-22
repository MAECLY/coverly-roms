import { describe, expect, it } from 'vitest';
import registry from '../../../integrations/integrations.json';
import en from '../../../locales/en/ui.json';
import es from '../../../locales/es/ui.json';

describe.each([
  ['en', en],
  ['es', es],
])('integration texts in %s', (_, texts) => {
  it('say which field is missing, for every field of the registry', () => {
    const missing: Record<string, string> =
      texts.integrations.stateLine.missing;
    const inputs = registry.entries.flatMap((i) =>
      (i.fields ?? []).map((f) => f.input),
    );
    expect(inputs).not.toHaveLength(0);
    expect(inputs.filter((i) => !missing[i])).toEqual([]);
  });

  it('say that ScreenScraper is sent the serial', () => {
    expect(texts.integrations.service.screenscraper.privacy).toMatch(/serial/);
  });
});
