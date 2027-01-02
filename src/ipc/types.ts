/** Wire types: mirror of src-tauri/src/library/{view,identify}.rs. */

import type {
  DupGroupView,
  InLibraryReason,
  OrganizeDedupeMode,
  OrganizeSetAsideAction,
} from './dedupeTypes';
import type { BackendError, ErrorCode } from './errors';
import type { BroughtBack } from './deviceBringTypes';
import type { DeviceHistory } from './deviceCopyTypes';
import type { MovedHistory } from './storageTypes';

export * from './dedupeTypes';
export * from './deviceCopyTypes';
export * from './deviceBringTypes';
export * from './deviceOutTypes';
export * from './deviceTypes';
export * from './storageTypes';

/** Art slots; the serde names of `profiles::Media` (a wire contract). */
export type Media =
  | 'cover'
  | 'cover-wide'
  | 'cover-square'
  | 'background'
  | 'logo'
  | 'icon'
  | 'screenshot'
  | 'title'
  | 'marquee'
  | 'box-back'
  | 'box-spine'
  | 'box-3d'
  | 'physical'
  | 'bezel';
/** Every slot in display order (art slots spec D1): the panel, Ajustes,
 * the profile editor and the art cache use it. */
export const MEDIA: readonly Media[] = [
  'cover',
  'cover-wide',
  'cover-square',
  'background',
  'logo',
  'icon',
  'screenshot',
  'title',
  'marquee',
  'box-back',
  'box-spine',
  'box-3d',
  'physical',
  'bezel',
];
/** The six of the box, the media and the arcade cabinet (sources tanda 2
 * §4.6): grouped apart wherever every type is listed. */
export const BOX_MEDIA: readonly Media[] = [
  'box-back',
  'box-spine',
  'box-3d',
  'physical',
  'marquee',
  'bezel',
];
/** The three slots the views know (Galería, Estanterías, filters, Huecos
 * de arte): those views look exactly as before the art slots (D27). */
export type LegacyMedia = 'cover' | 'screenshot' | 'title';
export const LEGACY_MEDIA: readonly LegacyMedia[] = [
  'cover',
  'screenshot',
  'title',
];

/** `kept`: Coverly holds a chosen image for a slot the layout has no
 * folder for (D20). */
export type ArtMark = 'present' | 'missing' | 'unsupported' | 'kept';

/** The legacy three always; a new slot only when the layout has it or
 * Coverly keeps a choice for it (read them with `artMark`). */
export interface ArtMarks {
  cover: ArtMark;
  screenshot: ArtMark;
  title: ArtMark;
  'cover-wide'?: ArtMark;
  'cover-square'?: ArtMark;
  background?: ArtMark;
  logo?: ArtMark;
  icon?: ArtMark;
  marquee?: ArtMark;
  'box-back'?: ArtMark;
  'box-spine'?: ArtMark;
  'box-3d'?: ArtMark;
  physical?: ArtMark;
  bezel?: ArtMark;
}

export type Region =
  | 'world'
  | 'usa'
  | 'europe'
  | 'japan'
  | 'asia'
  | 'australia'
  | 'brazil'
  | 'canada'
  | 'china'
  | 'france'
  | 'germany'
  | 'hong-kong'
  | 'italy'
  | 'korea'
  | 'netherlands'
  | 'russia'
  | 'spain'
  | 'sweden'
  | 'taiwan'
  | 'united-kingdom';

export const REGIONS: readonly Region[] = [
  'world',
  'usa',
  'europe',
  'japan',
  'asia',
  'australia',
  'brazil',
  'canada',
  'china',
  'france',
  'germany',
  'hong-kong',
  'italy',
  'korea',
  'netherlands',
  'russia',
  'spain',
  'sweden',
  'taiwan',
  'united-kingdom',
];

/** Where a child's art came from (`.art.json` beside its slots). */
export type ChildOrigin = 'package' | 'screenscraper' | 'steamgriddb' | 'user';

/** Which art slots of an update or DLC have a file, with each present
 * slot's origin. */
export interface ChildArtMarks {
  icon: boolean;
  banner: boolean;
  icon_origin?: ChildOrigin;
  banner_origin?: ChildOrigin;
}

/** An update or DLC inside a game's folder (addon views D2). Addressed by
 * the entry id and `index`; `rel_path` is for display only. */
export interface ChildView {
  index: number;
  rel_path: string;
  name: string;
  role: 'update' | 'dlc';
  /** The version its name carries. */
  version?: string;
  size: number;
  mtime: number;
  art: ChildArtMarks;
}

/** An art slot of an update or DLC (Rust `ChildMedia`). */
export type ChildMedia = 'icon' | 'banner';

/** How sure the verified 3DS letter table is (Rust `Certainty`). */
export type RegionCertainty = 'certain' | 'likely' | 'unknown';

/** The 3DS region verdict of a product code (part C §5). */
export interface RegionVerdictView {
  /** The last letter of the game code (`E`, `P`, `T`…). */
  letter: string;
  /** The product code as read, upper-cased. */
  code: string;
  region?: Region;
  country?: Region;
  certainty: RegionCertainty;
}

/** Which offline title list knew the newest version (Rust `LatestSource`). */
export type LatestSource = 'title-db' | 'game-tdb';

/** The newest version an offline title list knows (D6); never invented. */
export interface LatestView {
  version: string;
  source: LatestSource;
}

/** What the headers say about one update or DLC (`ChildView.index`). */
export interface ChildDetailView {
  index: number;
  title_id?: string;
  /** Never `unknown`: left out instead. */
  kind?: TitleKind;
}

/** The game panel's lazy facts (D3): offline, read when it opens. */
export interface GameDetailsView {
  /** The request id sent, echoed: drop an answer that is not the latest. */
  request: number;
  title_id?: string;
  product_code?: string;
  /** 3DS only. */
  region?: RegionVerdictView;
  /** Only when a title list answered. */
  latest?: LatestView;
  /** With `latest`: whether the library holds that version (Rust
   * `version_order`); left out when nothing can be claimed. */
  latest_installed?: boolean;
  children: ChildDetailView[];
}

/** A sheet field (tanda B §6.1, Rust `FieldId`). */
export type FieldId =
  | 'title'
  | 'sort-title'
  | 'description'
  | 'developer'
  | 'publisher'
  | 'release-date'
  | 'genres'
  | 'players'
  | 'rating'
  | 'age-rating'
  | 'series'
  | 'region'
  | 'language';

/** Where a sheet value came from (tanda B §6.2, Rust `SourceId`). */
export type SheetSource =
  | 'gametdb'
  | 'libretro'
  | 'nointro'
  | 'titledb'
  | 'screenscraper'
  | 'wikidata'
  | 'x360db'
  | 'igdb'
  | 'scan'
  | 'user';

/** An external id kind (tanda B §6.4, Rust `GameIdKind`). */
export type GameIdKind =
  | 'screenscraper'
  | 'steamgriddb'
  | 'igdb'
  | 'wikidata'
  | 'steam'
  | 'retroachievements'
  | 'store';

/** What a sheet source said last (Rust `SourceNote`). */
export type SourceNote = 'ok' | 'not-found' | 'off' | 'offline' | 'error';

/** A sheet value (Rust `FieldValue`): dates are `YYYY[-MM[-DD]]`. */
export type FieldValueView =
  | { kind: 'text'; text: string }
  | { kind: 'list'; items: string[] }
  | { kind: 'date'; date: string }
  | { kind: 'players'; min: number; max: number }
  | { kind: 'score'; score: number }
  | { kind: 'series'; name: string; number?: string };

/** One field + qualifier as the sheet shows it. */
export interface SheetFieldView {
  field: FieldId;
  /** A language (description), region (release date) or organisation
   * (age rating); `''` otherwise. */
  qualifier: string;
  /** `null`: nothing known, or emptied by the person (`edited`). */
  value: FieldValueView | null;
  origin: SheetSource | null;
  edited: boolean;
  fetched_at?: number;
  /** Every other source's value, best first. */
  alternatives: { source: SheetSource; value: FieldValueView }[];
  /** An IGDB value shown live, never stored. */
  live?: true;
}

/** One external id kind: the person's id first, else a source's. */
export interface ExtIdView {
  kind: GameIdKind;
  value: string | null;
  origin: SheetSource | null;
  edited: boolean;
  /** The provider has a public game page (`openExtId`). */
  link: boolean;
}

/** A slot's image chosen for the game and kept by the library. */
export interface KeptArtView {
  slot: Media;
  source: string;
  /** SteamGridDB asset id: marks the very candidate in the gallery. */
  asset_id?: number;
  author?: string;
  /** `[width, height]`. */
  size?: [number, number];
  chosen_at?: number;
  language?: string;
  /** Size of the kept file. */
  bytes?: number;
  animated: boolean;
  /** The bytes are in the library (shown with the drive away). */
  stored: boolean;
}

/** Where the image of one slot came from (sources tanda 2 §7). */
export interface ArtOriginView {
  slot: Media;
  source: string;
  author?: string;
  /** Two-letter language of the image. */
  language?: string;
  format: 'png' | 'jpg';
  /** `[width, height]`. */
  size: [number, number];
  bytes: number;
  written_at: number;
  /** The file is another one now: the rest is what Coverly last wrote. */
  changed: boolean;
  /** `openArtOrigin` can open the image. */
  link: boolean;
}

/** Why a sheet cannot be edited. */
export type SheetReadonlyReason =
  'offline' | 'not-in-library' | 'unknown-system';

/** A game's sheet (tanda B §7.2). */
export interface GameSheetView {
  /** The request id sent, echoed: drop an answer that is not the latest. */
  request: number;
  game_id: string | null;
  editable: boolean;
  readonly_reason?: SheetReadonlyReason;
  /** Every field, resolved (absent values have `value: null`). */
  fields: SheetFieldView[];
  /** Every id kind. */
  ext_ids: ExtIdView[];
  serial?: string;
  title_id?: string;
  gathered_at?: number;
  refreshed_at?: number;
  notes: Partial<Record<SheetSource, SourceNote>>;
  kept_art: KeptArtView[];
  /** Where the images in the game's folder came from, when Coverly wrote them. */
  art_origins: ArtOriginView[];
}

/** Why «Leer el arte incluido» wrote nothing for a child (Rust `SkipWhy`). */
export type ChildSkipWhy =
  | 'key-material'
  | 'no-art-in-clear'
  | 'exists'
  | 'path-too-long'
  | 'read-only'
  | 'refused';

/** What `read_child_art` did (D11 b). */
export interface ChildArtReadView {
  /** The job to undo; absent when nothing was written. */
  job?: string;
  written: number;
  skipped: { index: number; why: ChildSkipWhy }[];
  /** The game's children again, with their new art marks. */
  children: ChildView[];
}

export interface EntryView {
  id: number;
  system: number;
  rel_path: string;
  dir: string;
  name: string;
  ext: string;
  size: number;
  mtime: number;
  regions: Region[];
  art: ArtMarks;
  /** Index in `LibraryView.locations`. Rust always sends it; webview
   * fixtures of a folder may leave it out (read as 0). */
  location?: number;
  /** The library game behind the entry (D12), library mode only. */
  game_id?: string;
  /** When the library first saw the game (Unix seconds), library mode
   * only. */
  added?: number;
  // Game content (addon views D2): every field is left out when empty, so
  // a plain retro entry has none of them. Rust decides every ordering.
  /** Updates and DLC in the game's folder, newest version first (Rust
   * `version_order`), then by name. */
  children?: ChildView[];
  /** An update or DLC with no base at its folder's root. */
  orphan?: 'update' | 'dlc';
  /** The entry id of the game an orphan belongs to (by title key). */
  orphan_of?: number;
  /** Shared by the revisions of one retro game (only when there are two
   * or more). */
  version_group?: string;
  /** The revision as written (`Rev 1`). */
  revision?: string;
  /** Set on a demo, with its full game when the library has it. */
  demo?: { of?: number; of_name?: string };
  /** The entry's own version, only when its name carries one. */
  version?: string;
  /** The newest version in the library for this game (D5, Rust). */
  installed?: string;
  /** A linked orphan update newer than `installed` (D6, in-library). */
  newer_elsewhere?: { entry: number; version: string };
  /** File counts of the game folder's Mods/Cheats/Extras/Saves (D9). */
  addons?: {
    mods: number;
    cheats: number;
    extras: number;
    saves: number;
    capped?: true;
  };
  /** A folder game whose own folder holds its Updates/, DLC/ or fixed
   * folders: the entry is its game folder already (Rust `folder_root`). */
  folder_root?: true;
}

