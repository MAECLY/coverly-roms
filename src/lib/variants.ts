/**
 * Variant labels a file name says (tanda C C5), the same reading as
 * Rust's `variants_of_name`: the shown labels in folder mode, where no
 * database keeps a source's list or the person's.
 */
import { VARIANTS, type VariantKey } from '@/ipc/playerTypes';

/** The labels a file name says (C5), like Rust's `variants_of_name`. */
export function variantsOfName(name: string): VariantKey[] {
  const out = new Set<VariantKey>();
  const groups = [...name.matchAll(/[([]([^)\]]+)[)\]]/g)].map((m) =>
    m[1]!.trim().toLowerCase(),
  );
  for (const g of groups) {
    if (/^beta( \d+)?$/.test(g)) out.add('beta');
    else if (/^(demo|sample|kiosk)/.test(g)) out.add('demo');
    else if (/^proto/.test(g)) out.add('prototype');
    else if (/^(t[-+ ]|tr )/.test(g) || g === 't') out.add('translation');
    else if (g === 'hack' || /^h[ -]/.test(g)) out.add('hack');
    else if (g === 'unl' || g === 'unlicensed' || g === 'pirate')
      out.add('unlicensed');
    else if (g === 'bios' || g === 'program' || g === 'test program')
      out.add('not-game');
  }
  return VARIANTS.filter((v) => out.has(v));
}
