import { LibraryBig, Undo2 } from 'lucide-react';
import { useContext, useId, useState } from 'react';

import { Button } from '@/components/ui/button';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { errorKey } from '@/ipc/errors';
import type { StructureUndo } from '@/ipc/types';
import { machine } from '@/lib/onboarding';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { shortPath } from './home';
import { OnboardingFresh } from './OnboardingFresh';
import { OnboardingHave } from './OnboardingHave';
import { StepHeading } from './OnboardingStep';

type Path = 'have' | 'fresh';

type Step =
  | { kind: 'choose' }
  | { kind: 'have'; path?: string }
  | { kind: 'fresh' }
  | { kind: 'done'; path: string; job?: string };

export interface OnboardingProps {
  /** A library exists: the same screens explain, nothing is created
   * (D50, Q13); «Ya tengo juegos» leads to «Añadir ubicación…». */
  tour?: boolean;
  /** Where tanda A would put the library («Usar {ruta}»). */
  suggestion?: string | null | undefined;
  /** A path was entered: the guide must outlive the library it makes. */
  onStart?(): void;
  /** «Ahora no» (first run) or «Cerrar la guía» (tour). */
  onDismiss(): void;
  /** *Listo*'s «Abrir biblioteca». */
  onOpen(): void;
  /** The tour's «Ya tengo juegos»: add a location. */
  onAddLocation?(): void;
}

/**
 * The first-run guide in Inicio's library block (library A.2 D50, §9.4,
 * §24.3): *Elegir* (two paths, «Continuar»), then «Ya tengo juegos» or
 * «Empiezo de cero», then *Listo*. Never a modal; «Ahora no» leaves the
 * short invitation of tanda A. Nothing here suggests where games come
 * from.
 */
export function Onboarding({
  tour = false,
  suggestion = null,
  onStart,
  onDismiss,
  onOpen,
  onAddLocation,
}: OnboardingProps) {
  const [step, setStep] = useState<Step>({ kind: 'choose' });

  if (step.kind === 'have')
    return (
      <OnboardingHave
        initialPath={step.path}
        suggestion={suggestion}
        onBack={() => setStep({ kind: 'choose' })}
        onDone={(path) => setStep({ kind: 'done', path })}
      />
    );
  if (step.kind === 'fresh')
    return (
      <OnboardingFresh
        tour={tour}
        onBack={() => setStep({ kind: 'choose' })}
        onDone={(path, job) => setStep({ kind: 'done', path, job })}
        onUseHave={(path) => setStep({ kind: 'have', path })}
      />
    );
  if (step.kind === 'done')
    return <Done path={step.path} job={step.job} onOpen={onOpen} />;

  return (
    <Choose
      tour={tour}
      onDismiss={onDismiss}
      onContinue={(path) => {
        if (tour && path === 'have') {
          onAddLocation?.();
          return;
        }
        if (!tour) onStart?.();
        setStep({ kind: path });
      }}
    />
  );
}

/** *Elegir*: what a library is, and the two ways to start. */
function Choose({
  tour,
  onDismiss,
  onContinue,
}: {
  tour: boolean;
  onDismiss(): void;
  onContinue(path: Path): void;
}) {
  const t = useT();
  const id = useId();
  const [path, setPath] = useState<Path | ''>('');
  const options: { value: Path; title: string; body: string }[] = [
    {
      value: 'have',
      title: t('onboard.have.title'),
      body: tour ? t('onboard.have.tourBody') : t('onboard.have.body'),
    },
    {
      value: 'fresh',
      title: t('onboard.fresh.title'),
      body: tour ? t('onboard.fresh.tourBody') : t('onboard.fresh.body'),
    },
  ];
  return (
    <div className="flex flex-col gap-5">
      <div className="flex max-w-[64ch] flex-col gap-2">
        {tour ? (
          <StepHeading title={t('onboard.tourTitle')} />
        ) : (
          <StepHeading step={1} title={t('onboard.title')} />
        )}
        <p className="m-0 text-dense text-cr-text-secondary">
          {t(`onboard.explain.${machine()}`)}
        </p>
      </div>
      <RadioGroup
        aria-label={t('onboard.choice')}
        value={path}
        onValueChange={(v) => setPath(v as Path)}
        className="max-w-[40rem] gap-0 divide-y divide-cr-border rounded-md border border-cr-border"
      >
        {options.map((o) => (
          <label
            key={o.value}
            htmlFor={`${id}-${o.value}`}
            className="grid cursor-pointer grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-0.5 px-4 py-3 transition-colors duration-fast ease-standard hover:bg-cr-hover has-[[data-state=checked]]:bg-cr-active"
          >
            <RadioGroupItem
              id={`${id}-${o.value}`}
              value={o.value}
              aria-labelledby={`${id}-${o.value}-title`}
              aria-describedby={`${id}-${o.value}-body`}
              className="mt-0.5"
            />
            <span
              id={`${id}-${o.value}-title`}
              className="text-dense font-semibold text-cr-text"
            >
              {o.title}
            </span>
            <span
              id={`${id}-${o.value}-body`}
              className="col-start-2 text-ui text-cr-text-secondary"
            >
              {o.body}
            </span>
          </label>
        ))}
      </RadioGroup>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-cr-border pt-4">
        <Button
          variant="primary"
          disabled={!path}
          onClick={() => path && onContinue(path)}
        >
          {t('onboard.continue')}
        </Button>
        <Button variant="link" size="sm" onClick={onDismiss}>
          {tour ? t('onboard.closeTour') : t('onboard.notNow')}
        </Button>
      </div>
    </div>
  );
}

/** *Listo*: where the library is, how it grows, and for «Empiezo de
 * cero» the undo of the folders it made. */
function Done({
  path,
  job,
  onOpen,
}: {
  path: string;
  job?: string | undefined;
  onOpen(): void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = new Intl.NumberFormat(locale);
  const error = useMyLibraryStore((s) => s.error);
  const [undone, setUndone] = useState<StructureUndo | null>(null);
  const [busy, setBusy] = useState(false);

  async function undo() {
    if (!job) return;
    setBusy(true);
    const got = await useMyLibraryStore.getState().undoStructure(job);
    setBusy(false);
    if (got) setUndone(got);
  }

  return (
    <div className="flex flex-col gap-5">
      <div className="flex max-w-[64ch] flex-col gap-2">
        <StepHeading
          step={3}
          title={t('onboard.done.title', { path: shortPath(path) })}
        />
        <p className="m-0 text-dense text-cr-text-secondary">
          {t('onboard.done.more')}
        </p>
      </div>
      <p aria-live="polite" className="m-0 text-ui text-cr-text empty:hidden">
        {undone
          ? [
              t('onboard.done.undone', { n: n.format(undone.removed) }),
              undone.kept > 0
                ? t('onboard.done.kept', { n: n.format(undone.kept) })
                : '',
            ]
              .filter(Boolean)
              .join(' ')
          : ''}
      </p>
      {error && (
        <p role="alert" className="m-0 text-ui text-cr-danger">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2 border-t border-cr-border pt-4">
        <Button variant="primary" onClick={onOpen}>
          <LibraryBig aria-hidden />
          {t('start.library.open')}
        </Button>
        {job && !undone && (
          <Button variant="ghost" loading={busy} onClick={() => void undo()}>
            <Undo2 aria-hidden />
            {t('onboard.done.undo')}
          </Button>
        )}
      </div>
    </div>
  );
}
