/**
 * Both directions in one list (devices spec §9.2): what is to be answered,
 * and then what would be copied and what would be brought, in the order that
 * they run.
 */
import { useContext, type JSX } from 'react';

import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCard } from '@/ipc/types';
import { copiesAny } from '@/lib/deviceCopy';
import { formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';
import {
  answerOf,
  followCount,
  keptCount,
  toFollow,
  useDeviceAnswers,
} from '@/stores/deviceAnswers';
import type { BothList } from '@/stores/deviceCopyStore';

import { BringGames, BringNot, BringPlaces, BringStays } from './BringPreview';
import { Conflicts } from './Conflicts';
import { CopyList } from './CopyList';
import { picturesText } from './copyText';
import { Follow } from './Follow';

export function BothPreview({
  list: { said, view },
  device,
}: {
  list: BothList;
  device: DeviceCard;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const after = useDeviceAnswers((s) => s.after[device.id]);
  const name = device.nickname;
  const { copy, bring, conflicts, other_covers: covers } = view;
  const { games, art, space, lists } = copy;
  const size = (n: number) => formatDecimalSize(n, locale);
  const say = (key: string, vars = {}) => t(`devices.both.${key}`, vars);
  const left = conflicts.filter((c) => answerOf(said, c) === 'leave').length;
  const writes = copiesAny(copy);
  const brings = bring.games.length > 0;
  const follow = toFollow(said, conflicts);
  return (
    <>
      <p className="device-note">{say('order')}</p>
      {conflicts.length > 0 && (
        <section aria-label={say('decide')} className="both-part">
          <h3>{say('decide')}</h3>
          <p className="device-note">
            {left === 0
              ? say('leftNone')
              : counted(t, 'devices.both.left', left, locale)}
          </p>
          <Conflicts view={view} device={device} />
        </section>
      )}
      {covers > 0 && (
        <p className="device-note">
          {counted(t, 'devices.both.covers', covers, locale, { name })}
        </p>
      )}
      <section aria-label={say('copy', { name })} className="both-part">
        <h3>{say('copy', { name })}</h3>
        <p>
          {!writes
            ? say('copyNone')
            : games.length === 0
              ? t('devices.copy.sumOnly', {
                  what: picturesText(t, art, locale),
                })
              : counted(t, 'devices.copy.sum', games.length, locale, {
                  size: size(space.adds),
                })}
        </p>
        {writes && (
          <p className="device-note">
            {t(`devices.copy.${lists.length > 0 ? 'safeLists' : 'safe'}`)}
          </p>
        )}
        <CopyList plan={copy} />
      </section>
      <section aria-label={say('bring')} className="both-part">
        <h3>{say('bring')}</h3>
        <p>
          {brings
            ? counted(t, 'devices.bring.sum', bring.games.length, locale, {
                size: size(bring.bytes),
              })
            : say('bringNone')}
        </p>
        {brings && (
          <p className="device-note">{t('devices.bring.safe', { name })}</p>
        )}
        <BringPlaces places={bring.places} />
        <BringGames games={bring.games} />
        <BringNot left={bring.left} device={device} />
        <BringStays plan={bring} name={name} />
      </section>
      <Follow
        device={device}
        of={followCount(follow) > 0 ? follow : after}
        wait={writes || brings || keptCount(said, conflicts) > 0}
      />
    </>
  );
}