export interface SystemView {
  index: number;
  folder: string;
  dir: string;
  system_id: string | null;
  name: string;
  roms: number;
  /** The system's folder per location, only when it differs between
   * locations; `dir` is the first location's. */
  location_dirs?: LocationDir[];
}

export interface ProfileView {
  id: string;
  name: string;
  media: Media[];
  detected: boolean;
  evidence: string[];
  fitted: boolean;
  /** Fills also merge the art paths into `gamelist.xml` (D31). */
  gamelist: boolean;
}

export interface WarningView {
  path: string;
  message: string;
}

export interface LibraryView {
  generation: number;
  root: string;
  name: string;
  profile: ProfileView;
  systems: SystemView[];
  entries: EntryView[];
  warnings: WarningView[];
  scan_ms: number;
  /** ROM-like files directly in the root or the ROMs folder, outside any
   * system folder (what "Organise loose files" sorts). */
  loose_files: number;
  /** The revision chosen per version group in this library (D7): version
   * group → `rel_path`. Left out when none was chosen. */
  revision_defaults?: Record<string, string>;
  /** The library this view shows (library A.2); absent for a folder
   * opened with «Abrir carpeta». */
  library?: LibraryRootRef;
  /** Every location of the view, main first (one in folder mode). */
  locations: LocationView[];
}

/** Which library a `LibraryView` shows. */
export interface LibraryRootRef {
  /** The library id. */
  id: string;
  /** The library's name. */
  name: string;
}

/** One location of the open library (library A.2 §10.1). */
export interface LocationView {
  /** Index in `LibraryView.locations`; entries carry it. */
  index: number;
  /** The location id; `null` in folder mode. */
  id: string | null;
  /** The drive's (or folder's) name a person knows it by. */
  label: string;
  /** Where it is now, or where it was last seen. */
  path: string;
  /** The main location: new games go there. */
  main: boolean;
  state: RootState;
  /** Unix seconds of the last scan (snapshot locations). */
  read_at: number | null;
  games: number;
  loose_files: number;
  /** Online and not read-only: imports may target it. */
  writable: boolean;
  /** Covers it keeps in a device's layout, which the library does not
   * read: those games show without one. Absent when there are none. */
  other_covers?: OtherCovers;
  /** Pictures of its games where its own frontend does not look; absent
   * when there are none to move. */
  misplaced?: MisplacedCovers;
  /** A muOS card without a catalogue: with two cards, muOS would read the
   * one a fill makes here instead of the other's. */
  new_catalogue?: boolean;
}

/** Mirror of src-tauri/src/library/misplaced.rs. */
export interface MisplacedCovers {
  /** Name of the frontend's layout. */
  profile: string;
  games: number;
  /** The ones that would move, and the ones that would stay. */
  pictures: number;
  left: number;
  bytes: number;
  /** The folders of the first one, below the location. */
  from: string;
  to: string;
  /** How many other folders have some too. */
  more_folders: number;
  /** Larger covers are reduced on the way (muOS shows them at their size). */
  fitted: boolean;
}

/** The art of the open library, read again from disk. */
export interface ArtPlaces {
  entries: EntryArtUpdate[];
  locations: LocationView[];
}

export interface MovedCovers {
  /** Its undo; `null` when nothing moved. */
  job: string | null;
  moved: number;
  left: number;
  cancelled: boolean;
  /** What ended it early; what had moved stays moved. */
  stopped: WireError | null;
  places: ArtPlaces;
}

/** Payload of `covers-progress`. */
export interface CoversProgress {
  done: number;
  total: number;
}

export interface OtherCovers {
  /** The layout that finds them (a profile id) and its name. */
  layout: string;
  name: string;
  /** Games with a cover there and none in the library's place. */
  games: number;
}

/** Payload of `library-locations` (library A.2 §6.2): the open view's
 * locations as they are now, and which ones changed. */
export interface LocationsEvent {
  generation: number | null;
  locations: LocationView[];
  changed: { id: string; from: RootState; to: RootState }[];
}

/** A folder read by the onboarding before the library exists. */
export interface ProbeView {
  path: string;
  games: number;
  /** Games per system, largest first. */
  systems: { id: string; games: number }[];
  /** The device layout it looks like, when not the library layout. */
  device_profile?: string;
}

/** The library created with its system folders, and the undoable job. */
export interface StructureHome {
  home: LibraryHome;
  job: string;
}

/** What «Deshacer las carpetas creadas» did: empty folders removed,
 * folders with files kept (library A.2 D51). */
export interface StructureUndo {
  removed: number;
  kept: number;
}

/** What «Actualizar ruta» checks before pointing a location at a new
 * folder (library A.2 D48); nothing is written. */
export interface PathCheck {
  /** Games of the last snapshot found at the new folder. */
  found: number;
  /** Games of the snapshot looked for. */
  sampled: number;
  /** Enough of them are there (or the snapshot was empty). */
  accepted: boolean;
  old_path: string;
  new_path: string;
  /** The new folder is on the drive the location was on. */
  same_volume: boolean;
  /** The new folder's drive name, when it has one. */
  volume_label: string | null;
}

/** One location's folder of a merged system. */
export interface LocationDir {
  location: number;
  dir: string;
}

/** A snapshot location as the webview shows it (derived, not on the
 * wire): the volume to connect and when it was read. */
export interface OfflineInfo {
  /** The volume to connect. */
  volume: string;
  /** Unix seconds of the last scan (0: never scanned). */
  read_at: number;
}

/** Where a library root is now (library spec §5.4). */
export type RootState = 'online' | 'offline' | 'missing' | 'ambiguous';

export interface LibraryRef {
  id: string;
  name: string;
  /** The master layout's profile id. */
  layout: string;
}

/** One root of the library. */
export interface LibraryRoot {
  id: string;
  /** The volume's name, when known. */
  label?: string;
  /** Where it is now, else where it was last seen. */
  path: string;
  state: RootState;
  main: boolean;
  games: number;
  bytes: number;
  last_scan_at: number | null;
  /** The paths that hold it when two volumes share its identity. */
  candidates?: string[];
  /** Online and writable: imports can go there. */
  writable: boolean;
}

/** Games of one system across every root (the shelf). */
export interface ShelfSystem {
  id: string;
  games: number;
}

export type ImportMode = 'copy' | 'move';
export type ImportStatus =
  'planned' | 'applying' | 'paused' | 'done' | 'failed' | 'undone';

export interface ImportCounts {
  copied: number;
  moved: number;
  /** Games already in the library, not copied. */
  in_library: number;
  skipped: number;
  failed: number;
}

/** One import into the library. */
export interface ImportSummary {
  id: string;
  mode: ImportMode;
  status: ImportStatus;
  /** The organise job it ran as (undo with `organizeUndo`). */
  job: string | null;
  root_id: string | null;
  source: string;
  counts: ImportCounts | null;
  started_at: number;
  finished_at: number | null;
}

/** What Inicio shows of the library (`library_home`). */
export interface LibraryHome {
  library: LibraryRef | null;
  roots: LibraryRoot[];
  /** Largest first. */
  systems: ShelfSystem[];
  recent_imports: ImportSummary[];
  /** A recent folder to offer as the first root, only while there is no
   * library. */
  suggestion?: string;
}

export interface LibraryBackup {
  name: string;
  /** Unix seconds. */
  created_at: number;
  bytes: number;
}

/** Why a folder cannot be a root (`root-invalid`). */
export type RootInvalidWhy =
  'nested' | 'system-root' | 'home' | 'app-dir' | 'not-a-folder';

export interface ScanProgress {
  generation: number;
  done: number;
  total: number;
  folder: string;
  roms: number;
}

export interface RecentLibrary {
  path: string;
  name: string;
  profile_id: string;
  roms: number;
  opened_at: number;
  available: boolean;
}

export interface LibrarySettings {
  ignored_dirs: string[];
}

export type IdMethod =
  'hash' | 'arcade-dat' | 'serial' | 'name' | 'unknown' | 'manual';

export interface IdentityView {
  canonical: string | null;
  method: IdMethod;
  confidence: number;
  title: string;
  regions: Region[];
  offline: boolean;
}

export interface ArtImage {
  bytes: Uint8Array<ArrayBuffer>;
  mime: string;
}

/* Fill jobs — mirror of src-tauri/src/jobs/view.rs. */

export type StrategyKind = 'priority' | 'rom-region' | 'popularity';
export const STRATEGIES: readonly StrategyKind[] = [
  'rom-region',
  'priority',
  'popularity',
];
export type OverwritePolicy = 'never' | 'backup';
/** `rom` = the ROM's own regions. */
export type RegionPref = 'rom' | Region;

export interface FillRequest {
  /** Selection or current filter; null = the whole library. */
  entry_ids: number[] | null;
  media: Media[];
  strategy: StrategyKind;
  regions: RegionPref[];
  overwrite: OverwritePolicy;
  /** Sources to ask again whatever is kept of them: the ones that had a
   * problem in the fill this one repeats. */
  refresh_sources?: string[];
  /** Only what an earlier job left without an image. */
  pending?: PendingOf;
}

/** What job `job` left waiting for these sources; none named = every image
 * that job looked for. */
export interface PendingOf {
  job: number;
  sources: string[];
}

export type JobState =
  | 'gathering'
  | 'planned'
  | 'applying'
  | 'paused'
  | 'cancelled'
  | 'done'
  | 'failed';
export type Phase = 'gather' | 'apply';
export type PauseKind = 'rate-limit' | 'offline' | 'volume';

export interface JobProgress {
  phase: Phase;
  done: number;
  total: number;
  label: string;
  /** The source being asked whether it can answer, before the games. */
  asking?: string;
}

export interface PauseView {
  phase: Phase;
  kind: PauseKind;
  detail: string;
  /** The library location whose drive left (a `volume` pause of a fill
   * across locations, library A.2 D56). */
  location?: { id: string; label: string };
}

export interface PlanCounts {
  auto: number;
  review: number;
  none: number;
  /** Those of `none` that nobody, or not everybody, could be asked for. */
  not_searched: number;
}

export interface SystemCounts extends PlanCounts {
  folder: string;
}

export interface PlanSummary {
  totals: PlanCounts;
  per_system: SystemCounts[];
  warnings: string[];
  /** The sources that refused the gather and why (Rust leaves the field
   * out when none did): notices link them to their integration card. */
  troubles?: SourceTrouble[];
  /** Locations not connected when the job started: their chosen games
   * were left out (library A.2 D53). Empty for one location. */
  offline: OfflineLocation[];
  /** Who could be asked and who answered. */
  search: SearchSummary;
}

/** How the search of a fill went (Rust `SearchOutcome`): `nothing` = the
 * art was there already; `no-source` = no source outside the games is on;
 * `no-offer` = none that is on has these images; `none` = nobody answered;
 * `partial` = some did; `full` = all did. */
export type SearchOutcome =
  'nothing' | 'no-source' | 'no-offer' | 'none' | 'partial' | 'full';

/** Who can leave an image without an answer: a source, or the server of the
 * name catalogues (`libretro-database`), which gives names and no art. */
export type AskedId = SourceId | 'libretro-database';

/** One online source of a search, or the name catalogues when an image was
 * not searched for want of them. */
export interface SearchSource {
  source: AskedId;
  /** How much of what it offers it answered. */
  answered: 'nothing' | 'some' | 'all';
  trouble?: SourceTrouble['kind'];
  /** When it was asked (Unix seconds); absent when it was not. */
  asked_at?: number;
}

export interface SearchSummary {
  outcome: SearchOutcome;
  sources: SearchSource[];
  /** Sources with a list on this computer that were looked at. */
  catalogues?: SourceId[];
  /** Images some source offers, and none of those answered. */
  not_searched: number;
  /** Images no source that is on offers. */
  not_offered: number;
}

/** A location a fill left out because its drive was not connected. */
export interface OfflineLocation {
  id: string;
  label: string;
  entries: number;
}

/** How far a fill job got on one of its locations. */
export type JobPartState = 'pending' | 'done' | 'paused' | 'skipped';

/** One location of a fill job (library A.2 D53), in run order. */
export interface JobLocationView {
  /** `null` in folder mode. */
  id: string | null;
  label: string;
  state: JobPartState;
}

/** Images left behind by the same sources. */
export interface JobGap {
  sources: AskedId[];
  count: number;
}

/** What became of every image a fill was asked for: `filled` to `not_done`
 * add up to all of them (`with_key` and `covers` look at them again). */
