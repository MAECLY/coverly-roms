import { HardDrive, Import } from 'lucide-react';

import { Tip } from '@/components/library/Tip';
import { Button } from '@/components/ui/button';
import { useT } from '@/i18n/useT';
import type { LibraryHome, Volume } from '@/ipc/types';

import { holdsLibrary, importBlocked } from './home';

export interface DevicesSectionProps {
  volumes: readonly Volume[];
  /** The library, when there is one: devices import into it. */
  home: LibraryHome | null;
  /** Importing is possible (a connected, writable root exists). */
  canImport: boolean;
  onImport(volume: Volume): void;
  onOpen(volume: Volume): void;
  opening: boolean;
}

/**
 * «Dispositivos» on Inicio (library spec §8.2): every mounted card or
 * drive, to import into the library or to open on its own.
 */
export function DevicesSection({
  volumes,
  home,
  canImport,
  onImport,
  onOpen,
  opening,
}: DevicesSectionProps) {
  const t = useT();
  const hasLibrary = Boolean(home?.library);
  const blocked = home && !canImport ? importBlocked(home) : null;
  const blockedReason = blocked
    ? t(`start.library.${blocked.key}`, blocked.values)
    : null;
  return (
    <section aria-labelledby="devices-heading" className="flex flex-col gap-2">
      <h2
        id="devices-heading"
        className="m-0 text-dense font-semibold text-cr-text"
      >
        {t('start.devices.heading')}
      </h2>
      {volumes.length === 0 ? (
        <p className="m-0 text-ui text-cr-text-secondary">
          {t('start.devices.none')}
        </p>
      ) : (
        <ul className="m-0 flex list-none flex-col p-0">
          {volumes.map((v) => {
            const holds = holdsLibrary(v, home);
            return (
              <li
                key={v.path}
                className="flex flex-wrap items-center gap-x-3 gap-y-2 border-b border-cr-border py-2.5"
              >
                <HardDrive
                  aria-hidden
                  className="size-4 shrink-0 text-cr-text-secondary"
                />
                <span className="flex min-w-0 flex-1 basis-[16rem] items-baseline gap-3">
                  <span
                    className="truncate text-ui font-semibold text-cr-text"
                    title={v.name}
                  >
                    {v.name}
                  </span>
                  <span
                    className="min-w-0 truncate font-mono text-caption text-cr-text-secondary"
                    title={v.path}
                  >
                    {v.path}
                  </span>
                </span>
                <span className="ml-auto flex shrink-0 items-center gap-2">
                  {hasLibrary &&
                    (holds ? (
                      <span className="text-ui text-cr-text-secondary">
                        {t('start.devices.holdsLibrary')}
                      </span>
                    ) : canImport || !blockedReason ? (
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={opening || !canImport}
                        onClick={() => onImport(v)}
                      >
                        <Import aria-hidden />
                        {t('start.devices.import')}
                      </Button>
                    ) : (
                      // Focusable and with its reason, like «Importar…».
                      <Tip content={blockedReason}>
                        <Button
                          variant="outline"
                          size="sm"
                          aria-disabled
                          className="aria-disabled:text-cr-text-disabled"
                        >
                          <Import aria-hidden />
                          {t('start.devices.import')}
                        </Button>
                      </Tip>
                    ))}
                  <Button
                    variant="ghost"
                    size="sm"
                    aria-label={t('start.openVolume', { name: v.name })}
                    disabled={opening}
                    onClick={() => onOpen(v)}
                  >
                    {t('start.devices.open')}
                  </Button>
                </span>
              </li>
            );
          })}
        </ul>
      )}
      {hasLibrary && (
        <p className="m-0 text-caption text-cr-text-secondary">
          {t('start.devices.soon')}
        </p>
      )}
    </section>
  );
}
