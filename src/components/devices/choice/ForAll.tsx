import { useContext, type JSX } from 'react';

import { Checkbox } from '@/components/ui/checkbox';
import { NativeSelect } from '@/components/ui/select';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceTake } from '@/ipc/types';
import {
  applyToAll,
  ASKED_PARTS,
  lineState,
  pressLine,
  updatesSaid,
  type AskedPart,
  type Panel,
} from '@/lib/choicePanel';
import { formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';

/** «Para todos»: one line for each part that some of the games have. */
export function ForAll({
  panel,
  onChange,
}: {
  panel: Panel;
  onChange(how: (panel: Panel) => Panel): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const say = (key: string, vars = {}) => t(`devices.panel.${key}`, vars);
  const n = (v: number) => new Intl.NumberFormat(locale).format(v);
  const { choice } = panel;
  const updates = updatesSaid(panel);
  const place = choice.art_place;

  const line = (part: AskedPart) => {
    const { state, chosen, total, games, bytes } = lineState(panel, part);
    if (total === 0) return null;
    if (part === 'art' && place !== 'card')
      return (
        <div key={part} className="choice-all__line">
          <span aria-hidden className="choice-all__dash">
            –
          </span>
          <span className="choice-all__why">
            {t(
              `devices.choice.covers.${place === 'internal' ? 'internal' : 'unknown'}`,
            )}
          </span>
        </div>
      );
    const name = say(`part.${part}`);
    const set = (take: DeviceTake) =>
      onChange((p) => applyToAll(p, part, take));
    const older =
      part === 'updates' &&
      choice.games.some((g) =>
        g.items.some((i) => i.part === 'updates' && !i.newest),
      );
    return (
      <div key={part} className="choice-all__line">
        <Checkbox
          aria-label={say('partName', {
            part: name,
            chosen: n(chosen),
            total: n(total),
          })}
          checked={state === 'some' ? 'indeterminate' : state === 'all'}
          onCheckedChange={() => onChange((p) => pressLine(p, part))}
        />
        <span className="choice-all__part">{name}</span>
        <span className="choice-all__take">
          {older && updates !== 'no' ? (
            <NativeSelect
              size="sm"
              className="w-[8.5rem]"
              aria-label={say('whichUpdates')}
              value={updates}
              onChange={(e) => set(e.target.value as DeviceTake)}
            >
              {updates === 'mixed' && (
                <option value="mixed" disabled>
                  {say('take.mixed')}
                </option>
              )}
              <option value="latest">{say('take.latest')}</option>
              <option value="all">{say('take.all')}</option>
            </NativeSelect>
          ) : null}
          <span className="tabular-nums">
            {say('chosen', { chosen: n(chosen), total: n(total) })}
          </span>
        </span>
        <span className="choice-all__games">
          {counted(t, 'devices.panel.games', games, locale)}
        </span>
        <span className="is-end is-size">
          {formatDecimalSize(bytes, locale)}
        </span>
      </div>
    );
  };
  return (
    <div role="group" aria-label={say('forAll')} className="choice-all">
      <h3 aria-hidden>{say('forAll')}</h3>
      {ASKED_PARTS.map(line)}
    </div>
  );
}
