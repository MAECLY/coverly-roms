/** What would be copied, and what would not and why (devices spec §11.4). */
import { useContext, useId, useState, type JSX } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCopyPlan, LeftGame } from '@/ipc/types';
import {
  copyGroups,
  gameBytes,
  leftGroups,
  type CopyGroup,
} from '@/lib/deviceCopy';
import { formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { Listed } from './Listed';

export function CopyList({
  plan,
}: {
  plan: DeviceCopyPlan['plan'];
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const names = useMyLibraryStore((s) => s.systemNames);
  const added = useDeviceCopyStore((s) => s.changed?.added);
  const { games, left, never, by_ra: byRa } = plan;
  const count = (key: string, n: number, vars = {}) =>
    counted(t, `devices.copy.${key}`, n, locale, vars);
  const size = (n: number) => formatDecimalSize(n, locale);
  const warned = (kind: string) =>
    games.filter((g) => g.warn.some((w) => w.kind === kind)).length;
  const kept = (['licences', 'bios', 'saves'] as const)
    .filter((k) => never[k] > 0)
    .map((k) => count(k, never[k]));
  const group = (g: CopyGroup) => {
    const title = count('group', g.games.length, {
      system: names[g.system] ?? g.system,
    });
    return (
      <Listed
        key={g.system}
        title={
          <>
            <strong>{title}</strong>{' '}
            {g.folder && (
              <span className="copy-list__why">
                {t('devices.copy.to', { folder: g.folder })}
              </span>
            )}
          </>
        }
        aside={<span className="copy-list__size">{size(g.bytes)}</span>}
        label={title}
        items={g.games}
        row={(p) => (
          <>
            <span className="truncate">
              {p.title}
              {added?.has(p.game) && (
                <Badge variant="tag" className="ml-2">
                  {t('devices.copy.new')}
                </Badge>
              )}
              {p.renamed && (
                <span className="copy-list__why ml-2">
                  {t('devices.copy.renamed', { name: p.renamed })}
                </span>
              )}
            </span>
            <span className="copy-list__size">{size(gameBytes(p))}</span>
          </>
        )}
      />
    );
  };
  return (
    <>
      {games.length > 0 && <div>{copyGroups(games).map(group)}</div>}
      {byRa.length > 0 && (
        <Listed
          title={count('byRa', byRa.length)}
          label={count('byRa', byRa.length)}
          items={byRa}
          row={(g) => (
            <>
              <span className="truncate">{g.title}</span>
              <span className="copy-list__why truncate">
                {t('devices.copy.insteadOf', { title: g.instead_of })}
              </span>
            </>
          )}
        />
      )}
      {warned('extracted') > 0 && (
        <p className="device-note">{count('extracted', warned('extracted'))}</p>
      )}
      {warned('shows-not-known') > 0 && (
        <p className="device-note">
          {count('showsNotKnown', warned('shows-not-known'))}
        </p>
      )}
      {warned('not-on-android') > 0 && (
        <p className="device-note">
          {count('notOnAndroid', warned('not-on-android'))}
        </p>
      )}
      {left.length > 0 && (
        <section aria-label={count('notCopied', left.length)}>
          <h3>{count('notCopied', left.length)}</h3>
          {leftGroups(left).map((games) => (
            <Left key={`${games[0]!.why.kind}${games[0]!.system}`} of={games} />
          ))}
        </section>
      )}
      {kept.length > 0 && (
        <p className="device-note">
          {t('devices.copy.never', {
            what: new Intl.ListFormat(locale).format(kept),
          })}
        </p>
      )}
    </>
  );
}

function Left({ of }: { of: LeftGame[] }): JSX.Element {
  const t = useT();
  const names = useMyLibraryStore((s) => s.systemNames);
  const busy = useDeviceCopyStore((s) => s.busy);
  const { kind, proposed } = of[0]!.why;
  const why = t(`devices.copy.why.${kind}`);
  const system = names[of[0]!.system] ?? of[0]!.system;
  /** The file, the format or the place that it is about. */
  const about = ({ why: w }: LeftGame) =>
    w.ext ? t('devices.copy.ext', { ext: w.ext }) : (w.path ?? w.file ?? '');
  return (
    <>
      <Listed
        title={kind === 'ask-folder' ? `${system}: ${why}` : why}
        aside={<span className="copy-list__size">{of.length}</span>}
        label={kind === 'ask-folder' ? `${system}: ${why}` : why}
        items={of}
        row={(l) => (
          <>
            <span className="truncate">{l.title}</span>
            {kind === 'incomplete' ? (
              <Button
                variant="link"
                size="sm"
                disabled={busy}
                aria-label={t('devices.copy.anywayOf', { title: l.title })}
                onClick={() =>
                  void useDeviceCopyStore.getState().decide([l.game], 'anyway')
                }
              >
                {t('devices.copy.anyway')}
              </Button>
            ) : (
              <span className="copy-list__why truncate">{about(l)}</span>
            )}
          </>
        )}
      />
      {kind === 'ask-folder' && (
        <AskFolder
          system={of[0]!.system}
          name={system}
          proposed={proposed ?? ''}
        />
      )}
    </>
  );
}

function AskFolder({
  system,
  name,
  proposed,
}: {
  system: string;
  name: string;
  proposed: string;
}): JSX.Element {
  const t = useT();
  const id = useId();
  const busy = useDeviceCopyStore((s) => s.busy);
  const [folder, setFolder] = useState(proposed);
  return (
    <form
      className="copy-folder"
      onSubmit={(e) => {
        e.preventDefault();
        void useDeviceCopyStore.getState().setFolder(system, folder);
      }}
    >
      <label htmlFor={id}>
        {t('devices.copy.folder.label', { system: name })}
      </label>
      <Input
        id={id}
        value={folder}
        aria-describedby={`${id}-hint`}
        onChange={(e) => setFolder(e.target.value)}
      />
      <Button
        type="submit"
        size="sm"
        disabled={busy || folder.trim() === ''}
        aria-label={t('devices.copy.folder.useOf', { system: name })}
      >
        {t('devices.copy.folder.use')}
      </Button>
      <p id={`${id}-hint`} className="device-note">
        {t('devices.copy.folder.hint')}
      </p>
    </form>
  );
}
