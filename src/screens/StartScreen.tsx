import { Settings } from 'lucide-react';
import { useEffect, useState } from 'react';

import { AppFooter } from '@/components/AppFooter';
import { LanguageSwitch } from '@/components/LanguageSwitch';
import {
  DEFAULT_LAYOUT,
  OrganizeOffer,
} from '@/components/organize/OrganizeOffer';
import { ScanProgressView } from '@/components/ScanProgressView';
import { DevicesSection } from '@/components/start/DevicesSection';
import { importRoot } from '@/components/start/home';
import { LibraryBlock } from '@/components/start/LibraryBlock';
import { OtherFolders } from '@/components/start/OtherFolders';
import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { TooltipProvider } from '@/components/ui/tooltip';
import { UpdateBanner } from '@/components/update/UpdateBanner';
import { Wordmark } from '@/components/Wordmark';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, type BackendError } from '@/ipc/errors';
import type { FolderProbe, LibraryRoot, Volume } from '@/ipc/types';
import { useFilterStore } from '@/stores/filterStore';
import { useLibraryStore } from '@/stores/libraryStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { useNavStore } from '@/stores/navStore';
import { useSettingsStore } from '@/stores/settingsStore';

/** The probe of the folder a `no-profile` error is about. */
interface ProbeState {
  error: BackendError;
  path: string;
  /** `'failed'` keeps the error text. */
  probe: FolderProbe | 'failed';
}

