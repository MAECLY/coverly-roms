/**
 * Pure helpers for the organise proposal: grouping a plan for display and
 * turning reasons and evidence (data from the core) into i18n keys.
 */
import type { TranslateVars } from '@/i18n/core';
import type {
  AddonFormat,
  AddonLink,
  ArchiveTool,
  DupGroupView,
  DiscId,
  Evidence,
  FixedFolder,
  GameRole,
  ItemNote,
  IdSource,
  LeftReason,
  LinkVia,
  NotARom,
  NotSupportedWhy,
  OrganizeItem,
  OrganizePlan,
  OrganizeReport,
  ProfileFile,
  RenameReason,
  TitleIdRef,
  TransferMode,
  TranslateNote,
  TranslatedGameView,
} from '@/ipc/types';

import { emulatorName } from './emulators';

export { defaultEmulator, emulatorName, emulatorsFor } from './emulators';

type Translate = (key: string, vars?: TranslateVars) => string;

/** Rows a system group (or bucket) renders before "Show more". */
export const ROWS_PER_GROUP = 200;

/**
 * Who an item is across scans: its primary file, `\` as `/`, lower-cased
 * (FAT and macOS volumes ignore case). Ids are positions and shift as soon
 * as the folder gains or loses a file.
 */
export function itemKey(item: OrganizeItem): string {
  return (item.sources[0] ?? '').replace(/\\/g, '/').toLowerCase();
}

const collator = new Intl.Collator('en', {
  sensitivity: 'base',
  numeric: true,
});

export interface SystemGroup {
  folder: string;
  systemId: string;
  items: OrganizeItem[];
}

/** Items that move, grouped by target system folder, in folder order. */
export function groupBySystem(plan: OrganizePlan): SystemGroup[] {
  const groups = new Map<string, SystemGroup>();
  for (const item of plan.items) {
    if (item.action !== 'auto' || !item.folder || !item.system_id) continue;
    let g = groups.get(item.folder);
    if (!g) {
      g = { folder: item.folder, systemId: item.system_id, items: [] };
      groups.set(item.folder, g);
    }
    g.items.push(item);
  }
  return [...groups.values()]
    .map((g) => ({ ...g, items: updatesUnderBases(g.items) }))
    .sort((a, b) => collator.compare(a.folder, b.folder));
}

/** The game an update or DLC row belongs to (`note.of`), if it is one. */
function childOf(item: OrganizeItem): string | null {
  const n = item.notes.find((x) => x.kind === 'update' || x.kind === 'dlc');
  return n && (n.kind === 'update' || n.kind === 'dlc') ? n.of : null;
}

/** The names a base row answers to: its catalogue name, its file (or
 * folder) name without extension and tags, and its title id. */