export interface JobTotals {
  filled: number;
  /** Where those came from. */
  from: SourceId[];
  replaced: number;
  /** Nobody who offers them answered. */
  not_searched: JobGap[];
  /** Somebody answered without art, and these sources did not answer. */
  not_searched_in: JobGap[];
  review: number;
  failed: number;
  no_art: number;
  /** Those of `no_art` that a source without a key could still have. */
  with_key: JobGap[];
  not_offered: number;
  /** Skipped by the user. */
  skipped: number;
  existing: number;
  not_done: number;
  /** Games without a cover, when covers were looked for. */
  covers?: { games: number; filled: number };
}

/** Whether a source can answer now what a job left waiting for it. */
export interface SourceAnswer {
  source: AskedId;
  answers: boolean;
  /** Why not, when it is known: `exhausted`, its daily limit. */
  trouble?: SearchSource['trouble'];
  /** Unix seconds. */
  asked_at: number;
}

export interface JobView {
  id: number;
  generation: number;
  state: JobState;
  progress: JobProgress | null;
  paused: PauseView | null;
  plan: PlanSummary | null;
  decided: number;
  /** Review items decided as skip: decided, but not written. */
  skipped: number;
  /** Images accepted after the job ran, not written yet. */
  ready: number;
  /** One journal per location written, in run order (library A.2 D55):
   * every journal of one job shares a group. */
  journals: string[];
  /** The job's locations, in run order. */
  locations: JobLocationView[];
  /** Ids of the locations the job wrote to (their views go stale). */
  locations_written: string[];
  result: JobTotals | null;
  error: string | null;
}

export type MatchKind = 'fuzzy' | 'title-exact' | 'name-exact' | 'canonical';

export interface CandidateView {
  /** 0 = the chosen image; n = alternative n - 1. */
  index: number;
  source: string;
  name: string;
  regions: Region[];
  kind: MatchKind;
  score: number;
  confidence: number;
  /** Community votes (SteamGridDB), when the source has them. */
  votes: Votes | null;
  /** Where in the source it came from (ids, never a credential). */
  origin: string | null;
  /** Why it was chosen: only on index 0 of a plan item. */
  reason: PickReason | null;
  /** The source has a small preview (`entryCandidateArt(…, thumb)`). The
   * gallery fields below are left out when empty. */
  has_thumb?: boolean;
  /** SteamGridDB style (`official`, `blurred`…). */
  style?: string;
  /** `[width, height]` the source reports. */
  size?: [number, number];
  animated?: boolean;
  /** The uploader's display name (SteamGridDB). */
  author?: string;
  /** ISO 639-1 language of a logo. */
  language?: string;
  /** SteamGridDB asset id (the gallery's «Elegida», tanda B). */
  asset_id?: number;
}

/** Options of `entryCandidates` (art slots D22). */
export interface CandidateOpts {
  /** 1–3: one more SteamGridDB page; only the new candidates come back. */
  page?: number;
  /** One SteamGridDB style only. */
  style?: string;
}

/** The game the user says a ROM is («No es este juego»). */
export type SgdbGamePick = { id: number } | { steam: string };

/** A SteamGridDB game as the gallery lists it. */
export interface SgdbGameView {
  id: number;
  name: string;
  year: number | null;
  verified: boolean;
  /** The game the images come from now. */
  current: boolean;
}

export interface Votes {
  up: number;
  down: number;
}

/** Why the chosen image beat the next one (the UI localises it). */
export type PickReason =
  | { why: 'only' }
  | { why: 'better-match' }
  | { why: 'release' }
  | { why: 'votes'; score: number; next: number }
  | { why: 'consensus'; count: number; next: number }
  | { why: 'source-order'; source: string }
  | { why: 'embedded-first' }
  | { why: 'region'; rom: boolean }
  | { why: 'language' }
  | { why: 'tie' }
  | { why: 'user' };

export type ActionKind = 'auto' | 'review' | 'none';
export type NoneKind =
  | 'no-candidates'
  | 'below-threshold'
  | 'source-error'
  | 'only-with-key'
  | 'not-searched'
  | 'not-offered'
  | 'no-target'
  | 'skipped';
export type Decision =
  | { choice: 'accept' }
  | { choice: 'skip' }
  | { choice: 'pick'; candidate: number };
export type DecisionIn = Decision & { index: number };
export type ItemErrorKind =
  | 'no-art'
  | 'network'
  | 'decode'
  | 'write-denied'
  | 'disk-full'
  | 'name-invalid'
  | 'outside-root'
  | 'volume-gone'
  | 'io';
export type OutcomeKind =
  | 'filled'
  | 'replaced'
  | 'skipped-exists'
  | 'skipped-review'
  | 'skipped'
  | 'no-art'
  | 'not-searched'
  | 'not-offered'
  | 'not-attempted'
  | 'failed';

export interface ItemOutcome {
  status: OutcomeKind;
  error: ItemErrorKind | null;
  message: string | null;
}

export interface JobItemView {
  index: number;
  entry_id: number | null;
  folder: string;
  name: string;
  media: Media;
  action: ActionKind;
  confidence: number | null;
  note: 'unreleased-variant' | null;
  none_reason: NoneKind | null;
  candidates: CandidateView[];
  replaces_existing: boolean;
  decision: Decision | null;
  outcome: ItemOutcome | null;
}

export type ItemFilter = 'all' | 'auto' | 'review' | 'failed';

/** What one game of a search, or one image of a write, came to. */
export type Ending =
  | 'found'
  | 'found-partly'
  | 'nothing'
  | 'not-searched'
  | 'filled'
  | 'replaced'
  | 'no-art'
  | 'failed'
  | 'kept';

/** How many games or images came to each ending so far. */
export interface Tally {
  found: number;
  not_searched: number;
  filled: number;
  replaced: number;
  no_art: number;
  failed: number;
}

export interface JobProgressEvent {
  job: number;
  phase: Phase;
  done: number;
  total: number;
  label: string;
  /** See {@link JobProgress.asking}. */
  asking?: string;
  /** What everything that is over came to, exact in every event. */
  tally: Tally;
  /** What each game or image that ended since the last event came to: at
   * most the last 32. */
  landed?: Ending[];
  /** The sources in trouble so far. */
  troubles?: SourceTrouble[];
}

export interface EntryArtUpdate {
  id: number;
  art: ArtMarks;
  /** The game folder's fixed-folder counts read again after a write in
   * its Extras/ (extras D22); absent when they did not change. */
  addons?: EntryView['addons'];
}

export interface EntriesUpdated {
  generation: number;
  entries: EntryArtUpdate[];
}

export interface UndoView {
  job: string;
  removed: number;
  restored: number;
  kept: number;
  entries: EntryArtUpdate[];
}

export interface JobHistoryItem {
  job: string;
  root: string;
  created_at: string;
  entries: number;
  complete: boolean;
  undone: boolean;
  /** What the job did: fill art or organise a pile of loose ROMs. */
  kind: JobKind;
  /** False for a journal written by a newer Coverly. */
  undoable: boolean;
  /** The game folder an Extras job wrote in (its root is the library);
   * absent for other jobs. */
  game?: string;
  /** The job group: every journal of one fill across locations shares
   * it (library A.2 D55). */
  group?: string;
  /** The library location the journal wrote to. */
  location?: { id: string; label: string };
  /** Games moved between two locations of the library (storage S19). */
  moved?: MovedHistory;
  /** Set aside to free space («Liberar espacio», S28): how many. */
  reclaimed?: number;
  /** Games copied to a device (devices spec §11.4). */
  device?: DeviceHistory;
}

/** What a job did: fill art, organise a pile, set duplicates aside or
 * change a game's Extras/ (part D D10). */
export type JobKind =
  | 'fill'
  | 'organize'
  | 'dedupe'
  | 'extras'
  /** «Empiezo de cero»: the system folders made (library A.2 D51). */
  | 'structure'
  /** Pictures moved to the folder their frontend reads. */
  | 'covers'
  /** Games copied to a console's card. */
  | 'device'
  | 'bring';

export type ExportFormat = 'csv' | 'json';

/* Settings, profiles and credentials — mirror of coverly_core::settings,
 * coverly_core::profiles::custom, coverly_core::credentials and
 * src-tauri/src/{prefs,profiles}.rs. */

export type LanguageChoice = 'auto' | 'en' | 'es';
export type ThemeChoice = 'system' | 'light' | 'dark';
export type UpdateChannel = 'stable' | 'beta';
export type OverwriteSetting = 'never' | 'ask' | 'backup';
/** How backgrounds are shown and written (Ajustes › Arte › Fondos). */
export type BackgroundFit = 'contain' | 'crop-16x9';
export type OutputFormat = 'profile' | 'png' | 'jpg';
export type ProxyChoice = 'system' | 'env' | 'manual';
export type LogLevel = 'error' | 'warn' | 'info' | 'debug';
/** Organise transfer mode (`auto` = move on the same volume, copy otherwise). */
export type OrganizeModeSetting = 'auto' | 'move' | 'copy';
/** Whether Organise may run an external archive tool (unrar, 7-Zip, bsdtar). */
export type ExternalToolsSetting = 'auto' | 'off';
/** Organised files keep their name or take the catalogue name. */
export type OrganizeNameMode = 'keep' | 'catalogue';

export interface OrganizeSettings {
  default_layout: string;
  nest_in_roms_root: boolean;
  mode: OrganizeModeSetting;
  names: OrganizeNameMode;
  download_dats: boolean;
  auto_threshold: number;
  review_threshold: number;
  companion_exts: string[];
  /** Profile id → system id → folder name. */
  folder_names: Record<string, Record<string, string>>;
  /** Profile id → arcade system order. */
  arcade_order: Record<string, string[]>;
  /** Profile id → game folders on or off (absent = the profile's own
   * value; game folders spec D1). Not sent while empty. */
  game_folders?: Record<string, boolean>;
  recent_seconds: number;
  keep_organize_journals_days: number;
  external_tools: ExternalToolsSetting;
}
export type MatchMethod = 'hash-then-name' | 'hash-only' | 'name-only';
export type SourceId =
  | 'libretro'
  | 'steamgriddb'
  | 'screenscraper'
  | 'embedded'
  | 'gametdb'
  | 'titledb';

export interface RecentEntry {
  path: string;
  name: string;
  profile_id: string;
  roms: number;
  opened_at: number;
}

export interface MaxSize {
  width: number;
  height: number;
}

export interface SourceEntry {
  id: SourceId;
  enabled: boolean;
}

/** SteamGridDB style names per asset family (art slots spec D13). */
export const SGDB_STYLES = {
  grids: ['alternate', 'blurred', 'white_logo', 'material', 'no_logo'],
  heroes: ['alternate', 'blurred', 'material'],
  logos: ['official', 'white', 'black', 'custom'],
  icons: ['official', 'custom'],
} as const;
export type SgdbFamily = keyof typeof SGDB_STYLES;

/** What SteamGridDB is asked for (`sources.steamgriddb`, spec D25). */
export interface SgdbSettings {
  /** Preferred first; a preference, never a filter. */
  styles: {
    grids: string[];
    heroes: string[];
    logos: string[];
    icons: string[];
  };
  animated: boolean;
  nsfw: boolean;
  humor: boolean;
  epilepsy: boolean;
}

export interface Settings {
  version: number;
  general: {
    language: LanguageChoice;
    theme: ThemeChoice;
    check_updates_on_launch: boolean;
    update_channel: UpdateChannel;
  };
  library: {
    default_profile: string | null;
    ignored_dirs: string[];
    ignored_exts: string[];
    include_hidden: boolean;
    follow_symlinks: boolean;
    recent: RecentEntry[];
    /** Library root → version group → chosen `rel_path` (addon views D7).
     *  Absent while empty; set only through `set_default_revision`. */
    revision_defaults?: Record<string, Record<string, string>>;
  };
  art: {
    media: Media[];
    single_slot_media: Media;
    output_format: OutputFormat;
    max_size: Record<string, MaxSize>;
    keep_aspect: boolean;
    backgrounds: BackgroundFit;
    jpeg_quality: number;
    overwrite: OverwriteSetting;
  };
  matching: {
    strategy: StrategyKind;
    regions: RegionPref[];
    languages: string[];
    auto_threshold: number;
    review_threshold: number;
    fuzzy: boolean;
    arcade_translation: boolean;
    match_method: MatchMethod;
    max_hash_mb: number;
  };
  sources: {
    order: SourceEntry[];
    steamgriddb: SgdbSettings;
    /** Sheet sources (tanda B): IGDB off until turned on. */
    metadata: {
      igdb: boolean;
      screenscraper_text: boolean;
      gametdb: boolean;
      wikidata: boolean;
      x360db: boolean;
    };
    /** Tanda D: RetroAchievements off until turned on. */
    achievements: { retroachievements: boolean; show_badges: boolean };
  };
  network: {
    concurrency: number;
    timeout_secs: number;
    retries: number;
    proxy: ProxyChoice;
    proxy_url: string;
    cache_max_mb: number;
    index_refresh_hours: number;
  };
  safety: {
    backup_before_overwrite: boolean;
    backup_dir: string | null;
    dry_run_default: boolean;
    clean_apple_double: boolean;
    undo_depth: number;
  };
  advanced: { log_level: LogLevel; custom_dir: string | null };
  organize: OrganizeSettings;
  /** Optional, downloaded name catalogues (adjustments D2). */
  catalogs: CatalogSettings;
}

