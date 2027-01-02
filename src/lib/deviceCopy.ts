import type {
  BringPlace,
  DeviceCopyEnd,
  DeviceCopyPlan,
  LeftGame,
} from '@/ipc/types';

export interface CopyGroup {
  system: string;
  /** The folder that all of them go in; '' if there is none. */
  folder: string;
  bytes: number;
  games: DeviceCopyPlan['plan']['games'];
}

export const gameBytes = (g: DeviceCopyPlan['plan']['games'][number]) =>
  g.files.reduce((n, f) => n + f.size, 0);

/** The folders that `a` and `b` have in common. */
function common(a: string[], b: string[]): string[] {
  const at = a.findIndex((part, i) => part !== b[i]);
  return at < 0 ? a : a.slice(0, at);
}

/** What is copied, by system: the ones that take the most go first. */
export function copyGroups(games: DeviceCopyPlan['plan']['games']) {
  const of = new Map<string, CopyGroup & { path: string[] | null }>();
  for (const g of games) {
    const group = of.get(g.system) ?? {
      system: g.system,
      folder: '',
      bytes: 0,
      games: [],
      path: null,
    };
    of.set(g.system, group);
    group.games.push(g);
    group.bytes += gameBytes(g);
    for (const f of g.files) {
      const dir = f.to.split('/').slice(0, -1);
      group.path = group.path ? common(group.path, dir) : dir;
    }
  }
  return [...of.values()]
    .map(({ path, ...g }): CopyGroup => ({
      ...g,
      folder: path?.join('/') ?? '',
    }))
    .sort((a, b) => b.bytes - a.bytes);
}

/** What is not copied, by why; a folder to say is of each system. */
export function leftGroups(left: readonly LeftGame[]): LeftGame[][] {
  const of = new Map<string, LeftGame[]>();
  for (const l of left) {
    const key =
      l.why.kind === 'ask-folder' ? `ask-folder|${l.system}` : l.why.kind;
    of.set(key, [...(of.get(key) ?? []), l]);
  }
  return [...of.values()];
}

/** The games that an undo looked at. */
export const undoneOf = (e: DeviceCopyEnd): number =>
  e.done.length +
  e.gone.length +
  e.changed.length +
  e.only_copy.length +
  e.waiting.length +
  e.in_use.length +
  e.partly.length;

/** What comes does not fit there. */
export const isShort = ({ free, needed }: BringPlace): boolean =>
  free !== null && free < needed;

/** Games, or pictures, would be written on the card. */
export const copiesAny = ({ games, art }: DeviceCopyPlan['plan']): boolean =>
  games.length + art.covers + art.others > 0;
