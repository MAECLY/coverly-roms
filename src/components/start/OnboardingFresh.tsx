import { Search } from 'lucide-react';
import {
  useContext,
  useEffect,
  useId,
  useMemo,
  useState,
  type FormEvent,
} from 'react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey } from '@/ipc/errors';
import type { SystemFamily, SystemInfo } from '@/ipc/types';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { MASTER_LAYOUT } from './home';
import { StepHeading } from './OnboardingStep';
import { StructureTree } from './StructureTree';

const FAMILIES: readonly SystemFamily[] = [
  'console',
  'handheld',
  'computer',
  'arcade',
  'engine',
];

/** Diacritics and case folded, for the search box. */
const fold = (s: string) =>
  s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

export interface OnboardingFreshProps {
  /** The tour (a library exists): the explanation and tree only. */
  tour?: boolean;
  onBack(): void;
  /** The library and its system folders were created. */
  onDone(path: string, job: string): void;
  /** The folder has files: offer «Ya tengo juegos» with it. */
  onUseHave(path: string): void;
}

/**
 * Path B, «Empiezo de cero» (library A.2 D51, §9.4, §24.3): where the
 * library goes (proposed, never read before «Crear»), which systems, by
 * family and searchable, nothing preselected, and how each game is laid
 * out. Creating makes only empty system folders, undoable at *Listo*.
 */
