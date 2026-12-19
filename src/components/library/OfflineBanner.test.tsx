import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';

import { OfflineBanner } from './OfflineBanner';

describe('OfflineBanner', () => {
  it('names the volume and the last read', () => {
    render(
      <I18nProvider locale="en">
        <OfflineBanner
          offline={{ volume: 'TinyExt', read_at: 1_766_052_000 }}
        />
      </I18nProvider>,
    );
    expect(screen.getByRole('status')).toHaveTextContent(
      /^TinyExt isn't connected\. You're seeing what was there at the last read \(.*2025.*\)\.$/,
    );
  });

  it('says so when it was never read', () => {
    render(
      <I18nProvider locale="es">
        <OfflineBanner offline={{ volume: 'SD', read_at: 0 }} />
      </I18nProvider>,
    );
    expect(screen.getByRole('status')).toHaveTextContent('(—)');
  });
});
