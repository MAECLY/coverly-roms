import { useContext, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCopyQuestion } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';

/** «¿Es Mi Anbernic?», with what is on the card now. Neither answer is the
 * default, and neither has the focus: only the user knows. */
export function CopyQuestion({
  ask,
  undoing = false,
  said = false,
  busy = false,
  onYes,
  onNo,
}: {
  ask: DeviceCopyQuestion;
  undoing?: boolean;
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
  const { nickname: name, face } = ask;
  const games = new Intl.ListFormat(locale).format(face.games);
  const card = undoing ? 'undo' : 'card';
  const has =
    face.games.length > 0
      ? face.free === null
        ? say('hasGames', { games })
        : say('has', { games, free: size(face.free) })
      : face.free === null
        ? null
        : say('hasFree', { free: size(face.free) });
  return (
    <div role="group" aria-label={say('label')} className="device-question">
      <p>
        {face.total === null
          ? say(`${card}NoSize`)
          : say(card, { total: size(face.total) })}{' '}
        {has} <strong>{say('is', { name })}</strong>
      </p>
      {said ? (
        <p role="status">{say('said', { name })}</p>
      ) : (
        <div className="device-question__answers">
          <Button size="sm" disabled={busy} onClick={onYes}>
            {say('yes')}
          </Button>
          <Button size="sm" disabled={busy} onClick={onNo}>
            {say('no')}
          </Button>
        </div>
      )}
    </div>
  );
}
