import { useContext, type JSX } from 'react';

import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCard, DeviceSpace, FollowedCollection } from '@/ipc/types';
import { followedNotes, spaceParts } from '@/lib/deviceChoice';
import { formatDate, formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

const pct = (part: number) => `${(part * 100).toFixed(3)}%`;

/**
 * The card, drawn as the disks of the library are: what is taken, what is
 * to be copied and what is left. Every figure is written under it.
 */
export function SpaceBar({
  space,
  device,
  chosen,
  followed = [],
  busy = false,
}: {
  space: DeviceSpace;
  device: Pick<DeviceCard, 'nickname' | 'path' | 'last_read_at'>;
  /** How many games the user chose. */
  chosen: number;
  followed?: readonly FollowedCollection[];
  /** The figure is on its way. */
  busy?: boolean;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const names = useMyLibraryStore((s) => s.systemNames);
  const size = (n: number) => formatDecimalSize(n, locale);
  const say = (key: string, vars = {}) => t(`devices.choice.bar.${key}`, vars);
  const name = device.nickname;
  const adds = space.adds + space.art;
  const short = space.short_by > 0;
  const parts = spaceParts(space);

  const notes: string[] = [];
  if (short)
    notes.push(
      say('heaviest', {
        names: new Intl.ListFormat(locale).format(
          space.systems
            .slice(0, 3)
            .map(([id, bytes]) =>
              say('system', { name: names[id] ?? id, size: size(bytes) }),
            ),
        ),
      }),
    );
  if (space.free === null) notes.push(say('unknown', { name }));
  if (space.games > 0 && !space.sure) notes.push(say('approx'));
  if (space.waiting > 0)
    notes.push(counted(t, 'devices.choice.bar.waiting', space.waiting, locale));
  notes.push(...followedNotes(t, followed, locale));
  if (device.path === null && parts && device.last_read_at !== null)
    notes.push(say('seen', { date: formatDate(device.last_read_at, locale) }));

  return (
    <div className="device-space" aria-busy={busy || undefined}>
      {parts && (
        <>
          <div
            role="img"
            aria-label={say('alt', {
              name,
              used: size(space.total! - space.free!),
              adds: size(adds),
              total: size(space.total!),
            })}
            className="disk-bar"
          >
            <span
              className="disk-bar__part"
              data-part="other"
              style={{ width: pct(parts.used) }}
            />
            {adds > 0 && (
              <span
                className="disk-bar__part"
                data-part={short ? 'short' : 'games'}
                style={{ width: pct(parts.adds) }}
              />
            )}
          </div>
          <p className="storage-figures m-0">
            <span>
              <i aria-hidden className="disk-key" data-part="other" />
              {say('used')} <strong>{size(space.total! - space.free!)}</strong>
            </span>
            {adds > 0 && (
              <span>
                <i
                  aria-hidden
                  className="disk-key"
                  data-part={short ? 'short' : 'games'}
                />
                {say('adds')} <strong>{size(adds)}</strong>
              </span>
            )}
            {!short && (
              <span>
                <i aria-hidden className="disk-key" data-part="free" />
                {say(adds > 0 ? 'left' : 'free')}{' '}
                <strong>{size(Math.max(0, space.free! - adds))}</strong>
              </span>
            )}
          </p>
        </>
      )}
      <p role="status" className="device-space__note">
        {busy ? (
          say('counting')
        ) : (
          <>
            {short && (
              <strong className="text-cr-danger">
                {say('short', { short: size(space.short_by) })}
              </strong>
            )}
            {space.games === 0 && space.waiting === 0 && adds === 0 && (
              <span>{say(chosen === 0 ? 'none' : 'nothing')}</span>
            )}
            {!parts && adds > 0 && (
              <span>{say('unknownAdds', { adds: size(adds) })}</span>
            )}
            {notes.map((n) => (
              <span key={n}>{n}</span>
            ))}
          </>
        )}
      </p>
    </div>
  );
}
