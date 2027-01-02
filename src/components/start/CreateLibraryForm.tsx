import { FolderPlus, Star, X } from 'lucide-react';
import { useEffect, useId, useState, type FormEvent } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { NativeSelect } from '@/components/ui/select';
import { SimpleTooltip } from '@/components/ui/tooltip';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey } from '@/ipc/errors';
import type { ProfileInfo } from '@/ipc/types';
import { shownPath } from '@/lib/shownPath';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { folderName, MASTER_LAYOUT, shortPath } from './home';

export interface CreateLibraryFormProps {
  /** Folders already chosen (the suggestion, when «Usar esta carpeta»). */
  initialRoots?: string[];
  onCancel(): void;
}

/** What a layout with game folders makes of one modern game (§8.3). */
const PREVIEW = [
  'PS4/Juego/Juego.pkg',
  'PS4/Juego/Updates/…',
  'PS4/Juego/DLC/…',
];

/**
 * The library block opened in place into the form that creates it
 * (library spec §8.3): a name, its folders (the first one is the main
 * one) and the structure the library reads them with. Nothing is moved
 * by creating a library.
 */
export function CreateLibraryForm({
  initialRoots = [],
  onCancel,
}: CreateLibraryFormProps) {
  const t = useT();
  const id = useId();
  const error = useMyLibraryStore((s) => s.error);
  const [name, setName] = useState(() => t('start.create.defaultName'));
  const [roots, setRoots] = useState<string[]>(initialRoots);
  const [layout, setLayout] = useState(MASTER_LAYOUT);
  const [custom, setCustom] = useState<ProfileInfo[]>([]);
  const [busy, setBusy] = useState(false);

  // Custom layouts with game folders can be the library's structure too.
  useEffect(() => {
    let alive = true;
    void getBackend()
      .then((b) => b.listProfiles())
      .then(
        (list) => {
          if (!alive || !Array.isArray(list)) return;
          setCustom(
            list.filter((p) => !p.builtin && p.profile.game_folders === true),
          );
        },
        () => undefined,
      );
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => () => useMyLibraryStore.getState().clearError(), []);

  async function addRoot() {
    let path: string | null;
    try {
      path = await (await getBackend()).pickFolder();
    } catch {
      return;
    }
    if (path && !roots.includes(path)) {
      useMyLibraryStore.getState().clearError();
      setRoots([...roots, path]);
    }
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (roots.length === 0 || !name.trim()) return;
    setBusy(true);
    await useMyLibraryStore.getState().create(name.trim(), layout, roots);
    setBusy(false);
  }

  const reason =
    error?.code === 'root-invalid' && error.detail
      ? t(`start.create.rootInvalid.${error.detail}`)
      : error?.code === 'disk-has-location'
        ? t('start.create.sameDisk')
        : error
          ? t(errorKey(error.code), { detail: error.detail ?? '' })
          : null;

  return (
    <form
      aria-labelledby={`${id}-title`}
      className="flex flex-col gap-5"
      onSubmit={(e) => void submit(e)}
    >
      <h3
        id={`${id}-title`}
        className="m-0 font-display text-title font-semibold text-cr-text"
      >
        {t('start.create.title')}
      </h3>
      <div className="flex max-w-[28rem] flex-col gap-1.5">
        <label
          htmlFor={`${id}-name`}
          className="text-ui font-semibold text-cr-text"
        >
          {t('start.create.name')}
        </label>
        <Input
          id={`${id}-name`}
          value={name}
          required
          onChange={(e) => setName(e.target.value)}
        />
      </div>
      <fieldset className="m-0 flex flex-col gap-1.5 border-0 p-0">
        <legend className="mb-1.5 p-0 text-ui font-semibold text-cr-text">
          {t('start.library.roots')}
        </legend>
        {roots.length > 0 && (
          <ul className="m-0 flex list-none flex-col p-0">
            {roots.map((path, i) => (
              <li
                key={path}
                className="flex min-w-0 items-center gap-3 border-b border-cr-border py-1.5"
              >
                <span className="truncate text-ui font-semibold text-cr-text">
                  {folderName(path)}
                </span>
                <span
                  className="min-w-0 flex-1 truncate font-mono text-caption text-cr-text-secondary"
                  title={shownPath(path)}
                >
                  {shortPath(path)}
                </span>
                {i === 0 && (
                  <Badge variant="primary">
                    <Star aria-hidden className="fill-current" />
                    {t('start.library.main')}
                  </Badge>
                )}
                <SimpleTooltip
                  content={t('start.create.remove', { name: folderName(path) })}
                >
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    className="size-7 text-cr-text-secondary"
                    aria-label={t('start.create.remove', {
                      name: folderName(path),
                    })}
                    onClick={() => {
                      useMyLibraryStore.getState().clearError();
                      setRoots(roots.filter((r) => r !== path));
                    }}
                  >
                    <X aria-hidden />
                  </Button>
                </SimpleTooltip>
              </li>
            ))}
          </ul>
        )}
        <div>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => void addRoot()}
          >
            <FolderPlus aria-hidden />
            {t('start.library.addRoot')}
          </Button>
        </div>
        {reason && (
          <p role="alert" className="m-0 text-ui text-cr-danger">
            {reason}
          </p>
        )}
      </fieldset>
      <div className="flex max-w-[28rem] flex-col gap-1.5">
        <label
          htmlFor={`${id}-layout`}
          className="text-ui font-semibold text-cr-text"
        >
          {t('start.create.layout')}
        </label>
        <NativeSelect
          id={`${id}-layout`}
          value={layout}
          onChange={(e) => setLayout(e.target.value)}
        >
          <option value={MASTER_LAYOUT}>
            {t('start.create.layoutMaster')}
          </option>
          {custom.map((p) => (
            <option key={p.profile.id} value={p.profile.id}>
              {p.profile.name}
            </option>
          ))}
        </NativeSelect>
        <pre className="m-0 font-mono text-caption leading-relaxed text-cr-text-secondary">
          {PREVIEW.join('\n')}
        </pre>
      </div>
      <div className="flex flex-wrap items-center gap-2 border-t border-cr-border pt-4">
        <Button
          type="submit"
          variant="primary"
          loading={busy}
          disabled={roots.length === 0 || !name.trim()}
        >
          {t('start.create.submit')}
        </Button>
        <Button type="button" variant="ghost" onClick={onCancel}>
          {t('start.create.cancel')}
        </Button>
      </div>
    </form>
  );
}
