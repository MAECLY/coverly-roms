// What a row of the comparison says (devices spec V13, V51).
import type { TFunction } from '@/i18n/useT';
import type { DeviceRow } from '@/ipc/types';

import { formatDate } from './format';

export interface StatusText {
  key: string;
  /** `where` is a key too; `date`, Unix seconds. */
  values: { where?: string; date?: number };
}

type Facts = Pick<
  DeviceRow,
  'status' | 'proof' | 'whole' | 'read_at' | 'from_card' | 'library' | 'device'
>;

const PLAIN = {
  'other-format': 'otherFormat',
  'other-version': 'otherVersion',
  changed: 'changed',
  unsure: 'unsure',
  'only-library': 'onlyLibrary',
  'only-device': 'onlyDevice',
  unchecked: 'unchecked',
} as const;

/** Known to be another one than the library's, which may go instead. */
export const isAnother = ({ status }: Pick<DeviceRow, 'status'>): boolean =>
  status === 'other-version' ||
  status === 'other-format' ||
  status === 'changed';

/** The side, or sides, that seem cut. */
export function cutWhere(row: Pick<DeviceRow, 'library' | 'device'>): string {
  const side =
    row.library?.incomplete && row.device?.incomplete
      ? 'both'
      : row.library?.incomplete
        ? 'library'
        : 'device';
  return `devices.where.${side}`;
}

/** It was read before the card was connected this time. */
const isOld = (row: Facts, since: number | null) =>
  since === null || (row.read_at !== null && row.read_at < since);

/** The state, and how it is known. `since` is when the card was connected;
 * null: it is not. «Comprobado» is only for a game that is whole, and never
 * for what another computer read (V47). */
export function statusText(row: Facts, since: number | null): StatusText {
  const say = (key: string, values: StatusText['values'] = {}) => ({
    key: `devices.status.${key}`,
    values,
  });
  if (row.status === 'incomplete')
    return say('incomplete', { where: cutWhere(row) });
  if (row.status !== 'same') return say(PLAIN[row.status]);
  if (row.from_card) return say('fromCard');
  const old = isOld(row, since);
  const date = row.read_at;
  if (row.proof === 'full') {
    const key = row.whole ? 'checked' : 'identical';
    return old && date !== null ? say(`${key}On`, { date }) : say(key);
  }
  if (old) return say('asLastRead');
  switch (row.proof) {
    case 'declared':
      return say('declared');
    case 'title':
      return say('title');
    case 'prefix':
      return say('start');
    default:
      return say('same');
  }
}

/** The same, in words. */
export function statusWords(
  t: TFunction,
  row: Facts,
  since: number | null,
  name: string,
  locale: string,
): string {
  const { key, values } = statusText(row, since);
  return t(key, {
    name,
    where: values.where ? t(values.where, { name }) : '',
    date: values.date === undefined ? '' : formatDate(values.date, locale),
  });
}
