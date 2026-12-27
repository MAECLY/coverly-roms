import type {
  AskedId,
  JobGap,
  JobView,
  SearchOutcome,
  SearchSource,
} from '@/ipc/types';

import { integrationForSource } from './integrations';

/** The server of the name catalogues: it gives names, not images. */
export const CATALOGUES = 'libretro-database';

/** The name catalogues were out of reach, and some games without art could
 * not be named: nobody can say that there is none. */
export function namesMissed(plan: JobView['plan'] | undefined): boolean {
  return plan?.search.sources.some((s) => s.source === CATALOGUES) ?? false;
}

/** How many images a planned job would write. */
export function toWrite(job: JobView): number {
  if (!job.plan) return 0;
  return job.plan.totals.auto + job.decided - job.skipped;
}

/** Why a planned job has nothing to write and nothing to review, or `null`
 * when it does: the summary table shows then. */
export function emptyOutcome(job: JobView | null): SearchOutcome | null {
  if (!job?.plan || job.state !== 'planned' || toWrite(job) > 0) return null;
  const { totals, search } = job.plan;
  if (totals.auto + totals.review + totals.none === 0) return 'nothing';
  return totals.review > 0 ? null : search.outcome;
}

/** Nobody could answer the search and the job wrote nothing: it is neither
 * ready nor finished. */
export function couldNotSearch(job: JobView): boolean {
  if (job.plan?.search.outcome !== 'none') return false;
  return job.state === 'done'
    ? written(job) === 0 && (job.result?.review ?? 0) === 0
    : emptyOutcome(job) === 'none';
}

/** The images a job wrote. */
export function written(job: JobView): number {
  return (job.result?.filled ?? 0) + (job.result?.replaced ?? 0);
}

/** The images of a finished job still to review, or accepted and not
 * written yet: another job would lose them. */
export function leftToSettle(job: JobView): number {
  return job.state === 'done' ? (job.result?.review ?? 0) : 0;
}

/** Something was not searched because a source was down or limited. A
 * missing key alone does not make a job partial. */
export function partlyFinished(job: JobView): boolean {
  const { not_searched = [], not_searched_in = [] } = job.result ?? {};
  return [...not_searched, ...not_searched_in].some((g) =>
    g.sources.some((id) => passes(troubleOf(job, id))),
  );
}

/** The integration whose key or account would let a source answer. */
export function fixableBy(sources: readonly SearchSource[]): string | null {
  for (const kind of ['missing-key', 'auth'] as const) {
    for (const s of sources) {
      const entry = s.trouble === kind && integrationForSource(s.source);
      if (entry) return entry.id;
    }
  }
  return null;
}

type Trouble = NonNullable<SearchSource['trouble']>;

/** Problems that pass on their own: the server is down or limits us. The
 * others wait for a key, an account or another build. */
const passes = (t: Trouble | undefined) =>
  t !== 'missing-key' &&
  t !== 'auth' &&
  t !== 'not-in-build' &&
  t !== 'app-rejected';

/** The server is not down: it wants to be asked later. */
export const asksToWait = (t: Trouble | undefined) =>
  t === 'limited' || t === 'closed';

/** What stopped source `id` in the search of `job`, if anything did. */
export function troubleOf(job: JobView, id: string): Trouble | undefined {
  return (
    job.plan?.search.sources.find((s) => s.source === id)?.trouble ??
    job.plan?.troubles?.find((t) => t.source === id)?.kind
  );
}

const sum = (gaps: readonly JobGap[]) => gaps.reduce((n, g) => n + g.count, 0);

/** One line of the result. */
export type ResultLine =
  | {
      kind:
        | 'filled'
        | 'replaced'
        | 'review'
        | 'failed'
        | 'no_art'
        | 'not_offered'
        | 'skipped'
        | 'existing'
        | 'not_done';
      n: number;
    }
  | {
      kind: 'not_searched';
      n: number;
      /** The sources that were down or limited. */
      down: AskedId[];
      /** The only sources that have some of them, and cannot be asked. */
      stuck: AskedId[];
    }
  | { kind: 'not_searched_in'; n: number; sources: AskedId[] };

/** The counts of a finished job, in order: they add up to what it was
 * asked for. A line at 0 is left out, except the first. */
export function resultLines(job: JobView): ResultLine[] {
  const t = job.result;
  if (!t) return [];
  const down = (id: AskedId) => passes(troubleOf(job, id));
  const lines: ResultLine[] = [
    { kind: 'filled', n: t.filled },
    { kind: 'replaced', n: t.replaced },
  ];
  const [whole] = t.not_searched;
  const only =
    t.not_searched.length === 1 && whole?.sources.length === 1
      ? whole.sources[0]
      : undefined;
  const inOne = (g: JobGap) => g.sources.length === 1 && g.sources[0] === only;
  if (only !== undefined && down(only) && t.not_searched_in.some(inOne)) {
    // One source to blame for both: one line.
    for (const g of t.not_searched_in)
      lines.push({
        kind: 'not_searched_in',
        n: g.count + (inOne(g) ? sum(t.not_searched) : 0),
        sources: g.sources,
      });
  } else {
    lines.push({
      kind: 'not_searched',
      n: sum(t.not_searched),
      down: [...new Set(t.not_searched.flatMap((g) => g.sources.filter(down)))],
      stuck: [
        ...new Set(
          t.not_searched
            .filter((g) => !g.sources.some(down))
            .flatMap((g) => g.sources),
        ),
      ],
    });
    for (const g of t.not_searched_in)
      lines.push({ kind: 'not_searched_in', n: g.count, sources: g.sources });
  }
  lines.push(
    { kind: 'review', n: t.review },
    { kind: 'failed', n: t.failed },
    { kind: 'no_art', n: t.no_art },
    { kind: 'not_offered', n: t.not_offered },
    { kind: 'skipped', n: t.skipped },
    { kind: 'existing', n: t.existing },
    { kind: 'not_done', n: t.not_done },
  );
  return lines.filter((l) => l.n > 0 || l.kind === 'filled');
}

/** The sources whose key or account could bring more art. */
export function keySources(job: JobView): AskedId[] {
  const t = job.result;
  if (!t) return [];
  const all: AskedId[] = [...t.not_searched, ...t.with_key].flatMap(
    (g) => g.sources,
  );
  return [...new Set(all)].filter((id) => {
    const why = troubleOf(job, id);
    return why === 'missing-key' || why === 'auth';
  });
}

/** What a repeat can change now: the images left behind by sources that
 * were down or limited, or that have got their key (`ready`) since. */
export function pendingWork(
  job: JobView,
  ready: readonly string[],
): { sources: AskedId[]; n: number; keySaved: boolean } {
  const t = job.result;
  const gaps = t
    ? [...t.not_searched, ...t.not_searched_in, ...t.with_key]
    : [];
  const keyed = keySources(job).filter((id) => ready.includes(id));
  const can = (id: AskedId) => passes(troubleOf(job, id)) || keyed.includes(id);
  const waiting = gaps.filter((g) => g.sources.some(can));
  return {
    sources: [...new Set(waiting.flatMap((g) => g.sources.filter(can)))],
    n: sum(waiting),
    keySaved: keyed.length > 0,
  };
}
