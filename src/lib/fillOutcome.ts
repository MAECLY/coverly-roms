import type { JobView, SearchOutcome, SearchSource } from '@/ipc/types';

import { integrationForSource } from './integrations';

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
    ? (job.result?.filled ?? 0) + (job.result?.replaced ?? 0) === 0
    : emptyOutcome(job) === 'none';
}

/** The images a finished job wrote although nobody online answered (art
 * from inside the games); `null` for any other job. */
export function partlyFinished(job: JobView): number | null {
  if (job.state !== 'done' || job.plan?.search.outcome !== 'none') return null;
  const n = (job.result?.filled ?? 0) + (job.result?.replaced ?? 0);
  return n > 0 ? n : null;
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
