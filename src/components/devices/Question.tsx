import { useContext, type JSX } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceQuestion } from '@/ipc/types';

/** «¿Qué tarjeta es?»: why it cannot be told, and one button for each
 * answer. None is the default: only the user knows. */
export function QuestionTag({
  question,
  onAnswer,
}: {
  question: DeviceQuestion;
  /** Of one of the options; null: it is another card. */
  onAnswer(deviceId: string | null): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const { why, options } = question;
  const names = options.map((o) => o.nickname);
  const key =
    why === 'alike' && options.length < 2
      ? 'devices.question.alikeOne'
      : `devices.question.${why}`;
  return (
    <div
      role="group"
      aria-label={t('devices.which')}
      className="device-question"
    >
      <p>
        <Badge variant="tag" className="mr-2">
          {t('devices.which')}
        </Badge>
        {t(key, {
          name: names[0] ?? '',
          names: new Intl.ListFormat(locale, { type: 'disjunction' }).format(
            names,
          ),
          found: question.found ?? 0,
          sample: question.sample ?? 0,
        })}
      </p>
      <div className="device-question__answers">
        {options.map((o) => (
          <Button
            key={o.device_id}
            size="sm"
            onClick={() => onAnswer(o.device_id)}
          >
            {t('devices.question.itIs', { name: o.nickname })}
          </Button>
        ))}
        <Button size="sm" onClick={() => onAnswer(null)}>
          {t('devices.question.itIsAnother')}
        </Button>
      </div>
    </div>
  );
}
