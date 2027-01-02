import { HardDrive, Import, Plus } from 'lucide-react';
import { useContext, useEffect, useState } from 'react';

import { AddDeviceDialog } from '@/components/devices/AddDeviceDialog';
import { DeviceRowItem } from '@/components/devices/DeviceRowItem';
import { Tip } from '@/components/library/Tip';
import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { errorKey } from '@/ipc/errors';
import type { DeviceVolume, LibraryHome, Volume } from '@/ipc/types';
import { profileName } from '@/lib/devices';
import { formatDecimalSize } from '@/lib/format';
import { shownPath } from '@/lib/shownPath';
import { useDevicesStore } from '@/stores/devicesStore';
import { useNavStore } from '@/stores/navStore';

import { holdsLibrary, importBlocked } from './home';

import '@/components/devices/devices.css';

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

/** A card or drive that is not a device: as the list of the disks tells
 * it, as the devices do, or both. */
interface Card extends Volume {
  seen: DeviceVolume | null;
}

/**
 * «Dispositivos» on Inicio (devices spec §11.1): the consoles and cards
 * that were added, how each one is, and what is connected and is not one
 * yet, to add it, import it into the library or open it on its own.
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
  const locale = useContext(LocaleContext);
  const view = useDevicesStore((s) => s.view);
  const status = useDevicesStore((s) => s.status);
  const error = useDevicesStore((s) => s.error);
  /** The window that adds one, at this folder; null: at none yet. */
  const [adding, setAdding] = useState<{ path: string | null } | null>(null);
  const hasLibrary = Boolean(home?.library);
  const blocked = home && !canImport ? importBlocked(home) : null;
  const blockedReason = blocked
    ? t(`start.library.${blocked.key}`, blocked.values)
    : null;

  // Without a library the list has only cards; it is asked again when one
  // is made, and when the window comes back.
  useEffect(() => {
    const reload = () => void useDevicesStore.getState().load();
    reload();
    window.addEventListener('focus', reload);
    return () => window.removeEventListener('focus', reload);
  }, [hasLibrary]);

  const devices = view?.devices ?? [];
  const own = new Set(devices.map((d) => d.path && shownPath(d.path)));
  const seen = view?.volumes ?? [];
  const cards: Card[] = [
    ...seen.map((v) => ({ path: v.path, name: v.label, seen: v })),
    ...volumes
      .filter((v) => !seen.some((s) => shownPath(s.path) === shownPath(v.path)))
      .map((v) => ({ ...v, seen: null })),
  ].filter((v) => !own.has(shownPath(v.path)));
  const asked = new Set<string>();

  function toLibrary() {
    const block = document.getElementById('library-heading');
    block?.scrollIntoView({ block: 'start' });
    block?.parentElement
      ?.querySelector<HTMLElement>('button:not(:disabled)')
      ?.focus({ preventScroll: true });
  }

  return (
    <section aria-labelledby="devices-heading" className="flex flex-col gap-2">
      <div className="flex min-h-8 items-center gap-3">
        <h2
          id="devices-heading"
          className="m-0 text-dense font-semibold text-cr-text"
        >
          {t('start.devices.heading')}
        </h2>
        {hasLibrary && devices.length > 1 && (
          <Button
            variant="ghost"
            size="sm"
            className="ml-auto"
            onClick={() => useNavStore.getState().openDevices()}
          >
            {t('devices.all.see')}
          </Button>
        )}
        {hasLibrary && (
          <Button
            size="sm"
            className={devices.length > 1 ? undefined : 'ml-auto'}
            onClick={() => setAdding({ path: null })}
          >
            <Plus aria-hidden />
            {t('devices.add')}
          </Button>
        )}
      </div>
      {home && !hasLibrary && (
        <p className="m-0 flex flex-wrap items-center gap-x-2 text-ui text-cr-text-secondary">
          {t('devices.noLibrary')}
          <Button variant="link" size="sm" onClick={toLibrary}>
            {t('devices.noLibraryAction')}
          </Button>
        </p>
      )}
      {error && !adding && (
        <Alert variant="danger">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </Alert>
      )}
      {devices.length > 0 && (
        <ul className="device-list" aria-label={t('start.devices.heading')}>
          {devices.map((d) => {
            const at = d.question?.path;
            const ask = at !== undefined && !asked.has(at);
            if (at !== undefined) asked.add(at);
            return (
              <DeviceRowItem
                key={d.id}
                device={d}
                ask={ask}
                onOpen={() => useNavStore.getState().openDevice(d.id)}
              />
            );
          })}
        </ul>
      )}
      {hasLibrary && status === 'ready' && devices.length === 0 && (
        <p className="m-0 text-ui text-cr-text-secondary">
          {t('devices.empty')}
        </p>
      )}
      {cards.length === 0 && home && !hasLibrary && (
        <p className="m-0 text-ui text-cr-text-secondary">
          {t('start.devices.none')}
        </p>
      )}
      {cards.length > 0 && (
        <>
          <h3
            id="devices-not-added"
            className="m-0 mt-2 text-ui font-medium text-cr-text-secondary"
          >
            {t(hasLibrary ? 'devices.notAdded' : 'devices.state.connected')}
          </h3>
          <ul className="device-list" aria-labelledby="devices-not-added">
            {cards.map((v) => (
              <li key={v.path} className="device-line">
                <span className="device-line__icon">
                  <HardDrive aria-hidden className="size-4" />
                </span>
                <span className="device-line__name" title={shownPath(v.path)}>
                  {v.name}
                </span>
                <span className="device-line__facts device-line__facts--volume">
                  <span>
                    {v.seen?.total != null &&
                      formatDecimalSize(v.seen.total, locale)}
                  </span>
                  <span>
                    {v.seen?.boot
                      ? t('devices.boot')
                      : v.seen?.profile_id
                        ? t('devices.looksLike', {
                            profile: profileName(t, v.seen.profile_id),
                          })
                        : ''}
                  </span>
                </span>
                {!v.seen?.boot && (
                  <span className="device-line__actions">
                    {hasLibrary && v.seen && !holdsLibrary(v, home) && (
                      <Button
                        size="sm"
                        aria-label={t('devices.addNamed', { name: v.name })}
                        onClick={() => setAdding({ path: v.path })}
                      >
                        {t('devices.addThis')}
                      </Button>
                    )}
                    {hasLibrary &&
                      (holdsLibrary(v, home) ? (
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
                )}
              </li>
            ))}
          </ul>
          <p className="m-0 text-caption text-cr-text-secondary">
            {t('devices.initialise')}
          </p>
        </>
      )}
      {adding && (
        <AddDeviceDialog
          path={adding.path}
          onClose={() => setAdding(null)}
          onOpen={(id) => {
            setAdding(null);
            useNavStore.getState().openDevice(id);
          }}
        />
      )}
    </section>
  );
}