export function StartScreen() {
  const t = useT();
  const status = useLibraryStore((s) => s.status);
  const home = useMyLibraryStore((s) => s.home);
  const loadHome = useMyLibraryStore((s) => s.load);
  const progress = useLibraryStore((s) => s.progress);
  const error = useLibraryStore((s) => s.error);
  const openingPath = useLibraryStore((s) => s.openingPath);
  const lastPath = useLibraryStore((s) => s.lastPath);
  const settings = useSettingsStore((s) => s.settings);
  const loadRecents = useLibraryStore((s) => s.loadRecents);
  const open = useLibraryStore((s) => s.open);
  const fail = useLibraryStore((s) => s.fail);
  const opening = status === 'opening';
  const [volumes, setVolumes] = useState<Volume[]>([]);
  const [probed, setProbed] = useState<ProbeState | null>(null);
  const noProfile =
    status === 'error' && error?.code === 'no-profile' ? error : null;
  const probePath = noProfile ? (lastPath ?? noProfile.detail ?? null) : null;

  // A folder with no known layout may still be a pile of ROMs: probe it
  // once per error (names only) and offer to organise it. Until the answer
  // for this very error arrives, neither the offer nor the banner shows.
  useEffect(() => {
    if (!noProfile || !probePath) return;
    let alive = true;
    void getBackend()
      .then((b) => b.probeFolder(probePath))
      .then(
        (probe) => {
          if (alive) setProbed({ error: noProfile, path: probePath, probe });
        },
        () => {
          if (alive)
            setProbed({ error: noProfile, path: probePath, probe: 'failed' });
        },
      );
    return () => {
      alive = false;
    };
  }, [noProfile, probePath]);

  useEffect(() => {
    void loadRecents();
    void loadHome();
  }, [loadRecents, loadHome]);

  // Drives come and go: list them now and again whenever the window
  // regains focus (after plugging in an SD card). Only the newest answer
  // counts; a failed or malformed listing shows as no drives.
  useEffect(() => {
    let latest = 0;
    function reload() {
      const ask = ++latest;
      void getBackend()
        .then((b) => b.mountedVolumes())
        .then(
          (list) => {
            if (ask === latest) setVolumes(Array.isArray(list) ? list : []);
          },
          () => {
            if (ask === latest) setVolumes([]);
          },
        );
    }
    reload();
    window.addEventListener('focus', reload);
    return () => {
      latest = -1;
      window.removeEventListener('focus', reload);
    };
  }, []);

  useEffect(() => {
    let alive = true;
    let off: (() => void) | undefined;
    void getBackend()
      .then((b) => b.onFolderDrop((path) => void open(path)))
      .then(
        (unlisten) => {
          if (alive) off = unlisten;
          else unlisten();
        },
        () => undefined,
      );
    return () => {
      alive = false;
      off?.();
    };
  }, [open]);

  async function pick() {
    let path: string | null;
    try {
      const backend = await getBackend();
      path = await backend.pickFolder();
    } catch (e) {
      fail(e);
      return;
    }
    if (path) await open(path);
  }

  /** Opens the library: its main root when it can be read, else the
   * first one that can (an offline root opens from its snapshot). */
  async function openLibrary(systemId?: string | null) {
    const roots = home?.roots ?? [];
    const root =
      roots.find((r) => r.main && r.state !== 'missing') ??
      roots.find((r) => r.state !== 'missing');
    if (!root) return;
    await useMyLibraryStore.getState().openRoot(root.id);
    if (!systemId) return;
    const lib = useLibraryStore.getState();
    if (lib.status !== 'ready' || !lib.view) return;
    const index = lib.view.systems.findIndex((s) => s.system_id === systemId);
    if (index >= 0) useFilterStore.getState().toggleSystem(index);
  }

  /** Organise with the library's import preset (D23): `source` into
   * `root`. */
  function importInto(source: string, root: LibraryRoot) {
    if (!home?.library) return;
    useNavStore.getState().openOrganize(source, {
      layout: home.library.layout,
      mode: 'copy',
      flat: true,
      locked: true,
      import: {
        rootId: root.id,
        libraryName: home.library.name,
        rootPath: root.path,
      },
    });
  }

  async function pickAndImport(root: LibraryRoot) {
    let path: string | null;
    try {
      path = await (await getBackend()).pickFolder();
    } catch (e) {
      fail(e);
      return;
    }
    if (path) importInto(path, root);
  }

  const target = home?.library ? importRoot(home) : null;

  const current = probed && probed.error === error ? probed : null;
  const probing = noProfile !== null && probePath !== null && !current;
  const offer =
    current &&
    current.probe !== 'failed' &&
    (current.probe.rom_like > 0 || current.probe.sorted_folders.length > 0)
      ? { path: current.path, probe: current.probe }
      : null;
  const defaultLayout =
    settings?.organize?.default_layout ||
    settings?.library?.default_profile ||
    DEFAULT_LAYOUT;

  return (
    <TooltipProvider>
      <div className="flex min-h-screen flex-col">
        <header className="flex items-center gap-2 border-b border-cr-border bg-cr-surface px-6 py-2.5">
          <Wordmark as="h1" size="sm" />
          <span aria-hidden className="flex-1" />
          <Button
            variant="ghost"
            size="sm"
            data-settings-opener
            onClick={() => useNavStore.getState().openSettings()}
          >
            <Settings aria-hidden />
            {t('settings.open')}
          </Button>
          <LanguageSwitch />
        </header>
        <main className="flex flex-1 justify-center px-8 py-10 start-main">
          <div className="flex w-full max-w-[880px] flex-col gap-10">
            <UpdateBanner className="m-0" />
            {opening && (
              <ScanProgressView path={openingPath} progress={progress} />
            )}
            <LibraryBlock
              opening={opening}
              onOpen={(systemId) => void openLibrary(systemId)}
              onImport={(root) => void pickAndImport(root)}
            />
            <DevicesSection
              volumes={volumes}
              home={home}
              canImport={target !== null}
              opening={opening}
              onImport={(v) => target && importInto(v.path, target)}
              onOpen={(v) => void open(v.path)}
            />
            <OtherFolders opening={opening} onPick={() => void pick()}>
              {offer && (
                <OrganizeOffer
                  probe={offer.probe}
                  defaultLayout={defaultLayout}
                  onOrganize={() =>
                    useNavStore.getState().openOrganize(offer.path)
                  }
                  onOpenSorted={(layout) => void open(offer.path, layout)}
                  onPickOther={() => void pick()}
                />
              )}
              {status === 'error' && error && !offer && !probing && (
                <Alert variant="danger">
                  <p className="m-0">
                    {t(errorKey(error.code), { detail: error.detail ?? '' })}
                  </p>
                </Alert>
              )}
            </OtherFolders>
          </div>
        </main>
        <AppFooter />
      </div>
    </TooltipProvider>
  );
}
