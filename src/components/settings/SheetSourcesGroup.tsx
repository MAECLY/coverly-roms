import { useEffect, useState } from 'react';

import { Button } from '@/components/ui/button';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import type { CredentialStatus } from '@/ipc/types';
import { integration } from '@/lib/integrations';
import { useSettingsStore } from '@/stores/settingsStore';

import { SwitchSetting, hintText, sectionTitle } from './Field';
import { IntegrationLink } from './IntegrationLink';

/** A credit's site, opened by Rust (the URL lives in `credits.json`). */
function CreditButton({ id, children }: { id: string; children: string }) {
  return (
    <Button
      size="sm"
      variant="link"
      className="h-auto p-0"
      onClick={() => void getBackend().then((b) => b.openCredit(id, 'site'))}
    >
      {children}
    </Button>
  );
}

/**
 * «Fichas de juego» in Fuentes (tanda B §8.5): where a game's facts come
 * from. GameTDB and libretro are local data (no switch); ScreenScraper
 * adds synopses, dates and ratings with the person's account; IGDB is off
 * until turned on and needs both keys, set in «Integraciones».
 */
export function SheetSourcesGroup() {
  const t = useT();
  const metadata = useSettingsStore((s) => s.settings!.sources.metadata);
  const update = useSettingsStore((s) => s.update);
  const [status, setStatus] = useState<CredentialStatus | null>(null);
  useEffect(() => {
    let alive = true;
    void getBackend()
      .then((b) => b.credentialStatus())
      .then(
        (s) => alive && setStatus(s),
        () => undefined,
      );
    return () => {
      alive = false;
    };
  }, []);
  const igdbKeys =
    status?.set['igdb-client-id'] === true &&
    status.set['igdb-client-secret'] === true;
  const save = (patch: Partial<typeof metadata>) =>
    void update({ sources: { metadata: { ...metadata, ...patch } } });
  return (
    <section
      className="settings-group mt-8"
      aria-labelledby="sheet-sources-title"
    >
      <h3 id="sheet-sources-title" className={sectionTitle}>
        {t('settings.sheetSources.title')}
      </h3>
      <p className={hintText}>
        {t('settings.sheetSources.local')}{' '}
        <CreditButton id="gametdb">GameTDB</CreditButton>
        {', '}
        <CreditButton id="libretro-database">libretro</CreditButton>
      </p>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className={hintText}>{t('settings.sheetSources.more')}</span>
        {(['gametdb', 'wikidata', 'x360db'] as const).map((id) => (
          <IntegrationLink key={id} id={id}>
            {integration(id)!.name}
          </IntegrationLink>
        ))}
      </div>
      <SwitchSetting
        id="setting-sheet-screenscraper"
        name="sheet-screenscraper"
        label={t('settings.sheetSources.screenscraperLabel')}
        hint={t('settings.sheetSources.screenscraper')}
        checked={metadata.screenscraper_text}
        onCheckedChange={(on) => save({ screenscraper_text: on })}
      />
      <SwitchSetting
        id="setting-sheet-igdb"
        name="sheet-igdb"
        label={t('settings.sheetSources.igdb')}
        hint={
          <>
            {t('settings.sheetSources.igdbNote')}{' '}
            {!igdbKeys && t('settings.sheetSources.igdbNeedsKeys')}
          </>
        }
        checked={metadata.igdb}
        // An enabled IGDB can always be turned off.
        disabled={!igdbKeys && !metadata.igdb}
        onCheckedChange={(on) => save({ igdb: on })}
      />
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
        <IntegrationLink id="igdb" describedBy="setting-sheet-igdb">
          {t('settings.sheetSources.igdbKeys')}
        </IntegrationLink>
        <CreditButton id="igdb">
          {t('settings.sheetSources.igdbCredit')}
        </CreditButton>
      </div>
    </section>
  );
}