/** Mirror of `coverly_core::settings::SwitchCatalogSettings`: the optional
 * `blawar/titledb` name catalogue, off by default. `icons` and `fallback`
 * count only while `enabled` (the core turns them off with it). */
export interface SwitchCatalogSettings {
  enabled: boolean;
  icons: boolean;
  /** 7–90. */
  refresh_days: number;
  fallback: boolean;
  /** HTTPS base URL, no query or credentials. */
  fallback_url: string;
}

export interface CatalogSettings {
  switch: SwitchCatalogSettings;
}

export type SettingsGroup = Exclude<keyof Settings, 'version'>;

/** A merge patch: maps merge key by key, so removing a per-profile max
 * size or game folders override takes an explicit `null` for that key. */
export type SettingsPatch = {
  [G in SettingsGroup]?: G extends 'art'
    ? Partial<Omit<Settings['art'], 'max_size'>> & {
        max_size?: Record<string, MaxSize | null>;
      }
    : G extends 'catalogs'
      ? { switch?: Partial<SwitchCatalogSettings> | null }
      : G extends 'organize'
        ? Partial<Omit<Settings['organize'], 'game_folders'>> & {
            game_folders?: Record<string, boolean | null>;
          }
        : Partial<Settings[G]>;
};

export type FieldErrorCode =
  | 'range'
  | 'required'
  | 'invalid'
  | 'order'
  | 'unknown'
  | 'duplicate'
  | 'not-absolute';

export interface FieldError {
  field: string;
  code: FieldErrorCode;
  min: number | null;
  max: number | null;
}

export type SettingsNotice =
  'migrated' | 'reset-corrupt' | 'fixed' | 'future-version';

export interface SettingsView {
  settings: Settings;
  notice: SettingsNotice | null;
  backup: string | null;
  fixed: string[];
  /** The external archive tools found on this machine, in preference
   * order, whatever `organize.external_tools` says. */
  external_tools_found: FoundTool[];
}

/** One external archive tool found on this machine. */
export interface FoundTool {
  tool: ArchiveTool;
  /** From the tool's banner (`24.08`, `7.01`). */
  version: string;
  /** Absolute path of the executable. */
  path: string;
}

export interface SettingsUpdate {
  settings: Settings;
  errors: FieldError[];
  reopen: boolean;
}

export type LinkId =
  | 'repo'
  | 'license'
  | 'notices'
  | 'trademarks'
  | 'releases'
  | 'issues'
  /** The roadmap the «Próximamente» list of Integraciones links to. */
  | 'roadmap';

/** Which link of a credit entry `open_credit` opens (adjustments D27). */
export type CreditLink = 'site' | 'license';

/** Mirror of `coverly_core::catalog::CatalogStatus`: the optional Switch
 * name catalogue as the Sources group shows it (spec §7, §10). `updated`
 * is an ISO date; `fallback` = the United States list instead of the UI
 * language's. */
export type CatalogStatus =
  | { state: 'off' }
  | { state: 'pending' }
  | { state: 'downloading'; done: number; total: number | null }
  | { state: 'ready'; count: number; updated: string; fallback: boolean }
  | { state: 'failed-old'; updated: string }
  | { state: 'failed-none' }
  | { state: 'rejected' }
  | { state: 'remove-failed' };

export type CredentialKey =
  | 'steamgriddb-api-key'
  | 'screenscraper-user'
  | 'screenscraper-password'
  | 'igdb-client-id'
  | 'igdb-client-secret'
  | 'retroachievements-user'
  | 'retroachievements-api-key';
export const CREDENTIAL_KEYS: readonly CredentialKey[] = [
  'steamgriddb-api-key',
  'screenscraper-user',
  'screenscraper-password',
  'igdb-client-id',
  'igdb-client-secret',
  'retroachievements-user',
  'retroachievements-api-key',
];

/** What "Test key" found (never the key itself). */
export type KeyCheck =
  'ok' | 'invalid' | 'missing' | 'offline' | 'rate-limited' | 'unavailable';
export const KEY_CHECKS: readonly KeyCheck[] = [
  'ok',
  'invalid',
  'missing',
  'offline',
  'rate-limited',
  'unavailable',
];

/** One source as the Sources settings show it. */
export interface SourceInfo {
  id: SourceId;
  /** This build can use it (ScreenScraper needs developer credentials). */
  built: boolean;
  /** Credentials it needs before it can run. */
  needs: CredentialKey[];
  /** Built and every needed credential stored. */
  ready: boolean;
}

export interface CredentialStatus {
  available: boolean;
  set: Record<CredentialKey, boolean>;
}

/** A card's state (integrations spec D6), as
 * `coverly_core::integrations::State`. Precedence, strongest first: `off` >
 * `unavailable` > `not-configured` > `quota` > `error` > `connected` >
 * `saved`. */
export type IntegrationState =
  | 'off'
  | 'unavailable'
  | 'not-configured'
  | 'saved'
  | 'connected'
  | 'error'
  | 'quota';

/** Why the keychain could not be read (D16), without its message. */
export type KeychainKind = 'unavailable' | 'locked' | 'denied' | 'failed';

/** The kind of input a credential field (or a planned service's need) is. */
export type FieldInput =
  'user' | 'password' | 'api-key' | 'client-id' | 'secret';

/** Why a card is in `error` or `not-configured`. */
export type IntegrationReason =
  | { kind: 'check'; detail: KeyCheck }
  | { kind: 'keychain'; detail: KeychainKind }
  | { kind: 'missing'; detail: FieldInput };

/** ScreenScraper's quota as its account answer gives it. */
export interface SsQuota {
  requests_today: number;
  max_requests_per_day: number;
  max_threads: number;
  /** Questions without an answer today, and their own daily limit; absent
   * when the service does not tell. */
  errors_today?: number;
  max_errors_per_day?: number;
}

/** How a service stands (Rust `ServiceState`), the first that applies. */
export type ServiceState =
  | 'app-rejected'
  | 'not-in-build'
  | 'off'
  | 'keychain'
  | 'not-set-up'
  | 'limited-daily'
  | 'limited'
  | 'refused'
  | 'down'
  | 'offline'
  | 'partial'
  | 'ok'
  | 'unchecked';

/** A state with its times, in Unix seconds (Rust `ServiceStatus`). */
export interface ServiceStatus {
  state: ServiceState;
  /** The first and the last time it was seen like this. */
  since?: number;
  at?: number;
  /** From then on it is told in the past; it is never hidden for that. */
  fresh_until?: number;
  /** Systems without an answer (`partial`). */
  missing?: number;
  /** It said that it is too busy (`down`). */
  closed?: boolean;
  /** The last time it did answer, whatever came after. */
  answered_at?: number;
}

/** What `check_service` did: asked, or left the service to rest. */
export interface ServiceCheck {
  asked: boolean;
  /** Seconds until it may be asked again. */
  wait?: number;
}

/** One card of the «Integraciones» tab (Rust `IntegrationView`). Values
 * never come back: each field says only whether it is stored. Optional
 * keys are left out by Rust when absent. */
export interface IntegrationView {
  id: string;
  enabled: boolean;
  /** This build can use it (ScreenScraper needs developer credentials). */
  built: boolean;
  fields: { key: CredentialKey; set: boolean }[];
  state: IntegrationState;
  reason?: IntegrationReason;
  /** When the last test or job said what `state` shows (unix seconds). */
  checked_at?: number;
  quota?: SsQuota;
  /** When `quota` was read or, without numbers, when the quota was seen
   * used up (unix seconds). */
  quota_at?: number;
  /** How the service stands, from what Coverly saw of it. */
  status: ServiceStatus;
}

/** What «Probar conexión» found. */
export interface IntegrationTestResult {
  verdict: KeyCheck;
  quota?: SsQuota;
}

/** What a notice on another screen says about an integration (D28). */
export type IntegrationProblem = 'missing' | 'rejected' | 'quota' | 'off';
export interface IntegrationNotice {
  integration: string;
  problem: IntegrationProblem;
}

/** A source that refused a run or was down, and why (Rust `SourceTrouble`). */
export interface SourceTrouble {
  source: AskedId;
  kind:
    | 'missing-key'
    | 'auth'
    | 'exhausted'
    | 'not-responding'
    | 'not-in-build'
    | 'limited'
    | 'offline'
    | 'closed'
    | 'app-rejected';
}

export interface SlotFile {
  template: string;
  format: 'png' | 'jpg';
  max_width: number | null;
  max_height: number | null;
  /** Shape of the bezel to look for (`bezel` slot); absent = 16:9. */
  bezel_ratio?: '4:3' | '16:9';
}

export interface ProfileFile {
  id: string;
  name: string;
  roms_root: string;
  art_dirs: string[];
  gamelist: boolean;
  slots: Partial<Record<Media, SlotFile>>;
  /** How organise names system folders; absent = `first-alias`. */
  system_folder?: FolderNaming;
  /** Per-system folder names (system id → folder); absent = none. */
  folder_names?: Record<string, string>;
  /** Systems kept in another system's folder (system id → host id, e.g.
   * `ngpc → ngp` on Anbernic cards); absent = none. */
  host_folders?: Record<string, string>;
  /** Folder the frontend keeps the art of a system in, for
   * `{system_folder}` (system id → name, muOS); absent = the folder of the
   * games. */
  art_folders?: Record<string, string>;
  /** Where disc games are extracted; absent = flat without `.m3u`. */
  disc_layout?: DiscLayout;
  /** Containers whose cartridge ROMs move as they are; absent = zip, 7z. */
  accepts_containers?: ContainerKind[];
  /** Per-system replacements of `accepts_containers`; absent = `psp: []`
   * and `ps5: [zip, 7z, rar]`. */
  container_overrides?: Record<string, ContainerKind[]>;
  /** Suffix a folder game of a system must end in (system id → suffix,
   * `ps3 → .ps3` on ES-DE and Batocera); absent = none. */
  folder_game_suffix?: Record<string, string>;
  /** Media of a folder game are named after its whole folder name, suffix
   * included (ES-DE); absent = the suffix is dropped. */
  folder_stem_keeps_suffix?: boolean;
  /** Folder, relative to a system's folder, where the frontend reads DLC
   * (system id → template whose only token is `{title_id}`, `ps4 →
   * DLC/{title_id}` on Batocera); absent = DLC sits beside its game. */
  dlc_folder?: Record<string, string>;
  /** Organise puts a modern game's base, updates and DLC in one folder
   * (game folders spec D1); absent = off. */
  game_folders?: boolean;
  /** The emulator Organizar lays each system out for by default (system id
   * → emulator id, `ps4 → shadps4` on ES-DE; mods spec D16); absent =
   * none. */
  emulators?: Record<string, EmulatorId>;
  /** The frontend shows the art of updates and DLC (part C D16); absent =
   * off, so Organizar never copies child art to it. */
  child_art?: boolean;
}

/** `profiles::DiscLayout`. */
export interface DiscLayout {
  kind: 'flat' | 'game-folder';
  m3u_for_multi: boolean;
}

/** `archive::ContainerKind`, as profile files name it. */
export type ContainerKind =
  | 'zip'
  | '7z'
  | 'rar'
  | 'tar'
  | 'tar.gz'
  | 'tar.bz2'
  | 'tar.xz'
  | 'tar.zst'
  | 'tar.lz4'
  | 'tar.lzma'
  | 'gz'
  | 'bz2'
  | 'xz'
  | 'zst'
  | 'lz4'
  | 'lzma';

/** `profiles::FolderNaming`: `GBA`/`SFC` card names or system ids. */
export type FolderNaming = 'first-alias' | 'id';

