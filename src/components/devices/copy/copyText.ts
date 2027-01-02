import type { TFunction } from '@/i18n/useT';
import type {
  BringEnd,
  DeviceCopyEnd,
  DeviceCopyView,
  DeviceHistory,
  DeviceTask,
  PictureTally,
} from '@/ipc/types';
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

const broughtWell = (b: BringEnd) =>
  !b.paused &&
  !b.not_started &&
  !b.error &&
  !b.unread &&
  b.not_begun === 0 &&
  b.left.length + b.only_copies.length === 0 &&
  (!b.back ||
    (!b.back.unread && b.back.kept.length + b.back.waits.length === 0));

/** Nothing of it is left to be looked at. */
export const endedWell = ({ end }: DeviceCopyView): boolean =>
  end !== null &&
  !end.paused &&
  !end.not_kept &&
  [
    end.failed,
    end.waiting,
    end.in_use,
    end.partly,
    end.not_taken,
    end.not_back,
    end.stayed,
  ].every((games) => games.length === 0) &&
  (!end.bring || broughtWell(end.bring));

/** «36 carátulas y 72 imágenes más». */
export function picturesText(
  t: TFunction,
  { covers, others }: Pick<PictureTally, 'covers' | 'others'>,
  locale: string,
): string {
  const some = (key: string, n: number) =>
    n > 0 ? [counted(t, `devices.copy.pics.${key}`, n, locale)] : [];
  return new Intl.ListFormat(locale).format([
    ...some('covers', covers),
    ...some(covers > 0 ? 'more' : 'images', others),
  ]);
}

/** What happened to the pictures; of a job of pictures alone, of how many. */
function picturesDone(
  t: TFunction,
  end: DeviceCopyEnd,
  undoing: boolean,
  locale: string,
): string {
  if (end.pictures === 0 && !end.only_pictures) return '';
  const n = (v: number) => new Intl.NumberFormat(locale).format(v);
  const say = (key: string, vars: Record<string, string>) =>
    t(`devices.copy.covers.${key}`, vars);
  const all = !end.only_pictures || end.pictures >= end.of;
  return say(
    `${undoing ? 'removed' : 'copied'}${end.only_covers ? '' : 'Images'}`,
    {
      n: all
        ? n(end.pictures)
        : say('nOf', { n: n(end.pictures), of: n(end.of) }),
    },
  );
}

/** How a copy goes, or how it ended, in one or two sentences. `boxed`: that
 * the card does not keep what is written has its own box beside it.
 * `ejected`: it is not to be ejected any more. */
export function copyText(
  t: TFunction,
  view: DeviceCopyView,
  locale: string,
  { boxed = false, ejected = false } = {},
): string {
  const both = view.end?.task === 'copy' ? view.end.bring : null;
  if (both && view.state === 'ended' && !view.error) {
    const first: DeviceCopyView = {
      ...view,
      task: 'copy',
      end: { ...view.end!, bring: null },
    };
    const says = [
      copyText(t, first, locale, { boxed, ejected: true }),
      broughtText(t, both, view.nickname, locale),
    ];
    const stays =
      ejected ||
      view.end!.paused ||
      view.end!.not_kept ||
      both.paused ||
      both.error;
    if (!stays) says.push(t('devices.copy.canEject'));
    return says.join(' ').trim();
  }
  if (view.task === 'bring') return bringText(t, view, locale, { ejected });
  if (view.task !== 'copy') return outText(t, view, locale, { ejected });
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
  const pictures = picturesDone(t, end, undoing, locale);
  const games =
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
  // Undone again, only for the lists of games that waited.
  const again = undoing && !end.paused && end.of === 0;
  const how = again
    ? say(end.lists_kept.length > 0 ? 'undoneNoList' : 'undoneList')
    : end.only_pictures
      ? pictures
      : `${games} ${pictures}`.trim();
  const why = end.paused ? pausedText(t, end, name, undoing) : '';
  // Nobody is told that those games are on the card.
  const what = end.not_kept && !undoing ? (boxed ? '' : say('notKept')) : how;
  if (end.paused || end.not_kept) return `${why} ${what}`.trim();
  return undoing || ejected ? how : `${how} ${say('canEject')}`;
}

/** How the games came to the library, or left it again. */
function bringText(
  t: TFunction,
  view: DeviceCopyView,
  locale: string,
  { ejected = false } = {},
): string {
  const { nickname: name, kind, state } = view;
  const undoing = kind === 'undo';
  const say = (key: string, vars = {}) => t(`devices.bring.${key}`, vars);
  if (state === 'finishing') return say('finishing');
  if (view.error) return say(undoing ? 'brokeUndo' : 'broke', { name });
  const end = view.end?.bring;
  if (state === 'running' || !end)
    return say(undoing ? 'undoing' : 'running', { name });
  const how = broughtText(t, end, name, locale);
  return undoing || ejected || end.paused || end.error
    ? how
    : `${how} ${t('devices.copy.canEject')}`;
}