export function OnboardingFresh({
  tour = false,
  onBack,
  onDone,
  onUseHave,
}: OnboardingFreshProps) {
  const t = useT();
  const id = useId();
  const locale = useContext(LocaleContext);
  const n = new Intl.NumberFormat(locale);

  useEffect(() => () => useMyLibraryStore.getState().clearError(), []);
  const [location, setLocation] = useState('');
  const [systems, setSystems] = useState<SystemInfo[]>([]);
  const [picked, setPicked] = useState<string[]>([]);
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState(false);
  const error = useMyLibraryStore((s) => s.error);

  // The proposal is only a path: Rust never looks at it (R17).
  useEffect(() => {
    let live = true;
    void (async () => {
      const backend = await getBackend();
      const [where, list] = await Promise.all([
        tour ? Promise.resolve('') : backend.defaultFreshLocation(),
        backend.listSystems().catch(() => [] as SystemInfo[]),
      ]);
      if (!live) return;
      setLocation((now) => now || where);
      setSystems(Array.isArray(list) ? list : []);
    })();
    return () => {
      live = false;
    };
  }, [tour]);

  const visible = useMemo(() => {
    const q = fold(query.trim());
    return q ? systems.filter((s) => fold(s.name).includes(q)) : systems;
  }, [systems, query]);
  const byFamily = useMemo(
    () =>
      FAMILIES.map((f) => ({
        family: f,
        list: visible.filter((s) => s.family === f),
      })).filter((g) => g.list.length > 0),
    [visible],
  );

  function toggle(sid: string) {
    setPicked((p) =>
      p.includes(sid) ? p.filter((x) => x !== sid) : [...p, sid],
    );
  }

  function chooseVisible() {
    setPicked((p) => [
      ...p,
      ...visible.map((s) => s.id).filter((x) => !p.includes(x)),
    ]);
  }

  async function change() {
    try {
      const next = await (await getBackend()).pickFolder();
      if (next) {
        useMyLibraryStore.getState().clearError();
        setLocation(next);
      }
    } catch {
      // The proposal stays.
    }
  }

  async function create(e: FormEvent) {
    e.preventDefault();
    if (!location || picked.length === 0) return;
    setBusy(true);
    const store = useMyLibraryStore.getState();
    const job = await store.createFresh(
      t('start.create.defaultName'),
      MASTER_LAYOUT,
      location,
      picked,
    );
    setBusy(false);
    if (job) onDone(location, job);
  }

  const tree = <StructureTree picked={picked} systems={systems} />;
  if (tour)
    return (
      <div className="flex flex-col gap-5">
        <StepHeading title={t('onboard.fresh.title')} />
        <p className="m-0 max-w-[64ch] text-dense text-cr-text-secondary">
          {t('onboard.fresh.tourBody')}
        </p>
        {tree}
        <div className="flex flex-wrap items-center gap-2 border-t border-cr-border pt-4">
          <Button variant="ghost" onClick={onBack}>
            {t('onboard.back')}
          </Button>
        </div>
      </div>
    );

  const exists = error?.code === 'structure-exists';
  return (
    <form className="flex flex-col gap-6" onSubmit={(e) => void create(e)}>
      <StepHeading step={2} title={t('onboard.fresh.title')} />
      <div className="flex flex-col gap-1.5">
        <label
          htmlFor={`${id}-where`}
          className="text-ui font-semibold text-cr-text"
        >
          {t('onboard.fresh.where')}
        </label>
        <div className="flex max-w-[40rem] items-center gap-2">
          <Input
            id={`${id}-where`}
            value={location}
            readOnly
            className="font-mono text-caption"
          />
          <Button type="button" variant="outline" onClick={() => void change()}>
            {t('onboard.fresh.change')}
          </Button>
        </div>
        {exists && (
          <p
            role="alert"
            className="m-0 flex flex-wrap items-center gap-x-2 text-ui text-cr-text"
          >
            {t('onboard.fresh.exists')}
            <Button
              type="button"
              variant="link"
              size="sm"
              onClick={() => onUseHave(location)}
            >
              {t('onboard.have.title')}
            </Button>
          </p>
        )}
      </div>

      <fieldset className="m-0 flex min-w-0 flex-col gap-3 border-0 p-0">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <legend className="float-left p-0 text-ui font-semibold text-cr-text">
            {t('onboard.fresh.systems')}
          </legend>
          <div className="flex items-center gap-2">
            <div className="relative">
              <Search
                aria-hidden
                className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-cr-text-secondary"
              />
              <Input
                type="search"
                aria-label={t('onboard.fresh.search')}
                placeholder={t('onboard.fresh.search')}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                className="w-56 pl-8"
              />
            </div>
            <Button
              type="button"
              variant="ghost"
              disabled={visible.length === 0}
              onClick={chooseVisible}
            >
              {query.trim()
                ? t('onboard.fresh.allVisible', {
                    n: n.format(visible.length),
                  })
                : t('onboard.fresh.all')}
            </Button>
            {picked.length > 0 && (
              <Button
                type="button"
                variant="ghost"
                onClick={() => setPicked([])}
              >
                {t('onboard.fresh.none')}
              </Button>
            )}
          </div>
        </div>
        <div className="flex max-h-[18rem] flex-col gap-3 overflow-auto rounded-md border border-cr-border px-4 py-3">
          {byFamily.map(({ family, list }) => (
            <div
              key={family}
              role="group"
              aria-labelledby={`${id}-${family}`}
              className="grid grid-cols-[8rem_minmax(0,1fr)] gap-x-4"
            >
              <div className="flex flex-col gap-0.5 pt-0.5">
                <p
                  id={`${id}-${family}`}
                  className="m-0 text-caption font-semibold text-cr-text-secondary"
                >
                  {t(`onboard.family.${family}`)}
                </p>
                {family === 'engine' && (
                  // «Motores» is jargon: a hint with games people know.
                  <p className="m-0 text-caption text-cr-text-secondary">
                    {t('onboard.familyHint.engine')}
                  </p>
                )}
              </div>
              <ul className="m-0 flex list-none flex-wrap gap-x-4 gap-y-1.5 p-0">
                {list.map((s) => (
                  <li key={s.id} className="flex items-center gap-1.5">
                    <Checkbox
                      id={`${id}-sys-${s.id}`}
                      checked={picked.includes(s.id)}
                      onCheckedChange={() => toggle(s.id)}
                    />
                    <Label
                      htmlFor={`${id}-sys-${s.id}`}
                      className="cursor-pointer font-normal"
                    >
                      {s.name}
                    </Label>
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
        <p
          aria-live="polite"
          className="m-0 text-caption text-cr-text-secondary tabular-nums"
        >
          {t('onboard.fresh.chosen', { n: n.format(picked.length) })}
        </p>
      </fieldset>

      {tree}

      {error && !exists && (
        <p role="alert" className="m-0 text-ui text-cr-danger">
          {error.code === 'root-invalid' && error.detail
            ? t(`start.create.rootInvalid.${error.detail}`)
            : t(errorKey(error.code), { detail: error.detail ?? '' })}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2 border-t border-cr-border pt-4">
        <Button
          type="submit"
          variant="primary"
          loading={busy}
          disabled={!location || picked.length === 0}
        >
          {t('onboard.fresh.submit')}
        </Button>
        <Button type="button" variant="ghost" onClick={onBack}>
          {t('onboard.back')}
        </Button>
      </div>
    </form>
  );
}
