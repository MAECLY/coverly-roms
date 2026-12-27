import { useId, useState, type JSX } from 'react';

import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '@/components/ui/popover';

import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from '@/components/ui/tooltip';
import { useNow } from '@/hooks/useNow';
import { summarize, summaryText } from '@/lib/services';
import { cn, focusRing } from '@/lib/utils';
import { useIntegrationsStore } from '@/stores/integrationsStore';

import { ServiceIcon } from './ServiceIcon';
import { ServiceStatusPanel } from './ServiceStatusPanel';
import './services.css';
import { useServiceCheck } from './useServiceCheck';
import { useServices, useTexts } from './useServices';

/** Ages move this often while the item is on screen. */
const TICK_MS = 30_000;

/**
 * How the services stand, in the bar (integration status spec §3): an
 * icon, one word and how many need attention, always the same width. The
 * sentence is its name and its tooltip. Opening it asks nobody.
 */
export function ServiceStatusButton({
  side = 'top',
  disabled = false,
  className,
  onOpenSettings,
}: {
  side?: 'top' | 'bottom';
  disabled?: boolean;
  className?: string;
  /** Runs before Settings opens (Organizar stamps its settings). */
  onOpenSettings?: () => void;
}): JSX.Element {
  const triggerId = useId();
  const titleId = useId();
  const [open, setOpen] = useState(false);
  const [hint, setHint] = useState(false);
  const now = useNow(TICK_MS);
  const texts = useTexts(now);
  const services = useServices(now);
  const busy = useIntegrationsStore((s) => s.busy);
  const check = useServiceCheck(texts);
  const summary = summarize(services, busy);
  const sentence = summaryText(summary, texts);

  return (
    // Out of the footer's live region: `ServiceEvents` speaks.
    <span aria-live="off" className={cn('service-item', className)}>
      <Popover
        open={open}
        onOpenChange={(next) => {
          setOpen(next);
          setHint(false);
          if (next) void useIntegrationsStore.getState().load();
        }}
      >
        <TooltipProvider>
          <Tooltip open={hint && !open} onOpenChange={setHint}>
            <TooltipTrigger asChild>
              <PopoverTrigger asChild>
                <button
                  type="button"
                  id={triggerId}
                  data-settings-opener=""
                  data-tone={summary.tone}
                  disabled={disabled}
                  aria-label={sentence}
                  // The tooltip is the same sentence: once is enough.
                  aria-describedby={undefined}
                  className={cn('service-item__trigger', focusRing)}
                >
                  <ServiceIcon icon={summary.icon} />
                  <span className="service-item__word">
                    {texts.t('integrations.status.button')}
                  </span>
                  {summary.count > 0 && (
                    <span className="service-item__count">{summary.count}</span>
                  )}
                </button>
              </PopoverTrigger>
            </TooltipTrigger>
            <TooltipContent side={side} align="end">
              {sentence}
            </TooltipContent>
          </Tooltip>
        </TooltipProvider>
        <PopoverContent
          side={side}
          align="end"
          aria-labelledby={titleId}
          collisionPadding={12}
          // As utilities, so they replace the popover's own.
          className="service-panel w-[25.5rem] max-w-[calc(100vw-1.5rem)] p-0"
          onOpenAutoFocus={(e) => {
            // The panel itself, so it is read from the top.
            e.preventDefault();
            (e.currentTarget as HTMLElement | null)?.focus();
          }}
        >
          <ServiceStatusPanel
            titleId={titleId}
            openerId={triggerId}
            services={services}
            texts={texts}
            onCheck={check}
            onOpenSettings={onOpenSettings}
          />
        </PopoverContent>
      </Popover>
    </span>
  );
}
