import {
  useContext,
  useEffect,
  useId,
  useMemo,
  useState,
  type JSX,
} from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { SystemLabel } from '@/components/system/SystemLabel';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, type BackendError } from '@/ipc/errors';
import type {
  DeviceCard,
  DeviceChange,
  DevicePlace,
  DeviceSystem,
} from '@/ipc/types';
import { profileName, withPlace } from '@/lib/devices';
import { useDevicesStore } from '@/stores/devicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { NameFields, UsesField } from './DeviceForm';
import { UnknownFolders } from './UnknownFolders';

export type DeviceSection = 'name' | 'uses' | 'folders' | 'systems';

const same = (a: unknown, b: unknown) =>
  JSON.stringify(a) === JSON.stringify(b);

/** Corrects one thing of a device, connected or not (devices spec V5).
 * Nothing changes on the card. */
export function DeviceSettingsDialog({
  device: d,
  section,
  onClose,
}: {
  device: DeviceCard;
  section: DeviceSection;
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const onCloseAutoFocus = useReturnFocus();
  const [name, setName] = useState(d.nickname);
  const [icon, setIcon] = useState(d.icon);
  const [profile, setProfile] = useState<string | null>(d.profile_id);
  const [places, setPlaces] = useState(d.places);
  const [systems, setSystems] = useState(d.systems);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<BackendError | null>(null);

  const change: DeviceChange | null = (() => {
    switch (section) {
      case 'name':
        return name.trim() !== '' && (name !== d.nickname || icon !== d.icon)
          ? { nickname: name.trim(), icon }
          : null;
      case 'uses':
        return profile !== null && profile !== d.profile_id
          ? { profile_id: profile }
          : null;
      case 'folders': {
        const changed = places.filter((p) => !d.places.some((o) => same(o, p)));
        return changed.length > 0 ? { places: changed } : null;
      }
      case 'systems': {
        const was = (id: string) => d.systems.find((s) => s.system_id === id);
        const changed = systems.filter((s) => {
          const old = was(s.system_id) ?? asProfile(s.system_id);
          return !same(old, s);
        });
        return changed.length > 0 ? { systems: changed } : null;
      }
    }
  })();

  async function save() {
    if (!change) return;
    setSaving(true);
    const refused = await useDevicesStore.getState().update(d.id, change);
    useDevicesStore.getState().clearError();
    if (!refused) {
      onClose();
      return;
    }
    setSaving(false);
    setError(refused);
  }

  const words = error
    ? t(errorKey(error.code), { detail: error.detail ?? '' })
    : null;
  /** The folder it is about; its error goes beside its field. */
  const bad = error?.code === 'device-bad-folder' ? error.detail : undefined;

  return (
    <Dialog open onOpenChange={(open) => !open && !saving && onClose()}>
      <DialogContent
        size={section === 'systems' ? 'lg' : 'md'}
        onCloseAutoFocus={onCloseAutoFocus}
        aria-describedby={undefined}
      >
        <DialogHeader>
          <DialogTitle className="pr-8">
            {t(`devices.settings.${section}`)}
          </DialogTitle>
        </DialogHeader>
        <DialogBody className="device-form">
          {section === 'name' && (
            <NameFields
              name={name}
              icon={icon}
              onName={setName}
              onIcon={setIcon}
            />
          )}
          {section === 'uses' && (
            <UsesField value={profile} onChange={setProfile} />
          )}
          {section === 'folders' && (
            <Folders
              places={places}
              onChange={(p) => {
                setError(null);
                setPlaces((all) => withPlace(all, p));
              }}
              bad={bad}
              error={words}
            />
          )}
          {section === 'systems' && d.unknown_folders.length > 0 && (
            <UnknownFolders
              folders={d.unknown_folders}
              value={systems}
              onChange={setSystems}
              defaultOpen
            />
          )}
          {section === 'systems' && (
            <Systems
              device={d}
              value={systems}
              onChange={(s) => {
                setError(null);
                setSystems((all) => [
                  ...all.filter((o) => o.system_id !== s.system_id),
                  s,
                ]);
              }}
              bad={bad}
              error={words}
            />
          )}
          {section !== 'name' && (
            <p className="device-note">
              {t(
                d.path === null
                  ? 'devices.settings.rereadsLater'
                  : 'devices.settings.rereads',
              )}
            </p>
          )}
          {error && bad === undefined && (
            <Alert variant="danger">{words}</Alert>
          )}
        </DialogBody>
        <DialogFooter>
          <Button disabled={saving} onClick={onClose}>
            {t('devices.form.cancel')}
          </Button>
          <Button
            variant="primary"
            loading={saving}
            disabled={saving || !change}
            onClick={() => void save()}
          >
            {t('devices.settings.save')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

const asProfile = (system_id: string): DeviceSystem => ({
  system_id,
  accepted: null,
  emulator: null,
  folder: null,
});

function Folders({
  places,
  onChange,
  bad,
  error,
}: {
  places: readonly DevicePlace[];
  onChange(place: DevicePlace): void;
  bad: string | undefined;
  error: string | null;
}): JSX.Element {
  const t = useT();
  const id = useId();
  return (
    <>
      {places.map((p, i) => {
        const wrong = bad !== undefined && bad === p.rel_path;
        return (
          <div key={`${p.role}/${p.emulator}`} className="grid gap-1">
            <label htmlFor={`${id}-${i}`}>
              {p.role === 'saves'
                ? t('devices.settings.savesFolder', { emulator: p.emulator })
                : t('devices.settings.romsFolder')}
            </label>
            <Input
              id={`${id}-${i}`}
              mono
              value={p.rel_path}
              placeholder={t('devices.form.root')}
              aria-invalid={wrong || undefined}
              aria-describedby={wrong ? `${id}-${i}-error` : undefined}
              onChange={(e) => onChange({ ...p, rel_path: e.target.value })}
            />
            {wrong && (
              <span
                id={`${id}-${i}-error`}
                role="alert"
                className="text-cr-danger"
              >
                {error}
              </span>
            )}
          </div>
        );
      })}
      <p className="device-note">{t('devices.settings.folderHint')}</p>
    </>
  );
}

function Systems({
  device: d,
  value,
  onChange,
  bad,
  error,
}: {
  device: DeviceCard;
  value: readonly DeviceSystem[];
  onChange(system: DeviceSystem): void;
  bad: string | undefined;
  error: string | null;
}): JSX.Element {
  const t = useT();
  const id = useId();
  const locale = useContext(LocaleContext);
  const names = useMyLibraryStore((s) => s.systemNames);
  const [there, setThere] = useState<readonly string[]>([]);
  // Of the whole table: the one on the screen may be filtered.
  useEffect(() => {
    let live = true;
    void getBackend()
      .then((b) =>
        b.deviceComparison(d.id, {
          status: null,
          todo: null,
          chosen: false,
          there: false,
          system: null,
          text: '',
          by_size: false,
          offset: 0,
          limit: 1,
        }),
      )
      .then(
        (r) => live && setThere(r.systems.map(([s]) => s)),
        () => undefined,
      );
    return () => {
      live = false;
    };
  }, [d.id]);
  const corrected = d.systems.map((s) => s.system_id).join('\n');
  const ids = useMemo(() => {
    const { compare } = new Intl.Collator(locale, { sensitivity: 'base' });
    const own = corrected === '' ? [] : corrected.split('\n');
    return [...new Set([...there, ...own])].sort((a, b) =>
      compare(names[a] ?? a, names[b] ?? b),
    );
  }, [there, corrected, names, locale]);
  const profile = profileName(t, d.profile_id);

  if (ids.length === 0)
    return <p className="device-note">{t('devices.settings.noSystems')}</p>;
  return (
    <>
      <p className="device-note">
        {t('devices.settings.gamesHint', { profile })}
      </p>
      <datalist id={`${id}-folders`}>
        {d.unknown_folders.map((f) => (
          <option key={f} value={f} />
        ))}
      </datalist>
      <ul className="device-systems">
        {ids.map((sys) => {
          const s = value.find((v) => v.system_id === sys) ?? asProfile(sys);
          const system = names[sys] ?? sys;
          const wrong = bad !== undefined && bad === s.folder;
          return (
            <li key={sys}>
              <span className="flex min-w-0 items-center gap-2.5">
                <Checkbox
                  aria-label={t('devices.settings.compare', { system })}
                  checked={s.accepted !== false}
                  onCheckedChange={(on) =>
                    onChange({ ...s, accepted: on === true ? null : false })
                  }
                />
                <SystemLabel systemId={sys} name={system} />
              </span>
              <Input
                size="sm"
                mono
                list={`${id}-folders`}
                aria-label={t('devices.settings.folderOf', { system })}
                aria-invalid={wrong || undefined}
                value={s.folder ?? ''}
                disabled={s.accepted === false}
                onChange={(e) =>
                  onChange({ ...s, folder: e.target.value || null })
                }
              />
              {same(s, asProfile(sys)) ? (
                <span className="truncate text-cr-text-secondary">
                  {t('devices.settings.asProfile', { profile })}
                </span>
              ) : (
                <Button
                  variant="link"
                  size="sm"
                  className="justify-self-start"
                  aria-label={t('devices.settings.asProfileOf', {
                    system,
                    profile,
                  })}
                  onClick={() => onChange(asProfile(sys))}
                >
                  <span className="truncate">
                    {t('devices.settings.asProfile', { profile })}
                  </span>
                </Button>
              )}
              {wrong && (
                <span role="alert" className="col-span-full text-cr-danger">
                  {error}
                </span>
              )}
            </li>
          );
        })}
      </ul>
    </>
  );
}
