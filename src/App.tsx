import { useEffect, useRef } from 'react';

import { CopyHost } from '@/components/devices/copy/CopyHost';
import { StorageJobHost } from './components/storage/StorageJobHost';
import { AllDevicesScreen } from './screens/AllDevicesScreen';
import { DeviceScreen } from './screens/DeviceScreen';
import { DuplicatesScreen } from './screens/DuplicatesScreen';
import { LibraryScreen } from './screens/LibraryScreen';
import { OrganizeScreen } from './screens/OrganizeScreen';
import { SettingsScreen } from './screens/SettingsScreen';
import { StorageScreen } from './screens/StorageScreen';
import { StartScreen } from './screens/StartScreen';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';
import { useDevicesStore } from './stores/devicesStore';
import { useJobStore } from './stores/jobStore';
import { useLibraryStore } from './stores/libraryStore';
import { useNavStore } from './stores/navStore';

export default function App() {
  const status = useLibraryStore((s) => s.status);
  const screen = useNavStore((s) => s.screen);
  const ready = status === 'ready';
  // Job events for as long as a library is open, whatever screen shows:
  // art a job writes while Settings is open still reaches the grid.
  useEffect(() => {
    if (!ready) return;
    let alive = true;
    let off: (() => void) | undefined;
    void useJobStore
      .getState()
      .connect()
      .then(
        (release) => {
          if (alive) off = release;
          else release();
        },
        () => undefined,
      );
    return () => {
      alive = false;
      off?.();
    };
  }, [ready]);
  // A card that is connected, and what is read of it, on any screen.
  useEffect(() => {
    let alive = true;
    let off: (() => void) | undefined;
    void useDevicesStore
      .getState()
      .connect()
      .then(
        (release) => {
          if (alive) off = release;
          else release();
        },
        () => undefined,
      );
    return () => {
      alive = false;
      off?.();
    };
  }, []);
  // A copy to a card, too.
  useEffect(() => {
    let alive = true;
    let off: (() => void) | undefined;
    void useDeviceCopyStore
      .getState()
      .connect()
      .then(
        (release) => {
          if (alive) off = release;
          else release();
        },
        () => undefined,
      );
    return () => {
      alive = false;
      off?.();
    };
  }, []);
  // Back from Settings: focus returns to the control that opened it, on
  // whichever screen that was. A screen can have several openers (the
  // organise options and a «Configurar» notice), so the one clicked is
  // remembered by its place among them; the screen mounts again in the
  // same order. Links inside Settings (to another tab or card) are
  // openers too, but they never replace the one that left the screen.
  const shown = useRef(screen);
  const opener = useRef(0);
  useEffect(() => {
    const note = (ev: Event) => {
      if (useNavStore.getState().screen === 'settings') return;
      const at = ev.target instanceof Element ? ev.target : null;
      // A link in a panel that closes names the control that opened it.
      const via = at
        ?.closest('[data-settings-via]')
        ?.getAttribute('data-settings-via');
      const el = via
        ? document.getElementById(via)
        : at?.closest('[data-settings-opener]');
      if (!el) return;
      const all = [...document.querySelectorAll('[data-settings-opener]')];
      opener.current = Math.max(0, all.indexOf(el));
    };
    document.addEventListener('click', note, true);
    return () => document.removeEventListener('click', note, true);
  }, []);
  useEffect(() => {
    if (shown.current === 'settings' && screen !== 'settings') {
      const all = document.querySelectorAll<HTMLElement>(
        '[data-settings-opener]',
      );
      (all[opener.current] ?? all[0])?.focus();
      opener.current = 0;
    }
    shown.current = screen;
  }, [screen]);
  return (
    <>
      {screen === 'settings' ? (
        <SettingsScreen />
      ) : screen === 'organize' ? (
        <OrganizeScreen />
      ) : screen === 'duplicates' ? (
        <DuplicatesScreen />
      ) : screen === 'storage' ? (
        <StorageScreen />
      ) : screen === 'device' ? (
        <DeviceScreen />
      ) : screen === 'devices' ? (
        <AllDevicesScreen />
      ) : ready ? (
        <LibraryScreen />
      ) : (
        <StartScreen />
      )}
      {/* A move goes on, and says how it ended, on any screen. */}
      <StorageJobHost />
      <CopyHost />
    </>
  );
}