/** What came, or what an undo took out, in one or two sentences. */
export function broughtText(
  t: TFunction,
  end: BringEnd,
  name: string,
  locale: string,
): string {
  const say = (key: string, vars = {}) => t(`devices.bring.${key}`, vars);
  const count = (key: string, n: number) =>
    counted(t, `devices.bring.${key}`, n, locale, { name });
  const n = new Intl.NumberFormat(locale);
  if (end.back) {
    const done = end.back.gone.length;
    const how =
      done === 0
        ? say('undoneNone')
        : done < end.of
          ? say('undoneSome', { done: n.format(done), of: n.format(end.of) })
          : count('undone', done);
    return end.paused ? `${say('paused.stopped')} ${how}` : how;
  }
  if (end.not_started) return say(`notStarted.${end.not_started}`);
  const done = end.done.length;
  const how =
    done === 0
      ? say('none')
      : done < end.of
        ? say('partly', { done: n.format(done), of: n.format(end.of) })
        : count('done', done);
  if (end.error) return `${say('broke', { name })} ${how}`;
  return end.paused
    ? `${say(`paused.${end.paused.kind}`, {
        name,
        library: end.library ?? say('aDisk'),
      })} ${how}`
    : how;
}

/** The same, of games that were removed or changed. */
function outText(
  t: TFunction,
  view: DeviceCopyView,
  locale: string,
  { ejected }: { ejected: boolean },
): string {
  const { nickname: name, kind, task, state, end } = view;
  const undoing = kind === 'undo';
  const say = (key: string, vars = {}) => t(`devices.out.${key}`, vars);
  if (state === 'finishing') return say('finishing');
  if (view.error)
    return undoing
      ? t('devices.copy.brokeUndo')
      : say(`broke.${task}`, { name });
  if (state === 'running' || !end)
    return say(`${undoing ? 'undoing' : 'running'}.${task}`, { name });
  const done = end.done.length;
  const n = (v: number) => new Intl.NumberFormat(locale).format(v);
  // Undone again, only for the lists of games that waited.
  const again = undoing && !end.paused && end.of === 0;
  const how = again
    ? t(
        `devices.copy.${end.lists_kept.length > 0 ? 'undoneNoList' : 'undoneList'}`,
      )
    : done < end.of
      ? undoing
        ? t('devices.copy.undonePartly', { done: n(done), of: n(end.of) })
        : say(`partly.${task}`, { done: n(done), of: n(end.of) })
      : counted(
          t,
          `devices.out.${undoing ? 'undone' : 'done'}.${task}`,
          done,
          locale,
          { name },
        );
  if (end.paused)
    return `${pausedText(t, end, name, undoing || end.paused.kind === 'stopped')} ${how}`;
  return undoing || ejected || end.not_kept
    ? how
    : `${how} ${t('devices.copy.canEject')}`;
}

/** The games of a location that did not begin: going on does not bring them. */
export const notBegunText = (t: TFunction, n: number, locale: string) =>
  counted(t, 'devices.bring.notBegun', n, locale);

/** What the panel is about; `n` of its list, when there is one. */
export function outTitle(
  t: TFunction,
  task: Exclude<DeviceTask, 'copy'>,
  name: string,
  locale: string,
  { back = false, n = 0 } = {},
): string {
  const key = `devices.${task === 'bring' ? 'bring' : 'out'}.title.`;
  if (back && task === 'bring') return t(`${key}back`, { name });
  if (back)
    return t(`${key}${task === 'remove' ? 'backRemove' : 'backChange'}`, {
      name,
    });
  return n > 0
    ? counted(t, `${key}${task}`, n, locale, { name })
    : t(`${key}${task}Any`, { name });
}

/** «12 juegos a Mi Anbernic»; of an undo that stopped, how far it got. */
export function copiedText(
  t: TFunction,
  { task, nickname: name, games, of, undoing, pictures }: DeviceHistory,
  locale: string,
): string {
  const n = new Intl.NumberFormat(locale);
  // All of it was undone: none is left to count.
  if (task === 'bring' && of === 0) return t('jobs.broughtNone', { name });
  if (task === 'bring')
    return undoing || games < of
      ? t(`jobs.${undoing ? 'broughtUndoing' : 'broughtPartly'}`, {
          name,
          done: n.format(games),
          of: n.format(of),
        })
      : counted(t, 'jobs.brought', games, locale, { name });
  if (task !== 'copy') {
    const key = task === 'remove' ? 'removed' : 'changed';
    return undoing || games < of
      ? t(`jobs.${undoing ? 'outUndoing' : `${key}Partly`}`, {
          name,
          done: n.format(games),
          of: n.format(of),
        })
      : counted(t, `jobs.${key}`, games, locale, { name });
  }
  const what = pictures ? 'Pictures' : '';
  return undoing || games < of
    ? t(`jobs.${undoing ? 'copiedUndoing' : 'copiedPartly'}${what}`, {
        name,
        done: n.format(games),
        of: n.format(of),
      })
    : counted(t, `jobs.copied${what}`, games, locale, { name });
}

/** Systems by their names: «Game Boy Advance y SNES». */
export const systemsText = (
  ids: readonly string[],
  names: Record<string, string>,
  locale: string,
): string =>
  new Intl.ListFormat(locale).format(ids.map((id) => names[id] ?? id));

/** What «Darlo por terminado» leaves as it is. */
export const closeHint = (t: TFunction, task: DeviceTask) =>
  t(
    task === 'copy' || task === 'bring'
      ? `devices.${task}.closeHint`
      : `devices.out.closeHint.${task}`,
  );

/** What to do about a job that stopped. */
export function bringNext(end: BringEnd): string | null {
  const kind = end.paused?.kind;
  if (!kind || kind === 'stopped') return null;
  return kind === 'full' || kind === 'denied'
    ? `devices.bring.next.${kind}`
    : `devices.copy.next.${kind}`;
}