/** `systems::Family`: the kind of machine, which groups the pickers. */
export type SystemFamily =
  'console' | 'handheld' | 'computer' | 'arcade' | 'engine';

/** One system Coverly knows (`list_systems`), sorted by name. */
export interface SystemInfo {
  id: string;
  name: string;
  family: SystemFamily;
  /** No public emulator runs it (systems batch 3 D22). */
  no_emulator: boolean;
  /** Runs only on PC hardware (Type X): the shelf says it does not run on
   * ARM handhelds; no loader is named. */
  pc_only?: boolean;
}

export interface ProfileInfo {
  profile: ProfileFile;
  builtin: boolean;
  mirror_subdirs: boolean;
}

export interface ProfileSaveOutcome {
  profiles: ProfileInfo[];
  errors: FieldError[];
}

export interface PreviewExample {
  system_folder: string;
  rel_dir: string;
  file_name: string;
}

export interface ProfilePreview {
  paths: Partial<Record<Media, string>>;
  errors: FieldError[];
}

/** What asked for an update check (Rust `CheckTrigger`). */
export type UpdateTrigger = 'startup' | 'manual';

/** Rust `UpdateOfferView`: the version the channel offers. */
export interface UpdateOffer {
  version: string;
  notes: string | null;
  date: string | null;
}

/** Rust `UpdateCheckView`; `skipped` = a startup check with the setting off. */
export type UpdateCheck =
  | { kind: 'skipped' }
  | { kind: 'up-to-date'; current: string; latest: string }
  | { kind: 'available'; current: string; offer: UpdateOffer };

/** Rust `UpdateProgressEvent` (the `update-progress` event). */
export interface UpdateProgress {
  downloaded: number;
  total: number | null;
}

/** Rust `UpdateInstallView`. */
export interface UpdateInstall {
  restart_required: boolean;
}

/** Rust `coverly_core::volumes::Volume`: a connected drive or SD card. */
export interface Volume {
  path: string;
  name: string;
}

/* Organising a loose pile of ROMs — mirror of coverly_core::organize
 * (plan.rs, apply.rs), coverly_core::identify::evidence and
 * src-tauri/src/organize/view.rs. */

/** How files reach their system folder. */
export type TransferMode = 'move' | 'copy';
/** Organised files keep their name or take the catalogue (DAT) name. */
export type NameMode = OrganizeNameMode;
/** The rung of the identification ladder a clue comes from. */
export type IdLevel =
  'hash' | 'header' | 'extension' | 'name' | 'online' | 'user';

/** One clue: `detail` is data for the UI (a CRC, `CGB 0xC0`, `.gb`), never prose. */
export interface Evidence {
  kind: IdLevel;
  system: string;
  weight: number;
  detail: string;
}

/** Why an archive entry's stored path is never extracted. */
export type UnsafeWhy =
  | 'absolute'
  | 'dot-dot'
  | 'device'
  | 'illegal'
  | 'encoding'
  | 'link'
  | 'too-long';

/** What a file says it is not (Rust `NotARom`). */
export type NotARom =
  | 'web-page'
  | 'text'
  | 'patch'
  | 'pc-game-data'
  /** A macOS installer package named `.pkg`. */
  | 'installer'
  /** An Autodesk 3D Studio model named `.3ds`. */
  | 'model3d'
  /** A console's own system file or folder, never a game. */
  | 'console-system'
  /** An emulator's shader or pipeline cache, recognised by name. */
  | 'emulator-cache'
  /** An emulator's per-game settings file, recognised by name. */
  | 'emulator-config'
  /** A music rip (SPC, NSF, GBS, VGM, the PSF family), by its extension. */
  | 'music';

/** Why a file stays where it is. */
export type LeftReason =
  | { kind: 'partial-download' }
  | { kind: 'recently-modified' }
  | { kind: 'cloud-only' }
  | { kind: 'not-a-rom'; what: NotARom }
  | { kind: 'bios' }
  | { kind: 'damaged-archive' }
  /** `need` names the tool that would open it (absent in older plans). */
  | {
      kind: 'unsupported-archive';
      format?: string | null;
      need?: ArchiveTool | null;
    }
  | { kind: 'encrypted-archive' }
  /** Decoding needs more memory than the cap. */
  | { kind: 'archive-needs-memory'; mib: number }
  /** Too many entries or declared bytes to open safely (not damage). */
  | { kind: 'archive-too-big'; entries: number | null; bytes: number | null }
  | { kind: 'multi-volume-archive'; parts: number }
  | { kind: 'unsafe-archive-entry'; name: string; why: UnsafeWhy }
  /** A set member's name the target cannot store unchanged. */
  | { kind: 'set-unsafe-name'; name: string }
  | { kind: 'path-too-long' }
  /** The only payload is another archive. */
  | { kind: 'nested-archive' }
  /** An arcade set in a container other than zip. */
  | { kind: 'repack-arcade' }
  /** The FAT32 folder has no directory slots left. */
  | { kind: 'folder-full'; folder: string }
  /** The target folder is a symlink or junction. */
  | { kind: 'unsafe-target' }
  | { kind: 'multi-game-archive'; count: number }
  | { kind: 'unsupported-system'; name: string }
  | { kind: 'unknown' }
  | { kind: 'duplicate'; of: string }
  | { kind: 'already-present'; at: string }
  | { kind: 'already-sorted'; folder: string }
  /** A game that is a folder (Doom WAD, Solarus, Lutro, ScummVM): left as
   * one item; `folder` is the system's folder under the target layout
   * (spec D15). */
  | { kind: 'folder-game'; system: string; folder: string }
  /** The game is already in the library (duplicates step). */
  | InLibraryReason
  | { kind: 'symlink' }
  | { kind: 'set-incomplete'; missing: string[] }
  | { kind: 'set-outside-folder' }
  | { kind: 'shared-track' }
  | { kind: 'ambiguous-companion' }
  | { kind: 'too-big-for-fat' }
  | { kind: 'unreadable' }
  | { kind: 'collision-set' }
  /** A console key or licence file: never read, never moved on its own. */
  | { kind: 'key-material' }
  /** A licence that goes with its game as a companion (`of`: the game's
   * source path); never read, moved only by a same-volume rename. */
  | { kind: 'licence-of'; of: string }
  /** Inside an emulator's own data tree; `folder` is its root (`ux0`). */
  | { kind: 'emulator-data'; folder: string }
  /** A mods or patch folder beside its base that cannot move alone; `of`
   * is the base's title (its folder name when the base is not an item). */
  | { kind: 'game-overlay'; of: string }
  /** A piece of a game that cannot play alone (an ExeFS file, a loose NCA,
   * a library, title metadata, a module or a backup); `title_id` is the
   * game's when the piece or its path says. */
  | {
      kind: 'game-part';
      part: PartKind;
      system: string;
      title_id: string | null;
    }
  /** A huge item the user said «No» to: it stays where it is. */
  | { kind: 'not-confirmed' }
  /** Its system goes to another location of the library (storage spec
   * S25); no `root_id` when this import only takes its own location's. */
  | { kind: 'other-location'; root_id?: string }
  /** A file inside a fixed folder of a game folder (`of`: the game
   * folder's name): it belongs to its game and stays for now. */
  | { kind: 'game-folder-content'; folder: FixedFolder; of: string }
  /** An addon whose game is not known: never moved, never deleted (mods
   * spec D7). `addon` is its kind (`kind` is the tag). */
  | {
      kind: 'addon-unlinked';
      addon: AddonKind;
      format: AddonFormat;
      why: UnlinkedWhy;
    }
  /** Another file of that name is already in its fixed folder (`at`,
   * relative to the target root): never renamed to ` (2)`. */
  | { kind: 'addon-name-taken'; at: string }
  /** A linked addon the layout has no place for. */
  | { kind: 'addon-no-place'; addon: AddonKind }
  /** Goes in the emulator's own data folder (`path` relative to it),
   * which the run did not name; `emulator` is the product name. */
  | { kind: 'addon-for-emulator'; emulator: string; path: string }
  /** The chosen emulator does not use the item like this. */
  | { kind: 'not-supported'; emulator: string; why: NotSupportedWhy }
  /** A patch the emulator would apply when playing, renamed for it only
   * when the user chooses that emulator. */
  | { kind: 'patch-not-applied'; emulator: string }
  /** An official extra whose game is not known, or not only one (extras
   * D7): never guessed, never moved. */
  | { kind: 'extra-without-game'; category: ExtrasCategory }
  /** The game's `extras.json` is from a newer Coverly (extras D5): the
   * extra is never placed without its record. */
  | { kind: 'extras-index-newer' };

/** A fixed folder inside a game folder (Rust `FixedFolder`). Its name on
 * disk is English (`Updates`, `DLC`, `Mods`, `Cheats`, `Extras`,
 * `Saves`); the UI translates it. */
export type FixedFolder =
  'updates' | 'dlc' | 'mods' | 'cheats' | 'extras' | 'saves';

/** What an item is to its game (Rust `GameRole`); `extra` is an official
 * extra or a tagged music rip filed into `Extras/<Category>/`. */
export type GameRole =
  'base' | 'update' | 'dlc' | 'demo' | 'mod' | 'cheat' | 'extra';

/** What an `extra` row is and how it was linked (Rust `ExtraLink`). */
export interface ExtraLink {
  category: ExtrasCategory;
  format: ExtraFormat;
  /** `official` for a detected extra, `user` for a music rip. */
  provenance: Provenance;
  via: LinkVia;
  /** The raw PKG or STFS content type, shown in mono so a wrong guess is
   * visible in the dry run. */
  content_type?: number;
  /** The rip's own tags, for its `extras.json` record. */
  rip?: RipTags;
}

/** What an addon is to its game (Rust `AddonKind`). */
export type AddonKind = 'patch' | 'cheat' | 'mod';

/** The format of an addon (Rust `AddonFormat`). */
export type AddonFormat =
  | 'bps'
  | 'ups'
  | 'ips'
  | 'xdelta'
  | 'ppf'
  | 'aps'
  | 'retro-arch-cht'
  | 'fceux-cht'
  | 'duck-station-cht'
  | 'pnach'
  | 'dolphin-ini'
  | 'ppsspp-ini'
  | 'ctr-cheats'
  | 'switch-cheats'
  | 'pchtxt'
  | 'rpcs3-patch'
  | 'shadps4-cheat'
  | 'shadps4-patch'
  | 'xenia-patch'
  | 'vita3k-patch'
  | 'melon-ds-cheats'
  | 'mgba-cheats'
  | 'desmume-cheats'
  | 'code-text'
  | 'texture-pack'
  | 'dolphin-graphic-mod'
  | 'riivolution'
  | 'layered-fs'
  | 'switch-mod'
  | 'exefs-patches'
  | 'cemu-graphic-pack'
  | 'vita-repatch'
  | 'mesen-hd-pack'
  | 'msu1'
  | 'xenia-plugin'
  | 'n64-hires-textures'
  | 'shadps4-mods';

/** How an addon was linked to its game (Rust `LinkVia`). */
export type LinkVia =
  'source-crc' | 'dat' | 'name' | 'readme' | 'key' | 'folder';

/** Whether a patch fits the ROM as it is on disk (Rust `HeaderFit`). */
export type HeaderFit = 'matches' | 'needs-headerless' | 'needs-headered';

/** Why an addon stays where it is (Rust `UnlinkedWhy`). */
export type UnlinkedWhy =
  | { kind: 'no-match' }
  | { kind: 'several'; count: number }
  | { kind: 'many'; count: number }
  | { kind: 'no-key' }
  | { kind: 'budget' }
  | { kind: 'partial' };

/** An addon linked to its game (Rust `AddonLink`). */
export interface AddonLink {
  kind: AddonKind;
  format: AddonFormat;
  /** «SLUS-00594», «0004000000055D00», «CRC32 1A2B3C4D»: shown in mono. */
  key_text: string;
  via: LinkVia;
  header?: HeaderFit;
}

/** An emulator a translator knows (Rust `EmulatorId`). */
export type EmulatorId =
  | 'shadps4'
  | 'rpcs3'
  | 'azahar'
  | 'cemu'
  | 'vita3k'
  | 'ryujinx'
  | 'yuzu-family'
  | 'retroarch'
  | 'duckstation'
  | 'pcsx2'
  | 'dolphin'
  | 'ppsspp'
  | 'xenia'
  | 'flycast'
  | 'mesen';

/** The emulator a run chose for one system, or `none` for the library
 * layout (Rust `EmulatorChoice`). */
