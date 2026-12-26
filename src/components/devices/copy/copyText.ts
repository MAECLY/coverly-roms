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

/** Nothing of it is left to be looked at. */
export const endedWell = ({ end }: DeviceCopyView): boolean =>
  end !== null &&
  !end.paused &&
  !end.not_kept &&
  [end.failed, end.waiting, end.in_use, end.partly].every(
    (games) => games.length === 0,
  );

/** How a copy goes, or how it ended, in one or two sentences. `boxed`: that
 * the card does not keep what is written has its own box beside it.
 * `ejected`: it is not to be ejected any more. */
export function copyText(
  t: TFunction,
  view: DeviceCopyView,
  locale: string,
  { boxed = false, ejected = false } = {},
): string {
  const { nickname: name, kind, state, end } = view;
  const undoing = kind === 'undo';
  const n = (v: number) => new Intl.NumberFormat(locale).format(v);
  const say = (key: string, vars = {}) => t(`devices.copy.${key}`, vars);
  if (state === 'finishing') return say('finishing');
  if (view.error) return say(undoing ? 'brokeUndo' : 'broke', { name });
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
  const why = end.paused ? pausedText(t, end, name, undoing) : '';
  // Nobody is told that those games are on the card.
  const what = end.not_kept && !undoing ? (boxed ? '' : say('notKept')) : how;
  if (end.paused || end.not_kept) return `${why} ${what}`.trim();
  return undoing || ejected ? how : `${how} ${say('canEject')}`;
}

/** «12 juegos a Mi Anbernic»; of an undo that stopped, how far it got. */
export function copiedText(
  t: TFunction,
  { nickname: name, games, of, undoing }: DeviceHistory,
  locale: string,
): string {
  const n = new Intl.NumberFormat(locale);
  return undoing || games < of
    ? t(`jobs.${undoing ? 'copiedUndoing' : 'copiedPartly'}`, {
        name,
        done: n.format(games),
        of: n.format(of),
      })
    : counted(t, 'jobs.copied', games, locale, { name });
}
