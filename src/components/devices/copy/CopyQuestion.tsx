import { useContext, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCopyQuestion } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';

import { picturesText } from './copyText';

/** «¿Es Mi Anbernic?», with what is on the card now. Neither answer is the
 * default, and neither has the focus: only the user knows. An undo asks
 * also whether to take its games out, and only that of a card that says by
 * itself which one it is. */
export function CopyQuestion({
  ask,
  said = false,
  busy = false,
  onYes,
  onNo,
}: {
  ask: DeviceCopyQuestion;
  /** It was already said that it is. */
  said?: boolean;
  busy?: boolean;
  onYes(): void;
  onNo(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const say = (key: string, vars = {}) => t(`devices.copy.ask.${key}`, vars);
  const size = (n: number) => formatDecimalSize(n, locale);
  const { nickname: name, face, undo, pictures, sure } = ask;
  const games = new Intl.ListFormat(locale).format(face.games);
  const card = undo === null ? 'card' : 'undo';
  const has =
    face.games.length > 0
      ? face.free === null
        ? say('hasGames', { games })
        : say('has', { games, free: size(face.free) })
      : face.free === null
        ? null
        : say('hasFree', { free: size(face.free) });
  const what = picturesText(
    t,
    ask.only_covers
      ? { covers: pictures, others: 0 }
      : { covers: 0, others: pictures },
    locale,
  );
  const take =
    undo === null
      ? null
      : pictures > 0
        ? say(undo > 0 ? 'takeWith' : 'takeOnly', {
            name,
            games: counted(t, 'devices.copy.ask.games', undo, locale),
            pictures: what,
          })
        : undo === 0
          ? say('takeNone', { name })
          : counted(t, 'devices.copy.ask.take', undo, locale, { name });
  const yes =
    take === null
      ? 'yes'
      : pictures > 0
        ? undo === 0
          ? 'yesTakePictures'
          : 'yesTake'
        : undo === 0
          ? 'yesUndo'
          : undo === 1
            ? 'yesTakeOne'
            : 'yesTake';
  return (
    <div
      role="group"
      aria-label={say(take === null ? 'label' : 'labelUndo')}
      className="device-question"
    >
      <p>
        {!sure && (
          <>
            {face.total === null
              ? say(`${card}NoSize`)
              : say(card, { total: size(face.total) })}{' '}
            {has} <strong>{say('is', { name })}</strong>{' '}
          </>
        )}
        {take !== null && <strong>{take}</strong>}
      </p>
      {said ? (
        <p role="status">{say('said', { name })}</p>
      ) : (
        <div className="device-question__answers">
          <Button size="sm" disabled={busy} onClick={onYes}>
            {say(yes)}
          </Button>
          <Button size="sm" disabled={busy} onClick={onNo}>
            {say('no')}
          </Button>
        </div>
      )}
    </div>
  );
}
