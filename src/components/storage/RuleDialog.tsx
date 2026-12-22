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
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { NativeSelect } from '@/components/ui/select';
import { LocaleContext } from '@/i18n/core';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey } from '@/ipc/errors';
import type { StorageView, SystemInfo } from '@/ipc/types';
import { systemOptionGroups } from '@/lib/systems';
import { useStorageStore } from '@/stores/storageStore';

/** The location of each system; '' is the main one, whichever it is.
 * Nothing is saved until «Guardar». */
export function RuleDialog({
  view,
  main,
  onClose,
}: {
  view: StorageView;
  main: string;
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const onCloseAutoFocus = useReturnFocus();
  const locale = useContext(LocaleContext);
  const id = useId();
  const error = useStorageStore((s) => s.error);
  const [systems, setSystems] = useState<SystemInfo[]>([]);
  const [saving, setSaving] = useState(false);
  const [picked, setPicked] = useState<ReadonlyMap<string, string>>(
    () => new Map(view.rules.map((r) => [r.system_id, r.root_id])),
  );

  useEffect(() => {
    let live = true;
    void getBackend()
      .then((b) => b.listSystems())
      .then((s) => live && setSystems(s))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  const names = useMemo(
    () => new Map(systems.map((s) => [s.id, s.name])),
    [systems],
  );
  const rows = [...picked.keys()]
    .map((system) => ({ system, name: names.get(system) ?? system }))
    .sort((a, b) => a.name.localeCompare(b.name, locale));
  const groups = systemOptionGroups(
    systems.filter((s) => !picked.has(s.id)),
    t,
    locale,
  );
  const put = (system: string, root: string) =>
    setPicked(new Map(picked).set(system, root));

  async function save() {
    const { setRule, clearRule } = useStorageStore.getState();
    const now = new Map(view.rules.map((r) => [r.system_id, r.root_id]));
    setSaving(true);
    for (const [system, root] of picked) {
      if (root === (now.get(system) ?? '')) continue;
      const ok = await (root ? setRule(system, root) : clearRule(system));
      if (!ok) {
        setSaving(false);
        return;
      }
    }
    onClose();
  }

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent
        onCloseAutoFocus={onCloseAutoFocus}
        aria-describedby={`${id}-body`}
      >
        <DialogHeader>
          <DialogTitle className="pr-8">{t('storage.rules.title')}</DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-4 text-ui">
          <p id={`${id}-body`} className="m-0">
            {t('storage.rules.body')}
          </p>
          {rows.length > 0 ? (
            <ul className="storage-rule-rows">
              {rows.map(({ system, name }) => (
                <li key={system}>
                  <label htmlFor={`${id}-${system}`}>{name}</label>
                  <NativeSelect
                    id={`${id}-${system}`}
                    value={picked.get(system) ?? ''}
                    disabled={saving}
                    onChange={(e) => put(system, e.target.value)}
                  >
                    <option value="">
                      {t('storage.rules.main', { name: main })}
                    </option>
                    {view.locations.map((l) => (
                      <option key={l.root.id} value={l.root.id}>
                        {l.label}
                      </option>
                    ))}
                  </NativeSelect>
                </li>
              ))}
            </ul>
          ) : (
            <p className="m-0 text-cr-text-secondary">
              {t('storage.rules.none', { name: main })}
            </p>
          )}
          <NativeSelect
            aria-label={t('storage.rules.add')}
            className="w-[14rem]"
            value=""
            disabled={saving}
            onChange={(e) => {
              if (!e.target.value) return;
              // The one it is not in by default: what a rule is for.
              const other = view.locations.find((l) => !l.root.main);
              put(e.target.value, other?.root.id ?? '');
            }}
          >
            <option value="">{t('storage.rules.addHint')}</option>
            {groups.map((g) => (
              <optgroup key={g.family} label={g.label}>
                {g.systems.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name}
                  </option>
                ))}
              </optgroup>
            ))}
          </NativeSelect>
          {error && (
            <Alert variant="danger">
              {t(errorKey(error.code), { detail: error.detail ?? '' })}
            </Alert>
          )}
        </DialogBody>
        <DialogFooter>
          <Button onClick={onClose}>{t('storage.rules.cancel')}</Button>
          <Button
            variant="primary"
            disabled={saving}
            onClick={() => void save()}
          >
            {t('storage.rules.save')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