export type EmulatorChoice = EmulatorId | 'none';

/** Why an emulator does not use an item as the library keeps it. */
export type NotSupportedWhy =
  | 'rpcs3-mods'
  | 'vita-repatch'
  | 'several-patches'
  | 'older-update'
  | 'config-exists';

/** What a translator says about one placement instead of doing it. */
export type TranslateNote =
  | { kind: 'install-in-emulator'; emulator: EmulatorId }
  | { kind: 'extract-first' }
  | { kind: 'not-supported'; emulator: EmulatorId; why: NotSupportedWhy }
  | { kind: 'header-mismatch'; needs: HeaderFit }
  | { kind: 'point-emulator-here'; emulator: EmulatorId; folder: string }
  | { kind: 'patch-not-applied'; emulator: EmulatorId };

/** Where a placement goes: under the device's system folder, under the
 * emulator's own data folder, or nowhere (it stays in the library). */
export type PlacementTo =
  | { kind: 'system'; path: string }
  | { kind: 'emulator-data'; path: string }
  | { kind: 'library' };

/** One placement of a translated game (`from`: relative to the master
 * system folder). */
export interface PlacementView {
  from: string;
  to: PlacementTo;
  note?: TranslateNote;
}

/** A game of the plan laid out for one emulator, for the preview. */
export interface TranslatedGameView {
  system: string;
  /** The base item's id, when the base is an item. */
  base?: number;
  emulator: EmulatorId;
  placements: PlacementView[];
}

/** How an item belongs to a game folder (Rust `GameLink`); optional
 * fields are left out when absent or false. */
export interface GameLink {
  role: GameRole;
  /** Display form, never the raw header value. */
  version?: string;
  region?: Region;
  /** The base item's id in this plan. */
  of?: number;
  /** The game folder, relative to the target root. */
  folder?: string;
  /** The game folder was already on disk. */
  folder_exists?: boolean;
  /** A demo's base title, linked by name only. */
  demo_of?: string;
  /** Highest version present for this base. */
  newest_here?: boolean;
  /** What a `mod` or `cheat` row is and how it was linked. */
  addon?: AddonLink;
  /** What an `extra` row is and how it was linked. */
  extra?: ExtraLink;
}

/** A piece of a game that cannot play alone (Rust `PartKind`). */
export type PartKind =
  'exe-fs' | 'nca' | 'library' | 'title-meta' | 'module' | 'backup';

/** What a console title is (Rust `TitleKind`). */
export type TitleKind =
  'base' | 'update' | 'dlc' | 'demo' | 'homebrew' | 'system' | 'unknown';

/** Where a console title's name came from (Rust `TitleSource`). */
export type TitleSource = 'header' | 'titledb' | 'nlib' | 'file-name';

/** Something worth telling about an item that still moves. */
export type ItemNote =
  | { kind: 'multi-rom-zip'; count: number }
  | { kind: 'no-folder-on-device'; folder: string }
  /** The card already has `folder`, which `layout` does not show: its own
   * is `shown_as`. It goes on being used. */
  | {
      kind: 'folder-not-shown';
      folder: string;
      shown_as: string;
      layout: string;
    }
  /** `layout` does not list `.ext` files of the system, and the game has no
   * other. It goes all the same. */
  | { kind: 'format-not-shown'; ext: string; layout: string }
  /** `system`: the extension's owner, whose header is missing or lost to
   * another system's (spec D24); absent in plans made before it. */
  | { kind: 'extension-contradicted'; ext: string; system?: string }
  | { kind: 'catalogue-missing'; system: string }
  | { kind: 'encrypted' }
  /** The magic says another container than the extension (`actual`: `7z`). */
  | { kind: 'container-mismatch'; ext: string; actual: string }
  /** A `.gdi` and a `.cue` for the same tracks: both are extracted. */
  | { kind: 'twin-sheets'; kept: string[] }
  /** The format stores no CRC: only the size is checked. */
  | { kind: 'no-stored-checksum' }
  /** The decode budget ran out during the dry run. */
  | { kind: 'archive-not-fully-read' }
  /** Move mode keeps the archive: it holds files that are not extracted. */
  | { kind: 'archive-kept-leftovers'; count: number; examples: string[] }
  /** The sheet sits beyond the plan-time budget: checked on apply. */
  | { kind: 'sheet-not-read-yet' }
  /** Several ROMs of one system are extracted from one archive. */
  | { kind: 'multi-rom-extract'; count: number }
  /** An update of `of` (its title, or its title id without the base). */
  | { kind: 'update'; of: string }
  /** Downloadable content of `of`. */
  | { kind: 'dlc'; of: string }
  /** The content is encrypted; `emulator` (a fixed name) only opens
   * decrypted copies. */
  | { kind: 'encrypted-content'; emulator: string }
  /** A package the emulator installs (PS3/Vita PKG). */
  | { kind: 'install-first'; emulator: string }
  /** The folder is renamed to `name` so `layout` shows it. */
  | { kind: 'folder-suffix'; name: string; layout: string }
  /** A PS4 PKG: catalogued, has to be extracted to play. */
  | { kind: 'extract-first' }
  /** A PS5 store PKG, `.exfat`, `.ffpfs`, `.ffpfsc` or an XVC. */
  | { kind: 'no-emulator' }
  /** Enhanced for PS5 Pro (`attribute3` bit 22). */
  | { kind: 'pro-enhanced' }
  /** Goes to the DLC folder where `layout` looks for downloadable content. */
  | { kind: 'dlc-folder'; layout: string }
  /** Homebrew: goes to the system folder like any ROM. */
  | { kind: 'homebrew' }
  /** A Vita game kept in a 7z: Vita3K only installs .zip, .vpk or .vci. */
  | { kind: 'vita7z' }
  /** Disc `n` of a multi-disc set is not in the pile. */
  | { kind: 'missing-disc'; n: number }
  /** The title cannot be read without decrypting it («Cifrado»). */
  | { kind: 'encrypted-name' }
  /** The archive holds the folders of `count` games: review. */
  | { kind: 'archive-games'; count: number }
  /** PS4 and Vita share the structure; param.sfo was not read: review. */
  | { kind: 'ps4-or-vita' }
  /** Two names in the archive differ only in case: review. */
  | { kind: 'archive-case-collision' }
  /** Loose discs whose names alone say they are one game: review. */
  | { kind: 'disc-set' }
  /** A demo of `of`, linked by name only: its own game. */
  | { kind: 'demo-of'; of: string }
  /** An update or DLC whose game is not in the plan or the library. */
  | { kind: 'base-missing' }
  /** A mod, patch or cheats of `of` (its title). */
  | { kind: 'mod-of'; of: string }
  | { kind: 'patch-of'; of: string }
  | { kind: 'cheat-of'; of: string }
  /** The patch expects the ROM with or without its header. */
  | { kind: 'header-mismatch'; needs: HeaderFit }
  /** The emulator (product name) has to be pointed at `folder`. */
  | { kind: 'point-emulator-here'; emulator: string; folder: string }
  /** A 3DS product code's region letter the verified table does not know. */
  | { kind: 'region-letter-unknown'; letter: string }
  /** `count` art files of this update or DLC stay at its source: the
   * layout shows no child art, or a name is taken or too long there. */
  | { kind: 'child-art-stays'; count: number }
  /** An official extra of `of` filed into `Extras/<category>/`, with its
   * format and, for a package, its raw content type. */
  | {
      kind: 'extra-of';
      category: ExtrasCategory;
      of: string;
      format: ExtraFormat;
      content_type?: number;
    }
  /** A music rip of `of` filed into `Extras/Soundtrack/` as the user's
   * own content, linked by its `tag` game. */
  | { kind: 'extra-rip'; of: string; format: ExtraFormat; tag: string }
  /** The game's `extras.json` cannot be read: apply keeps a copy first. */
  | { kind: 'extras-backup-first' };

/** Why an item's target name differs from its source name. */
export type RenameReason =
  | { kind: 'collision'; name: string }
  | { kind: 'safe-name'; from: string }
  | { kind: 'path-length' }
  | { kind: 'catalogue'; from: string }
  /** Renamed to its game folder's name. */
  | { kind: 'game-folder'; from: string };

/** Something about the whole plan. */
export type PlanWarning =
  | { kind: 'catalogue-missing'; system: string }
  | { kind: 'target-layout-mismatch'; profile: string }
  | { kind: 'move-unavailable' }
  | { kind: 'sorted-only' }
  /** The target lacks room: cluster-rounded bytes needed vs free for this user. */
  | { kind: 'no-space'; needed: number; free: number }
  /** The items that move by default write at least 10 GB to the target. */
  | { kind: 'large-transfer'; bytes: number; items: number };

/** A save, patch or note that follows its ROM. */
export interface Companion {
  /** Relative to the source root. */
  source: string;
  /** Relative to the target root. */
  target: string;
  /** A licence recognised by its name only (never opened); Rust leaves
   * it out when false. */
  licence?: boolean;
  /** An art slot or origin file of an update or DLC that follows it;
   * Rust leaves it out when false. */
  child_art?: boolean;
}

/** Size and mtime of a source when planned (apply re-validates them). */
export interface SourceFp {
  size: number;
  mtime_ns: number;
}

/** A game that is a folder moves whole; its `size` is the sum of its files. */
export type OrganizeItemKind = 'file' | 'archive' | 'set' | 'folder';

/** Where a console title id was read (Rust `IdSource`). */
export type IdSource =
  | 'param-sfo'
  | 'meta-xml'
  | 'app-xml'
  | 'default-xbe'
  | 'default-xex'
  | 'cnmt-xml'
  | 'ticket-name'
  | 'file-name'
  | 'header'
  | 'param-json'
  | 'microsoft-game-config'
  | 'appx-manifest'
  | 'nca-catalog'
  | 'tmd'
  | 'npdm'
  | 'xbe'
  | 'xex'
  | 'self-header'
  | 'pbp';

/** A console title id and where it came from. */
export interface TitleIdRef {
  id: string;
  source: IdSource;
}

export type OrganizeAction =
  | { action: 'auto' }
  | { action: 'review' }
  | { action: 'left'; reason: LeftReason }
  | OrganizeSetAsideAction;

/** An external archive program (unrar, 7-Zip, bsdtar; names are not translated). */
export type ArchiveTool = 'unrar' | 'seven-zip' | 'bsdtar';

/** One archive entry an extract item writes. */
export interface ExtractEntry {
  /** Position in the archive's own order. */
  index: number;
  /** The validated entry path, `/`-separated. */
  name: string;
  size: number;
  crc32: number | null;
  /** Relative to the target root. */
  target: string;
}

/** What happens to the archive once every entry is verified. */
export type ArchiveAfter = 'keep' | 'trash';

/** Who decodes the archive on apply. */
export type ExtractSource =
  { kind: 'builtin' } | { kind: 'tool'; tool: ArchiveTool; version: string };

/** Whether a disc set's sheet was parsed at plan time. */
export type SheetCheck = 'read' | 'deferred';

/** How an item reaches its target. */
export type Transfer =
  | { kind: 'as-is' }
  | {
      kind: 'extract';
      entries: ExtractEntry[];
      bytes: number;
      archive_after: ArchiveAfter;
      source: ExtractSource;
      sheet_check: SheetCheck;
      /** A generated playlist, relative to the target root. */
      m3u: string | null;
      /** A folder game extracted out of an archive (adjustments D23):
       * always asked on its own before apply. Absent when false. */
      folder_game?: boolean;
    };

/** The ISO 9660 descriptor and boot-file hash of a disc. */
export interface VolumeFingerprint {
  space_size: number;
  created: number[];
  modified: number[];
  boot_sha1: string;
}

/** A disc's serials and fingerprint. */
export interface DiscId {
  /** Normalised serials (`SLUS-00862`), in disc order. */
  serials: string[];
  disc_no: number | null;
  volume: VolumeFingerprint | null;
  source:
    | 'system-cnf'
    | 'param-sfo'
    | 'ip-bin'
    | 'umd-data'
    | 'chd'
    | 'm3u-position'
    | 'signature';
}

