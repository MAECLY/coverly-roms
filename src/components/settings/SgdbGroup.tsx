import { ChevronLeft, ChevronRight, Plus, X } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { SimpleTooltip } from '@/components/ui/tooltip';
import { useT } from '@/i18n/useT';
import { SGDB_STYLES, type SgdbFamily, type SgdbSettings } from '@/ipc/types';
import { useSettingsStore } from '@/stores/settingsStore';

import { SwitchSetting, hintText, sectionTitle } from './Field';
import { IntegrationLink } from './IntegrationLink';
import { ReorderAnnouncer, useReorderAnnouncer } from './ReorderAnnouncer';

const FAMILIES = Object.keys(SGDB_STYLES) as SgdbFamily[];

/** A style's name, or its raw id when this build does not know it. */
function useStyleName() {
  const t = useT();
  const all = Object.values(SGDB_STYLES).flat() as readonly string[];
  return (s: string) => (all.includes(s) ? t(`art.style.${s}`) : s);
}

/** One family's preferred styles: an ordered list (the order is the
 * preference) and the styles left to add. */
function StyleRow({
  family,
  value,
  onChange,
  onMoved,
}: {
  family: SgdbFamily;
  value: readonly string[];
  onChange: (next: string[]) => void;
  onMoved: (style: string, at: number, of: number) => void;
}) {
  const t = useT();
  const name = useStyleName();
  const id = `setting-sgdb-styles-${family}`;
  const rest = SGDB_STYLES[family].filter((s) => !value.includes(s));
  const move = (i: number, d: -1 | 1) => {
    const next = [...value];
    const [x] = next.splice(i, 1);
    next.splice(i + d, 0, x!);
    onChange(next);
    onMoved(name(x!), i + d + 1, next.length);
  };
  return (
    <div
      id={id}
      tabIndex={-1}
      role="group"
      aria-labelledby={`sgdb-styles-${family}-label`}
      className="sgdb-styles"
      data-setting-row=""
    >
      <span id={`sgdb-styles-${family}-label`} className="sgdb-styles__label">
        {t(`settings.sgdb.family.${family}`)}
      </span>
      <div className="sgdb-styles__chips">
        {value.length > 0 && (
          <ol className="sgdb-styles__list">
            {value.map((s, i) => (
              <li key={s} className="sgdb-chip">
                <span className="sgdb-chip__name">{name(s)}</span>
                <SimpleTooltip
                  content={t('settings.sgdb.up', { style: name(s) })}
                >
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    disabled={i === 0}
                    aria-label={t('settings.sgdb.up', { style: name(s) })}
                    onClick={() => move(i, -1)}
                  >
                    <ChevronLeft aria-hidden />
                  </Button>
                </SimpleTooltip>
                <SimpleTooltip
                  content={t('settings.sgdb.down', { style: name(s) })}
                >
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    disabled={i === value.length - 1}
                    aria-label={t('settings.sgdb.down', { style: name(s) })}
                    onClick={() => move(i, 1)}
                  >
                    <ChevronRight aria-hidden />
                  </Button>
                </SimpleTooltip>
                <SimpleTooltip
                  content={t('settings.sgdb.remove', { style: name(s) })}
                >
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={t('settings.sgdb.remove', { style: name(s) })}
                    onClick={() => onChange(value.filter((x) => x !== s))}
                  >
                    <X aria-hidden />
                  </Button>
                </SimpleTooltip>
              </li>
            ))}
          </ol>
        )}
        {rest.map((s) => (
          <button
            key={s}
            type="button"
            className="sgdb-add"
            aria-label={t('settings.sgdb.add', { style: name(s) })}
            onClick={() => onChange([...value, s])}
          >
            <Plus aria-hidden className="size-3" />
            {name(s)}
          </button>
        ))}
      </div>
    </div>
  );
}

/**
 * «Fuentes › SteamGridDB» (art slots §8.5): the preferred styles per asset
 * family, animated images and the three content filters. The key lives in
 * Integraciones; the group links to its card.
 */
export function SgdbGroup() {
  const t = useT();
  const sgdb = useSettingsStore((s) => s.settings!.sources.steamgriddb);
  const update = useSettingsStore((s) => s.update);
  const announcer = useReorderAnnouncer();
  const save = (patch: Partial<SgdbSettings>) =>
    void update({ sources: { steamgriddb: { ...sgdb, ...patch } } });
  return (
    <section className="settings-group" aria-labelledby="sgdb-group-title">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h3 id="sgdb-group-title" className={sectionTitle}>
          {t('settings.sgdb.title')}
        </h3>
        <IntegrationLink id="steamgriddb" describedBy="sgdb-group-title">
          {t('settings.sgdb.keyLink')}
        </IntegrationLink>
      </div>
      <div className="grid gap-2">
        <span className="text-ui font-medium text-cr-text">
          {t('settings.sgdb.styles')}
        </span>
        <p className={hintText}>{t('settings.sgdb.stylesHint')}</p>
        {FAMILIES.map((f) => (
          <StyleRow
            key={f}
            family={f}
            value={sgdb.styles[f]}
            onChange={(next) => save({ styles: { ...sgdb.styles, [f]: next } })}
            onMoved={announcer.moved}
          />
        ))}
        <ReorderAnnouncer message={announcer.message} />
      </div>
      <SwitchSetting
        id="setting-sgdb-animated"
        name="sgdb-animated"
        label={t('settings.sgdb.animated')}
        hint={t('settings.sgdb.animatedHint')}
        checked={sgdb.animated}
        onCheckedChange={(on) => save({ animated: on })}
      />
      <fieldset className="m-0 grid gap-2 border-0 p-0">
        <legend className="mb-1 p-0 text-ui font-medium text-cr-text">
          {t('settings.sgdb.content')}
        </legend>
        <p className={hintText}>{t('settings.sgdb.contentHint')}</p>
        {(['nsfw', 'humor', 'epilepsy'] as const).map((k) => (
          <SwitchSetting
            key={k}
            id={`setting-sgdb-${k}`}
            name={`sgdb-${k}`}
            label={t(`settings.sgdb.${k}`)}
            checked={sgdb[k]}
            onCheckedChange={(on) => save({ [k]: on })}
          />
        ))}
      </fieldset>
    </section>
  );
}