function baseNames(item: OrganizeItem): string[] {
  const path = item.sources[0] ?? '';
  const file = path.slice(
    Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1,
  );
  const stem = item.kind === 'folder' ? file : file.replace(/\.[^.]+$/, '');
  const title = stem.replace(/\s*[([].*$/, '').trim();
  return [item.catalogue_name, title, item.title_id?.id]
    .filter((x): x is string => !!x)
    .map((x) => x.toLowerCase());
}

/** The order of a base's children: updates, DLC, mods, cheats, then
 * extras (the order of the fixed folders, mods spec §9.1, extras D6). */
const CHILD_ORDER: Record<GameRole, number> = {
  base: 0,
  demo: 0,
  update: 1,
  dlc: 2,
  mod: 3,
  cheat: 4,
  extra: 5,
};

/** A row matched by name (a plan without links) keeps its order. */
function childRank(item: OrganizeItem): number {
  return item.game ? (CHILD_ORDER[item.game.role] ?? 0) : 0;
}

/**
 * Puts every update and DLC row right under its base (spec §9.1), keeping
 * the order of everything else; the core already sends them so, this only
 * holds the rule when a group is built from another order. A child that
 * carries a game link (`game.of`, game folders P-5) goes under that base,
 * so two bases with one name keep their own children; a row without a
 * link (plans made before game folders, or the option off) is matched by
 * name. A row whose base is not in the group keeps its place. Mods and
 * cheats (mods spec §9.1) fold by their link only, after updates and DLC.
 */
export function updatesUnderBases(items: OrganizeItem[]): OrganizeItem[] {
  const children = new Map<OrganizeItem, OrganizeItem[]>();
  const placed = new Set<OrganizeItem>();
  // One pass over the bases, then one lookup per update: a library with
  // thousands of updates must not match every update against every base.
  let byName: Map<string, OrganizeItem> | null = null;
  let byId: Map<number, OrganizeItem> | null = null;
  for (const item of items) {
    let base: OrganizeItem | undefined;
    if (item.game && item.game.role !== 'base' && item.game.role !== 'demo') {
      const of = item.game.of;
      if (of === undefined) continue;
      byId ??= new Map(items.map((b) => [b.id, b]));
      base = byId.get(of);
      if (base === item) continue;
    } else {
      if (item.game) continue;
      const of = childOf(item)?.toLowerCase();
      if (of === undefined) continue;
      if (!byName) {
        byName = new Map();
        for (const b of items) {
          if (childOf(b) !== null) continue;
          for (const n of baseNames(b)) if (!byName.has(n)) byName.set(n, b);
        }
      }
      base = byName.get(of);
    }
    if (!base) continue;
    children.set(base, [...(children.get(base) ?? []), item]);
    placed.add(item);
  }
  if (placed.size === 0) return items;
  const out: OrganizeItem[] = [];
  for (const item of items) {
    if (placed.has(item)) continue;
    const kids = children.get(item) ?? [];
    // Stable: same-kind children keep the order they came in.
    const sorted = kids
      .map((k, i) => [k, i] as const)
      .sort(([a, i], [b, j]) => childRank(a) - childRank(b) || i - j)
      .map(([k]) => k);
    out.push(item, ...sorted);
  }
  return out;
}

/** A fixed folder's name on disk: English, whatever the UI says (D4). */
export const FIXED_FOLDER_DISK: Record<FixedFolder, string> = {
  updates: 'Updates',
  dlc: 'DLC',
  mods: 'Mods',
  cheats: 'Cheats',
  extras: 'Extras',
  saves: 'Saves',
};

/** A fixed folder's name in the UI language. */
export function fixedFolderLabel(folder: FixedFolder): KeyedText {
  return { key: `gameFolder.${folder}`, vars: {} };
}

/** At most this many names per fixed folder in the preview (§9.1). */
export const PREVIEW_NAMES = 20;

export interface GameFolderPreview {
  /** The game folder's name (its last path part). */
  name: string;
  /** The folder was already on disk. */
  exists: boolean;
  /** Files at the folder's root: the base, then its companions. */
  files: string[];
  /** Fixed folders this plan fills, in on-disk order (Updates, DLC…). */
  folders: {
    folder: FixedFolder;
    disk: string;
    count: number;
    /** The first `PREVIEW_NAMES` names, sorted. */
    names: string[];
    more: number;
  }[];
}

const pathParts = (p: string) => p.split(/[\\/]/).filter((x) => x !== '');

const DISK_FOLDER = new Map(
  (Object.entries(FIXED_FOLDER_DISK) as [FixedFolder, string][]).map(
    ([f, disk]) => [disk.toLowerCase(), f],
  ),
);

/**
 * How `base`'s game folder will look once applied (spec §9.1, plan P-5),
 * from the plan's own targets: its root files and each fixed folder its
 * linked children fill. `null` when the base has no folder or no child.
 */
export function gameFolderPreview(
  items: readonly OrganizeItem[],
  base: OrganizeItem,
): GameFolderPreview | null {
  const folder = base.game?.role === 'base' ? base.game.folder : undefined;
  if (!folder) return null;
  const root = pathParts(folder);
  const kids = items.filter(
    (i) => i !== base && i.game?.of === base.id && i.target,
  );
  if (kids.length === 0) return null;
  const below = (target: string): string[] | null => {
    const parts = pathParts(target);
    if (parts.length <= root.length) return null;
    for (let k = 0; k < root.length; k += 1)
      if (parts[k]!.toLowerCase() !== root[k]!.toLowerCase()) return null;
    return parts.slice(root.length);
  };
  const files: string[] = [];
  const byFolder = new Map<FixedFolder, string[]>();
  const add = (target: string | null | undefined, isFolder = false) => {
    const rest = target ? below(target) : null;
    if (!rest) return;
    const fixed =
      rest.length >= 2 ? DISK_FOLDER.get(rest[0]!.toLowerCase()) : undefined;
    // The plan's own separator (Windows targets use backslashes).
    const sep = target!.includes('\\') && !target!.includes('/') ? '\\' : '/';
    // A mod can sit one level deeper (`Mods/textures/<serial>`): it keeps
    // its inner path. Updates and DLC are always one name. A folder reads
    // as one (`0004000000055D00/`), like the game folder itself.
    const deep = fixed === 'mods' || fixed === 'cheats';
    if (fixed && (rest.length === 2 || deep))
      byFolder.set(fixed, [
        ...(byFolder.get(fixed) ?? []),
        rest.slice(1).join(sep) + (isFolder ? sep : ''),
      ]);
    else if (rest.length === 1) files.push(rest[0]!);
  };
  add(base.target);
  for (const c of base.companions) add(c.target);
  for (const k of kids) add(k.target, k.kind === 'folder');
  const order = Object.keys(FIXED_FOLDER_DISK) as FixedFolder[];
  return {
    name: root[root.length - 1]!,
    exists: base.game?.folder_exists === true,
    files,
    folders: order.flatMap((f) => {
      const all = byFolder.get(f);
      if (!all) return [];
      const sorted = [...all].sort(collator.compare);
      return [
        {
          folder: f,
          disk: FIXED_FOLDER_DISK[f],
          count: sorted.length,
          names: sorted.slice(0, PREVIEW_NAMES),
          more: Math.max(0, sorted.length - PREVIEW_NAMES),
        },
      ];
    }),
  };
}

/**
 * A linked update's, DLC's, mod's or cheats' target shortened to its fixed
 * folder and name (`…/Updates/<name>`, spec §9.1); the whole target
 * otherwise.
 */
export function childTarget(item: OrganizeItem): string | null {
  const target = item.target;
  const role = item.game?.role;
  if (
    !target ||
    (role !== 'update' && role !== 'dlc' && role !== 'mod' && role !== 'cheat')
  )
    return target;
  const sep = target.includes('\\') && !target.includes('/') ? '\\' : '/';
  const parts = pathParts(target);
  if (
    parts.length < 3 ||
    !DISK_FOLDER.has(parts[parts.length - 2]!.toLowerCase())
  )
    return target;
  return `…${sep}${parts.slice(-2).join(sep)}`;
}

/**
 * An addon format's short name: a product or format name, never
 * translated (mods spec §9.1). `null` for a generic format, whose family
 * («Pack de texturas», «Trucos») already says it.
 */
const ADDON_FORMAT_NAMES: Record<AddonFormat, string | null> = {
  bps: 'BPS',
  ups: 'UPS',
  ips: 'IPS',
  xdelta: 'xdelta',
  ppf: 'PPF',
  aps: 'APS',
  'retro-arch-cht': 'RetroArch',
  'fceux-cht': 'FCEUX',
  'duck-station-cht': 'DuckStation',
  pnach: 'PCSX2',
  'dolphin-ini': 'Dolphin',
  'ppsspp-ini': 'PPSSPP',
  'ctr-cheats': 'Azahar',
  'switch-cheats': null,
  pchtxt: 'IPSwitch',
  'rpcs3-patch': 'RPCS3',
  'shadps4-cheat': 'shadPS4',
  'shadps4-patch': 'shadPS4',
  'xenia-patch': 'Xenia',
  'vita3k-patch': 'Vita3K',
  'melon-ds-cheats': 'melonDS',
  'mgba-cheats': 'mGBA',
  'desmume-cheats': 'DeSmuME',
  'code-text': null,
  'texture-pack': null,
  'dolphin-graphic-mod': 'Dolphin',
  riivolution: 'Riivolution',
  'layered-fs': 'LayeredFS',
  'switch-mod': null,
  'exefs-patches': 'ExeFS',
  'cemu-graphic-pack': 'Cemu',
  'vita-repatch': 'rePatch',
  'mesen-hd-pack': 'Mesen HD Pack',
  msu1: 'MSU-1',
  'xenia-plugin': 'Xenia',
  'n64-hires-textures': null,
  'shadps4-mods': 'shadPS4',
};

/** What an addon is, in words: its kind, or the format family when that
 * says more (texture packs, emulator patches), like the CLI. */
function addonWhat(link: Pick<AddonLink, 'kind' | 'format'>): string {
  switch (link.format) {
    case 'texture-pack':
    case 'n64-hires-textures':
      return 'texturePack';
    case 'rpcs3-patch':
    case 'shadps4-patch':
    case 'xenia-patch':
    case 'vita3k-patch':
    case 'pchtxt':
    case 'exefs-patches':
      return 'emulatorPatch';
    default:
      return link.kind;
  }
}

/**
 * An addon row's line (mods spec §9.1): what it is in words, then its
 * format and key as data («Parche de traducción o hack · BPS CRC32
 * 1A2B3C4D»). `what` is a fragment to translate first (`keyedText`);
 * `format` and `key` go in mono.
 */
/** The left reasons only a mod, patch or cheats item has (mods spec D7). */
const ADDON_LEFT: ReadonlySet<LeftReason['kind']> = new Set([
  'addon-unlinked',
  'addon-no-place',
  'addon-name-taken',
  'addon-for-emulator',
  'patch-not-applied',
]);

/** A mod, patch or cheats item, linked or not: a folder of one is a mod
 * folder, never a game folder. */
export function isAddonItem(item: OrganizeItem): boolean {
  const role = item.game?.role;
  if (item.game?.addon || role === 'mod' || role === 'cheat') return true;
  return item.action === 'left' && ADDON_LEFT.has(item.reason.kind);
}

export function addonText(link: AddonLink): KeyedText {
  const what = `organize.addon.${addonWhat(link)}`;
  const format = ADDON_FORMAT_NAMES[link.format] ?? null;
  return format
    ? {
        key: 'organize.addon.line',
        vars: { what, format, key: link.key_text },
      }
    : { key: 'organize.addon.lineBare', vars: { what, key: link.key_text } };
}

const VIA_KEYS: Record<LinkVia, string> = {
  'source-crc': 'sourceCrc',
  dat: 'dat',
  name: 'name',
  readme: 'readme',
  key: 'key',
  folder: 'folder',
};

/** How an addon was linked to its game, in plain words (§10); a key
 * (serial, title id) is data in the sentence. */
export function addonViaKey(
  link: Pick<AddonLink, 'via' | 'key_text'>,
): KeyedText {
  const name = VIA_KEYS[link.via] ?? 'name';
  return {
    key: `organize.addon.via.${name}`,
    vars: link.via === 'key' ? { key: link.key_text } : {},
  };
}

/** One entry of a translated preview's «stays in the library» list:
 * `why` is null when the emulator installs it (the list's own hint). */
export interface LibraryEntry {
  path: string;
  why: KeyedText | null;
}

/**
 * Why a translator leaves a placement in the library, as a line (mods
 * spec D14, §10); null for «install it in the emulator», which the
 * library list already says once.
 */
export function translateNoteKey(note: TranslateNote): KeyedText | null {
  switch (note.kind) {
    case 'install-in-emulator':
      return null;
    case 'extract-first':
      return { key: 'organize.note.extractFirst', vars: {} };
    case 'not-supported':
      return {
        key: 'organize.left.notSupported',
        vars: {
          emulator: emulatorName(note.emulator),
          why: `organize.translate.why.${NOT_SUPPORTED[note.why]}`,
        },
      };
    case 'header-mismatch':
      return noteKey(note);
    case 'point-emulator-here':
      return {
        key: 'organize.note.pointEmulatorHere',
        vars: { emulator: emulatorName(note.emulator), folder: note.folder },
      };
    case 'patch-not-applied':
      return {
        key: 'organize.left.patchNotApplied',
        vars: { emulator: emulatorName(note.emulator) },
      };
    // A note a newer core sends: no line, never a crash.
    default:
      return null;
  }
}

export interface TranslatedPreview {
  /** Paths relative to the device's system folder. */
  system: string[];
  /** Paths relative to the emulator's own data folder. */
  emulatorData: string[];
  /** What stays in the library, by its path in the master layout, with
   * why when it is not simply installed in the emulator. */
  library: LibraryEntry[];
  /** How many of each list are past the cap. */
  more: { system: number; emulatorData: number; library: number };
}

/**
 * A translated game as the preview's three lists (mods spec §9.1), in the
 * translator's order, at most `cap` entries each and the rest counted.
 */
export function translatedPreview(
  view: Pick<TranslatedGameView, 'placements'>,
  cap: number = PREVIEW_NAMES,
): TranslatedPreview {
  const all = { system: [], emulatorData: [], library: [] } as {
    system: string[];
    emulatorData: string[];
    library: LibraryEntry[];
  };
  for (const p of view.placements) {
    if (p.to.kind === 'system') all.system.push(p.to.path);
    else if (p.to.kind === 'emulator-data') all.emulatorData.push(p.to.path);
    else if (p.to.kind === 'library')
      all.library.push({
        path: p.from,
        why: p.note ? translateNoteKey(p.note) : null,
      });
  }
  function capped<T>(list: T[]): T[] {
    return list.slice(0, cap);
  }
  const more = (list: readonly unknown[]) => Math.max(0, list.length - cap);
  return {
    system: capped(all.system),
    emulatorData: capped(all.emulatorData),
    library: capped(all.library),
    more: {
      system: more(all.system),
      emulatorData: more(all.emulatorData),
      library: more(all.library),
    },
  };
}

/** The translated layout of the base item `baseId`, if the plan has one. */
export function translatedFor(
  views: readonly TranslatedGameView[] | undefined,
  baseId: number,
): TranslatedGameView | null {
  return views?.find((v) => v.base === baseId) ?? null;
}

/** A base's name in the translated preview: its game folder's name, else
 * its file name without the extension. */
export function translatedTitle(base: OrganizeItem): string {
  const folder = base.game?.folder;
  if (folder) return pathParts(folder).at(-1) ?? folder;
  const name = pathParts(base.target ?? base.sources[0] ?? '').at(-1) ?? '';
  const dot = name.lastIndexOf('.');
  return base.kind !== 'folder' && dot > 0 ? name.slice(0, dot) : name;
}

/** The licence line of a row: its licence goes with it (a companion), or
 * the core left it where it was (`staying`, from `licencesStaying`). */
export function licenceLine(
  item: OrganizeItem,
  staying: ReadonlySet<number>,
): KeyedText | null {
  if (item.companions.some((c) => c.licence))
    return { key: 'organize.companion.licence', vars: {} };
  return staying.has(item.id)
    ? { key: 'organize.licenceStays', vars: {} }
    : null;
}

/**
 * Moving items whose licence the core left in place (`key-material`):
 * matched by the licence's file name only (its stem is the item's title
 * id, content id or own stem), never by its contents (keys rule).
 */
export function licencesStaying(
  plan: Pick<OrganizePlan, 'items'>,
): Set<number> {
  const stems = new Set<string>();
  for (const i of plan.items) {
    if (i.action !== 'left' || i.reason.kind !== 'key-material') continue;
    const name = baseName(i.sources[0] ?? '');
    const dot = name.lastIndexOf('.');
    if (dot > 0) stems.add(name.slice(0, dot).toLowerCase());
  }
  const out = new Set<number>();
  if (stems.size === 0) return out;
  for (const i of plan.items) {
    if (i.action === 'left' || i.action === 'set-aside') continue;
    const own = baseName(i.sources[0] ?? '');
    const names = [
      i.title_id?.id,
      i.content_id,
      i.kind === 'folder' ? own : own.replace(/\.[^.]+$/, ''),
    ];
    if (names.some((n) => n && stems.has(n.toLowerCase()))) out.add(i.id);
  }
  return out;
}

export interface ReviewBucket {
  /** Stable for a candidate set, whatever the order of the scores. */
  key: string;
  /** Candidate systems, best score (of the first item) first. */
  systems: string[];
  items: OrganizeItem[];
}

function candidates(item: OrganizeItem): string[] {
  const all = [
    ...(item.system_id ? [item.system_id] : []),
    ...item.alternatives.map(([s]) => s),
  ];
  return [...new Set(all)];
}

/** Review items bucketed by their set of candidate systems ("GB or GBC: 37"). */
export function reviewBuckets(plan: OrganizePlan): ReviewBucket[] {
  const buckets = new Map<string, ReviewBucket>();
  for (const item of plan.items) {
    if (item.action !== 'review') continue;
    const systems = candidates(item);
    const key = [...systems].sort().join('|');
    const b = buckets.get(key);
    if (b) b.items.push(item);
    else buckets.set(key, { key, systems, items: [item] });
  }
  return [...buckets.values()];
}

/** Items that stay where they are. */
export function leftItems(plan: OrganizePlan): OrganizeItem[] {
  return plan.items.filter((i) => i.action === 'left');
}

/** Pile copies the duplicates step found (set aside, or reported as
 * already in the library) and how many of them the library holds. */
export function duplicateCounts(plan: OrganizePlan): {
  extras: number;
  inLibrary: number;
} {
  const extras = plan.items.filter(
    (i) =>
      i.action === 'set-aside' ||
      (i.action === 'left' && i.reason.kind === 'in-library'),
  ).length;
  return { extras, inLibrary: plan.counts.in_library };
}

/** One duplicates group of the proposal, ready for `DupGroup`. */
export interface OrganizeDupGroup {
  group: DupGroupView;
  /** Where its copies go (absolute); '' when none is set aside. */
  quarantine: string;
  /** Some copy leaves (set-aside mode); otherwise they all stay. */
  setAside: boolean;
}

const slashed = (p: string) => p.replace(/\\/g, '/');
const isAbs = (p: string) => p.startsWith('/') || /^[A-Za-z]:[\\/]/.test(p);
const joinPath = (root: string, rel: string) =>
  `${root.replace(/[\\/]+$/, '')}/${rel}`;

/** Where plan item source `rel` lies (absolute; sources may be
 * relative to the pile). */
export function sourcePath(plan: OrganizePlan, rel: string): string {
  return isAbs(rel) ? rel : joinPath(plan.source_root, rel);
}

/** A path as a comparison key: forward slashes, any case. */
export const pathKey = (p: string) => slashed(p).toLowerCase();

/**
 * Which of the paths an undo could not bring back from the Trash were
 * duplicates the job sent there (status `trashed`), not archives it
 * extracted: a lost copy is simply gone (its keeper stays), while a lost
 * archive leaves its extracted files in place. Without the plan, a job
 * that extracted nothing only trashed duplicates.
 */
export function lostTrashedCopies(
  lost: readonly string[],
  report: OrganizeReport | null,
  plan: OrganizePlan | null,
): Set<string> {
  const trashed = (report?.items ?? []).filter((o) => o.status === 'trashed');
  if (trashed.length === 0) return new Set();
  if (!plan)
    return report?.items.some(
      (o) => o.status === 'extracted' || o.status === 'extracted-kept',
    )
      ? new Set()
      : new Set(lost);
  const byId = new Map(plan.items.map((i) => [i.id, i]));
  const keys = new Set(
    trashed.flatMap((o) => {
      const first = byId.get(o.item)?.sources[0];
      return first ? [pathKey(sourcePath(plan, first))] : [];
    }),
  );
  return new Set(lost.filter((p) => keys.has(pathKey(p))));
}

/**
 * The plan's duplicate groups with each set-aside copy's destination
 * written in (the plan item knows it: relative to the pile, or absolute
 * in the library's quarantine) and the quarantine folder they land in.
 */
export function organizeDupGroups(plan: OrganizePlan): OrganizeDupGroup[] {
  const bySource = new Map<string, OrganizeItem>();
  for (const item of plan.items) {
    const first = item.sources[0];
    if (!first) continue;
    bySource.set(pathKey(sourcePath(plan, first)), item);
  }
  return (plan.duplicates ?? []).map((group) => {
    let quarantine = '';
    const members = group.members.map((m) => {
      const item = bySource.get(pathKey(m.unit.primary));
      if (item?.action !== 'set-aside') return m;
      const dest = isAbs(item.dest)
        ? item.dest
        : joinPath(plan.source_root, item.dest);
      if (!quarantine) {
        // The folder is the destination without the copy's own path.
        const rel = slashed(item.sources[0] ?? '');
        const d = slashed(dest);
        quarantine =
          rel && d.toLowerCase().endsWith(`/${rel.toLowerCase()}`)
            ? dest.slice(0, d.length - rel.length - 1)
            : dest.slice(0, Math.max(d.lastIndexOf('/'), 0));
      }
      return { ...m, dest };
    });
    return {
      group: { ...group, members },
      quarantine,
      setAside: quarantine !== '',
    };
  });
}

/** High ≥ 0.95, medium ≥ 0.85, otherwise no label (review territory). */
export function confidenceKey(
  c: number,
): 'organize.confidence.high' | 'organize.confidence.medium' | null {
  if (c >= 0.95) return 'organize.confidence.high';
  if (c >= 0.85) return 'organize.confidence.medium';
  return null;
}

export interface KeyedText {
  key: string;
  vars: TranslateVars;
}

/** Tool names are never translated (spec §11.2). */
const TOOL_NAMES: Record<ArchiveTool, string> = {
  unrar: 'unrar',
  'seven-zip': '7-Zip',
  bsdtar: 'bsdtar',
};

/** An external archive tool's name for the copy (never translated). */
export function toolName(tool: ArchiveTool): string {
  return TOOL_NAMES[tool];
}

/**
 * A container's name for the copy (`RAR`, `TAR.LZ4`, `7z`), or `null` when
 * `format` is absent or is a diagnostic rather than a name (a refused tool
 * puts its path and the reason there).
 */
function formatLabel(format: string | null | undefined): string | null {
  const f = format?.trim() ?? '';
  if (!/^[A-Za-z0-9][A-Za-z0-9.]{0,11}$/.test(f)) return null;
  return f.toLowerCase() === '7z' ? '7z' : f.toUpperCase();
}

/**
 * The i18n key of a left reason. A var whose value is itself an
 * `organize.*` key (the `what` of `not-a-rom`) is a fragment to translate
 * first: `leftReasonText` does that.
 */
export function leftReasonKey(
  r: LeftReason,
  systemName: (id: string) => string = (id) => id,
): KeyedText {
  const k = (name: string, vars: TranslateVars = {}): KeyedText => ({
    key: `organize.left.${name}`,
    vars,
  });
  switch (r.kind) {
    case 'partial-download':
      return k('partialDownload');
    case 'recently-modified':
      return k('recent');
    case 'cloud-only':
      return k('cloudOnly');
    case 'not-a-rom':
      return k('notARom', { what: `organize.left.${NOT_A_ROM[r.what]}` });
    case 'bios':
      return k('bios');
    case 'damaged-archive':
      return k('damagedArchive');
    case 'unsupported-archive':
      if (!r.need) return k('unsupportedArchive');
      {
        const format = formatLabel(r.format);
        const tool = TOOL_NAMES[r.need];
        return format
          ? k('unsupportedArchiveTool', { format, tool })
          : k('unsupportedArchiveInstall', { tool });
      }
    case 'encrypted-archive':
      return k('encryptedArchive');
    case 'archive-needs-memory':
      return k('archiveNeedsMemory', { mib: r.mib });
    case 'archive-too-big':
      return k('archiveTooBig');
    case 'multi-volume-archive':
      return k('multiVolume', { parts: r.parts });
    case 'nested-archive':
      return k('nestedArchive');
    case 'repack-arcade':
      return k('repackArcade');
    case 'unsafe-archive-entry':
      return k('unsafeArchiveEntry', { name: r.name });
    case 'set-unsafe-name':
      return k('setUnsafeName', { name: r.name });
    case 'path-too-long':
      return k('pathTooLong');
    case 'unsafe-target':
      return k('unsafeTarget');
    case 'folder-full':
      return k('folderFull', { folder: r.folder });
    case 'multi-game-archive':
      return k('multiGameArchive', { count: r.count });
    case 'unsupported-system':
      return k('unsupportedSystem', { name: r.name });
    case 'unknown':
      return k('unknown');
    case 'duplicate':
      return k('duplicate', { name: r.of });
    case 'in-library':
      return k('inLibrary', { path: r.path });
    case 'already-present':
      return k('alreadyPresent', { path: r.at });
    case 'already-sorted':
      return k('alreadySorted', { folder: r.folder });
    case 'folder-game':
      return k('folderGame', {
        system: systemName(r.system),
        folder: r.folder,
      });
    case 'symlink':
      return k('symlink');
    case 'set-incomplete':
      return k('setIncomplete', { missing: r.missing.join(', ') });
    case 'set-outside-folder':
      return k('setOutsideFolder');
    case 'shared-track':
      return k('sharedTrack');
    case 'ambiguous-companion':
      return k('ambiguousCompanion');
    case 'too-big-for-fat':
      return k('tooBigForFat');
    case 'unreadable':
      return k('unreadable');
    case 'collision-set':
      return k('collisionSet');
    case 'key-material':
      return k('keyMaterial');
    case 'licence-of':
      return k('licenceOf', { title: baseName(r.of) });
    case 'emulator-data':
      return k('emulatorData', { folder: r.folder });
    case 'game-overlay':
      return k('gameOverlay', { title: r.of });
    case 'other-location':
      return k(r.root_id ? 'otherLocation' : 'noRuleHere');
    case 'not-confirmed':
      return k('notConfirmed');
    case 'game-folder-content':
      return k('gameFolderContent', {
        folder: fixedFolderLabel(r.folder).key,
        title: r.of,
      });
    // A Vita backup is its own sentence; every other part stays alike.
    case 'game-part':
      return r.part === 'backup' ? k('backup') : k('gamePart');
    // Addons and emulator layouts (mods spec D7, D16, §10).
    case 'addon-unlinked':
      switch (r.why.kind) {
        case 'several':
          return k('addonSeveral', { count: r.why.count });
        case 'many':
          return k('addonMany', { count: r.why.count });
        case 'partial':
          return k('addonPart');
        default:
          return k('addonUnlinked');
      }
    case 'addon-name-taken':
      return k('addonNameTaken');
    case 'addon-no-place':
      return k('addonNoPlace');
    case 'addon-for-emulator':
      return k('addonForEmulator', { emulator: r.emulator, path: r.path });
    case 'not-supported':
      return k('notSupported', {
        emulator: r.emulator,
        why: `organize.translate.why.${NOT_SUPPORTED[r.why]}`,
      });
    case 'patch-not-applied':
      return k('patchNotApplied', { emulator: r.emulator });
    // A reason a newer core sends: the generic «staying» text, never a crash.
    default:
      return k('title');
  }
}

/** The fragment of `organize.left.notSupported` for each reason. */
const NOT_SUPPORTED: Record<NotSupportedWhy, string> = {
  'rpcs3-mods': 'rpcs3Mods',
  'vita-repatch': 'vitaRepatch',
  'several-patches': 'severalPatches',
  'older-update': 'olderUpdate',
  'config-exists': 'configExists',
};

/** The fragment of `organize.left.notARom` for each kind of non-ROM. */
const NOT_A_ROM: Record<NotARom, string> = {
  'web-page': 'webPage',
  text: 'text',
  patch: 'patch',
  'pc-game-data': 'pcGameData',
  'console-system': 'consoleSystem',
  'emulator-cache': 'emulatorCache',
  'emulator-config': 'emulatorConfig',
  installer: 'installer',
  model3d: 'model3d',
  music: 'music',
};

/** A left reason as text, nested fragments translated first. */
export function leftReasonText(
  t: (key: string, vars?: TranslateVars) => string,
  r: LeftReason,
  systemName?: (id: string) => string,
): string {
  return keyedText(t, leftReasonKey(r, systemName));
}

/**
 * A keyed text with its nested fragments (a var whose value is itself an
 * `organize.*` or `gameFolder.*` key) translated first, with the same
 * data (`{emulator}` inside a «why» fragment).
 */
export function keyedText(t: Translate, { key, vars }: KeyedText): string {
  const isFragment = (v: unknown): v is string =>
    typeof v === 'string' &&
    (v.startsWith('organize.') || v.startsWith('gameFolder.'));
  const data: TranslateVars = {};
  for (const [name, v] of Object.entries(vars))
    if (!isFragment(v)) data[name] = v;
  const resolved: TranslateVars = {};
  for (const [name, v] of Object.entries(vars))
    resolved[name] = isFragment(v)
      ? Object.keys(data).length > 0
        ? t(v, data)
        : t(v)
      : v;
  return t(key, resolved);
}

/** Below this an extension is shared by several systems (spec §6.4). */
const UNIQUE_EXTENSION = 0.85;
const CRC_DETAIL = /^(?:CRC\s+)?([0-9A-Fa-f]{8})(?:\s+(.*))?$/;

/** The "why" line of one clue; `detail` is data from the core, never prose. */
export function whyKey(
  e: Evidence,
  systemName: (id: string) => string,
  disc?: DiscId | null,
): KeyedText {
  const system = systemName(e.system);
  // A disc's header clue names the serials read off the disc too.
  if (e.kind === 'header' && disc && disc.serials.length > 0)
    return {
      key: 'organize.why.disc',
      vars: { system, detail: e.detail, serial: disc.serials.join(', ') },
    };
  switch (e.kind) {
    case 'hash': {
      // Rust: "<crc> <catalogue game>".
      const m = CRC_DETAIL.exec(e.detail.trim());
      return {
        key: 'organize.why.hash',
        vars: m
          ? { crc: m[1]!.toUpperCase(), system, name: m[2] ?? '' }
          : { crc: '', system, name: e.detail },
      };
    }
    case 'header':
      return { key: 'organize.why.header', vars: { system, detail: e.detail } };
    case 'extension': {
      // Rust: `ext!` contradicted (D24), `ext~` a weak extension (D3, D4).
      const contradicted = e.detail.endsWith('!');
      const weak = e.detail.endsWith('~');
      const ext = e.detail.replace(/[!~]$/, '').replace(/^\./, '');
      const key = contradicted
        ? 'organize.why.extensionContradicted'
        : weak
          ? 'organize.why.extensionWeak'
          : e.weight >= UNIQUE_EXTENSION
            ? 'organize.why.extension'
            : 'organize.why.extensionShared';
      return { key, vars: { ext, system } };
    }
    case 'name':
      return { key: 'organize.why.name', vars: { name: e.detail, system } };
    case 'online':
      return { key: 'organize.why.online', vars: { name: e.detail, system } };
    case 'user':
      return { key: 'organize.why.user', vars: { system } };
  }
}

/** The file a title id was read from: a fixed set, never a file's text. */
const ID_FILES: Partial<Record<IdSource, string>> = {
  'param-sfo': 'PARAM.SFO',
  'meta-xml': 'meta.xml',
  'app-xml': 'app.xml',
  'default-xbe': 'default.xbe',
  'default-xex': 'default.xex',
  'cnmt-xml': 'cnmt.xml',
  'param-json': 'param.json',
  'microsoft-game-config': 'MicrosoftGame.config',
  'appx-manifest': 'AppxManifest.xml',
};

/**
 * The «why» line of a console title id (spec §10): the file it was read
 * from, the ticket's name or the file's name. `null` for an id read from
 * the header, which the header line already tells.
 */
export function titleIdKey(r: TitleIdRef): KeyedText | null {
  const file = ID_FILES[r.source];
  if (file)
    return { key: 'organize.why.titleIdFile', vars: { id: r.id, file } };
  if (r.source === 'ticket-name')
    return { key: 'organize.why.titleIdTicket', vars: { id: r.id } };
  if (r.source === 'file-name')
    return { key: 'organize.why.titleIdName', vars: { id: r.id } };
  if (r.source === 'nca-catalog')
    return { key: 'organize.why.ncaCatalog', vars: {} };
  return null;
}

/**
 * The «why» line of a title the optional Switch catalogue named (spec D7,
 * §10), with that name: `blawar/titledb` or its online fallback. `null`
 * for any other title, whose header or file-name line already tells.
 */
export function titleSourceKey(
  item: Pick<OrganizeItem, 'title_source' | 'catalogue_name'>,
): KeyedText | null {
  // The line carries the name: with «Conservar los nombres» nothing else
  // in the row shows it.
  const name = item.catalogue_name;
  if (!name) return null;
  if (item.title_source === 'titledb')
    return { key: 'organize.why.titledb', vars: { name } };
  if (item.title_source === 'nlib')
    return { key: 'organize.why.nlib', vars: { name } };
  return null;
}

/** The title nothing could read without decrypting it («Cifrado», D11). */
export function encryptedName(item: Pick<OrganizeItem, 'notes'>): boolean {
  return item.notes.some((n) => n.kind === 'encrypted-name');
}

/**
 * The `.m3u` a loose multi-disc set gets (spec D24), by its file name;
 * `null` when it gets none.
 */
export function playlistKey(
  item: Pick<OrganizeItem, 'playlist'>,
): KeyedText | null {
  const path = item.playlist?.path;
  return path
    ? { key: 'organize.extract.m3u', vars: { name: baseName(path) } }
    : null;
}

/**
 * The «why» line of a row's content id (PKG header, `param.sfo`,
 * `param.json`; spec §10), the code as the core read it. `null` without
 * one; the header line beside it already says where it was read.
 */
export function contentIdKey(
  item: Pick<OrganizeItem, 'content_id'>,
): KeyedText | null {
  const id = item.content_id;
  return id ? { key: 'organize.why.contentId', vars: { id } } : null;
}

/** How many rows are an update or DLC of a game; `null` when none. */
export function updatesSummaryKey(
  plan: Pick<OrganizePlan, 'updates'>,
): KeyedText | null {
  const count = plan.updates ?? 0;
  if (count <= 0) return null;
  return count === 1
    ? { key: 'organize.summaryUpdatesOne', vars: {} }
    : { key: 'organize.summaryUpdates', vars: { count } };
}

/**
 * The folder an item lands in, relative to the target (`ROMS/GBA`). The
 * backend sends native paths, so Windows targets use backslashes.
 */
export function targetDir(item: OrganizeItem): string {
  const target = item.target ?? '';
  const slash = Math.max(target.lastIndexOf('/'), target.lastIndexOf('\\'));
  return slash < 0 ? (item.folder ?? '') : target.slice(0, slash);
}

/**
 * The system folder a group of moving items sits in (`ROMS/3DS`): an
 * item in a game folder lands one level down, so its folder's parent.
 */
export function systemDir(item: OrganizeItem): string {
  const folder = item.game?.folder;
  if (!folder) return targetDir(item);
  const slash = Math.max(folder.lastIndexOf('/'), folder.lastIndexOf('\\'));
  return slash < 0 ? (item.folder ?? '') : folder.slice(0, slash);
}

/** Rename and note lines of one row; data, never markup. */
export function itemNotes(
  t: Translate,
  item: OrganizeItem,
  layoutName: string,
  systemName: (id: string) => string,
): string[] {
  const lines: string[] = [];
  if (item.rename) lines.push(renameText(t, item.rename));
  const system = item.system_id ? systemName(item.system_id) : '';
  for (const n of ownerFirst(item.notes)) {
    const line = noteText(t, n, system, layoutName, item, systemName);
    if (line !== null) lines.push(line);
  }
  return ownerLineFirst(lines, item.rename ? 1 : 0, item.notes);
}

/** Update and DLC notes first: the row sits under its base, so the first
 * line under it says whose it is (spec §9.1); the rest keep their order. */
function ownerFirst(notes: ItemNote[]): ItemNote[] {
  return [...notes.filter(isOwner), ...notes.filter((n) => !isOwner(n))];
}

/** A note that says whose a row is (an update, DLC, mod, patch, cheats). */
export function isOwner(n: ItemNote): boolean {
  return (
    n.kind === 'update' ||
    n.kind === 'dlc' ||
    n.kind === 'mod-of' ||
    n.kind === 'patch-of' ||
    n.kind === 'cheat-of'
  );
}

/** Moves the owner line (just after the rename line, when there is one)
 * to the top. */
function ownerLineFirst(
  lines: string[],
  at: number,
  notes: ItemNote[],
): string[] {
  if (at === 0 || !notes.some(isOwner)) return lines;
  return [lines[at]!, ...lines.slice(0, at), ...lines.slice(at + 1)];
}

/** Archive facts the extract row folds into its detail (spec §11.1). */
const DETAIL_NOTES: ReadonlySet<ItemNote['kind']> = new Set([
  'container-mismatch',
  'twin-sheets',
  'no-stored-checksum',
]);

/**
 * An item's note lines split for its row: an extract row folds the archive's
 * own facts (`ContainerMismatch`, `TwinSheets`, `NoStoredChecksum`) into its
 * detail, while renames and anything that asks the user to look or changes
 * the result stay in sight. Every line is inline for an as-is item.
 */
export function rowNotes(
  t: Translate,
  item: OrganizeItem,
  layoutName: string,
  systemName: (id: string) => string,
): { inline: string[]; detail: string[] } {
  if (item.transfer.kind !== 'extract')
    return { inline: itemNotes(t, item, layoutName, systemName), detail: [] };
  const inline: string[] = [];
  const detail: string[] = [];
  if (item.rename) inline.push(renameText(t, item.rename));
  const system = item.system_id ? systemName(item.system_id) : '';
  for (const n of ownerFirst(item.notes)) {
    const line = noteText(t, n, system, layoutName, item, systemName);
    if (line !== null) (DETAIL_NOTES.has(n.kind) ? detail : inline).push(line);
  }
  return {
    inline: ownerLineFirst(inline, item.rename ? 1 : 0, item.notes),
    detail,
  };
}

function renameText(t: Translate, r: RenameReason): string {
  switch (r.kind) {
    case 'collision':
      return t('organize.renamed', { name: r.name });
    case 'safe-name':
    case 'catalogue':
      return t('organize.renamedFrom', { name: r.from });
    case 'game-folder':
      return t('organize.renamedForFolder', { name: r.from });
    case 'path-length':
      return t('organize.renamedShort');
  }
}

function noteText(
  t: Translate,
  n: ItemNote,
  system: string,
  layout: string,
  item: OrganizeItem,
  systemName: (id: string) => string,
): string | null {
  switch (n.kind) {
    case 'multi-rom-zip':
      return t('organize.multiRomZip', { count: n.count });
    case 'no-folder-on-device':
      return t('organize.noFolderOnDevice', {
        layout,
        system,
        folder: n.folder,
      });
    case 'folder-not-shown':
      return t('organize.folderNotShown', {
        layout: n.layout,
        folder: n.folder,
        own: n.shown_as,
      });
    case 'format-not-shown':
      return t('organize.formatNotShown', { layout: n.layout, ext: n.ext });
    case 'extension-contradicted':
      // The extension's owner: under D24 a header proved another system
      // (`.st` with the Sufami magic contradicts Atari ST).
      return t('organize.why.extensionContradicted', {
        ext: n.ext.replace(/^\./, ''),
        system: n.system ? systemName(n.system) : system,
      });
    case 'catalogue-missing':
      return t('organize.noCatalogue', {
        system,
        level: t(`organize.level.${item.method ?? 'extension'}`),
      });
    case 'encrypted':
      // The «Cifrado» label already says it (D11): never twice.
      return encryptedName(item) ? null : t('organize.encrypted');
    default: {
      const keyed = noteKey(n);
      return keyed ? t(keyed.key, keyed.vars) : null;
    }
  }
}

/**
 * The i18n key of an archive or disc note (data only). The older notes need
 * the system, layout or level of their row and are worded by `itemNotes`.
 */
export function noteKey(n: ItemNote): KeyedText | null {
  const k = (name: string, vars: TranslateVars = {}): KeyedText => ({
    key: `organize.note.${name}`,
    vars,
  });
  switch (n.kind) {
    case 'container-mismatch':
      return k('containerMismatch', {
        actual: n.actual,
        ext: n.ext.replace(/^\./, ''),
      });
    case 'twin-sheets':
      return k('twinSheets');
    case 'no-stored-checksum':
      return k('noStoredChecksum');
    case 'archive-not-fully-read':
      return k('notFullyRead');
    case 'archive-kept-leftovers':
      return k('archiveKeptLeftovers', { count: n.count });
    case 'sheet-not-read-yet':
      return k('sheetNotReadYet');
    case 'multi-rom-extract':
      return k('multiRomExtract', { count: n.count });
    case 'update':
      return k('update', { title: n.of });
    case 'dlc':
      return k('dlc', { title: n.of });
    case 'encrypted-content':
      return k('encryptedContent', { emulator: n.emulator });
    case 'install-first':
      return k('installFirst', { emulator: n.emulator });
    case 'folder-suffix':
      return k('folderSuffix', { name: n.name, layout: n.layout });
    case 'extract-first':
      return k('extractFirst');
    case 'no-emulator':
      return k('noEmulator');
    case 'pro-enhanced':
      return k('proEnhanced');
    case 'dlc-folder':
      return k('dlcFolder', { layout: n.layout });
    case 'homebrew':
      return k('homebrew');
    case 'vita7z':
      return k('vita7z');
    case 'missing-disc':
      return k('missingDisc', { n: n.n });
    // Why an item is in review (spec §10).
    case 'archive-games':
      return { key: 'organize.review.archiveGames', vars: { count: n.count } };
    case 'ps4-or-vita':
      return { key: 'organize.review.ps4OrVita', vars: {} };
    case 'archive-case-collision':
      return { key: 'organize.review.caseCollision', vars: {} };
    case 'disc-set':
      return { key: 'organize.review.discSet', vars: {} };
    // A label on the name (`ItemName`), not a line.
    case 'encrypted-name':
      return null;
    case 'multi-rom-zip':
    case 'no-folder-on-device':
    case 'folder-not-shown':
    case 'format-not-shown':
    case 'extension-contradicted':
    case 'catalogue-missing':
    case 'encrypted':
      return null;
    case 'demo-of':
      return k('demoOf', { title: n.of });
    case 'base-missing':
      return k('baseMissing');
    // Addons and emulator layouts (mods spec D10, D15, §10).
    case 'mod-of':
      return k('modOf', { title: n.of });
    case 'patch-of':
      return k('patchOf', { title: n.of });
    case 'cheat-of':
      return k('cheatOf', { title: n.of });
    case 'header-mismatch':
      return n.needs === 'matches'
        ? null
        : {
            key:
              n.needs === 'needs-headerless'
                ? 'organize.addon.headerless'
                : 'organize.addon.headered',
            vars: {},
          };
    case 'point-emulator-here':
      return k('pointEmulatorHere', {
        emulator: n.emulator,
        folder: n.folder,
      });
    // 3DS region by product code (part C §5).
    case 'region-letter-unknown':
      return k('regionLetterUnknown', { letter: n.letter });
    // A child's own art that stays at its source (part C D10 d, D16).
    case 'child-art-stays':
      return n.count === 1
        ? k('childArtStaysOne')
        : k('childArtStays', { count: n.count });
    // A note a newer core sends: no line, never a crash.
    default:
      return null;
  }
}

/** What applying does with an item: the plan's mode, or extracting it. */
export function actionOf(
  item: OrganizeItem,
  mode: TransferMode,
): 'move' | 'copy' | 'extract' {
  return item.transfer.kind === 'extract' ? 'extract' : mode;
}

export interface ExtractTotals {
  count: number;
  bytes: number;
}

/**
 * Files an extract item writes out of its archive and their bytes; a
 * generated `.m3u` is not one of them (the CLI counts alike). `null` when
 * the item moves as it is.
 */
export function extractDetail(item: OrganizeItem): ExtractTotals | null {
  const t = item.transfer;
  return t.kind === 'extract'
    ? { count: t.entries.length, bytes: t.bytes }
    : null;
}

/**
 * Games the plan extracts (decided items only, like the apply button) and
 * their bytes; `null` when nothing is extracted.
 */
export function extractSummary(plan: OrganizePlan): ExtractTotals | null {
  let count = 0;
  let bytes = 0;
  for (const item of plan.items) {
    if (item.action !== 'auto' || item.transfer.kind !== 'extract') continue;
    count += 1;
    bytes += item.transfer.bytes;
  }
  return count > 0 ? { count, bytes } : null;
}

function baseName(path: string): string {
  return path.slice(
    Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1,
  );
}

/**
 * Where an extract item's files go, as lines for the row detail: a disc's
 * layout (flat or one folder per game, absent = flat) and its generated
 * playlist, or a cartridge's folder. Empty when the item moves as it is.
 */
export function layoutNote(
  item: OrganizeItem,
  profile: Pick<ProfileFile, 'disc_layout'> | null | undefined,
): KeyedText[] {
  const t = item.transfer;
  if (t.kind !== 'extract') return [];
  const folder = targetDir(item);
  if (item.kind !== 'set' && item.disc === null && t.m3u === null) {
    const isDisc = t.entries.some((e) => /\.(cue|gdi)$/i.test(e.name));
    if (!isDisc) return [{ key: 'organize.extract.into', vars: { folder } }];
  }
  const lines: KeyedText[] = [
    profile?.disc_layout?.kind === 'game-folder'
      ? { key: 'organize.extract.layoutFolder', vars: { folder } }
      : { key: 'organize.extract.layoutFlat', vars: { folder } },
  ];
  if (t.m3u)
    lines.push({
      key: 'organize.extract.m3u',
      vars: { name: baseName(t.m3u) },
    });
  return lines;
}
