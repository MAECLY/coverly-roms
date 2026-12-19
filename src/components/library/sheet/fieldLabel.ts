import { useContext } from 'react';

import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { REGIONS, type Region, type SheetFieldView } from '@/ipc/types';

import { displayValue, languageName } from './format';

/** A row's label: the field, plus its language, region or organisation. */
export function useFieldLabel() {
  const t = useT();
  const locale = useContext(LocaleContext);
  return (f: Pick<SheetFieldView, 'field' | 'qualifier'>) => {
    const name = t(`sheet.field.${f.field}`);
    if (!f.qualifier) return name;
    if (f.field === 'age-rating')
      return `${t('sheet.ageShort')} ${f.qualifier.toUpperCase()}`;
    if (f.field === 'description')
      return `${name} ${t('sheet.descriptionLang', {
        lang: languageName(f.qualifier, locale),
      })}`;
    return `${name} (${f.qualifier.toUpperCase()})`;
  };
}

/** A field's value as shown: region keys and language codes by name. */
export function useFieldText() {
  const t = useT();
  const locale = useContext(LocaleContext);
  return (f: Pick<SheetFieldView, 'field' | 'value'>) => {
    const v = f.value;
    if (!v) return '';
    if (v.kind === 'list' && f.field === 'region')
      return v.items
        .map((r) =>
          (REGIONS as readonly string[]).includes(r)
            ? t(`regions.${r as Region}`)
            : r,
        )
        .join(', ');
    if (v.kind === 'list' && f.field === 'language')
      return v.items.map((c) => languageName(c, locale)).join(', ');
    return displayValue(v, locale);
  };
}
