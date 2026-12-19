import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';

import { OfflineBanner } from './OfflineBanner';

const loc = (label: string, read_at: number, index = 1) => ({
  index,
  id: `r${index}`,
  label,
  path: `/Volumes/${label}`,
  main: false,
  state: 'offline' as const,
  read_at,
  games: 3,
  loose_files: 0,
  writable: false,
});

describe('OfflineBanner', () => {
  it('names the volume and the last read', () => {
    render(
      <I18nProvider locale="en">
        <OfflineBanner away={[loc('TinyExt', 1_766_052_000)]} />
      </I18nProvider>,
    );
    expect(screen.getByRole('status')).toHaveTextContent(
      /^TinyExt isn't connected\. You're seeing what was there at the last read \(.*2025.*\)\.Update path…Manage locations$/,
    );
  });

  it('says so when it was never read', () => {
    render(
      <I18nProvider locale="es">
        <OfflineBanner away={[loc('SD', 0)]} />
      </I18nProvider>,
    );
    expect(screen.getByRole('status')).toHaveTextContent('(—)');
  });

  it('one_away_location_offers_update_path', () => {
    render(
      <I18nProvider locale="es">
        <OfflineBanner away={[loc('TinyExt', 1)]} />
      </I18nProvider>,
    );
    expect(
      screen.getByRole('button', { name: 'Actualizar ruta…' }),
    ).toBeInTheDocument();
  });

  it('names every drive when several are away', () => {
    render(
      <I18nProvider locale="es">
        <OfflineBanner away={[loc('TinyExt', 1, 1), loc('SD', 1, 2)]} />
      </I18nProvider>,
    );
    expect(screen.getByRole('status')).toHaveTextContent(
      /^2 ubicaciones no están conectadas: TinyExt \(leída el .+\), SD \(leída el .+\)\. Ves sus juegos como en la última lectura\./,
    );
    // Each away drive's path can be updated from here, by name.
    expect(
      screen.queryByRole('button', { name: 'Actualizar ruta…' }),
    ).toBeNull();
    expect(
      screen.getByRole('button', { name: 'Actualizar ruta de TinyExt…' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Actualizar ruta de SD…' }),
    ).toBeInTheDocument();
    expect(screen.getByRole('status')).toHaveTextContent(
      /Gestionar ubicaciones$/,
    );
  });
});