/** One game of the plan: a file, an archive or a disc set. */
export type OrganizeItem = OrganizeAction & {
  id: number;
  /** Relative to the source root; the primary file first. */
  sources: string[];
  kind: OrganizeItemKind;
  size: number;
  fps: SourceFp[];
  /** Relative to the target root (the primary file). */
  target: string | null;
  /** The other members of a set, in the order of `sources[1..]`. */
  set_targets: string[];
  system_id: string | null;
  /** The system folder name actually used. */
  folder: string | null;
  confidence: number;
  method: IdLevel | null;
  why: Evidence[];
  /** Other systems with their weight, best first. */
  alternatives: [string, number][];
  rename: RenameReason | null;
  notes: ItemNote[];
  companions: Companion[];
  catalogue_name: string | null;
  /** As-is (move or copy the file) or extract. */
  transfer: Transfer;
  disc: DiscId | null;
  /** The console title id and its source (Rust leaves it out when absent). */
  title_id?: TitleIdRef;
  /** The console content id (PKG header, `param.sfo`, `param.json`, XVC);
   * Rust leaves it out when absent. */
  content_id?: string;
  /** The `.m3u` a loose multi-disc set gets (Rust leaves it out when
   * absent). */
  playlist?: Playlist;
  /** Set only when the optional Switch catalogue named the title
   * (`titledb` or `nlib`, adjustments D7); Rust leaves it out otherwise. */
  title_source?: TitleSource;
  /** What the item is to its game folder; Rust leaves it out when
   * absent. */
  game?: GameLink;
};

/** A playlist written for a loose multi-disc set: a new file, never over
 * an existing one, removed by undo. Paths relative to the target root. */
export interface Playlist {
  path: string;
  /** Each disc's sheet or image, in disc order: the playlist's lines. */
  discs: string[];
}

export interface OrganizeCounts {
  /** Items that move (automatically or once reviewed). */
  roms: number;
  systems: number;
  auto: number;
  review: number;
  left: number;
  junk: number;
  other_files: number;
  deep_folders: number;
  /** Bytes of the items that move. */
  bytes: number;
  /** Pile copies set aside as duplicates (Rust leaves it out when 0). */
  set_aside: number;
  /** Pile copies of games the library already holds, set aside or
   * reported (Rust leaves it out when 0). */
  in_library: number;
}

/** A dry run: what would move where, and why. */
export interface OrganizePlan {
  source_root: string;
  target_root: string;
  /** The folder holding the system folders. */
  roms_dir: string;
  /** Profile id of the target layout. */
  layout: string;
  mode: TransferMode;
  names: NameMode;
  items: OrganizeItem[];
  counts: OrganizeCounts;
  /** Relative to the source root, with the system they resolve to. */
  sorted_folders: [string, string][];
  deep_folders: string[];
  other_files: string[];
  warnings: PlanWarning[];
  broad_root: boolean;
  fat32: boolean;
  move_allowed: boolean;
  /** The layout the target already looks like, when not the chosen one. */
  target_detected: string | null;
  created_at: string;
  /** Duplicate groups with at least one pile copy (Rust leaves it out
   * when empty). */
  duplicates: DupGroupView[];
  /** Set-aside items go to the OS Trash (Rust leaves it out when false). */
  set_aside_trash: boolean;
  /** Rows that are an update or DLC of a game (Rust leaves it out when 0). */
  updates?: number;
  /** Services whose absence or used-up quota changes this plan (D28,
   * plan IP-2); Rust leaves it out when none. */
  integration_notices?: IntegrationNotice[];
  /** Games laid out for the emulator chosen for their system (mods spec
   * D16); Rust leaves it out when none. */
  translated?: TranslatedGameView[];
}

/** What to plan; missing fields take `settings.organize`. */
export interface OrganizeRequest {
  source: string;
  layout?: string | null;
  /** Where the system folders go (default: the source). */
  target?: string | null;
  /** System folders straight in the target, without the ROMs folder. */
  flat?: boolean | null;
  mode?: TransferMode | null;
  names?: NameMode | null;
  /** Cached catalogues only: no download, no online lookup. */
  offline?: boolean | null;
  /** Read the folder again instead of reusing the kept survey (files were
   * added or removed). Sent only by a refresh, never kept in a request. */
  rescan?: boolean;
  /** What the duplicates step does (missing: `dedupe.organize_step`). */
  duplicates?: OrganizeDedupeMode | null;
  /** Game folders for this run (missing: the layout's own value with the
   * user's override in `organize.game_folders`; game folders spec D1). */
  game_folders?: boolean | null;
  /** The emulator chosen per system for this run (mods spec D16); a
   * system left out uses the layout's default. */
  emulators?: Record<string, EmulatorChoice>;
  /** An import into this library root (library spec D23): Rust then
   * ignores `layout`, `target`, `flat`, `game_folders` and `duplicates`
   * and takes them from the library; `mode` is copy unless it says move. */
  import?: {
    root_id: string;
    /** What the rules per system do (storage spec S25): `follow` when
     * absent. */
    rules?: 'follow' | 'ignore' | 'only';
  } | null;
  /** The files of an OS drop on an empty system (library A.2 D52): the
   * token of the `extras://drop` event. Only they (and their companions)
   * are planned; `source` is ignored. */
  drop?: number | null;
}

/** The user's answer for one plan item. */
export type OrganizeDecision = { item: number } & (
  | { choice: 'accept' }
  | { choice: 'assign'; system: string }
  | { choice: 'leave' }
  /** «No» to a huge item: left as not confirmed, never remembered. */
  | { choice: 'decline' }
);

/** A quick, name-only look at a folder no layout was detected in. */
export interface FolderProbe {
  rom_like: number;
  partial_downloads: number;
  cloud_only: number;
  /** Names of folders that already resolve to a system. */
  sorted_folders: string[];
  writable: boolean;
  broad_root: boolean;
  /** Stopped after 5 000 entries: counts are "5 000+". */
  truncated: boolean;
}

/** A dry run kept by the backend: the UI sends back only its id and decisions. */
export interface OrganizePlanView {
  plan_id: number;
  plan: OrganizePlan;
  /** Dropped files under another folder, left for another import. */
  drop_rest?: DropRest;
  /** What an import left for other locations (storage spec S25). */
  rule_legs?: RuleLeg[];
}

/** «Importa {n} más desde {carpeta}» (library A.2 D52). */
export interface DropRest {
  count: number;
  folder: string;
}

export type OrganizePhase =
  'walk' | 'identify' | 'dats' | 'hash' | 'apply' | 'extract';

/** The `organize-progress` event (planning and applying). An `extract`
 * event also names the `item` being extracted and how many of the bytes
 * its decode pass goes through are done; an item's first event has
 * `bytes_done` 0 and its last `bytes_done === bytes_total`. */
export type OrganizeProgressEvent = {
  plan_id: number;
  done: number;
  total: number;
} & (
  | { phase: Exclude<OrganizePhase, 'extract'> }
  | {
      phase: 'extract';
      /** The plan item's id. */
      item: number;
      bytes_done: number;
      bytes_total: number;
      /** Entries staged so far, first in archive order (absent on an older wire). */
      entries_done?: number;
      /** The item's entries (the generated playlist is not one). */
      entries_total?: number;
    }
);

export type OrganizeSkipReason =
  | 'changed-since-plan'
  | 'keeper-unproven'
  | 'source-missing'
  | 'already-present'
  | 'collision-set'
  | 'not-decided'
  | 'cancelled'
  /** The external tool the plan used is gone or another version now. */
  | 'tool-gone'
  /** Its place is taken and the plan refuses another name. */
  | 'target-taken'
  /** The game went on from where the stopped job had put it. */
  | 'moved-on';

export type OrganizeItemStatus =
  | { status: 'moved' }
  | { status: 'copied' }
  /** A cross-volume move whose source could not be deleted: both exist. */
  | { status: 'copied-not-removed' }
  /** Every entry extracted and verified; in move mode with nothing left
   * in it, the archive went to the Trash. */
  | { status: 'extracted' }
  /** Extracted, but the archive meant for the Trash stays where it was. */
  | { status: 'extracted-kept' }
  /** A duplicate set aside in the pile's quarantine. */
  | { status: 'quarantined' }
  /** A duplicate sent to the Trash (`targets`: its places there). */
  | { status: 'trashed' }
  | { status: 'skipped'; reason: OrganizeSkipReason }
  | { status: 'failed'; kind: ItemErrorKind; detail: string };

/** One plan item and what happened to it. */
export type OrganizeItemOutcome = OrganizeItemStatus & {
  item: number;
  /** Where its files are now (absolute). */
  targets: string[];
  /** Its licences that stayed where they were (absolute): their rename
   * failed, so they were never copied. Rust leaves it out when none did. */
  licences_left?: string[];
  /** Its other companions (saves, art) that stayed (absolute): they could
   * not be read or written, or their name is taken there. */
  companions_left?: string[];
  /** Its files that a program had open (absolute): its originals stay
   * besides the copies. */
  in_use?: string[];
};

/** What an apply (or resume) did. */
export interface OrganizeReport {
  job: string | null;
  moved: number;
  copied: number;
  /** Archives whose entries were extracted (Rust leaves it out when 0;
   * the adapter fills it in). */
  extracted: number;
  skipped: number;
  failed: number;
  /** Duplicates set aside or sent to the Trash (Rust leaves it out when
   * 0; the adapter fills it in). */
  set_aside: number;
  items: OrganizeItemOutcome[];
  /** Set when the run stopped on a full, read-only or vanished volume. */
  paused: PauseKind | null;
  pause_reason: ItemErrorKind | null;
  /** Items not attempted yet: what a resume does. */
  resumable_items: number[];
  /** Unreadable `extras.json` files copied aside before a game's index
   * was written (extras spec D5); absent when none. */
  extras_saved?: string[];
  /** `Extras/` folders whose placed extras got no record (the index could
   * not be written); absent when none. */
  extras_unwritten?: string[];
  /** Originals that stay under another name, because another file took
   * theirs; absent when none. */
  originals_renamed?: string[];
}

export type OrganizeJobState =
  'applying' | 'done' | 'paused' | 'cancelled' | 'failed';

/** What `organize_apply` refused to write without a confirmation
 * (`large-transfer`, spec D23): the decided plan's numbers. */
export interface LargeTransferDetail {
  /** Bytes written to the target (copies and extractions). */
  bytes: number;
  /** Items that write them (updates, DLC and archives count). */
  items: number;
  /** Copy mode; false: a move across volumes (copied, then removed). */
  copies: boolean;
  /** Free bytes on the target volume for this user; null when unknown. */
  free: number | null;
  /** The target volume's name, else the target folder's. */
  volume: string;
  /** Items asked one by one, in plan order (adjustments D15). */
  huge: HugeItem[];
  /** Bytes of every other item (D16b: asked as a whole only when they
   * alone reach the threshold). */
  rest: number;
}

/** One item asked on its own before apply (adjustments D15): it alone,
 * with the shadPS4 overlays that follow it, writes 10 GB or more, or it
 * extracts a folder game out of an archive. */
export interface HugeItem {
  /** `OrganizeItem.id`. */
  item: number;
  /** File or folder name in the pile. */
  name: string;
  system: string;
  /** Bytes it writes, its followers included. */
  bytes: number;
  /** Extracted out of an archive. */
  extract: boolean;
  /** Items left with it when it is declined. */
  followers: number[];
}

/** What `organize_apply` gets once the questions are answered (D16):
 * every accepted huge item, and `rest + Σ accepted bytes` from the
 * numbers the error carried. A declined item travels as a `decline`
 * decision instead. */
export interface LargeConfirm {
  bytes: number;
  items: number[];
}

/** An IPC error as data (inside a view). */
export interface WireError {
  code: ErrorCode;
  detail?: string | null;
}

/** The organise apply of the app (`organize-changed` event). */
export interface OrganizeJobView {
  job: string | null;
  plan_id: number;
  state: OrganizeJobState;
  progress: OrganizeProgressEvent | null;
  report: OrganizeReport | null;
  /** The folder the library opens from afterwards. */
  target_root: string;
  /** Profile id the library opens with. */
  layout: string;
  /** Why it failed (`failed` only). */
  error: WireError | null;
}

/** Rust `UndoReport` (paths, unlike the fill `UndoView` counts). */
export interface OrganizeUndoReport {
  job: string;
  removed: string[];
  restored: string[];
  skipped_modified: string[];
  skipped_occupied: string[];
  dirs_removed: string[];
  /** Folders the job created that undo kept because they hold something
   * of the user's (Rust leaves it out when empty). */
  dirs_kept?: string[];
  /** Archives sent to the Trash that could not be brought back: their
   * extracted files stay (Rust leaves it out when empty; the adapter
   * fills it in). */
  archive_lost: string[];
}

