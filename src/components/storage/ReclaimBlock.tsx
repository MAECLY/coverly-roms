import { useContext, useState, type JSX, type ReactNode } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { ReclaimItem, StorageView } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';
import { counted, nameList } from '@/lib/storage';
import { useNavStore, WHOLE_LIBRARY } from '@/stores/navStore';
import { useStorageJobStore } from '@/stores/storageJobStore';

import { ReclaimDialog } from './ReclaimDialog';
import { useReclaim } from './useReclaim';

/** What can go (S28, S30): duplicates, old updates, demos. Each opens its
 * own review; nothing is chosen for the user. */
export function ReclaimBlock({ view }: { view: StorageView }): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const items = useReclaim(view);
  const [kind, setKind] = useState<ReclaimItem['kind'] | null>(null);
  const away = view.locations.filter((l) => l.root.state !== 'online');
  const connected = away.length < view.locations.length;

  const row = (of: ReclaimItem['kind']) => {
    const demo = of === 'demo';
    const found = items?.filter((i) => i.kind === of) ?? [];
    const size = formatDecimalSize(
      found.reduce((n, i) => n + (i.licences.length > 0 ? 0 : i.bytes), 0),
      locale,
    );
    return (
      <Row
        title={t(demo ? 'storage.free.demos' : 'storage.free.updates')}
        note={
          !items
            ? t('storage.free.loading')
            : found.length === 0
              ? t('storage.free.none')
              : counted(
                  t,
                  demo ? 'storage.free.count' : 'storage.free.files',
                  found.length,
                  locale,
                  { size },
                )
        }
      >
        {found.length > 0 && (
          <Button
            size="sm"
            onClick={() => {
              // A refusal of an earlier job is not this one's.
              useStorageJobStore.getState().closeMove();
              setKind(of);
            }}
          >
            {t('storage.free.review')}
          </Button>
        )}
      </Row>
    );
  };

  return (
    <section aria-labelledby="storage-free" className="storage-section">
      <h2 id="storage-free">{t('storage.free.title')}</h2>
      {connected && (
        <ul className="storage-free">
          <Row
            title={t('storage.free.duplicates')}
            note={t('storage.free.duplicatesHint')}
          >
            <Button
              size="sm"
              onClick={() =>
                useNavStore.getState().openDuplicates(WHOLE_LIBRARY)
              }
            >
              {t('storage.free.find')}
            </Button>
          </Row>
          {row('old-update')}
          {row('demo')}
        </ul>
      )}
      {away.length > 0 && (
        <p className="m-0 text-ui text-cr-manila-text">
          {t(
            away.length === 1
              ? 'storage.free.notLookedOne'
              : 'storage.free.notLooked',
            {
              names: nameList(
                away.map((l) => l.label),
                locale,
              ),
            },
          )}
        </p>
      )}
      {kind && items && (
        <ReclaimDialog
          kind={kind}
          items={items.filter((i) => i.kind === kind)}
          view={view}
          onClose={() => setKind(null)}
        />
      )}
    </section>
  );
}

function Row({
  title,
  note,
  children,
}: {
  title: string;
  note: string;
  children: ReactNode;
}): JSX.Element {
  return (
    <li aria-label={title}>
      <span className="storage-free__title">{title}</span>
      <span className="storage-free__note">{note}</span>
      <span className="storage-free__action">{children}</span>
    </li>
  );
}
