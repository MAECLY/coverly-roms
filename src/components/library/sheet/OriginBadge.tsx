import { Pencil } from 'lucide-react';
import { useContext } from 'react';

import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { SheetFieldView } from '@/ipc/types';
import { formatDate } from '@/lib/format';
import { SOURCE_NAMES } from '@/lib/sheet';

import { Tip } from '../Tip';

/**
 * Where a value came from (spec §8.1, §8.2): the source's name in the muted
 * step on a hairline outline, never a colour per source. The person's own
 * value reads «Editado por ti» in the default text step with a pencil.
 */
export function OriginBadge({ field }: { field: SheetFieldView }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const origin = field.origin;
  if (!origin) return null;
  const date = field.fetched_at ? formatDate(field.fetched_at, locale) : '';
  if (origin === 'user') {
    return (
      <Tip content={t('sheet.origin.userTip', { date })}>
        <span className="sheet-origin sheet-origin--user">
          <Pencil aria-hidden className="sheet-origin__icon" />
          <span aria-hidden>{t('sheet.origin.user')}</span>
          <span className="sr-only">{t('sheet.origin.userTip', { date })}</span>
        </span>
      </Tip>
    );
  }
  const name =
    origin === 'scan' ? t('sheet.origin.scan') : SOURCE_NAMES[origin];
  const tip = field.live
    ? t('sheet.origin.liveTip')
    : origin === 'scan'
      ? t('sheet.origin.scanTip')
      : t('sheet.origin.tip', { source: name, date });
  return (
    <Tip content={tip}>
      <span className="sheet-origin">
        <span aria-hidden>{name}</span>
        <span className="sr-only">{tip}</span>
      </span>
    </Tip>
  );
}
