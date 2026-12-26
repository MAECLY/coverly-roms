import type { TFunction } from '@/i18n/useT';
import type { DeviceCopyEnd, DeviceCopyView, DeviceHistory } from '@/ipc/types';
import { undoneOf } from '@/lib/deviceCopy';
import { counted } from '@/lib/storage';

/** Why it stopped. */
function pausedText(
  t: TFunction,
  end: DeviceCopyEnd,
  name: string,
  undoing: boolean,
): string {
  const { kind } = end.paused!;
  const key =
    kind === 'library' && end.library === null
      ? 'libraryNoName'
      : kind === 'stopped' && undoing
        ? 'stoppedUndo'
        : kind;
  return t(`devices.copy.paused.${key}`, { name, library: end.library ?? '' });
}

/** How a copy goes, or how it ended, in one or two sentences. */
export function copyText(
  t: TFunction,
  view: DeviceCopyView,
  locale: string,
): string {
  const { nickname: name, kind, state, end } = view;
  const undoing = kind === 'undo';
  const n = (v: number) => new Intl.NumberFormat(locale).format(v);
  const say = (key: string, vars = {}) => t(`devices.copy.${key}`, vars);
  if (state === 'finishing') return say('finishing');
  if (view.error) return say('broke', { name });
  if (state === 'running' || !end)
    return say(undoing ? 'undoing' : 'running', { name });
  const of = undoing ? undoneOf(end) : end.of;
  const done = end.done.length;
  const how =
    undoing && (end.paused || done < of)
      ? say('undonePartly', {
          done: n(done),
          of: n(end.paused ? end.of : of),
        })
      : undoing
        ? counted(t, 'devices.copy.undone', done, locale, { name })
        : done < of
          ? say('partly', { done: n(done), of: n(of) })
          : counted(t, 'devices.copy.done', done, locale);
  if (end.paused) return `${pausedText(t, end, name, undoing)} ${how}`;
  return undoing || end.not_kept ? how : `${how} ${say('canEject')}`;
}

/** «12 juegos a Mi Anbernic». */
export function copiedText(
  t: TFunction,
  { nickname: name, games, of }: DeviceHistory,
  locale: string,
): string {
  const n = new Intl.NumberFormat(locale);
  return games < of
    ? t('jobs.copiedPartly', { name, done: n.format(games), of: n.format(of) })
    : counted(t, 'jobs.copied', games, locale, { name });
}