/** One report per job undone (newest first) and the later jobs included. */
export interface OrganizeUndoView {
  report: OrganizeUndoReport[];
  /** What had come from a device (Rust leaves it out when empty). */
  brought?: BroughtBack[];
  later_jobs: JobHistoryItem[];
}

/* Wire forms: what Rust actually sends. It leaves `extracted` out of a
 * report when nothing was extracted and `archive_lost` out of an undo
 * report when empty, and plans exported before archives have no
 * `transfer`/`disc`. The Tauri adapter fills them in, so the app only
 * sees the types above. */

/** `T` with the keys `K` optional, member by member of a union. */
type WithOptional<T, K extends PropertyKey> = T extends unknown
  ? Omit<T, K & keyof T> & Partial<Pick<T, K & keyof T>>
  : never;

export type OrganizeItemWire = WithOptional<OrganizeItem, 'transfer' | 'disc'>;

export type OrganizeCountsWire = WithOptional<
  OrganizeCounts,
  'set_aside' | 'in_library'
>;

export type OrganizePlanWire = Omit<
  OrganizePlan,
  'items' | 'counts' | 'duplicates' | 'set_aside_trash'
> & {
  items: OrganizeItemWire[];
  counts: OrganizeCountsWire;
  duplicates?: DupGroupView[];
  set_aside_trash?: boolean;
};

/** Items an import left for another location of the library. */
export interface RuleLeg {
  root_id: string;
  systems: string[];
  items: number;
  bytes: number;
}

export interface OrganizePlanViewWire {
  plan_id: number;
  plan: OrganizePlanWire;
  drop_rest?: DropRest;
}

export type OrganizeReportWire = WithOptional<
  OrganizeReport,
  'extracted' | 'set_aside'
>;

export type OrganizeJobViewWire = Omit<OrganizeJobView, 'report'> & {
  report: OrganizeReportWire | null;
};

export type OrganizeUndoReportWire = WithOptional<
  OrganizeUndoReport,
  'archive_lost'
>;

export interface OrganizeUndoViewWire {
  report: OrganizeUndoReportWire[];
  brought?: BroughtBack[];
  later_jobs: JobHistoryItem[];
}

/* Extras/ of a game folder (part D) — mirror of coverly_core::extras and
 * src-tauri/src/library/{extras,extras_media}.rs. Files are named by
 * `(rev, index)` of a listing, drops by token and adds by plan: no path
 * from the webview ever reaches a read or a write (D22). */

/** A fixed, suggested category; its folder on disk is English
 * (`Soundtrack`, `Manuals`, `Artwork`, `Videos`, `Themes`, `Guides`). */
export type ExtrasCategory =
  'soundtrack' | 'manuals' | 'artwork' | 'videos' | 'themes' | 'guides';

/** Every fixed category, in Rust's (and the panel's) order. */
export const EXTRAS_CATEGORIES = [
  'soundtrack',
  'manuals',
  'artwork',
  'videos',
  'themes',
  'guides',
] as const satisfies readonly ExtrasCategory[];

/** A category of the section: fixed, the user's own folder, or the files
 * loose in `Extras/` itself. */
export type CategoryRef =
  | { kind: 'fixed'; name: ExtrasCategory }
  | { kind: 'user'; name: string }
  | { kind: 'root' };

/** What an extra is, by its extension. */
export type ExtraType = 'audio' | 'video' | 'image' | 'document' | 'other';

/** Whether a file came with the game (found by Organizar) or from the user. */
export type Provenance = 'official' | 'user';

/** The detected format of an official extra or a music rip. */
export type ExtraFormat =
  | 'ps3-p3t'
  | 'ps3-theme-pkg'
  | 'ps3-avatar-pkg'
  | 'vita-theme-pkg'
  | 'psp-ptf'
  | 'x360-theme'
  | 'x360-gamerpic'
  | 'x360-avatar'
  | 'x360-video'
  | '3ds-soundtrack-cia'
  | 'spc'
  | 'nsf'
  | 'gbs'
  | 'vgm'
  | 'psf';

/** Tags read from a music rip's own header (offered, never added); Rust
 * leaves out what the rip does not say and keeps unknown fields. */
export interface RipTags {
  game?: string;
  title?: string;
  artist?: string;
  [field: string]: unknown;
}

/** Why `extras.json` could not be read at all. */
export type UnreadableKind = 'symlink' | 'folder' | 'too-large' | 'io';

/** What reading `extras.json` found (D5). Reading never writes. */
export type IndexState =
  | { state: 'ok' }
  | { state: 'absent' }
  | {
      state: 'malformed';
      /** Records skipped, the rest still shown. */
      bad_records: number;
      /** Set when nothing could be read. */
      unreadable: UnreadableKind | null;
    }
  /** From a newer Coverly: view only. */
  | { state: 'newer'; version: number };

/** Whether the panel may write this game's extras now. */
export type Writability =
  | { kind: 'yes' }
  /** Not a game folder, or a folder the app cannot write. */
  | { kind: 'read-only' }
  /** A job or another write holds the library. */
  | { kind: 'busy' }
  /** `extras.json` comes from a newer Coverly. */
  | { kind: 'newer' };

/** What the panel may do with a file (D17): play or show it, hand it to
 * another app, or only show it in the file manager. */
export type Playable = 'inline' | 'external' | 'reveal-only';

/** One category of the section: every fixed one (a drop slot until it
 * exists), then the user's, then the files loose in `Extras/`. */
export interface CategoryView {
  category: CategoryRef;
  /** A folder on disk (always true for the root). */
  present: boolean;
  count: number;
  /** A spelling that is a symlink: listed, never entered. */
  link: boolean;
  /** Copy to devices (block 4, model only); `null` inherits the default. */
  sync: boolean | null;
}

/** One listed file; `index` is its handle within the listing's `rev`. */
export interface ExtraFileView {
  index: number;
  category: CategoryRef;
  /** `/`-joined, relative to `Extras/`: shown, never sent back. */
  path: string;
  name: string;
  kind: ExtraType;
  provenance: Provenance;
  format: ExtraFormat | null;
  tags: string[];
  size: number;
  link: boolean;
  playable: Playable;
}

/** A record whose file is gone («No encontrados»); `index` names it for
 * «Olvidar». */
export interface MissingView {
  index: number;
  category: CategoryRef;
  path: string;
  name: string;
  kind: ExtraType;
  provenance: Provenance;
  tags: string[];
  size: number;
}

/** A game's `Extras/` as the panel shows it (`extras_list`). */
export interface ExtrasView {
  entry_id: number;
  /** Names this listing: every write sends it back with file indexes. */
  rev: number;
  /** False for an entry that is no game folder: nothing to list or write. */
  game_folder: boolean;
  index: IndexState;
  writable: Writability;
  categories: CategoryView[];
  files: ExtraFileView[];
  missing: MissingView[];
  /** More files than one listing shows. */
  capped: boolean;
  system: string;
  /** The system keeps the e-manual inside the game (D16). */
  manual_inside: boolean;
  /** The drive has a Trash; without one, trashed files are set aside in
   * `.coverly-trash` inside the library, said before acting (D8). */
  trash: boolean;
}

/** Something the user should know about a finished Extras job. */
export type ExtrasNote =
  /** The unreadable `extras.json` was copied to `file` first (D5). */
  | { kind: 'malformed-saved'; file: string }
  | { kind: 'renamed-dup'; name: string }
  | { kind: 'sanitised'; names: string[] }
  | { kind: 'keys-skipped'; n: number }
  | { kind: 'hidden-skipped'; n: number }
  /** No Trash on this drive: set aside in `folder` inside the library. */
  | { kind: 'set-aside'; folder: string }
  | { kind: 'stays-no-trash'; name: string }
  | { kind: 'trash-failed'; name: string }
  /** The removed category's folder still holds unlisted things. */
  | { kind: 'folder-kept'; folder: string }
  | { kind: 'cancelled'; copied: number };

/** A finished Extras write: the job to undo (`null` when nothing changed),
 * the new listing (its handles are the ones to use next) and the notes. */
export interface ExtrasWriteView {
  job: string | null;
  listing: ExtrasView;
  notes: ExtrasNote[];
}

/** An undone Extras job and the game's listing after it. */
export interface ExtrasUndone {
  job: string;
  removed: number;
  restored: number;
  /** Files changed after the job: left as they are. */
  kept: number;
  listing: ExtrasView;
}

/** The `detail` of an `extras-refused` error: why a name, tags or a
 * write were refused (rendered by the UI, never prose from Rust). */
export type ExtrasRefusal =
  | 'empty'
  | 'too-long'
  | 'not-portable'
  | 'dot'
  | 'reserved'
  | 'taken'
  | 'path-too-long'
  | 'tags-empty'
  | 'tags-too-long'
  | 'tags-too-many'
  | 'index-unreadable'
  | 'no-trash'
  | 'too-many'
  | 'link'
  /** A key or licence file: never opened, played or shown. */
  | 'key-file'
  /** Not played or shown in the app (a package, a text file…). */
  | 'not-media'
  /** Not a text file (txt, md, nfo). */
  | 'not-text'
  /** Only shown in the file manager, never opened with another app. */
  | 'reveal-only'
  /** The drop is too old or was already added: drop the files again. */
  | 'drop-expired';

/** One file the add dialog offers; `index` names it in the commit. */
export interface AddFileView {
  index: number;
  name: string;
  size: number;
  kind: ExtraType;
  /** Suggested by its type and name, changeable in the dialog. */
  category: ExtrasCategory;
  /** A music rip's own tags, offered, never added. */
  rip: RipTags | null;
}

/** What the add dialog shows (D13): files by index, never by path. */
export interface AddPlanView {
  plan: number;
  entry_id: number;
  files: AddFileView[];
  total: number;
  /** Key files left out (never opened). */
  keys: number;
  /** Hidden files and system litter left out. */
  hidden: number;
  /** More files or bytes than one add may copy: nothing would be. */
  too_many: boolean;
}

/** One file of a plan to add and its category; files left out are not
 * added. */
export interface AddChoice {
  index: number;
  category: CategoryRef;
}

/** How an add started: done at once, or copying in the background under
 * `add` (ends with `onExtrasAdded`). */
export type AddStarted =
  | { kind: 'done'; write: ExtrasWriteView }
  | { kind: 'background'; add: number; n: number; total: number };

/** `extras://progress`: where a background add is. */
export interface AddProgressEvent {
  entry_id: number;
  add: number;
  i: number;
  n: number;
  done: number;
  total: number;
}

/** How a background add ended; a failure is the error a call would throw. */
export type AddEnd =
  | { kind: 'done'; write: ExtrasWriteView }
  | { kind: 'failed'; error: BackendError };

/** `extras://added`: a background add ended. */
export interface AddFinishedEvent {
  entry_id: number;
  add: number;
  end: AddEnd;
}

/** The Rust `IpcError` as it travels inside an event. */
export interface IpcErrorWire {
  code: string;
  detail?: unknown;
}

/** `extras://added` as Rust sends it: the error is still wire. */
export type AddFinishedEventWire = Omit<AddFinishedEvent, 'end'> & {
  end:
    | { kind: 'done'; write: ExtrasWriteView }
    | { kind: 'failed'; error: IpcErrorWire };
};

/** One dropped item as the webview sees it: its bare name, never a path. */
export interface DroppedItem {
  name: string;
  /** Bytes of a file; 0 for a folder. */
  size: number;
  is_dir: boolean;
}

/** `extras://drop`: an OS drop Rust recorded under `token` (D11). The
 * backend hands it over with `position` in CSS pixels (Rust sends
 * physical ones). */
export interface ExtrasDropEvent {
  token: number;
  position: { x: number; y: number };
  items: DroppedItem[];
}

/** How the viewer shows a granted file. */
export type ExtrasMediaKind = 'audio' | 'video' | 'image' | 'pdf';

/** `extras_media` as Rust sends it: the granted canonical path, which only
 * the backend turns into a URL. */
export interface ExtrasMediaWire {
  src_path: string;
  mime: string;
  kind: ExtrasMediaKind;
}

/** A granted media file as components get it: a URL, never a path. */
export interface ExtrasMedia {
  url: string;
  mime: string;
  kind: ExtrasMediaKind;
}

/** How a text extra was decoded. */
export type TextEncoding = 'utf-8' | 'cp437' | 'latin-1';

/** A text extra (txt, md, nfo; at most 1 MiB), shown as text, never HTML. */
export interface ExtrasTextView {
  text: string;
  /** Longer than 1 MiB: only the start is shown. */
  truncated: boolean;
  encoding: TextEncoding;
}

export * from './collectionTypes';
