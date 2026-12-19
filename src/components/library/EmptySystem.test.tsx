import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { createMockBackend } from '@/ipc/mock/mockBackend';

import { EmptySystem } from './EmptySystem';

describe('EmptySystem', () => {
  beforeEach(() => {
    setBackend(createMockBackend({ delayMs: 0, storage: null }));
  });

  it('says_why_nothing_can_be_dropped_when_every_drive_is_away', () => {
    render(
      <I18nProvider locale="es">
        <EmptySystem
          system={{ name: 'Game Boy', system_id: 'gb' }}
          onImport={vi.fn()}
          onDrop={vi.fn()}
          blocked="Conecta TinyExt para importar."
        />
      </I18nProvider>,
    );
    expect(screen.getByRole('status')).toHaveTextContent(
      'Conecta TinyExt para importar.',
    );
    expect(
      screen.queryByRole('button', { name: 'Importar…' }),
    ).not.toBeInTheDocument();
  });

  it('offers_import_when_a_location_can_receive', () => {
    render(
      <I18nProvider locale="es">
        <EmptySystem
          system={{ name: 'Game Boy', system_id: 'gb' }}
          onImport={vi.fn()}
          onDrop={vi.fn()}
        />
      </I18nProvider>,
    );
    expect(
      screen.getByRole('button', { name: 'Importar…' }),
    ).toBeInTheDocument();
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
  });
});
