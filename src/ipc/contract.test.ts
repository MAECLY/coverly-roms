import { describe, expect, it } from 'vitest';

import { MOCK_BUILTIN_PROFILES } from '@/ipc/mock/mockBackend';
import { BUILTIN_LAYOUTS, DEFAULT_SETTINGS, RANGES } from '@/lib/settingsRules';

import requests from './contract.requests.json';
import {
  RA_STATES,
  type AchievementsView,
  type AchievementView,
  type CheckDoneEvent,
  type CheckProgressEvent,
  type CheckScope,
  type CheckStarted,
  type ImportAppliedView,
  type IntegrityView,
  type LibraryExportView,
  type LibraryImportPreviewView,
  type RaConnected,
} from './libraryDTypes';
import { ERROR_CODES, toBackendError } from './errors';
import {
  MOVE_REFUSALS,
  STORAGE_PARTS,
  type LocationProblems,
  type LocationStorage,
  type MovePreview,
  type ReclaimItem,
  type StorageView,
} from './storageTypes';
import {
  DEVICE_ANSWERS,
  DEVICE_DECISIONS,
  DEVICE_MARKERS,
  DEVICE_ART_PLACES,
  DEVICE_GOES,
  DEVICE_PROOFS,
  DEVICE_TODOS,
  DEVICE_BOTH,
  DEVICE_WILLS,
  DEVICE_STATES,
  DEVICE_STATUSES,
  DEVICE_STAYS,
  DEVICE_STEPS,
  CARD_FILE_ACTIONS,
  CARD_STATES,
  CARD_WANTS,
  QUESTION_WHYS,
  type CardFile,
  type AddDevice,
  type DeviceCard,
  type DeviceChange,
  type DevicePlace,
  type DeviceProbe,
  type DeviceQuestion,
  type DeviceReadEvent,
  type DeviceRow,
  type DeviceRows,
  type DeviceRowSide,
  type DeviceItem,
  type DeviceRowsQuery,
  type OnDevicesView,
  type OverviewPage,
  type OverviewQuery,
  OVERVIEW_CELLS,
  type DeviceDraftSpace,
  type DeviceSpace,
  type DeviceAnswers,
  type DeviceTemplate,
  type DeviceTemplates,
  type GameOnDevice,
  type DeviceChoice,
  type DeviceOwnAnswer,
  type DeviceSystemAnswers,
  type DeviceSystemEmulator,
  type DeviceChoiceGame,
  type DeviceChoiceItem,
  type DeviceDraft,
  DEVICE_FROM,
  type DecidedGames,
  type DecideGames,
  type PickedGames,
  type PickGames,
  type DeviceSystem,
  type DevicesView,
  type DeviceVolume,
  type FollowedCollection,
} from './deviceTypes';
import {
  COPY_PAUSES,
  COPY_WHYS,
  DEVICE_TASKS,
  LEFT_OUT,
  type DeviceCopyAnswer,
  type DeviceCopyEnd,
  type DeviceCopyQuestion,
  type DeviceHistory,
  type DeviceJob,
  type PictureTally,
  type DeviceCopyPlan,
  type DeviceCopyView,
  type DeviceJobRequest,
  type PlannedGame,
} from './deviceCopyTypes';
import {
  BACK_WHYS,
  KEEP_WHYS,
  NOT_OUT,
  OUT_WHYS,
  STAYS,
  type BackWhy,
  type ChangeOrder,
  type DeviceChangePlan,
  type DeviceOutAnswer,
  type DeviceOutGames,
  type DeviceRemoval,
  type DeviceRemovalPlan,
  type DeviceVersionChange,
  type EmptiedKept,
  type KeptCard,
} from './deviceOutTypes';
import {
  BRING_PAUSES,
  CONFLICT_ANSWERS,
  CONFLICTS,
  NOT_BROUGHT,
  NOT_STARTED,
  STAYS_HERE,
  type BackQuestion,
  type BothAnswers,
  type BringEnd,
  type BringGame,
  type BringList,
  type BroughtBack,
  type DeviceBothWays,
  type DeviceBringGames,
  type DeviceConflict,
  type DeviceImport,
} from './deviceBringTypes';
import { normalizeOrganizePlanView } from './organizeWire';
import sample from './contract.sample.json';
import type { LibraryImage, RemovedImage } from './imageTypes';
import type {
  PlayApplyView,
  PlayerView,
  PlayPreviewView,
  TagChange,
  TagView,
  VariantsView,
} from './playerTypes';
import { PLAYER_FIELDS, PLAY_IMPORT_KINDS, VARIANTS } from './playerTypes';
import type {
  CollectionChange,
  CollectionPatch,
  CollectionsView,
  ExportReportView,
  GameFactsView,
  ImportPreviewView,
  ImportTarget,
  ShelfInput,
} from './collectionTypes';
import {
  type ImportCounts,
  type ImportSummary,
  type LibraryBackup,
  type LibraryHome,
  type LibraryRoot,
  type PathCheck,
  type StructureUndo,
  CREDENTIAL_KEYS,
  EXTRAS_CATEGORIES,
  KEY_CHECKS,
  MEDIA,
  type ArtMarks,
  type SgdbGameView,
  type AddFinishedEventWire,
  type AddPlanView,
  type AddProgressEvent,
  type AddStarted,
  type CategoryRef,
  type CategoryView,
  type ExtraFileView,
  type ExtraFormat,
  type ExtraLink,
  type ExtrasDropEvent,
  type ExtrasMediaKind,
  type ExtrasMediaWire,
  type ExtrasNote,
  type ExtrasRefusal,
  type ExtrasTextView,
  type ExtrasUndone,
  type ExtrasView,
  type ExtrasWriteView,
  type ExtraType,
  type IndexState,
  type MissingView,
  type Playable,
  type TextEncoding,
  type Writability,
  type CatalogStatus,
  type CreditLink,
  type LargeConfirm,
  type LargeTransferDetail,
  type PickReason,
  type SourceInfo,
  type CandidateView,
  type ChildArtReadView,
  type ChildDetailView,
  type ChildMedia,
  type ChildSkipWhy,
  type GameDetailsView,
  type RegionCertainty,
  type RegionVerdictView,
  type DedupeJobView,
  type DedupeOutcomeView,
  type DedupePlanView,
  type PlanLocationView,
  type DedupePlanViewWire,
  type DedupeProgressEvent,
  type DedupeReportView,
  type DedupeRequest,
  type DupGroupView,
  type ArtSeenView,
  type DumpFlagsView,
  MOD_CLASSES,
  type MemberFactsView,
  type MemberView,
  type TotalsView,
  type UnitRefView,
  type CredentialStatus,
  type FieldError,
  type ProfileInfo,
  type SettingsPatch,
  type DecisionIn,
  type DiscId,
  type ExtractEntry,
  type FoundTool,
  type Companion,
  type ItemNote,
  type FixedFolder,
  type GameRole,
  type GameLink,
  type AddonFormat,
  type AddonKind,
  type AddonLink,
  type EmulatorChoice,
  type EmulatorId,
  type HeaderFit,
  type LinkVia,
  type NotSupportedWhy,
  type TranslatedGameView,
  type TranslateNote,
  type UnlinkedWhy,
  type IdSource,
  type NotARom,
  type OrganizeItemKind,
  type PartKind,
  type TitleKind,
  type TitleSource,
  type TitleIdRef,
  type Transfer,
  type EntriesUpdated,
  type EntryView,
  type ChildView,
  type ChildArtMarks,
  type ChildOrigin,
  type FillRequest,
  type JobGap,
  type JobTotals,
  type PendingOf,
  type PlanCounts,
  type SourceAnswer,
  type IdentityView,
  type ItemErrorKind,
  type ArtPlaces,
  type CoversProgress,
  type JobHistoryItem,
  type MisplacedCovers,
  type MovedCovers,
  type JobItemView,
  type Ending,
  type JobProgressEvent,
  type Tally,
  type JobView,
  type LibraryView,
  type LocationView,
  type OtherCovers,
  type FolderProbe,
  type OrganizeItemOutcome,
  type LeftReason,
  type OrganizeCounts,
  type OrganizeDecision,
  type OrganizeItem,
  type OrganizeJobView,
  type OrganizeJobViewWire,
  type OrganizePlan,
  type OrganizePlanWire,
  type PlanWarning,
  type Playlist,
  type OrganizeReportWire,
  type OrganizeCountsWire,
  type OrganizePlanView,
  type OrganizePlanViewWire,
  type OrganizeProgressEvent,
  type OrganizeReport,
  type OrganizeRequest,
  type OrganizeUndoView,
  type OrganizeUndoViewWire,
  type OrganizeUndoReport,
  type ProfileView,
  type RecentLibrary,
  type ScanProgress,
  type SystemInfo,
  type SystemView,
  type UndoView,
  type UpdateCheck,
  type UpdateInstall,
  type UpdateOffer,
  type UpdateProgress,
  type Volume,
  type IntegrationState,
  type IntegrationNotice,
  type IntegrationProblem,
  type IntegrationTestResult,
  type IntegrationView,
  type ServiceCheck,
  type ServiceState,
  type ServiceStatus,
  type KeychainKind,
  type PlanSummary,
  type SearchSource,
  type SearchSummary,
  type SourceTrouble,
  type LinkId,
  GameSheetView,
  FieldValueView,
} from './types';

/** Compiles only when `K` lists every key of `T`. */
type AllKeys<T, K extends readonly (keyof T)[]> =
  Exclude<keyof T, K[number]> extends never ? K : never;

const VIEW_KEYS = [
  'generation',
  'root',
  'name',
  'profile',
  'systems',
  'entries',
  'warnings',
  'scan_ms',
  'loose_files',
  'revision_defaults',
  'library',
  'locations',
] as const;
const ENTRY_KEYS = [
  'id',
  'system',
  'rel_path',
  'dir',
  'name',
  'ext',
  'size',
  'mtime',
  'regions',
  'art',
  'location',
] as const;
/** Addon views D2: optional, left out by Rust when empty. */
const ENTRY_CONTENT_KEYS = [
  'children',
  'orphan',
  'orphan_of',
  'version_group',
  'revision',
  'demo',
  'version',
  'installed',
  'newer_elsewhere',
  'addons',
  'folder_root',
] as const;
/** Tanda 3.3: library mode only, left out in folder mode. */
const ENTRY_LIBRARY_KEYS = ['game_id', 'added'] as const;
const ENTRY_ALL_KEYS = [
  ...ENTRY_KEYS,
  ...ENTRY_LIBRARY_KEYS,
  ...ENTRY_CONTENT_KEYS,
] as const;
const CHILD_KEYS = [
  'index',
  'rel_path',
  'name',
  'role',
  'version',
  'size',
  'mtime',
  'art',
] as const;
const GAME_DETAILS_KEYS = [
  'request',
  'title_id',
  'product_code',
  'region',
  'latest',
  'latest_installed',
  'children',
] as const;
const REGION_VERDICT_KEYS = [
  'letter',
  'code',
  'region',
  'country',
  'certainty',
] as const;
const CHILD_DETAIL_KEYS = ['index', 'title_id', 'kind'] as const;
const CHILD_ART_READ_KEYS = ['job', 'written', 'skipped', 'children'] as const;
/** Every `SkipWhy` and `Certainty`, in Rust's order. */
const CHILD_SKIP_WHYS = [
  'key-material',
  'no-art-in-clear',
  'exists',
  'path-too-long',
  'read-only',
  'refused',
] as const;
const REGION_CERTAINTIES = ['certain', 'likely', 'unknown'] as const;
const _allChildSkipWhys: AllMembers<ChildSkipWhy, typeof CHILD_SKIP_WHYS> =
  CHILD_SKIP_WHYS;
const _allRegionCertainties: AllMembers<
  RegionCertainty,
  typeof REGION_CERTAINTIES
> = REGION_CERTAINTIES;
const CHILD_ART_KEYS = [
  'icon',
  'banner',
  'icon_origin',
  'banner_origin',
] as const;
const SYSTEM_KEYS = [
  'index',
  'folder',
  'dir',
  'system_id',
  'name',
  'roms',
  'location_dirs',
] as const;
const LOCATION_KEYS = [
  'index',
  'id',
  'label',
  'path',
  'main',
  'state',
  'read_at',
  'games',
  'loose_files',
  'writable',
  'other_covers',
  'misplaced',
  'new_catalogue',
] as const;
const MISPLACED_KEYS = [
  'profile',
  'games',
  'pictures',
  'left',
  'bytes',
  'from',
  'to',
  'more_folders',
  'fitted',
] as const;
const COVERS_MOVED_KEYS = [
  'job',
  'moved',
  'left',
  'cancelled',
  'stopped',
  'places',
] as const;
const COVERS_PROGRESS_KEYS = ['done', 'total'] as const;
const ART_PLACES_KEYS = ['entries', 'locations'] as const;
const OTHER_COVERS_KEYS = ['layout', 'name', 'games'] as const;
const PROFILE_KEYS = [
  'id',
  'name',
  'media',
  'detected',
  'evidence',
  'fitted',
  'gamelist',
] as const;
const PROGRESS_KEYS = [
  'generation',
  'done',
  'total',
  'folder',
  'roms',
] as const;
const RECENT_KEYS = [
  'path',
  'name',
  'profile_id',
  'roms',
  'opened_at',
  'available',
] as const;
const IDENTITY_KEYS = [
  'canonical',
  'method',
  'confidence',
  'title',
  'regions',
  'offline',
] as const;
const JOB_KEYS = [
  'id',
  'generation',
  'state',
  'progress',
  'paused',
  'plan',
  'decided',
  'skipped',
  'ready',
  'journals',
  'locations',
  'locations_written',
  'result',
  'error',
] as const;
const ITEM_KEYS = [
  'index',
  'entry_id',
  'folder',
  'name',
  'media',
  'action',
  'confidence',
  'note',
  'none_reason',
  'candidates',
  'replaces_existing',
  'decision',
  'outcome',
] as const;
const CANDIDATE_KEYS = [
  'index',
  'source',
  'name',
  'regions',
  'kind',
  'score',
  'confidence',
  'votes',
  'origin',
  'reason',
] as const;
/** Art slots D22: optional, left out by Rust when empty. */
const CANDIDATE_GALLERY_KEYS = [
  'has_thumb',
  'style',
  'size',
  'animated',
  'author',
  'language',
  'asset_id',
] as const;
const CANDIDATE_ALL_KEYS = [
  ...CANDIDATE_KEYS,
  ...CANDIDATE_GALLERY_KEYS,
] as const;
const ART_MARK_KEYS = ['cover', 'screenshot', 'title'] as const;
const ART_MARK_ALL_KEYS = [
  ...ART_MARK_KEYS,
  'cover-wide',
  'cover-square',
  'background',
  'logo',
  'icon',
  'marquee',
  'box-back',
  'box-spine',
  'box-3d',
  'physical',
  'bezel',
] as const;
const SGDB_GAME_KEYS = ['id', 'name', 'year', 'verified', 'current'] as const;
const JOB_PROGRESS_KEYS = [
  'job',
  'phase',
  'done',
  'total',
  'label',
  'asking',
  'tally',
  'landed',
  'troubles',
] as const;
const TALLY_KEYS = [
  'found',
  'not_searched',
  'filled',
  'replaced',
  'no_art',
  'failed',
] as const;
/** Every ending; one missing here or in the union fails to compile. */
const ENDINGS = {
  found: true,
  'found-partly': true,
  nothing: true,
  'not-searched': true,
  filled: true,
  replaced: true,
  'no-art': true,
  failed: true,
  kept: true,
} satisfies Record<Ending, true>;
const PLAN_SUMMARY_KEYS = [
  'totals',
  'per_system',
  'warnings',
  'troubles',
  'offline',
  'search',
] as const;
const SEARCH_KEYS = [
  'outcome',
  'sources',
  'catalogues',
  'not_searched',
  'not_offered',
] as const;
const SEARCH_SOURCE_KEYS = [
  'source',
  'answered',
  'trouble',
  'asked_at',
] as const;
const UPDATED_KEYS = ['generation', 'entries'] as const;
const UNDO_KEYS = ['job', 'removed', 'restored', 'kept', 'entries'] as const;
const HISTORY_KEYS = [
  'job',
  'root',
  'created_at',
  'entries',
  'complete',
  'undone',
  'kind',
  'undoable',
  'game',
  'group',
  'location',
  'moved',
  'reclaimed',
  'device',
] as const;
const UPDATE_OFFER_KEYS = ['version', 'notes', 'date'] as const;
const UPDATE_PROGRESS_KEYS = ['downloaded', 'total'] as const;
const UPDATE_INSTALL_KEYS = ['restart_required'] as const;
const VOLUME_KEYS = ['path', 'name'] as const;
const REQUEST_KEYS = [
  'entry_ids',
  'media',
  'strategy',
  'regions',
  'overwrite',
  'refresh_sources',
  'pending',
] as const;
const PENDING_KEYS = ['job', 'sources'] as const;
const PLAN_COUNTS_KEYS = ['auto', 'review', 'none', 'not_searched'] as const;
const JOB_TOTALS_KEYS = [
  'filled',
  'from',
  'replaced',
  'not_searched',
  'not_searched_in',
  'review',
  'failed',
  'no_art',
  'with_key',
  'not_offered',
  'skipped',
  'existing',
  'not_done',
  'covers',
] as const;
const JOB_GAP_KEYS = ['sources', 'count'] as const;
const SOURCE_ANSWER_KEYS = [
  'source',
  'answers',
  'trouble',
  'asked_at',
] as const;

const PROBE_KEYS = [
  'rom_like',
  'partial_downloads',
  'cloud_only',
  'sorted_folders',
  'writable',
  'broad_root',
  'truncated',
] as const;
const PLAN_VIEW_KEYS = ['plan_id', 'plan', 'drop_rest', 'rule_legs'] as const;
const PATH_CHECK_KEYS = [
  'found',
  'sampled',
  'accepted',
  'old_path',
  'new_path',
  'same_volume',
  'volume_label',
] as const;
const STRUCTURE_UNDO_KEYS = ['removed', 'kept'] as const;
const PLAN_KEYS = [
  'source_root',
  'target_root',
  'roms_dir',
  'layout',
  'mode',
  'names',
  'items',
  'counts',
  'sorted_folders',
  'deep_folders',
  'other_files',
  'warnings',
  'broad_root',
  'fat32',
  'move_allowed',
  'target_detected',
  'created_at',
  'duplicates',
  'set_aside_trash',
  'updates',
] as const;
/** Keys Rust leaves out of a plan with no duplicates step and no updates. */
const PLAN_OMITTED = ['duplicates', 'set_aside_trash', 'updates'] as const;
const ORGANIZE_ITEM_KEYS = [
  'id',
  'sources',
  'kind',
  'size',
  'fps',
  'target',
  'set_targets',
  'system_id',
  'folder',
  'confidence',
  'method',
  'why',
  'alternatives',
  'rename',
  'notes',
  'companions',
  'catalogue_name',
  'transfer',
  'disc',
  'action',
] as const;
/** `title_id` is left out of an item with no console title id. */
const CONSOLE_ITEM_KEYS = [...ORGANIZE_ITEM_KEYS, 'title_id'] as const;
/** `content_id` is left out of an item with no console content id. */
const CONTENT_ITEM_KEYS = [...CONSOLE_ITEM_KEYS, 'content_id'] as const;
const COUNTS_KEYS = [
  'roms',
  'systems',
  'auto',
  'review',
  'left',
  'junk',
  'other_files',
  'deep_folders',
  'bytes',
  'set_aside',
  'in_library',
] as const;
const ORGANIZE_PROGRESS_KEYS = ['plan_id', 'phase', 'done', 'total'] as const;
const EXTRACT_PROGRESS_KEYS = [
  ...ORGANIZE_PROGRESS_KEYS,
  'item',
  'bytes_done',
  'bytes_total',
  'entries_done',
  'entries_total',
] as const;
const EXTRACT_TRANSFER_KEYS = [
  'kind',
  'entries',
  'bytes',
  'archive_after',
  'source',
  'sheet_check',
  'm3u',
] as const;
const EXTRACT_ENTRY_KEYS = [
  'index',
  'name',
  'size',
  'crc32',
  'target',
] as const;
const DISC_KEYS = ['serials', 'disc_no', 'volume', 'source'] as const;
const FOUND_TOOL_KEYS = ['tool', 'version', 'path'] as const;
const ORGANIZE_JOB_KEYS = [
  'job',
  'plan_id',
  'state',
  'progress',
  'report',
  'target_root',
  'layout',
  'error',
] as const;
const ORGANIZE_REPORT_KEYS = [
  'job',
  'moved',
  'copied',
  'extracted',
  'skipped',
  'failed',
  'set_aside',
  'items',
  'paused',
  'pause_reason',
  'resumable_items',
  'extras_saved',
  'extras_unwritten',
  'originals_renamed',
] as const;
const DEDUPE_PLAN_KEYS = [
  'plan_id',
  'version',
  'root',
  'roms_dir',
  'quarantine',
  'same_volume',
  'removable',
  'profile_id',
  'groups',
  'unchanged',
  'not_roms',
  'unreadable',
  'no_catalogue',
  'chd_unread',
  'off_card_saves',
  'totals',
  'trash',
  'trash_available',
] as const;
const DUP_GROUP_KEYS = [
  'id',
  'system',
  'title',
  'keeper',
  'reason',
  'runner_up',
  'members',
  'action',
  'tie',
  'choice_dropped',
] as const;
const MEMBER_KEYS = [
  'id',
  'unit',
  'relation',
  'size',
  'travels',
  'stays',
  'dest',
  'catalogue_name',
  'serials',
  'confidence',
] as const;
const MEMBER_FACTS_KEYS = [
  'tags_from',
  'regions',
  'languages',
  'revision',
  'class',
  'flags',
  'flags_from',
  'modification',
  'modification_from',
  'other',
  'saves',
  'played',
  'art',
] as const;
const DUMP_FLAGS_KEYS = ['verified', 'bad', 'overdump', 'alternate'] as const;
const ART_SEEN_KEYS = ['media', 'path', 'size'] as const;
const UNIT_KEYS = [
  'primary',
  'files',
  'kind',
  'mtime_ns',
  'in_library',
] as const;
const TOTALS_KEYS = [
  'groups',
  'extras',
  'bytes',
  'conflicts',
  'by_system',
] as const;
const DEDUPE_PROGRESS_KEYS = ['plan_id', 'phase', 'done', 'total'] as const;
const DEDUPE_JOB_KEYS = [
  'job',
  'plan_id',
  'state',
  'progress',
  'report',
  'root',
  'quarantine',
  'trash',
  'error',
] as const;
const DEDUPE_REPORT_KEYS = [
  'job',
  'outcomes',
  'bytes_out',
  'art_left',
  'paused',
  'resumable',
  'notes',
] as const;
const DEDUPE_OUTCOME_KEYS = [
  'group',
  'member',
  'status',
  'to',
  'files',
] as const;
/** Rust leaves `brought` out when nothing had come from a device. */
const ORGANIZE_UNDO_KEYS = ['report', 'later_jobs'] as const;
const UNDO_REPORT_KEYS = [
  'job',
  'removed',
  'restored',
  'skipped_modified',
  'skipped_occupied',
  'dirs_removed',
  'dirs_kept',
  'archive_lost',
] as const;
const ORGANIZE_REQUEST_KEYS = [
  'source',
  'layout',
  'target',
  'flat',
  'mode',
  'names',
  'offline',
  'rescan',
  'duplicates',
  'game_folders',
  'emulators',
  'import',
  'drop',
] as const;
const LIBRARY_HOME_KEYS = [
  'library',
  'roots',
  'systems',
  'recent_imports',
  'suggestion',
] as const;
const LIBRARY_ROOT_KEYS = [
  'id',
  'label',
  'path',
  'state',
  'main',
  'games',
  'bytes',
  'last_scan_at',
  'candidates',
  'writable',
] as const;
const IMPORT_SUMMARY_KEYS = [
  'id',
  'mode',
  'status',
  'job',
  'root_id',
  'source',
  'counts',
  'started_at',
  'finished_at',
] as const;
const IMPORT_COUNTS_KEYS = [
  'copied',
  'moved',
  'in_library',
  'skipped',
  'failed',
] as const;
const LIBRARY_BACKUP_KEYS = ['name', 'created_at', 'bytes'] as const;

/** Compiles only when `K` lists every member of the union `T`. */
type AllMembers<T, K extends readonly T[]> =
  Exclude<T, K[number]> extends never ? K : never;

const ITEM_ERROR_KINDS = [
  'no-art',
  'network',
  'decode',
  'write-denied',
  'disk-full',
  'name-invalid',
  'outside-root',
  'volume-gone',
  'io',
] as const;

const checks: [string, readonly string[], object][] = [
  [
    'LibraryView',
    VIEW_KEYS satisfies AllKeys<LibraryView, typeof VIEW_KEYS>,
    // The library is left out of a folder opened as such.
    {
      ...sample.library_view,
      library: sample.library_root_ref,
    },
  ],
  [
    'LibraryHome',
    LIBRARY_HOME_KEYS satisfies AllKeys<LibraryHome, typeof LIBRARY_HOME_KEYS>,
    {
      ...sample.library_home,
      suggestion: sample.library_home_empty.suggestion,
    },
  ],
  [
    'LibraryRoot',
    LIBRARY_ROOT_KEYS satisfies AllKeys<LibraryRoot, typeof LIBRARY_ROOT_KEYS>,
    {
      ...sample.library_home.roots[0]!,
      candidates: sample.library_home.roots[2]!.candidates,
    },
  ],
  [
    'ImportSummary',
    IMPORT_SUMMARY_KEYS satisfies AllKeys<
      ImportSummary,
      typeof IMPORT_SUMMARY_KEYS
    >,
    sample.library_home.recent_imports[0]!,
  ],
  [
    'ImportCounts',
    IMPORT_COUNTS_KEYS satisfies AllKeys<
      ImportCounts,
      typeof IMPORT_COUNTS_KEYS
    >,
    sample.library_home.recent_imports[0]!.counts!,
  ],
  [
    'LibraryBackup',
    LIBRARY_BACKUP_KEYS satisfies AllKeys<
      LibraryBackup,
      typeof LIBRARY_BACKUP_KEYS
    >,
    sample.library_backup,
  ],
  ['EntryView', ENTRY_KEYS, sample.library_view.entries[0]!],
  [
    'EntryView with game content',
    ENTRY_ALL_KEYS satisfies AllKeys<EntryView, typeof ENTRY_ALL_KEYS>,
    Object.assign(
      {},
      ...sample.game_content_entries,
      sample.library_entry_with_game,
    ) as object,
  ],
  [
    'ChildView',
    CHILD_KEYS satisfies AllKeys<ChildView, typeof CHILD_KEYS>,
    sample.game_content_entries[0]!.children![0]!,
  ],
  [
    'ChildArtMarks',
    CHILD_ART_KEYS satisfies AllKeys<ChildArtMarks, typeof CHILD_ART_KEYS>,
    Object.assign({}, sample.game_content_entries[0]!.children![0]!.art, {
      banner_origin: 'user',
    }) as object,
  ],
  [
    'GameDetailsView',
    GAME_DETAILS_KEYS satisfies AllKeys<
      GameDetailsView,
      typeof GAME_DETAILS_KEYS
    >,
    sample.game_details,
  ],
  [
    'RegionVerdictView',
    REGION_VERDICT_KEYS satisfies AllKeys<
      RegionVerdictView,
      typeof REGION_VERDICT_KEYS
    >,
    sample.game_details.region,
  ],
  [
    'ChildDetailView',
    CHILD_DETAIL_KEYS satisfies AllKeys<
      ChildDetailView,
      typeof CHILD_DETAIL_KEYS
    >,
    sample.game_details.children[0]!,
  ],
  [
    'ChildArtReadView',
    CHILD_ART_READ_KEYS satisfies AllKeys<
      ChildArtReadView,
      typeof CHILD_ART_READ_KEYS
    >,
    sample.child_art_read,
  ],
  [
    'SystemView',
    SYSTEM_KEYS satisfies AllKeys<SystemView, typeof SYSTEM_KEYS>,
    sample.library_system_merged,
  ],
  [
    'LocationView',
    LOCATION_KEYS satisfies AllKeys<LocationView, typeof LOCATION_KEYS>,
    sample.library_location,
  ],
  [
    'OtherCovers',
    OTHER_COVERS_KEYS satisfies AllKeys<OtherCovers, typeof OTHER_COVERS_KEYS>,
    sample.library_location.other_covers,
  ],
  [
    'MisplacedCovers',
    MISPLACED_KEYS satisfies AllKeys<MisplacedCovers, typeof MISPLACED_KEYS>,
    sample.library_location.misplaced,
  ],
  [
    'MovedCovers',
    COVERS_MOVED_KEYS satisfies AllKeys<MovedCovers, typeof COVERS_MOVED_KEYS>,
    sample.covers_moved,
  ],
  [
    'ArtPlaces',
    ART_PLACES_KEYS satisfies AllKeys<ArtPlaces, typeof ART_PLACES_KEYS>,
    sample.covers_moved.places,
  ],
  [
    'CoversProgress',
    COVERS_PROGRESS_KEYS satisfies AllKeys<
      CoversProgress,
      typeof COVERS_PROGRESS_KEYS
    >,
    sample.covers_progress,
  ],
  [
    'ProfileView',
    PROFILE_KEYS satisfies AllKeys<ProfileView, typeof PROFILE_KEYS>,
    sample.library_view.profile,
  ],
  [
    'ScanProgress',
    PROGRESS_KEYS satisfies AllKeys<ScanProgress, typeof PROGRESS_KEYS>,
    sample.scan_progress,
  ],
  [
    'RecentLibrary',
    RECENT_KEYS satisfies AllKeys<RecentLibrary, typeof RECENT_KEYS>,
    sample.recent,
  ],
  [
    'IdentityView',
    IDENTITY_KEYS satisfies AllKeys<IdentityView, typeof IDENTITY_KEYS>,
    sample.identity,
  ],
  [
    'JobView',
    JOB_KEYS satisfies AllKeys<JobView, typeof JOB_KEYS>,
    sample.job_view,
  ],
  [
    'PlanSummary',
    PLAN_SUMMARY_KEYS satisfies AllKeys<PlanSummary, typeof PLAN_SUMMARY_KEYS>,
    sample.job_view.plan,
  ],
  [
    'PlanCounts',
    PLAN_COUNTS_KEYS satisfies AllKeys<PlanCounts, typeof PLAN_COUNTS_KEYS>,
    sample.job_view.plan.totals,
  ],
  [
    'JobTotals',
    JOB_TOTALS_KEYS satisfies AllKeys<JobTotals, typeof JOB_TOTALS_KEYS>,
    sample.job_view.result,
  ],
  [
    'JobGap',
    JOB_GAP_KEYS satisfies AllKeys<JobGap, typeof JOB_GAP_KEYS>,
    sample.job_view.result.not_searched[0]!,
  ],
  [
    'SourceAnswer',
    SOURCE_ANSWER_KEYS satisfies AllKeys<
      SourceAnswer,
      typeof SOURCE_ANSWER_KEYS
    >,
    sample.source_answer,
  ],
  [
    'SearchSummary',
    SEARCH_KEYS satisfies AllKeys<SearchSummary, typeof SEARCH_KEYS>,
    sample.job_view.plan.search,
  ],
  [
    'SearchSource',
    SEARCH_SOURCE_KEYS satisfies AllKeys<
      SearchSource,
      typeof SEARCH_SOURCE_KEYS
    >,
    sample.job_view.plan.search.sources[0]!,
  ],
  [
    'JobItemView',
    ITEM_KEYS satisfies AllKeys<JobItemView, typeof ITEM_KEYS>,
    sample.job_item,
  ],
  [
    'CandidateView',
    CANDIDATE_KEYS satisfies AllKeys<
      Omit<CandidateView, (typeof CANDIDATE_GALLERY_KEYS)[number]>,
      typeof CANDIDATE_KEYS
    >,
    sample.job_item.candidates[0]!,
  ],
  [
    'CandidateView (gallery)',
    CANDIDATE_ALL_KEYS satisfies AllKeys<
      CandidateView,
      typeof CANDIDATE_ALL_KEYS
    >,
    sample.gallery_candidate,
  ],
  [
    'ArtMarks (every slot)',
    ART_MARK_ALL_KEYS satisfies AllKeys<ArtMarks, typeof ART_MARK_ALL_KEYS>,
    sample.art_marks_all,
  ],
  ['ArtMarks (legacy)', ART_MARK_KEYS, sample.art_marks_legacy],
  [
    'SgdbGameView',
    SGDB_GAME_KEYS satisfies AllKeys<SgdbGameView, typeof SGDB_GAME_KEYS>,
    sample.sgdb_game,
  ],
  [
    'JobProgressEvent',
    JOB_PROGRESS_KEYS satisfies AllKeys<
      JobProgressEvent,
      typeof JOB_PROGRESS_KEYS
    >,
    sample.job_progress,
  ],
  [
    'Tally',
    TALLY_KEYS satisfies AllKeys<Tally, typeof TALLY_KEYS>,
    sample.job_progress.tally,
  ],
  [
    'EntriesUpdated',
    UPDATED_KEYS satisfies AllKeys<EntriesUpdated, typeof UPDATED_KEYS>,
    sample.entries_updated,
  ],
  [
    'UndoView',
    UNDO_KEYS satisfies AllKeys<UndoView, typeof UNDO_KEYS>,
    sample.undo,
  ],
  [
    'JobHistoryItem',
    HISTORY_KEYS satisfies AllKeys<JobHistoryItem, typeof HISTORY_KEYS>,
    // An Extras job names its game; other jobs leave `game` out. A job
    // of a library location names its group and location.
    {
      ...sample.history_item_extras,
      group: sample.history_item.group,
      location: sample.history_item.location,
      moved: sample.storage_moved,
      reclaimed: sample.organize_undo.later_jobs[0]!.reclaimed,
      device: sample.history_device,
    },
  ],
  [
    'PathCheck',
    PATH_CHECK_KEYS satisfies AllKeys<PathCheck, typeof PATH_CHECK_KEYS>,
    sample.path_check,
  ],
  [
    'StructureUndo',
    STRUCTURE_UNDO_KEYS satisfies AllKeys<
      StructureUndo,
      typeof STRUCTURE_UNDO_KEYS
    >,
    sample.structure_undo,
  ],
  [
    'UpdateOffer',
    UPDATE_OFFER_KEYS satisfies AllKeys<UpdateOffer, typeof UPDATE_OFFER_KEYS>,
    sample.update_check_available.offer,
  ],
  [
    'UpdateProgress',
    UPDATE_PROGRESS_KEYS satisfies AllKeys<
      UpdateProgress,
      typeof UPDATE_PROGRESS_KEYS
    >,
    sample.update_progress,
  ],
  [
    'UpdateInstall',
    UPDATE_INSTALL_KEYS satisfies AllKeys<
      UpdateInstall,
      typeof UPDATE_INSTALL_KEYS
    >,
    sample.update_install,
  ],
  [
    'Volume',
    VOLUME_KEYS satisfies AllKeys<Volume, typeof VOLUME_KEYS>,
    sample.volume,
  ],
  [
    'FolderProbe',
    PROBE_KEYS satisfies AllKeys<FolderProbe, typeof PROBE_KEYS>,
    sample.folder_probe,
  ],
  [
    'OrganizePlanView',
    PLAN_VIEW_KEYS satisfies AllKeys<OrganizePlanView, typeof PLAN_VIEW_KEYS>,
    sample.organize_plan_view,
  ],
  [
    'OrganizePlan',
    // `integration_notices` is optional and left out when empty; Rust
    // fills it once organise computes its notices (integrations plan IP-2).
    // `translated` is left out when no emulator lays out a game (mods
    // spec D16; its shape is pinned by `translated_game`).
    PLAN_KEYS satisfies AllKeys<
      Omit<OrganizePlan, 'integration_notices' | 'translated'>,
      typeof PLAN_KEYS
    >,
    {
      ...sample.organize_plan_view.plan,
      duplicates: [],
      set_aside_trash: true,
      updates: sample.organize_plan_updates,
    },
  ],
  [
    'OrganizeItem',
    ORGANIZE_ITEM_KEYS satisfies AllKeys<
      Omit<
        OrganizeItem,
        'title_id' | 'content_id' | 'playlist' | 'title_source' | 'game'
      >,
      typeof ORGANIZE_ITEM_KEYS
    >,
    sample.organize_plan_view.plan.items[0]!,
  ],
  [
    'OrganizeItem (game folder)',
    CONSOLE_ITEM_KEYS satisfies AllKeys<
      Omit<OrganizeItem, 'content_id' | 'playlist' | 'title_source' | 'game'>,
      typeof CONSOLE_ITEM_KEYS
    >,
    sample.organize_folder_item,
  ],
  [
    'OrganizeItem (content id)',
    CONTENT_ITEM_KEYS satisfies AllKeys<
      Omit<OrganizeItem, 'playlist' | 'title_source' | 'game'>,
      typeof CONTENT_ITEM_KEYS
    >,
    sample.organize_batch3_item,
  ],
  [
    'OrganizeCounts',
    COUNTS_KEYS satisfies AllKeys<OrganizeCounts, typeof COUNTS_KEYS>,
    sample.organize_counts_set_aside,
  ],
  [
    'OrganizeItem (set aside)',
    [...ORGANIZE_ITEM_KEYS, 'keeper', 'relation', 'reason', 'dest'],
    sample.organize_set_aside_item,
  ],
  [
    'OrganizeProgressEvent',
    ORGANIZE_PROGRESS_KEYS satisfies AllKeys<
      OrganizeProgressEvent,
      typeof ORGANIZE_PROGRESS_KEYS
    >,
    sample.organize_progress,
  ],
  [
    'OrganizeProgressEvent (extract)',
    EXTRACT_PROGRESS_KEYS satisfies AllKeys<
      Extract<OrganizeProgressEvent, { phase: 'extract' }>,
      typeof EXTRACT_PROGRESS_KEYS
    >,
    sample.organize_progress_extract,
  ],
  ['OrganizeItem (extract)', ORGANIZE_ITEM_KEYS, sample.organize_extract_item],
  [
    'Transfer (extract)',
    // `folder_game` is left out when false, as in this sample.
    EXTRACT_TRANSFER_KEYS satisfies AllKeys<
      Omit<Extract<Transfer, { kind: 'extract' }>, 'folder_game'>,
      typeof EXTRACT_TRANSFER_KEYS
    >,
    sample.organize_extract_item.transfer,
  ],
  [
    'ExtractEntry',
    EXTRACT_ENTRY_KEYS satisfies AllKeys<
      ExtractEntry,
      typeof EXTRACT_ENTRY_KEYS
    >,
    sample.organize_extract_item.transfer.entries[0]!,
  ],
  [
    'DiscId',
    DISC_KEYS satisfies AllKeys<DiscId, typeof DISC_KEYS>,
    sample.organize_extract_item.disc,
  ],
  [
    'FoundTool',
    FOUND_TOOL_KEYS satisfies AllKeys<FoundTool, typeof FOUND_TOOL_KEYS>,
    sample.settings_external_tools_found[0]!,
  ],
  [
    'OrganizeJobView',
    ORGANIZE_JOB_KEYS satisfies AllKeys<
      OrganizeJobView,
      typeof ORGANIZE_JOB_KEYS
    >,
    sample.organize_job,
  ],
  [
    'OrganizeReport',
    ORGANIZE_REPORT_KEYS satisfies AllKeys<
      OrganizeReport,
      typeof ORGANIZE_REPORT_KEYS
    >,
    {
      ...sample.organize_report_extracted,
      ...sample.organize_report_set_aside,
      ...sample.organize_report_extras,
    },
  ],
  [
    'DedupePlanView',
    // `locations` is left out for a plan of one folder.
    DEDUPE_PLAN_KEYS satisfies AllKeys<
      Omit<DedupePlanView, 'locations'>,
      typeof DEDUPE_PLAN_KEYS
    >,
    { ...sample.dedupe_plan_view, trash: false },
  ],
  [
    'DupGroupView',
    // `basis` is left out on a byte match (D19).
    DUP_GROUP_KEYS satisfies AllKeys<
      Omit<DupGroupView, 'basis'>,
      typeof DUP_GROUP_KEYS
    >,
    sample.dedupe_plan_view.groups[0]!,
  ],
  [
    'MemberView',
    // `gamelist`, `art_leaves` and `facts` are left out when there are none.
    MEMBER_KEYS satisfies AllKeys<
      Omit<MemberView, 'gamelist' | 'art_leaves' | 'facts'>,
      typeof MEMBER_KEYS
    >,
    sample.dedupe_plan_view.groups[0]!.members[1]!,
  ],
  [
    'MemberFactsView',
    // The sample keeper carries every fact.
    MEMBER_FACTS_KEYS satisfies AllKeys<
      MemberFactsView,
      typeof MEMBER_FACTS_KEYS
    >,
    sample.dedupe_plan_view.groups[0]!.members[0]!.facts!,
  ],
  [
    'DumpFlagsView',
    DUMP_FLAGS_KEYS satisfies AllKeys<DumpFlagsView, typeof DUMP_FLAGS_KEYS>,
    sample.dedupe_plan_view.groups[0]!.members[0]!.facts!.flags,
  ],
  [
    'ArtSeenView',
    ART_SEEN_KEYS satisfies AllKeys<ArtSeenView, typeof ART_SEEN_KEYS>,
    sample.dedupe_plan_view.groups[0]!.members[0]!.facts!.art[0]!,
  ],
  [
    'UnitRefView',
    // `mtimes_ns` is left out for a unit of one file, `holds_children`
    // when false (game folders D9).
    UNIT_KEYS satisfies AllKeys<
      Omit<UnitRefView, 'mtimes_ns' | 'holds_children'>,
      typeof UNIT_KEYS
    >,
    sample.dedupe_plan_view.groups[0]!.members[0]!.unit,
  ],
  [
    'TotalsView',
    TOTALS_KEYS satisfies AllKeys<TotalsView, typeof TOTALS_KEYS>,
    sample.dedupe_plan_view.totals,
  ],
  [
    'DedupeProgressEvent',
    DEDUPE_PROGRESS_KEYS satisfies AllKeys<
      DedupeProgressEvent,
      typeof DEDUPE_PROGRESS_KEYS
    >,
    sample.dedupe_progress,
  ],
  [
    'DedupeJobView',
    DEDUPE_JOB_KEYS satisfies AllKeys<DedupeJobView, typeof DEDUPE_JOB_KEYS>,
    sample.dedupe_job,
  ],
  [
    'DedupeReportView',
    DEDUPE_REPORT_KEYS satisfies AllKeys<
      DedupeReportView,
      typeof DEDUPE_REPORT_KEYS
    >,
    sample.dedupe_job.report,
  ],
  [
    'DedupeOutcomeView (quarantined)',
    DEDUPE_OUTCOME_KEYS satisfies AllKeys<
      Extract<DedupeOutcomeView, { status: 'quarantined' }>,
      typeof DEDUPE_OUTCOME_KEYS
    >,
    sample.dedupe_job.report.outcomes[0]!,
  ],
  [
    'OrganizeUndoView',
    ORGANIZE_UNDO_KEYS satisfies AllKeys<
      Omit<OrganizeUndoView, 'brought'>,
      typeof ORGANIZE_UNDO_KEYS
    >,
    sample.organize_undo,
  ],
  [
    'OrganizeUndoReport',
    UNDO_REPORT_KEYS satisfies AllKeys<
      OrganizeUndoReport,
      typeof UNDO_REPORT_KEYS
    >,
    sample.organize_undo_archive_lost,
  ],
  [
    'OrganizeRequest',
    ORGANIZE_REQUEST_KEYS satisfies AllKeys<
      OrganizeRequest,
      typeof ORGANIZE_REQUEST_KEYS
    >,
    {
      ...requests.organize_request,
      import: requests.organize_request_import.import,
      drop: requests.organize_request_drop.drop,
    },
  ],
  [
    'FillRequest',
    REQUEST_KEYS satisfies AllKeys<FillRequest, typeof REQUEST_KEYS>,
    requests.fill_request_all,
  ],
  [
    'PendingOf',
    PENDING_KEYS satisfies AllKeys<PendingOf, typeof PENDING_KEYS>,
    requests.fill_request_all.pending,
  ],
];

describe('wire contract', () => {
  it.each(checks)('%s keys match the Rust sample', (_name, keys, value) => {
    expect(Object.keys(value).sort()).toEqual([...keys].sort());
  });

  it('library views and errors use the Rust spellings (library spec §7.2)', () => {
    const home = sample.library_home as LibraryHome;
    expect(home.roots.map((r) => r.state)).toEqual([
      'online',
      'offline',
      'ambiguous',
    ]);
    // Optional fields are left out, never null.
    expect('candidates' in sample.library_home.roots[0]!).toBe(false);
    expect('suggestion' in sample.library_home).toBe(false);
    expect(sample.library_home_empty.library).toBeNull();
    const codes = sample.library_errors.map((e) => e.code);
    for (const code of codes) expect(ERROR_CODES).toContain(code);
    const corrupt = toBackendError(sample.library_errors[0]);
    expect(corrupt.code).toBe('library-corrupt');
    expect(corrupt.backup).toEqual({
      name: 'library-20261218-101500.sqlite3',
      created_at: 1_766_052_900,
    });
    expect(toBackendError(sample.library_errors[1]).backup).toBeUndefined();
    const newer = sample.library_errors
      .filter((e) => e.code === 'library-newer')
      .map(toBackendError);
    expect(newer.map((e) => e.backup?.name)).toEqual([
      'library-20261218-101500.sqlite3',
      undefined,
    ]);
    const invalid = toBackendError(
      sample.library_errors.find((e) => e.code === 'root-invalid'),
    );
    expect(invalid.detail).toBe('nested');
    const req: OrganizeRequest =
      requests.organize_request_import as OrganizeRequest;
    expect(req.import).toEqual({ root_id: '6f1c' });
  });

  it('«Almacenamiento» uses the Rust spellings (storage spec §6)', () => {
    const keys = (v: object) => Object.keys(v).sort();
    const storage = sample.storage_view as StorageView;
    expect(keys(storage)).toEqual([
      'games',
      'locations',
      'misplaced',
      'notices',
      'rules',
      'systems',
    ]);
    const [location] = storage.locations;
    expect(keys(location!)).toEqual([
      'disk',
      'disk_seen_at',
      'games',
      'games_bytes',
      'label',
      'other_bytes',
      'parts',
      'root',
      'shares_disk_with',
      'unmeasured',
      'writable',
    ] satisfies (keyof LocationStorage)[]);
    expect(location!.root.path).toBeNull();
    expect(sample.storage_parts).toEqual(STORAGE_PARTS);
    const preview = sample.storage_move_preview as MovePreview;
    expect([...new Set(preview.refused.map((r) => r.reason))].sort()).toEqual(
      [...MOVE_REFUSALS].sort(),
    );
    expect(preview.large?.huge[0]?.item).toBe(preview.legs[0]!.games[0]!.item);
    const reclaim = sample.storage_reclaim as ReclaimItem[];
    expect(reclaim.map((r) => r.kind)).toEqual(['old-update', 'demo']);
    expect(reclaim.map((r) => r.licences.length)).toEqual([0, 1]);
    const problems: LocationProblems = sample.storage_problems;
    expect(problems.missing[0]!.since).toBe(1_700_000_000);
    const plan: PlanLocationView = sample.storage_plan_location;
    expect(plan.label).toBe('TinyExt');
    const errors = (sample.storage_errors as unknown[]).map(toBackendError);
    expect(errors.map((e) => [e.code, e.detail, e.locationId])).toEqual([
      ['location-read-only', 'TinyExt', undefined],
      ['location-busy', 'TinyExt', undefined],
      ['disk-unconfirmed', '/Volumes/TinyExt/ROMs', undefined],
      ['disk-has-location', 'TinyExt', 'r1'],
    ]);
    expect(errors[3]!.locationPath).toBe('/Volumes/TinyExt/ROMs');
  });

  it('copying to a device uses the Rust spellings (devices spec §11.4)', () => {
    const keys = (v: object) => Object.keys(v).sort();
    const copy = sample.device_copy as {
      plan: DeviceCopyPlan;
      answers: DeviceCopyAnswer[];
      views: DeviceCopyView[];
      pauses: { kind: string }[];
      whys: string[];
      tasks: string[];
    };
    expect(copy.tasks).toEqual([...DEVICE_TASKS]);
    expect(keys(copy.plan)).toEqual([
      'large',
      'plan',
      'question',
      'token',
      'tried',
    ] satisfies (keyof DeviceCopyPlan)[]);
    const { plan } = copy.plan;
    expect(keys(plan.art)).toEqual([
      'covers',
      'none',
      'offered',
      'others',
      'taken',
      'without',
    ] satisfies (keyof PictureTally)[]);
    expect(keys(plan)).toEqual([
      'art',
      'bad_lists',
      'by_ra',
      'console_unseen',
      'games',
      'left',
      'lists',
      'never',
      'space',
      'stamp',
      'storage',
      'unsaved_lists',
    ] satisfies (keyof DeviceCopyPlan['plan'])[]);
    expect(keys(plan.games[0]!)).toEqual([
      'files',
      'game',
      'new_folder',
      'renamed',
      'system',
      'title',
      'warn',
    ] satisfies (keyof PlannedGame)[]);
    expect(plan.games[0]!.warn.map((w) => w.kind)).toEqual([
      'shows-not-known',
      'not-on-android',
      'extracted',
    ]);
    expect(plan.games[0]!.files[0]!.entry).toEqual({
      index: 0,
      name: 'Copper Fields.sfc',
      crc32: 7,
      packed: 1_048_576,
    } satisfies PlannedGame['files'][number]['entry']);
    expect(plan.left.map((l) => l.why.kind)).toEqual([...LEFT_OUT]);
    expect(keys(plan.never)).toEqual(['bios', 'licences', 'saves']);
    expect(keys(copy.plan.question!.face)).toEqual([
      'free',
      'games',
      'name',
      'total',
    ]);
    expect(keys(copy.plan.question!)).toEqual([
      'face',
      'nickname',
      'only_covers',
      'pictures',
      'sure',
      'task',
      'undo',
    ] satisfies (keyof DeviceCopyQuestion)[]);
    expect(keys(sample.devices_view.devices[0]!.job!)).toEqual([
      'done',
      'job',
      'not_begun',
      'of',
      'pictures',
      'pictures_left',
      'task',
      'undoing',
    ] satisfies (keyof DeviceJob)[]);
    expect(keys(sample.history_device)).toEqual([
      'games',
      'id',
      'nickname',
      'not_kept',
      'of',
      'pictures',
      'task',
      'undoing',
    ] satisfies (keyof DeviceHistory)[]);
    expect(copy.answers.map((a) => a.kind)).toEqual([
      'started',
      'expired',
      'ask',
      'not-done-here',
    ] satisfies DeviceCopyAnswer['kind'][]);
    expect(copy.views.map((v) => [v.kind, v.state])).toEqual([
      ['copy', 'running'],
      ['copy', 'finishing'],
      ['undo', 'ended'],
      ['copy', 'ended'],
    ]);
    expect(keys(copy.views[0]!)).toEqual([
      'both',
      'bytes',
      'end',
      'error',
      'game',
      'games',
      'id',
      'kind',
      'nickname',
      'state',
      'task',
      'title',
      'total',
    ] satisfies (keyof DeviceCopyView)[]);
    expect(keys(copy.views[2]!.end!)).toEqual([
      'bring',
      'change_pictures_failed',
      'changed',
      'done',
      'failed',
      'gone',
      'in_use',
      'job',
      'kept',
      'left',
      'library',
      'lists_failed',
      'lists_kept',
      'not_back',
      'not_kept',
      'not_kept_games',
      'not_taken',
      'of',
      'only_copy',
      'only_covers',
      'only_pictures',
      'partly',
      'paused',
      'pictures',
      'pictures_failed',
      'pictures_kept',
      'pictures_left',
      'stayed',
      'task',
      'waiting',
    ] satisfies (keyof DeviceCopyEnd)[]);
    expect(copy.pauses.map((p) => p.kind)).toEqual([...COPY_PAUSES]);
    expect(copy.whys).toEqual([...COPY_WHYS]);
    const go = requests.device_job satisfies DeviceJobRequest;
    expect(keys(go)).toEqual(['job', 'only_what_matches', 'token']);
  });

  it('taking games off a device uses the Rust spellings (devices spec §11.6)', () => {
    const keys = (v: object) => Object.keys(v).sort();
    const out = sample.device_out as unknown as {
      removal: DeviceRemoval;
      removal_answers: DeviceOutAnswer<DeviceRemoval>[];
      change: DeviceVersionChange;
      keep_whys: string[];
      out_whys: string[];
      back_whys: BackWhy[];
      kept: KeptCard[];
      emptied: EmptiedKept;
    };
    const { plan } = out.removal;
    expect(keys(out.removal)).toEqual(['plan', 'question', 'token']);
    expect(keys(plan)).toEqual([
      'computer_free',
      'counts',
      'frees',
      'games',
      'keeps',
      'left',
      'lists_stay',
      'may_keep',
      'stamp',
      'storage',
    ] satisfies (keyof DeviceRemovalPlan)[]);
    expect(keys(plan.counts)).toEqual(['compare', 'keep', 'only', 'same']);
    expect(plan.games.map((g) => g.sure.kind)).toEqual([
      'same',
      'compare',
      'keep',
    ]);
    expect(plan.games[0]!.stays.map((s) => s.kind)).toEqual([...STAYS]);
    expect(plan.left.map((l) => l.why.kind)).toEqual([...NOT_OUT]);
    expect(keys(plan.left[1]!.why)).toEqual(['count', 'kind', 'names']);
    expect(keys(plan.left[5]!.why)).toEqual(['bytes', 'kind']);
    expect(plan.lists_stay[0]).toEqual(['snes', 'unsaved-list']);
    expect(out.removal_answers.map((a) => a.kind)).toEqual([
      'started',
      'expired',
    ]);

    const change = out.change.plan;
    expect(keys(change)).toEqual([
      'changes',
      'left',
      'lists_stay',
      'stamp',
      'storage',
    ] satisfies (keyof DeviceChangePlan)[]);
    expect(change.changes.map((c) => c.order)).toEqual([
      { kind: 'both' },
      { kind: 'old-first', why: 'no-room' },
      { kind: 'old-first', why: 'same-folder' },
    ] satisfies ChangeOrder[]);
    expect(change.changes[0]!.other_format).toBe(false);
    expect(change.changes[0]!.new.files[0]!.to).toMatch(/Rev 1/);
    expect(change.left.map((l) => l.why.kind)).toEqual([
      'not-another',
      'out',
      'new',
      'no-room',
    ]);

    expect(out.keep_whys).toEqual([...KEEP_WHYS]);
    expect(out.out_whys).toEqual([...OUT_WHYS]);
    expect(
      out.back_whys.map((w) => (w.kind === 'new-stays' ? w.why : w.kind)),
    ).toEqual([...BACK_WHYS]);
    expect(keys(out.kept[0]!)).toEqual([
      'bytes',
      'created_at',
      'device',
      'games',
      'job',
      'lost',
      'nickname',
      'only_bytes',
      'paused',
      'undone',
      'unnamed',
    ] satisfies (keyof KeptCard)[]);
    expect(out.kept[0]!.games[0]!.only_copy).toBe(true);
    expect(keys(out.emptied)).toEqual(['bytes', 'files']);
    expect(requests.device_out_games satisfies DeviceOutGames).toBeTruthy();
    expect(keys(requests.device_out_filter)).toEqual(['except', 'filter']);
  });

  it('bringing games uses the Rust spellings (devices spec §9 and V36)', () => {
    const keys = (v: object) => Object.keys(v).sort();
    const bring = sample.device_bring as unknown as {
      view: DeviceImport;
      answers: (
        DeviceOutAnswer<DeviceImport> | { kind: 'kept' } | DeviceCopyAnswer
      )[];
      both: DeviceBothWays;
      copy: DeviceCopyView;
      pauses: { kind: string }[];
      not_started: string[];
      stays_here: string[];
      conflicts: string[];
      said: string[];
    };
    const { plan } = bring.view;
    expect(keys(bring.view)).toEqual(['plan', 'token']);
    expect(keys(plan)).toEqual([
      'bytes',
      'games',
      'large',
      'left',
      'places',
      'stays',
    ] satisfies (keyof BringList)[]);
    expect(keys(plan.games[0]!)).toEqual([
      'bytes',
      'files',
      'id',
      'incomplete',
      'is_parts',
      'may_need',
      'other_name',
      'root_id',
      'system',
      'title',
      'to',
    ] satisfies (keyof BringGame)[]);
    expect(plan.left.map((l) => l.why.kind)).toEqual([...NOT_BROUGHT]);
    expect(keys(plan.stays)).toEqual(['bios', 'licences', 'saves']);
    expect(keys(plan.places[0]!)).toEqual([
      'free',
      'label',
      'needed',
      'path',
      'root_id',
    ]);

    expect(bring.answers.map((a) => a.kind)).toEqual([
      'started',
      'expired',
      'kept',
      'ask-back',
    ]);
    const asked = bring.answers[3] as Extract<
      DeviceCopyAnswer,
      { kind: 'ask-back' }
    >;
    expect(keys(asked.question)).toEqual([
      'away',
      'games',
      'later',
      'nickname',
    ] satisfies (keyof BackQuestion)[]);

    expect(keys(bring.both)).toEqual([
      'bring',
      'conflicts',
      'copy',
      'dropped',
      'large',
      'other_covers',
      'question',
      'token',
      'tried',
    ] satisfies (keyof DeviceBothWays)[]);
    expect(keys(bring.both.conflicts[0]!)).toEqual([
      'answer',
      'conflict',
      'id',
      'library',
      'not_brought',
      'offers',
      'system',
      'title',
    ] satisfies (keyof DeviceConflict)[]);
    expect(bring.conflicts).toEqual([...CONFLICTS]);
    expect(bring.said).toEqual([...CONFLICT_ANSWERS]);

    expect(bring.copy).toMatchObject({ task: 'bring', both: true });
    const end = bring.copy.end!.bring!;
    expect(keys(end)).toEqual([
      'back',
      'done',
      'error',
      'had',
      'jobs',
      'later',
      'left',
      'library',
      'not_begun',
      'not_started',
      'of',
      'only_copies',
      'paused',
      'unread',
      'waiting',
    ] satisfies (keyof BringEnd)[]);
    expect(keys(end.only_copies[0]!)).toEqual(['files', 'id', 'title']);
    expect(keys(end.back!)).toEqual([
      'away',
      'gone',
      'kept',
      'nickname',
      'not_there',
      'unread',
      'waits',
    ] satisfies (keyof BroughtBack)[]);
    expect(bring.pauses.map((p) => p.kind)).toEqual([...BRING_PAUSES]);
    expect(bring.not_started).toEqual([...NOT_STARTED]);
    expect(bring.stays_here).toEqual([...STAYS_HERE]);

    expect(requests.device_bring_games satisfies DeviceBringGames).toBeTruthy();
    expect(keys(requests.device_bring_filter)).toEqual([
      'also_incomplete',
      'except',
      'filter',
      'other_name',
    ] satisfies (keyof DeviceBringGames)[]);
    const said = requests.device_both_answers;
    expect(keys(said)).toEqual([
      'of_game',
      'of_kind',
      'seen',
    ] satisfies (keyof BothAnswers)[]);
    expect(CONFLICTS).toContain(Object.keys(said.of_kind)[0]);
    expect(CONFLICT_ANSWERS).toContain(said.of_game.dg1);
  });

  it('«Dispositivos» uses the Rust spellings (devices spec §13)', () => {
    const keys = (v: object) => Object.keys(v).sort();
    const view = sample.devices_view as DevicesView;
    expect(keys(view)).toEqual(['devices', 'looks', 'volumes']);
    expect(view.devices.map((d) => d.state).sort()).toEqual(
      [...DEVICE_STATES].sort(),
    );
    expect(keys(view.devices[0]!)).toEqual([
      'answered',
      'card_file',
      'connected_since',
      'free',
      'games',
      'icon',
      'id',
      'job',
      'last_read_at',
      'nickname',
      'not_kept',
      'path',
      'places',
      'problem',
      'profile_id',
      'question',
      'skipped_links',
      'state',
      'systems',
      'total',
      'unknown_folders',
      'unread_files',
      'unread_library',
    ] satisfies (keyof DeviceCard)[]);
    expect(keys(view.devices[0]!.places[0]!)).toEqual([
      'emulator',
      'rel_path',
      'role',
    ] satisfies (keyof DevicePlace)[]);
    expect(keys(view.devices[0]!.systems[0]!)).toEqual([
      'accepted',
      'emulator',
      'folder',
      'system_id',
    ] satisfies (keyof DeviceSystem)[]);
    expect(keys(view.volumes[0]!)).toEqual([
      'boot',
      'games_first',
      'label',
      'path',
      'profile_id',
      'total',
    ] satisfies (keyof DeviceVolume)[]);
    const questions = sample.device_questions as DeviceQuestion[];
    expect(questions.map((q) => q.why)).toEqual([...QUESTION_WHYS]);
    const probe = sample.device_probe as DeviceProbe;
    expect(keys(probe)).toEqual([
      'android',
      'because',
      'boot',
      'card_file',
      'choices',
      'games',
      'looks_like_library',
      'name',
      'path',
      'places',
      'profile_ids',
      'read_only',
      'refused',
      'same_as',
      'same_profile',
      'systems',
      'unknown_folders',
    ] satisfies (keyof DeviceProbe)[]);
    expect(sample.device_markers).toEqual([...DEVICE_MARKERS]);
    const table = sample.device_rows as unknown as DeviceRows;
    expect(table.rows.map((r) => r.status)).toEqual([...DEVICE_STATUSES]);
    expect(new Set(table.rows.map((r) => r.proof))).toEqual(
      new Set([...DEVICE_PROOFS, null]),
    );
    expect(keys(table.rows[0]!)).toEqual([
      'all_updates',
      'alone',
      'also_on',
      'both',
      'brings',
      'by_user',
      'changed_both',
      'collection',
      'device',
      'for_ra',
      'from_card',
      'goes',
      'held_since',
      'instead',
      'library',
      'library_offline',
      'missing',
      'odd_sheet',
      'proof',
      'read_at',
      'status',
      'stays',
      'system_id',
      'unread_device',
      'unread_library',
      'was_in_library',
      'whole',
      'will',
    ] satisfies (keyof DeviceRow)[]);
    expect(new Set(table.rows.map((r) => r.goes))).toEqual(
      new Set(DEVICE_GOES),
    );
    expect(new Set(table.rows.map((r) => r.will))).toEqual(
      new Set(DEVICE_WILLS),
    );
    const item = table.rows.flatMap((r) => r.missing)[0]!;
    expect(keys(item)).toEqual([
      'bytes',
      'fit',
      'newest',
      'on_device',
      'part',
      'rel',
      'version',
    ] satisfies (keyof DeviceItem)[]);
    expect([item.part, item.fit]).toEqual(['dlc', { kind: 'goes' }]);
    const stay = table.rows.flatMap((r) => r.stays)[0]!;
    expect(stay.fit).toEqual({ kind: 'installed-in-emulator' });
    expect(Object.keys(table.stays).sort()).toEqual([...DEVICE_STAYS].sort());
    expect(keys(table)).toEqual([
      'all_updates',
      'brings',
      'chosen',
      'counts',
      'followed',
      'held',
      'lacking',
      'rows',
      'space',
      'stamp',
      'stays',
      'systems',
      'takeable',
      'to_copy',
      'to_decide',
      'to_update',
      'total',
      'with_each',
    ] satisfies (keyof DeviceRows)[]);
    expect(table.followed).toEqual([
      {
        id: 'c1',
        name: 'Para el tren',
        system_key: null,
        games: 12,
        unknown: 0,
        pending: false,
      },
      {
        id: 'c2',
        name: '',
        system_key: 'favorites',
        games: 0,
        unknown: 3,
        pending: true,
      },
    ] satisfies FollowedCollection[]);
    expect(
      table.rows.filter((r) => r.collection !== null).map((r) => r.goes),
    ).toEqual(['collection']);
    expect(keys(table.space)).toEqual([
      'adds',
      'art',
      'art_place',
      'free',
      'games',
      'need',
      'short_by',
      'sure',
      'systems',
      'total',
      'waiting',
    ] satisfies (keyof DeviceSpace)[]);
    expect(sample.device_art_places).toEqual([...DEVICE_ART_PLACES]);
    expect(sample.device_both).toEqual([...DEVICE_BOTH]);
    expect(sample.device_decided satisfies DecidedGames).toEqual({
      done: 3,
      left: 1,
      seen: '40',
    });
    expect(sample.device_picked satisfies PickedGames).toEqual({
      games: 38,
      freed: 2,
      refused: 1,
      kept_own: 3,
      to_copy: 30,
      to_update: 2,
      waiting: 4,
      stays: table.stays,
      all_updates: 1,
      seen: null,
    });
    const on = sample.games_on_devices satisfies OnDevicesView;
    expect(keys(on.devices[0]!)).toEqual([
      'icon',
      'id',
      'maybe',
      'nickname',
      'on',
      'read',
      'skipped_links',
      'unknown_folders',
    ]);
    const overview = sample.devices_overview as unknown as OverviewPage;
    expect(keys(overview)).toEqual([
      'devices',
      'rows',
      'systems',
      'token',
      'total',
    ]);
    expect(keys(overview.devices[0]!)).toEqual([
      'icon',
      'id',
      'last_read_at',
      'maybe',
      'nickname',
      'off',
      'skipped_links',
      'unknown_folders',
      'unsettled',
    ]);
    expect(keys(overview.rows[0]!)).toEqual([
      'cells',
      'device_game',
      'game',
      'system_id',
      'title',
    ]);
    expect(sample.overview_cells).toEqual(OVERVIEW_CELLS);
    const sheet = sample.game_on_devices as unknown as GameOnDevice[];
    expect(keys(sheet[0]!)).toEqual([
      'alone',
      'art_place',
      'by',
      'collection',
      'device_id',
      'goes',
      'gone',
      'held_since',
      'instead',
      'items',
      'mods_away',
      'nickname',
      'own',
      'parts',
      'system_id',
      'system_says',
      'there',
      'unsure',
      'will',
    ] satisfies (keyof GameOnDevice)[]);
    expect(sheet[0]!.by).toEqual({ name: '', system_key: 'favorites' });
    const draft = sample.device_draft_space as unknown as DeviceDraftSpace;
    expect(keys(draft)).toEqual(
      [...keys(table.space), 'others' satisfies keyof DeviceDraftSpace].sort(),
    );
    expect(draft.others).toBe(38);
    const answers = sample.device_rules as unknown as DeviceAnswers;
    expect(keys(answers)).toEqual([
      'emulators',
      'own',
      'parts',
      'prefer_ra',
      'systems',
      'take_all',
    ] satisfies (keyof DeviceAnswers)[]);
    expect(
      answers.systems[0] satisfies DeviceSystemAnswers | undefined,
    ).toEqual({
      system_id: 'switch',
      games: 12,
      goes: false,
      parts: [
        {
          part: 'updates',
          take: 'no',
          from: 'system',
          games: 3,
          why: 'no-emulator',
        },
      ],
      own: [['updates', 'no']],
    });
    expect(answers.own[0] satisfies DeviceOwnAnswer | undefined).toEqual({
      id: 'g1',
      title: 'A',
      system_id: 'gba',
      refused: false,
      parts: [['dlc', 'no']],
      items: 2,
    });
    expect(
      answers.emulators[0] satisfies DeviceSystemEmulator | undefined,
    ).toEqual({
      system_id: 'switch',
      said: null,
      may_be: [['eden', 'Eden']],
      games: 3,
    });
    const offers = sample.device_templates as unknown as DeviceTemplates;
    expect(offers.exceptions).toEqual({ systems: ['gba'], games: 2 });
    expect(offers.templates[0] satisfies DeviceTemplate | undefined).toEqual({
      id: 'small-card',
      name: 'Small card',
      built_in: true,
      parts: [['dlc', 'no']],
      changes: [{ part: 'dlc', before: 'all', after: 'no' }],
    });
    const panel = sample.device_choice as unknown as DeviceChoice;
    expect(keys(panel)).toEqual([
      'art_place',
      'games',
      'normal',
      'off',
      'systems',
    ] satisfies (keyof DeviceChoice)[]);
    expect(panel.systems).toEqual([['gba', [['dlc', 'no']]]]);
    expect(keys(panel.games[0]!)).toEqual([
      'art',
      'art_bytes',
      'bytes',
      'goes',
      'id',
      'items',
      'own',
      'stays',
      'sure_newest',
      'system_id',
      'there',
      'title',
    ] satisfies (keyof DeviceChoiceGame)[]);
    expect(keys(panel.games[0]!.items[0]!)).toEqual([
      'bytes',
      'fit',
      'newest',
      'on_device',
      'part',
      'rel',
      'take',
      'version',
    ] satisfies (keyof DeviceChoiceItem)[]);
    expect(panel.normal.map(([, r]) => r.from)).toEqual([...DEVICE_FROM]);
    expect(keys(requests.device_draft)).toEqual([
      'all',
      'games',
      'keep',
      'next',
      'own',
    ] satisfies (keyof DeviceDraft)[]);
    expect(keys(table.rows[0]!.library!)).toEqual([
      'bytes',
      'files',
      'format',
      'id',
      'incomplete',
      'rel_path',
      'title',
    ] satisfies (keyof DeviceRowSide)[]);
    expect(table.systems).toEqual([['gba', table.total]]);
    const events = sample.device_read_events as DeviceReadEvent[];
    expect(events.map((e) => e.finished)).toEqual([false, true]);
    expect(toBackendError(events[1]!.error).code).toBe('device-not-connected');
    expect(sample.device_steps).toEqual([...DEVICE_STEPS]);
    expect(sample.device_answers).toEqual([...DEVICE_ANSWERS]);
    expect(requests.device_answers).toEqual([...DEVICE_ANSWERS]);
    const errors = (sample.device_errors as unknown[]).map(toBackendError);
    expect(errors.map((e) => [e.code, e.detail])).toEqual([
      ['device-not-connected', undefined],
      ['device-needs-answer', undefined],
      ['device-incomplete', undefined],
      ['device-changed', undefined],
      ['device-is-library', undefined],
      ['device-not-allowed', 'home'],
      ['device-bad-folder', '../PS1'],
      ['device-many-missing', undefined],
      ['device-card-file', 'read-only'],
      ['device-choice-changed', undefined],
      ['device-template-exists', undefined],
      ['device-read-only', undefined],
      ['device-job-waiting', undefined],
      ['device-list-lost', undefined],
      ['device-was-undoing', undefined],
      ['device-in-use', 'Finder'],
      ['device-not-ejected', undefined],
      ['device-disk-stays', 'library'],
    ]);
    expect(sample.device_decisions).toEqual([...DEVICE_DECISIONS]);
    const files = sample.device_card_files as CardFile[];
    expect(keys(files[0]!)).toEqual([
      'bytes',
      'examples',
      'problem',
      'state',
      'want',
      'written_at',
    ] satisfies (keyof CardFile)[]);
    expect(new Set(files.map((f) => f.state))).toEqual(
      new Set([...CARD_STATES, null]),
    );
    expect(new Set(files.map((f) => f.want))).toEqual(new Set(CARD_WANTS));
    expect(sample.device_card_file_actions).toEqual([...CARD_FILE_ACTIONS]);
    expect(requests.device_card_file_actions).toEqual([...CARD_FILE_ACTIONS]);
    expect(requests.device_add satisfies AddDevice).toBeTruthy();
    expect(requests.device_update satisfies DeviceChange).toBeTruthy();
    expect(requests.device_rows_query as DeviceRowsQuery).toBeTruthy();
    const only = (requests.devices_overview_queries as OverviewQuery[]).map(
      (q) => q.only,
    );
    expect(only).toEqual([
      'all',
      { in: 'd1' },
      'nowhere',
      'only-on-devices',
      'different',
    ]);
    expect(requests.device_todos).toEqual([...DEVICE_TODOS]);
    expect(requests.device_pick_games as PickGames).toBeTruthy();
    expect(requests.device_pick_filter as PickGames).toBeTruthy();
    expect(requests.device_decide_games as DecideGames).toBeTruthy();
    expect(requests.device_decide_filter as DecideGames).toBeTruthy();
  });

  it('the game panel answers use the Rust spellings (part C D3, D11)', () => {
    const details = sample.game_details as GameDetailsView;
    expect(details.region).toEqual({
      letter: 'S',
      code: 'CTR-P-AXXS',
      region: 'europe',
      country: 'spain',
      certainty: 'certain',
    });
    expect(details.latest).toEqual({ version: '1.3.0', source: 'title-db' });
    expect(details.children[1]).toEqual({ index: 1 });
    // Optional fields are left out, never null.
    expect(sample.game_details_bare).toEqual({ request: 5, children: [] });
    expect(Object.keys(sample.child_art_read_nothing).sort()).toEqual([
      'children',
      'skipped',
      'written',
    ]);
    const read = sample.child_art_read as ChildArtReadView;
    expect(read.skipped).toEqual([{ index: 1, why: 'no-art-in-clear' }]);
    expect(sample.child_skip_reasons).toEqual([...CHILD_SKIP_WHYS]);
    expect(sample.region_certainties).toEqual([...REGION_CERTAINTIES]);
    expect(toBackendError(sample.unknown_child).code).toBe('unknown-child');
    const slots = requests.child_media as ChildMedia[];
    expect(slots).toEqual(['icon', 'banner'] satisfies ChildMedia[]);
  });

  it('game content uses the Rust spellings and ids (addon views D2)', () => {
    const [game, orphan, demo] = sample.game_content_entries as EntryView[];
    expect(game!.children!.map((c) => [c.index, c.role, c.version])).toEqual([
      [1, 'update', '1.0.2'],
      [0, 'dlc', undefined],
    ]);
    expect(game!.children![0]!.art).toEqual({
      icon: true,
      banner: false,
      icon_origin: 'package',
    });
    expect(game!.addons).toEqual({
      mods: 1,
      cheats: 2,
      extras: 3,
      saves: 0,
      capped: true,
    });
    expect(game!.newer_elsewhere).toEqual({
      entry: orphan!.id,
      version: '1.3.0',
    });
    expect(orphan!.orphan).toBe('update');
    expect(orphan!.orphan_of).toBe(game!.id);
    expect(demo!.demo).toEqual({ of: game!.id, of_name: game!.name });
    const origins: ChildOrigin[] = [
      'package',
      'screenscraper',
      'steamgriddb',
      'user',
    ];
    expect(origins).toHaveLength(4);
    // A plain retro entry carries none of the content fields.
    const plain = sample.library_view.entries[0]!;
    for (const key of ENTRY_CONTENT_KEYS) expect(plain).not.toHaveProperty(key);
    // Round trip: the wire value reads back unchanged.
    expect(JSON.parse(JSON.stringify(game))).toEqual(
      sample.game_content_entries[0],
    );
  });

  it('art marks and media use the Rust spellings', () => {
    expect(sample.library_view.entries[0]!.art).toEqual({
      cover: 'present',
      screenshot: 'unsupported',
      title: 'unsupported',
    });
    expect(sample.library_view.profile.media).toEqual(['cover']);
  });

  it('job payloads use the Rust spellings', () => {
    // A fill across locations paused because a drive left names it
    // (library A.2 D56).
    expect(sample.job_view.paused.kind).toBe('volume');
    expect(sample.job_view.paused.location).toEqual({
      id: 'loc-tiny',
      label: 'TinyExt',
    });
    expect(sample.job_view.locations.map((l) => l.state)).toEqual([
      'done',
      'paused',
    ]);
    expect(sample.job_view.plan.offline).toEqual([
      { id: 'loc-card', label: 'CARD', entries: 12 },
    ]);
    expect(sample.job_item.decision).toEqual({ choice: 'pick', candidate: 0 });
    expect(sample.job_item.outcome.error).toBe('write-denied');
    expect(sample.job_progress.landed).toEqual(Object.keys(ENDINGS));
    expect(sample.item_error_kinds).toEqual([
      ...(ITEM_ERROR_KINDS satisfies AllMembers<
        ItemErrorKind,
        typeof ITEM_ERROR_KINDS
      >),
    ]);
    const decisions = requests.decisions as DecisionIn[];
    expect(decisions[1]).toEqual({ index: 1, choice: 'pick', candidate: 2 });
    expect(requests.item_filters).toEqual(['all', 'auto', 'review', 'failed']);
  });
});

describe('update contract', () => {
  it('update checks use the Rust tags and keys', () => {
    const checks: UpdateCheck[] = [
      sample.update_check_available as UpdateCheck,
      sample.update_check_up_to_date as UpdateCheck,
      sample.update_check_skipped as UpdateCheck,
    ];
    expect(checks.map((c) => c.kind)).toEqual([
      'available',
      'up-to-date',
      'skipped',
    ]);
    expect(Object.keys(sample.update_check_available).sort()).toEqual([
      'current',
      'kind',
      'offer',
    ]);
    expect(Object.keys(sample.update_check_up_to_date).sort()).toEqual([
      'current',
      'kind',
      'latest',
    ]);
    expect(Object.keys(sample.update_check_skipped)).toEqual(['kind']);
  });
});

describe('settings contract', () => {
  it('the UI defaults and ranges are the Rust ones', () => {
    expect(DEFAULT_SETTINGS).toEqual(sample.settings);
    expect(RANGES).toEqual(sample.ranges);
    expect(BUILTIN_LAYOUTS).toEqual(
      sample.builtin_profiles.map((p) => p.profile.id),
    );
  });
  it('error and status samples have the TS shapes', () => {
    const e: FieldError = sample.field_error as FieldError;
    expect(Object.keys(e).sort()).toEqual(['code', 'field', 'max', 'min']);
    const st: CredentialStatus = sample.credential_status as CredentialStatus;
    expect(Object.keys(st.set).sort()).toEqual([...CREDENTIAL_KEYS].sort());
    const info: ProfileInfo = sample.profile_info as ProfileInfo;
    expect(Object.keys(info).sort()).toEqual([
      'builtin',
      'mirror_subdirs',
      'profile',
    ]);
    expect(Object.keys(sample.settings_view_meta).sort()).toEqual([
      'backup',
      'fixed',
      'notice',
    ]);
    expect(Object.keys(sample.profile_preview).sort()).toEqual([
      'errors',
      'paths',
    ]);
  });
  it('source info, key checks and pick reasons match Rust', () => {
    const info: SourceInfo = sample.source_info as SourceInfo;
    expect(Object.keys(info).sort()).toEqual(['built', 'id', 'needs', 'ready']);
    expect(sample.key_checks).toEqual([...KEY_CHECKS]);
    const reasons = sample.pick_reasons as PickReason[];
    expect(reasons.map((r) => r.why)).toEqual([
      'only',
      'consensus',
      'source-order',
      'embedded-first',
      'region',
      'user',
    ]);
  });
  it('the mock built-in profiles are the Rust ones', () => {
    expect(MOCK_BUILTIN_PROFILES).toEqual(sample.builtin_profiles);
  });
  it('requests use the Rust spellings', () => {
    const patch: SettingsPatch = requests.settings_patch as SettingsPatch;
    expect(patch.safety?.backup_dir).toBeNull();
    expect(patch.organize?.game_folders).toEqual({
      'coverly-library': false,
      'anbernic-stock': null,
    });
    expect(requests.credential_keys).toEqual([...CREDENTIAL_KEYS]);
  });
});

describe('organise contract', () => {
  const plan = sample.organize_plan_view.plan as OrganizePlanWire;

  it('plan items use the Rust tags', () => {
    expect(plan.items.map((i) => i.action)).toEqual(['auto', 'review', 'left']);
    const left = plan.items[2]!;
    const reason: LeftReason | null =
      left.action === 'left' ? left.reason : null;
    expect(reason).toEqual({ kind: 'partial-download' });
    expect(plan.items[0]!.rename).toEqual({
      kind: 'collision',
      name: 'Tetris Worlds (USA) (2).zip',
    });
    expect(plan.items[0]!.why[0]!.kind).toBe('hash');
    expect(plan.items[1]!.alternatives).toEqual([['gbc', 0.25]]);
    expect(plan.items[1]!.notes).toEqual([
      { kind: 'no-folder-on-device', folder: 'GB' },
    ]);
    expect(plan.warnings).toEqual([
      { kind: 'catalogue-missing', system: 'gb' },
    ]);
  });

  it('job views, outcomes and undo use the Rust spellings', () => {
    const job = sample.organize_job as OrganizeJobViewWire;
    const outcomes: OrganizeItemOutcome[] = job.report!.items;
    expect(outcomes.map((o) => o.status)).toEqual(['moved', 'skipped']);
    expect(outcomes[1]).toMatchObject({ reason: 'not-decided' });
    expect(job.report).toMatchObject({
      paused: 'volume',
      pause_reason: 'disk-full',
    });
    expect((sample.organize_job_applying as OrganizeJobView).progress).toEqual(
      sample.organize_progress,
    );
    const failed = sample.organize_job_failed as OrganizeJobView;
    expect(failed.error).toEqual({ code: 'no-space', detail: '8473027/1000' });
    const undo = sample.organize_undo as OrganizeUndoViewWire;
    expect(undo.later_jobs[0]!.kind).toBe('fill');
  });

  it('Rust leaves zero extractions and no lost archive out of the JSON', () => {
    const omitted = (keys: readonly string[], ...out: string[]) =>
      keys.filter((k) => !out.includes(k)).sort();
    expect(Object.keys(sample.organize_job.report).sort()).toEqual(
      omitted(
        ORGANIZE_REPORT_KEYS,
        'extracted',
        'set_aside',
        'extras_saved',
        'extras_unwritten',
        'originals_renamed',
      ),
    );
    expect(Object.keys(sample.organize_undo.report[0]!).sort()).toEqual(
      omitted(UNDO_REPORT_KEYS, 'archive_lost', 'dirs_kept'),
    );
    expect(Object.keys(sample.organize_plan_view.plan).sort()).toEqual(
      omitted(PLAN_KEYS, ...PLAN_OMITTED),
    );
    expect(Object.keys(sample.organize_plan_view.plan.counts).sort()).toEqual(
      omitted(COUNTS_KEYS, 'set_aside', 'in_library'),
    );
  });

  it('extract items, disc ids and progress use the Rust spellings', () => {
    const item = sample.organize_extract_item as OrganizeItem;
    expect(item.kind).toBe('archive');
    expect(item.transfer).toMatchObject({
      kind: 'extract',
      bytes: 405_749_493,
      archive_after: 'trash',
      source: { kind: 'builtin' },
      sheet_check: 'read',
      m3u: null,
    });
    const notes: ItemNote[] = item.notes;
    expect(notes).toEqual([
      { kind: 'container-mismatch', ext: 'zip', actual: '7z' },
    ]);
    const disc: DiscId | null = item.disc;
    expect(disc).toEqual({
      serials: ['SLUS-00862'],
      disc_no: null,
      volume: null,
      source: 'system-cnf',
    });
    const progress = sample.organize_progress_extract as OrganizeProgressEvent;
    expect(progress.phase).toBe('extract');
    if (progress.phase === 'extract') {
      expect([
        progress.item,
        progress.bytes_done,
        progress.bytes_total,
        progress.entries_done,
        progress.entries_total,
      ]).toEqual([3, 104_857_600, 405_749_493, 4, 12]);
    }
    const report = sample.organize_report_extracted as OrganizeReportWire;
    expect(report.extracted).toBe(1);
    expect(report.items.map((o) => o.status)).toEqual(['extracted-kept']);
    const undo = sample.organize_undo_archive_lost as OrganizeUndoReport;
    expect(undo.archive_lost).toEqual([
      '/Users/me/ROMs-Downloaded/Next Tetris, The.zip',
    ]);
    const tools: FoundTool[] =
      sample.settings_external_tools_found as FoundTool[];
    expect(tools.map((t) => t.tool)).toEqual(['seven-zip']);
  });

  it('the new left reasons and notes type-check with the Rust fields', () => {
    const reasons: LeftReason[] = [
      { kind: 'unsupported-archive', format: 'rar', need: 'unrar' },
      { kind: 'encrypted-archive' },
      { kind: 'archive-needs-memory', mib: 1536 },
      { kind: 'archive-too-big', entries: 20_000, bytes: null },
      { kind: 'multi-volume-archive', parts: 2 },
      { kind: 'unsafe-archive-entry', name: '../x.bin', why: 'dot-dot' },
      { kind: 'set-unsafe-name', name: 'a:b.bin' },
      { kind: 'path-too-long' },
      { kind: 'nested-archive' },
      { kind: 'repack-arcade' },
      { kind: 'folder-full', folder: 'PS' },
      { kind: 'unsafe-target' },
    ];
    const notes: ItemNote[] = [
      { kind: 'twin-sheets', kept: ['a.cue', 'a.gdi'] },
      { kind: 'no-stored-checksum' },
      { kind: 'archive-not-fully-read' },
      { kind: 'archive-kept-leftovers', count: 2, examples: ['readme.txt'] },
      { kind: 'sheet-not-read-yet' },
      { kind: 'multi-rom-extract', count: 3 },
    ];
    expect(reasons).toHaveLength(12);
    expect(notes).toHaveLength(6);
  });

  it('requests, decisions and organise errors match Rust', () => {
    const bare: OrganizeRequest = requests.organize_request_bare;
    expect(bare).toEqual({ source: '/Users/me/ROMs-Downloaded' });
    const decisions = requests.organize_decisions as OrganizeDecision[];
    expect(decisions.map((d) => d.choice)).toEqual([
      'accept',
      'assign',
      'leave',
    ]);
    for (const e of [...sample.organize_errors, ...sample.dedupe_errors]) {
      expect(ERROR_CODES).toContain(e.code);
    }
    expect(ERROR_CODES).toContain('cancelled');
    // The size gate's numbers travel as data (spec D23).
    const large = toBackendError(
      sample.organize_errors.find((e) => e.code === 'large-transfer'),
    );
    const detail: LargeTransferDetail | undefined = large.largeTransfer;
    expect(detail).toEqual({
      bytes: 187_420_000_000,
      items: 3,
      copies: true,
      free: 412_100_000_000,
      volume: 'TinyExt',
      huge: [
        {
          item: 4,
          name: 'CUSA00900',
          system: 'ps4',
          bytes: 61_000_000_000,
          extract: false,
          followers: [5],
        },
      ],
      rest: 126_420_000_000,
    });
    // What the answers send back (adjustments D16).
    const confirm: LargeConfirm = requests.organize_confirm;
    expect(confirm).toEqual({ bytes: 126_420_000_000, items: [4, 7] });
  });
});

describe('duplicates contract', () => {
  it('contract_round_trip', () => {
    // Requests: what the webview sends reads in Rust (rust_reads_the_shared_dedupe_requests).
    const full: DedupeRequest = requests.dedupe_request as DedupeRequest;
    expect(full.quarantine).toEqual({
      kind: 'folder',
      path: '/Users/me/Duplicados',
    });
    const bare: DedupeRequest = requests.dedupe_request_bare;
    expect(bare).toEqual({});
    const trash = requests.dedupe_request_trash as DedupeRequest;
    expect(trash.quarantine).toEqual({ kind: 'trash' });

    // Views: Rust leaves `trash` out of a plan made for the quarantine.
    const wire = sample.dedupe_plan_view as unknown as DedupePlanViewWire;
    expect('trash' in wire).toBe(false);
    expect(wire.trash_available).toBe(false);
    expect(wire.groups[0]!.reason).toEqual({
      kind: 'catalogue-name',
      name: 'Tetris Worlds (USA)',
    });
    const progress: DedupeProgressEvent[] = [
      sample.dedupe_progress as DedupeProgressEvent,
      sample.dedupe_progress_apply as DedupeProgressEvent,
    ];
    expect(progress.map((p) => p.phase)).toEqual(['fingerprints', 'apply']);

    const job = sample.dedupe_job as DedupeJobView;
    expect(job.report!.outcomes.map((o) => o.status)).toEqual([
      'quarantined',
      'skipped',
    ]);
    const skipped = job.report!.outcomes[1]!;
    expect(skipped.status === 'skipped' && skipped.reason).toEqual({
      kind: 'conflict',
    });
    expect((sample.dedupe_job_applying as DedupeJobView).progress).toEqual(
      sample.dedupe_progress_apply,
    );
    expect((sample.dedupe_job_failed as DedupeJobView).error).toEqual({
      code: 'no-space',
      detail: '4194304/1000',
    });
    for (const e of sample.dedupe_errors) expect(ERROR_CODES).toContain(e.code);

    // Facts: a member without any is written without the key.
    const [keeper, extra] = wire.groups[0]!.members;
    expect('facts' in extra!).toBe(false);
    const facts: MemberFactsView = keeper!.facts!;
    expect(facts.tags_from).toBe('catalogue');
    expect(facts.flags_from).toBe('file-name');
    expect(facts.regions).toEqual(['usa']);
    expect(facts.class).toBe('beta');
    expect(MOD_CLASSES).toContain(facts.modification);
    expect(facts.saves).toEqual({ count: 1, last_ns: 1700000050000000000 });
    expect(facts.played).toEqual({ count: 4, last: '20260102T101010' });
    expect(facts.art![0]!.media).toBe('cover');
  });

  it('organise set-aside items, in-library reasons and counts use the Rust spellings', () => {
    const item = sample.organize_set_aside_item as OrganizeItem;
    expect(item.action).toBe('set-aside');
    if (item.action === 'set-aside') {
      expect(item.keeper).toBe('ROMS/GB/Tetris (World) (Rev 1).gb');
      expect(item.relation).toBe('exact');
      expect(item.reason).toEqual({ kind: 'in-library' });
      expect(item.dest).toBe('_Duplicados/Tetris (1).gb');
    }
    const reason = sample.organize_in_library_reason as LeftReason;
    expect(reason).toEqual({
      kind: 'in-library',
      path: 'ROMS/GB/Tetris (World) (Rev 1).gb',
      relation: 'version',
    });
    const counts: OrganizeCountsWire = sample.organize_counts_set_aside;
    expect([counts.set_aside, counts.in_library]).toEqual([1, 2]);
    const report = sample.organize_report_set_aside as OrganizeReportWire;
    expect(report.items.map((o) => o.status)).toEqual([
      'quarantined',
      'trashed',
    ]);
    expect(report.set_aside).toBe(2);
    expect(report.extracted).toBeUndefined();
  });

  it('every SystemInfo names its family and a folder game names its folder', () => {
    const systems = sample.system_infos as SystemInfo[];
    expect(systems.map((s) => s.family)).toEqual([
      'console',
      'handheld',
      'computer',
      'arcade',
      'engine',
      'console',
      'arcade',
    ]);
    for (const s of systems) expect(s.family).toBeTruthy();
    // Systems batch 3 (spec D22): only Xbox Series has no emulator.
    expect(systems.filter((s) => s.no_emulator).map((s) => s.id)).toEqual([
      'xboxseries',
    ]);
    // PC arcade (spec P9): only Type X runs only on PC hardware.
    expect(systems.filter((s) => s.pc_only).map((s) => s.id)).toEqual([
      'typex',
    ]);
    const reason = sample.organize_folder_game_reason as LeftReason;
    expect(reason).toEqual({
      kind: 'folder-game',
      system: 'doom',
      folder: 'prboom',
    });
  });

  it('systems batch 2: game folders, title ids, the new notes and reasons use the Rust spellings', () => {
    const item = sample.organize_folder_item as OrganizeItem;
    const kind: OrganizeItemKind = item.kind;
    expect(kind).toBe('folder');
    expect(item.size).toBe(23_410_000_000);
    const tid: TitleIdRef = item.title_id!;
    expect(tid).toEqual({ id: 'BLUS30443', source: 'param-sfo' });
    // Every note kind of the batch, in Rust's order.
    const notes: ItemNote['kind'][] = item.notes.map((n) => n.kind);
    expect(notes).toEqual([
      'folder-suffix',
      'update',
      'dlc',
      'encrypted-content',
      'install-first',
      'folder-not-shown',
      'format-not-shown',
    ]);
    expect(item.notes.at(-1)).toEqual({
      kind: 'format-not-shown',
      ext: 'cia',
      layout: 'ES-DE',
    });
    expect(item.notes.at(-2)).toEqual({
      kind: 'folder-not-shown',
      folder: 'a2600',
      shown_as: 'atari2600',
      layout: 'ES-DE',
    });
    expect(item.notes[0]).toEqual({
      kind: 'folder-suffix',
      name: "Demon's Souls (BLUS-30443).ps3",
      layout: 'ES-DE',
    });
    const sources: IdSource[] = sample.organize_id_sources as IdSource[];
    expect(sources).toEqual(ID_SOURCES);
    const reasons = sample.organize_batch2_reasons as LeftReason[];
    expect(reasons).toEqual([
      { kind: 'key-material' },
      { kind: 'emulator-data', folder: 'ux0' },
      { kind: 'not-a-rom', what: 'installer' },
      { kind: 'not-a-rom', what: 'model3d' },
      { kind: 'not-a-rom', what: 'pc-game-data' },
    ]);
    const what: NotARom[] = reasons.flatMap((r) =>
      r.kind === 'not-a-rom' ? [r.what] : [],
    );
    expect(what).toEqual(['installer', 'model3d', 'pc-game-data']);
    // Round trip through the wire form.
    expect(JSON.parse(JSON.stringify(item))).toEqual(
      sample.organize_folder_item,
    );
    expect(sample.organize_plan_updates).toBe(2);
    // An older plan has no `updates`; it reads as none.
    expect(
      (sample.organize_plan_view.plan as OrganizePlanWire).updates,
    ).toBeUndefined();
  });

  it('systems batch 3: content ids, the new notes, reasons and warning use the Rust spellings', () => {
    const item = sample.organize_batch3_item as OrganizeItem;
    expect(item.content_id).toBe('UP9000-CUSA00900_00-BLOODBORNE000000');
    expect(item.title_id).toEqual({ id: 'CUSA00900', source: 'param-sfo' });
    const notes: ItemNote['kind'][] = item.notes.map((n) => n.kind);
    expect(notes).toEqual([
      'extract-first',
      'no-emulator',
      'pro-enhanced',
      'dlc-folder',
    ]);
    expect(item.notes[3]).toEqual({ kind: 'dlc-folder', layout: 'Batocera' });
    const reasons = sample.organize_batch3_reasons as LeftReason[];
    expect(reasons).toEqual([
      { kind: 'game-overlay', of: 'Bloodborne' },
      { kind: 'not-a-rom', what: 'console-system' },
    ]);
    const what: NotARom[] = reasons.flatMap((r) =>
      r.kind === 'not-a-rom' ? [r.what] : [],
    );
    expect(what).toEqual(['console-system']);
    const warnings = sample.organize_batch3_warnings as PlanWarning[];
    expect(warnings).toEqual([
      { kind: 'large-transfer', bytes: 12_000_000_000, items: 2 },
    ]);
    // An item without a content id leaves the key out, as Rust does.
    expect('content_id' in (sample.organize_folder_item as object)).toBe(false);
    expect(JSON.parse(JSON.stringify(item))).toEqual(
      sample.organize_batch3_item,
    );
  });
});

describe('game folders contract', () => {
  it('the game link, fixed folders, licences and the new values use the Rust spellings', () => {
    // game_folder_values_match_the_shared_sample
    const item = sample.game_folder_item as OrganizeItem;
    expect(item.game).toEqual({
      role: 'update',
      version: '1.5',
      region: 'europe',
      of: 1,
      folder: '3DS/Pokemon Y',
      newest_here: true,
    });
    // `folder_exists` and `demo_of` are left out when false or absent.
    expect('folder_exists' in item.game!).toBe(false);
    expect('demo_of' in item.game!).toBe(false);
    expect(item.rename).toEqual({
      kind: 'game-folder',
      from: 'pky-update.cia',
    });
    expect(item.companions).toEqual([
      {
        source: 'pky-update.tik',
        target: '3DS/Pokemon Y/Updates/Pokemon Y (v1.5).tik',
        licence: true,
      },
    ]);
    expect(Object.keys(item).sort()).toEqual(
      [...CONSOLE_ITEM_KEYS, 'game'].sort(),
    );
    // An item outside a game folder leaves `game` out, as Rust does, and
    // a companion that is no licence leaves `licence` out.
    expect('game' in (sample.organize_batch3_item as object)).toBe(false);
    for (const c of (
      sample.organize_plan_view.plan.items as OrganizeItem[]
    ).flatMap((i) => i.companions))
      expect('licence' in c).toBe(false);
    const reasons = sample.game_folder_reasons as LeftReason[];
    expect(reasons).toEqual([
      { kind: 'game-folder-content', folder: 'mods', of: 'Pokemon Y' },
      { kind: 'not-a-rom', what: 'emulator-cache' },
      { kind: 'not-a-rom', what: 'emulator-config' },
      { kind: 'not-a-rom', what: 'music' },
      { kind: 'licence-of', of: 'Resistance.pkg' },
    ]);
    const notes = sample.game_folder_notes as ItemNote[];
    expect(notes).toEqual([
      { kind: 'demo-of', of: 'Pokemon Y' },
      { kind: 'base-missing' },
    ]);
    expect(sample.game_folder_fixed_folders).toEqual(FIXED_FOLDERS);
    expect(sample.game_folder_roles).toEqual(GAME_ROLES);
    expect(JSON.parse(JSON.stringify(item))).toEqual(sample.game_folder_item);
  });
});

describe('addons and emulator layouts contract', () => {
  it('an addon row, its reasons and notes, and a translated layout use the Rust spellings', () => {
    // addon_values_match_the_shared_sample
    const item = sample.addon_item as OrganizeItem;
    const link: GameLink = item.game!;
    expect(link.role).toBe('cheat');
    expect(link.addon).toEqual({
      kind: 'cheat',
      format: 'duck-station-cht',
      key_text: 'SCUS-94900',
      via: 'key',
    } satisfies AddonLink);
    // `header` is left out when there is no fit to tell.
    expect('header' in link.addon!).toBe(false);
    expect(item.notes).toEqual([{ kind: 'cheat-of', of: 'Crash Bandicoot' }]);
    expect(JSON.parse(JSON.stringify(item))).toEqual(sample.addon_item);
    // A part A link has no `addon`.
    expect('addon' in (sample.game_folder_item as OrganizeItem).game!).toBe(
      false,
    );
    const reasons = sample.addon_reasons as LeftReason[];
    expect(reasons.map((r) => r.kind)).toEqual([
      'addon-unlinked',
      'addon-unlinked',
      'addon-unlinked',
      'addon-name-taken',
      'addon-no-place',
      'addon-for-emulator',
      'not-supported',
      'patch-not-applied',
    ]);
    expect(reasons[0]).toEqual({
      kind: 'addon-unlinked',
      addon: 'patch',
      format: 'ips',
      why: { kind: 'no-key' },
    });
    const whys: UnlinkedWhy[] = reasons.flatMap((r) =>
      r.kind === 'addon-unlinked' ? [r.why] : [],
    );
    expect(whys).toEqual([
      { kind: 'no-key' },
      { kind: 'several', count: 2 },
      { kind: 'many', count: 400 },
    ]);
    expect(reasons[4]).toEqual({ kind: 'addon-no-place', addon: 'mod' });
    expect(reasons[6]).toEqual({
      kind: 'not-supported',
      emulator: 'RPCS3',
      why: 'rpcs3-mods',
    });
    const notes = sample.addon_notes as ItemNote[];
    expect(notes).toEqual([
      { kind: 'mod-of', of: 'Zelda' },
      { kind: 'patch-of', of: 'Zelda' },
      { kind: 'cheat-of', of: 'Zelda' },
      { kind: 'header-mismatch', needs: 'needs-headerless' },
      { kind: 'point-emulator-here', emulator: 'shadPS4', folder: 'addcont' },
    ]);
    expect(sample.addon_kinds).toEqual(ADDON_KINDS);
    expect(sample.addon_formats).toEqual(ADDON_FORMATS);
    expect(sample.addon_vias).toEqual(LINK_VIAS);
    expect(sample.header_fits).toEqual(HEADER_FITS);
    expect(sample.emulator_ids).toEqual(EMULATOR_IDS);
    expect(sample.not_supported_whys).toEqual(NOT_SUPPORTED_WHYS);
    // Every reason an addon stays, in Rust's order, counts included.
    const unlinked = sample.unlinked_whys as UnlinkedWhy[];
    expect(unlinked.map((w) => w.kind)).toEqual(UNLINKED_WHY_KINDS);
    expect(unlinked[1]).toEqual({ kind: 'several', count: 3 });
    expect(unlinked[2]).toEqual({ kind: 'many', count: 400 });
    const game = sample.translated_game as TranslatedGameView;
    expect(game.emulator).toBe('shadps4');
    expect(game.base).toBe(0);
    expect(game.placements.map((p) => p.to.kind)).toEqual([
      'system',
      'system',
      'library',
      'emulator-data',
      'system',
    ]);
    // A placement without a note leaves `note` out.
    expect('note' in game.placements[0]!).toBe(false);
    expect(game.placements[2]!.note).toEqual({ kind: 'extract-first' });
    const translateNotes = sample.translate_notes as TranslateNote[];
    expect(translateNotes.map((n) => n.kind)).toEqual([
      'install-in-emulator',
      'extract-first',
      'not-supported',
      'header-mismatch',
      'point-emulator-here',
      'patch-not-applied',
    ]);
    // The request names an emulator or `none` per system.
    const emulators: Record<string, EmulatorChoice> | undefined = (
      requests.organize_request as OrganizeRequest
    ).emulators;
    expect(emulators).toEqual({ ps4: 'shadps4', snes: 'none' });
  });

  it('a plan keeps its addon rows and translated layout, and an older plan reads without them', () => {
    // a_plan_with_addons_and_a_translated_layout_round_trips
    const wire = sample.organize_plan_view as unknown as OrganizePlanViewWire;
    const withAddons: OrganizePlanViewWire = {
      ...wire,
      plan: {
        ...wire.plan,
        items: [...wire.plan.items, sample.addon_item as OrganizeItem],
        translated: [sample.translated_game as TranslatedGameView],
      },
    };
    const view = normalizeOrganizePlanView(
      JSON.parse(JSON.stringify(withAddons)) as OrganizePlanViewWire,
    );
    expect(view.plan.translated).toEqual([sample.translated_game]);
    expect(view.plan.items.at(-1)!.game!.addon!.format).toBe(
      'duck-station-cht',
    );
    // A plan from before part B has no `translated` and no `addon`.
    const old = normalizeOrganizePlanView(wire);
    expect(old.plan.translated).toBeUndefined();
    expect(old.plan.items.every((i) => !i.game?.addon)).toBe(true);
  });

  it('a request only names emulators, never a folder of theirs', () => {
    const req = requests.organize_request as Record<string, unknown>;
    expect(Object.keys(req)).toContain('emulators');
    expect(Object.keys(req)).not.toContain('emulator_data');
    // @ts-expect-error emulator data folders are CLI only (mods spec D16, Q2)
    const bad: OrganizeRequest = { source: '/pile', emulator_data: {} };
    void bad;
  });
});

describe('adjustments contract', () => {
  it('game parts, declined items, the new notes and kinds use the Rust spellings', () => {
    const reasons = sample.adjustments_reasons as LeftReason[];
    expect(reasons).toEqual([
      { kind: 'game-part', part: 'exe-fs', system: 'switch', title_id: null },
      {
        kind: 'game-part',
        part: 'backup',
        system: 'psvita',
        title_id: 'PCSE00120',
      },
      { kind: 'not-confirmed' },
      {
        kind: 'other-location',
        root_id: '019f3a4b-0000-7000-8000-000000000003',
      },
      { kind: 'other-location' },
    ]);
    const notes = sample.adjustments_notes as ItemNote[];
    expect(notes.map((n) => n.kind)).toEqual([
      'homebrew',
      'vita7z',
      'missing-disc',
      'encrypted-name',
      'archive-games',
      'ps4-or-vita',
      'archive-case-collision',
      'disc-set',
    ]);
    expect(notes[2]).toEqual({ kind: 'missing-disc', n: 2 });
    const playlist = sample.adjustments_playlist as Playlist;
    expect(playlist.path).toBe('ROMS/Saturn/Grandia (Japan).m3u');
    expect(playlist.discs).toHaveLength(2);
    expect(notes[4]).toEqual({ kind: 'archive-games', count: 2 });
    const decisions = sample.adjustments_decisions as OrganizeDecision[];
    expect(decisions).toEqual([{ item: 4, choice: 'decline' }]);
    expect(sample.adjustments_part_kinds).toEqual(PART_KINDS);
    expect(sample.adjustments_title_kinds).toEqual(TITLE_KINDS);
    expect(sample.adjustments_title_sources).toEqual(TITLE_SOURCES);
    // A 3DS product code's unknown region letter (part C §5, P-1).
    const regionNote: ItemNote = { kind: 'region-letter-unknown', letter: 'T' };
    expect(sample.region_letter_note).toEqual(regionNote);
    // A child's own art that stays, and one that follows (part C D10 d).
    const childArtNote: ItemNote = { kind: 'child-art-stays', count: 2 };
    expect(sample.child_art_note).toEqual(childArtNote);
    const childArt: Companion = {
      source: 'Pokemon Y/DLC/.media/Pack-icon.png',
      target: '3DS/Pokemon Y/DLC/.media/Pokemon Y - Pack-icon.png',
      child_art: true,
    };
    expect(sample.child_art_companion).toEqual(childArt);
    // A cartridge the catalogue named: its title id from the NCA ids and
    // where its name came from (adjustments_values_match_the_shared_sample).
    const cart = sample.adjustments_catalogue_item as OrganizeItem;
    expect(cart.title_id).toEqual({
      id: '0100000000010000',
      source: 'nca-catalog',
    });
    expect(cart.title_source).toBe('titledb');
    expect(Object.keys(cart).sort()).toEqual(
      [...CONSOLE_ITEM_KEYS, 'title_source'].sort(),
    );
  });

  it('catalogue statuses and credit links match Rust', () => {
    // Every `CatalogStatus` variant, in Rust's order
    // (catalogue_statuses_match_the_shared_sample).
    const statuses = sample.catalog_statuses as CatalogStatus[];
    expect(statuses.map((s) => s.state)).toEqual(CATALOG_STATES);
    const ready = statuses.find((s) => s.state === 'ready');
    expect(ready).toEqual({
      state: 'ready',
      count: 17_342,
      updated: '2026-10-30',
      fallback: false,
    });
    const links = requests.credit_links as CreditLink[];
    expect(links).toEqual(['site', 'license'] satisfies CreditLink[]);
  });
});

const CATALOG_STATES = [
  'off',
  'pending',
  'downloading',
  'downloading',
  'ready',
  'ready',
  'failed-old',
  'failed-none',
  'rejected',
  'remove-failed',
] as const satisfies readonly CatalogStatus['state'][];

/** Every `PartKind`, `TitleKind` and `TitleSource`, in Rust's order. */
const PART_KINDS = [
  'exe-fs',
  'nca',
  'library',
  'title-meta',
  'module',
  'backup',
] as const satisfies readonly PartKind[];
const TITLE_KINDS = [
  'base',
  'update',
  'dlc',
  'demo',
  'homebrew',
  'system',
  'unknown',
] as const satisfies readonly TitleKind[];
/** Every `FixedFolder` and `GameRole`, in Rust's order. */
const FIXED_FOLDERS = [
  'updates',
  'dlc',
  'mods',
  'cheats',
  'extras',
  'saves',
] as const satisfies readonly FixedFolder[];
const GAME_ROLES = [
  'base',
  'update',
  'dlc',
  'demo',
  'mod',
  'cheat',
  'extra',
] as const satisfies readonly GameRole[];
/** Every addon kind, format, link, header fit, emulator and why, in
 * Rust's order (mods spec D10, D16). */
const ADDON_KINDS = [
  'patch',
  'cheat',
  'mod',
] as const satisfies readonly AddonKind[];
const ADDON_FORMATS = [
  'bps',
  'ups',
  'ips',
  'xdelta',
  'ppf',
  'aps',
  'retro-arch-cht',
  'fceux-cht',
  'duck-station-cht',
  'pnach',
  'dolphin-ini',
  'ppsspp-ini',
  'ctr-cheats',
  'switch-cheats',
  'pchtxt',
  'rpcs3-patch',
  'shadps4-cheat',
  'shadps4-patch',
  'xenia-patch',
  'vita3k-patch',
  'melon-ds-cheats',
  'mgba-cheats',
  'desmume-cheats',
  'code-text',
  'texture-pack',
  'dolphin-graphic-mod',
  'riivolution',
  'layered-fs',
  'switch-mod',
  'exefs-patches',
  'cemu-graphic-pack',
  'vita-repatch',
  'mesen-hd-pack',
  'msu1',
  'xenia-plugin',
  'n64-hires-textures',
  'shadps4-mods',
] as const satisfies readonly AddonFormat[];
const LINK_VIAS = [
  'source-crc',
  'dat',
  'name',
  'readme',
  'key',
  'folder',
] as const satisfies readonly LinkVia[];
const HEADER_FITS = [
  'matches',
  'needs-headerless',
  'needs-headered',
] as const satisfies readonly HeaderFit[];
const EMULATOR_IDS = [
  'shadps4',
  'rpcs3',
  'azahar',
  'cemu',
  'vita3k',
  'ryujinx',
  'yuzu-family',
  'retroarch',
  'duckstation',
  'pcsx2',
  'dolphin',
  'ppsspp',
  'xenia',
  'flycast',
  'mesen',
] as const satisfies readonly EmulatorId[];
const NOT_SUPPORTED_WHYS = [
  'rpcs3-mods',
  'vita-repatch',
  'several-patches',
  'older-update',
  'config-exists',
] as const satisfies readonly NotSupportedWhy[];
const UNLINKED_WHY_KINDS = [
  'no-match',
  'several',
  'many',
  'no-key',
  'budget',
  'partial',
] as const satisfies readonly UnlinkedWhy['kind'][];
const _allUnlinkedWhys: AllMembers<
  UnlinkedWhy['kind'],
  typeof UNLINKED_WHY_KINDS
> = UNLINKED_WHY_KINDS;
const _allAddonKinds: AllMembers<AddonKind, typeof ADDON_KINDS> = ADDON_KINDS;
const _allAddonFormats: AllMembers<AddonFormat, typeof ADDON_FORMATS> =
  ADDON_FORMATS;
const _allLinkVias: AllMembers<LinkVia, typeof LINK_VIAS> = LINK_VIAS;
const _allHeaderFits: AllMembers<HeaderFit, typeof HEADER_FITS> = HEADER_FITS;
const _allEmulatorIds: AllMembers<EmulatorId, typeof EMULATOR_IDS> =
  EMULATOR_IDS;
const _allNotSupportedWhys: AllMembers<
  NotSupportedWhy,
  typeof NOT_SUPPORTED_WHYS
> = NOT_SUPPORTED_WHYS;
const _allFixedFolders: Exclude<
  FixedFolder,
  (typeof FIXED_FOLDERS)[number]
> extends never
  ? true
  : never = true;
const _allGameRoles: Exclude<
  GameRole,
  (typeof GAME_ROLES)[number]
> extends never
  ? true
  : never = true;
const TITLE_SOURCES = [
  'header',
  'titledb',
  'nlib',
  'file-name',
] as const satisfies readonly TitleSource[];
// Compile-time: each list names every member.
const _allParts: Exclude<PartKind, (typeof PART_KINDS)[number]> extends never
  ? true
  : never = true;
const _allKinds: Exclude<TitleKind, (typeof TITLE_KINDS)[number]> extends never
  ? true
  : never = true;
const _allTitleSources: Exclude<
  TitleSource,
  (typeof TITLE_SOURCES)[number]
> extends never
  ? true
  : never = true;
void _allParts;
void _allKinds;
void _allTitleSources;
void _allFixedFolders;
void _allGameRoles;
void _allAddonKinds;
void _allAddonFormats;
void _allLinkVias;
void _allHeaderFits;
void _allEmulatorIds;
void _allNotSupportedWhys;
void _allUnlinkedWhys;
void _allChildSkipWhys;
void _allRegionCertainties;

/** Every `IdSource`, in Rust's declaration order. */
const ID_SOURCES = [
  'param-sfo',
  'meta-xml',
  'app-xml',
  'default-xbe',
  'default-xex',
  'cnmt-xml',
  'ticket-name',
  'file-name',
  'header',
  'param-json',
  'microsoft-game-config',
  'appx-manifest',
  'nca-catalog',
  'tmd',
  'npdm',
  'xbe',
  'xex',
  'self-header',
  'pbp',
] as const satisfies readonly IdSource[];
// Compile-time: the list names every member.
const _allSources: Exclude<IdSource, (typeof ID_SOURCES)[number]> extends never
  ? true
  : never = true;
void _allSources;

const INTEGRATION_STATES = [
  'off',
  'unavailable',
  'not-configured',
  'saved',
  'connected',
  'error',
  'quota',
] as const;
const KEYCHAIN_KINDS = ['unavailable', 'locked', 'denied', 'failed'] as const;
const INTEGRATION_VIEW_KEYS = [
  'id',
  'enabled',
  'built',
  'fields',
  'state',
  'reason',
  'checked_at',
  'quota',
  'quota_at',
  'status',
] as const;
const SERVICE_STATES = [
  'app-rejected',
  'not-in-build',
  'off',
  'keychain',
  'not-set-up',
  'limited-daily',
  'limited',
  'refused',
  'down',
  'offline',
  'partial',
  'ok',
  'unchecked',
] as const;
const SERVICE_STATUS_KEYS = [
  'state',
  'since',
  'at',
  'fresh_until',
  'missing',
  'closed',
  'answered_at',
] as const;

describe('integrations contract', () => {
  const views = sample.integration_views as IntegrationView[];

  it('integration views, states and keychain kinds use the Rust spellings', () => {
    expect(sample.integration_states).toEqual([
      ...(INTEGRATION_STATES satisfies AllMembers<
        IntegrationState,
        typeof INTEGRATION_STATES
      >),
    ]);
    expect(sample.keychain_kinds).toEqual([
      ...(KEYCHAIN_KINDS satisfies AllMembers<
        KeychainKind,
        typeof KEYCHAIN_KINDS
      >),
    ]);
    // The fullest view names every key; Rust leaves absent optionals out.
    const keys = INTEGRATION_VIEW_KEYS satisfies AllKeys<
      IntegrationView,
      typeof INTEGRATION_VIEW_KEYS
    >;
    const seen = new Set(views.flatMap((v) => Object.keys(v)));
    expect([...seen].sort()).toEqual([...keys].sort());
    expect(views.map((v) => v.reason?.kind ?? null)).toEqual([
      'check',
      null,
      null,
      'missing',
      'keychain',
      null,
      null,
      null,
    ]);
    for (const v of views)
      for (const f of v.fields) expect(CREDENTIAL_KEYS).toContain(f.key);
  });

  it('the status of a service uses the Rust spellings', () => {
    expect(sample.service_states).toEqual([
      ...(SERVICE_STATES satisfies AllMembers<
        ServiceState,
        typeof SERVICE_STATES
      >),
    ]);
    const keys = SERVICE_STATUS_KEYS satisfies AllKeys<
      ServiceStatus,
      typeof SERVICE_STATUS_KEYS
    >;
    const seen = new Set(views.flatMap((v) => Object.keys(v.status)));
    expect([...seen].sort()).toEqual([...keys].sort());
    const checks = sample.service_checks as ServiceCheck[];
    expect(checks).toEqual([{ asked: true }, { asked: false, wait: 42 }]);
  });

  it('test results and source troubles use the Rust keys', () => {
    const full = sample.integration_test_result as IntegrationTestResult;
    expect(Object.keys(full).sort()).toEqual(['quota', 'verdict']);
    expect(Object.keys(full.quota!).sort()).toEqual([
      'errors_today',
      'max_errors_per_day',
      'max_requests_per_day',
      'max_threads',
      'requests_today',
    ]);
    const bare = sample.integration_test_result_bare as IntegrationTestResult;
    expect(bare).toEqual({ verdict: 'invalid' });
    const troubles = sample.source_troubles as SourceTrouble[];
    expect(troubles.map((t) => t.kind)).toEqual([
      'missing-key',
      'auth',
      'exhausted',
      'not-responding',
      'not-in-build',
      'limited',
      'offline',
      'closed',
      'app-rejected',
    ] satisfies SourceTrouble['kind'][]);
    expect(troubles[6]?.source).toBe(
      'libretro-database' satisfies SourceTrouble['source'],
    );
  });

  it('a plan says which sources failed and how the search went', () => {
    const plan = sample.job_view.plan as PlanSummary;
    expect(plan.troubles?.map((t) => t.kind)).toEqual([
      'missing-key',
      'not-in-build',
      'not-responding',
    ]);
    expect(plan.search.outcome).toBe('partial');
    expect(plan.search.sources.map((s) => s.answered)).toEqual([
      'some',
      'nothing',
    ]);
    // Rust leaves out what it does not know.
    expect(plan.search.sources[1]).not.toHaveProperty('asked_at');
  });

  it('integration notices use the Rust keys and problems', () => {
    const notices = sample.integration_notices as IntegrationNotice[];
    for (const n of notices)
      expect(Object.keys(n).sort()).toEqual(['integration', 'problem']);
    expect(notices.map((n) => n.problem)).toEqual([
      'missing',
      'rejected',
      'quota',
      'off',
    ] satisfies IntegrationProblem[]);
  });

  it('the mock answers the integration calls with the Rust shapes', async () => {
    const { createMockBackend } = await import('./mock/mockBackend');
    const m = createMockBackend({ delayMs: 0, storage: null });
    const mine = await m.integrationsView();
    expect(mine.map((v) => v.id)).toEqual([
      'libretro',
      'steamgriddb',
      'screenscraper',
      'switch-catalog',
      'updates',
      'igdb',
      'retroachievements',
      'gametdb',
      'wikidata',
      'x360db',
    ]);
    for (const v of mine) {
      for (const k of Object.keys(v))
        expect(INTEGRATION_VIEW_KEYS).toContain(k);
      expect(INTEGRATION_STATES).toContain(v.state);
      for (const f of v.fields)
        expect(Object.keys(f).sort()).toEqual(['key', 'set']);
    }
    const test = await m.testIntegration('steamgriddb');
    expect(Object.keys(test)).toEqual(['verdict']);
    expect(KEY_CHECKS).toContain(test.verdict);
    await m.setCredential('steamgriddb-api-key', 'sk-x');
    expect(await m.forgetIntegration('steamgriddb')).toHaveLength(mine.length);
    await expect(m.openIntegrationHelp('steamgriddb')).resolves.toBeUndefined();
    const link: LinkId = 'roadmap';
    await expect(m.openLink(link)).resolves.toBeUndefined();
  });
});

/* Part D: a game's Extras/, Organizar's extra rows and the viewer. */
const EXTRAS_VIEW_KEYS = [
  'entry_id',
  'rev',
  'game_folder',
  'index',
  'writable',
  'categories',
  'files',
  'missing',
  'capped',
  'system',
  'manual_inside',
  'trash',
] as const;
const CATEGORY_VIEW_KEYS = [
  'category',
  'present',
  'count',
  'link',
  'sync',
] as const;
const EXTRA_FILE_KEYS = [
  'index',
  'category',
  'path',
  'name',
  'kind',
  'provenance',
  'format',
  'tags',
  'size',
  'link',
  'playable',
] as const;
const MISSING_KEYS = [
  'index',
  'category',
  'path',
  'name',
  'kind',
  'provenance',
  'tags',
  'size',
] as const;
const ADD_PLAN_KEYS = [
  'plan',
  'entry_id',
  'files',
  'total',
  'keys',
  'hidden',
  'too_many',
] as const;
const EXTRA_TYPES = [
  'audio',
  'video',
  'image',
  'document',
  'other',
] as const satisfies readonly ExtraType[];
const EXTRA_FORMATS = [
  'ps3-p3t',
  'ps3-theme-pkg',
  'ps3-avatar-pkg',
  'vita-theme-pkg',
  'psp-ptf',
  'x360-theme',
  'x360-gamerpic',
  'x360-avatar',
  'x360-video',
  '3ds-soundtrack-cia',
  'spc',
  'nsf',
  'gbs',
  'vgm',
  'psf',
] as const satisfies readonly ExtraFormat[];
const EXTRAS_MEDIA_KINDS = [
  'audio',
  'video',
  'image',
  'pdf',
] as const satisfies readonly ExtrasMediaKind[];
const TEXT_ENCODINGS = [
  'utf-8',
  'cp437',
  'latin-1',
] as const satisfies readonly TextEncoding[];
const PLAYABLES = [
  'inline',
  'external',
  'reveal-only',
] as const satisfies readonly Playable[];
const WRITABILITY_KINDS = [
  'yes',
  'read-only',
  'busy',
  'newer',
] as const satisfies readonly Writability['kind'][];
const INDEX_STATES = [
  'ok',
  'absent',
  'malformed',
  'newer',
] as const satisfies readonly IndexState['state'][];
const EXTRAS_REFUSALS = [
  'empty',
  'too-long',
  'not-portable',
  'dot',
  'reserved',
  'taken',
  'path-too-long',
  'tags-empty',
  'tags-too-long',
  'tags-too-many',
  'index-unreadable',
  'no-trash',
  'too-many',
  'link',
  // Viewing, opening and adding (src-tauri error::extras_refusal::ACCESS).
  'key-file',
  'not-media',
  'not-text',
  'reveal-only',
  'drop-expired',
] as const satisfies readonly ExtrasRefusal[];
const EXTRAS_NOTE_KINDS = [
  'malformed-saved',
  'set-aside',
  'stays-no-trash',
  'trash-failed',
  'folder-kept',
  'renamed-dup',
  'sanitised',
  'keys-skipped',
  'hidden-skipped',
  'cancelled',
] as const satisfies readonly ExtrasNote['kind'][];
const _allExtraTypes: AllMembers<ExtraType, typeof EXTRA_TYPES> = EXTRA_TYPES;
const _allExtraFormats: AllMembers<ExtraFormat, typeof EXTRA_FORMATS> =
  EXTRA_FORMATS;
const _allMediaKinds: AllMembers<ExtrasMediaKind, typeof EXTRAS_MEDIA_KINDS> =
  EXTRAS_MEDIA_KINDS;
const _allEncodings: AllMembers<TextEncoding, typeof TEXT_ENCODINGS> =
  TEXT_ENCODINGS;
const _allPlayables: AllMembers<Playable, typeof PLAYABLES> = PLAYABLES;
const _allWritabilities: AllMembers<
  Writability['kind'],
  typeof WRITABILITY_KINDS
> = WRITABILITY_KINDS;
const _allIndexStates: AllMembers<IndexState['state'], typeof INDEX_STATES> =
  INDEX_STATES;
const _allRefusals: AllMembers<ExtrasRefusal, typeof EXTRAS_REFUSALS> =
  EXTRAS_REFUSALS;
const _allNoteKinds: AllMembers<ExtrasNote['kind'], typeof EXTRAS_NOTE_KINDS> =
  EXTRAS_NOTE_KINDS;
void [
  _allExtraTypes,
  _allExtraFormats,
  _allMediaKinds,
  _allEncodings,
  _allPlayables,
  _allWritabilities,
  _allIndexStates,
  _allRefusals,
  _allNoteKinds,
];

describe('extras contract (part D)', () => {
  it('a listing names files by index and keeps paths relative to Extras/', () => {
    // extras_views_match_the_shared_sample
    const view = sample.extras_view as ExtrasView;
    expect(Object.keys(view).sort()).toEqual(
      [
        ...(EXTRAS_VIEW_KEYS satisfies AllKeys<
          ExtrasView,
          typeof EXTRAS_VIEW_KEYS
        >),
      ].sort(),
    );
    for (const c of view.categories)
      expect(Object.keys(c).sort()).toEqual(
        [
          ...(CATEGORY_VIEW_KEYS satisfies AllKeys<
            CategoryView,
            typeof CATEGORY_VIEW_KEYS
          >),
        ].sort(),
      );
    for (const f of view.files)
      expect(Object.keys(f).sort()).toEqual(
        [
          ...(EXTRA_FILE_KEYS satisfies AllKeys<
            ExtraFileView,
            typeof EXTRA_FILE_KEYS
          >),
        ].sort(),
      );
    for (const m of view.missing)
      expect(Object.keys(m).sort()).toEqual(
        [
          ...(MISSING_KEYS satisfies AllKeys<MissingView, typeof MISSING_KEYS>),
        ].sort(),
      );
    // Fixed slots in Rust's order, then the user's, then the root.
    const expected: CategoryRef[] = [
      ...EXTRAS_CATEGORIES.map((name) => ({ kind: 'fixed' as const, name })),
      { kind: 'user', name: 'Remixes' },
      { kind: 'root' },
    ];
    expect(view.categories.map((c) => c.category)).toEqual(expected);
    // The sync flag is three-state: true, false or inherit (null).
    expect(view.categories.map((c) => c.sync).slice(0, 2)).toEqual([
      false,
      null,
    ]);
    expect(view.files.map((f) => f.index)).toEqual([0, 1, 2]);
    expect(view.files.map((f) => [f.format, f.playable])).toEqual([
      [null, 'inline'],
      ['ps3-p3t', 'reveal-only'],
      ['spc', 'external'],
    ]);
    // Never an absolute path: shown relative to Extras/.
    for (const f of [...view.files, ...view.missing]) {
      expect(f.path).not.toMatch(/^([/\\]|[A-Za-z]:)/);
      expect(f.path.split('/').at(-1)).toBe(f.name);
    }
    const bare = sample.extras_view_bare as ExtrasView;
    expect([bare.game_folder, bare.writable, bare.manual_inside]).toEqual([
      false,
      { kind: 'read-only' },
      true,
    ]);
  });

  it('index states, writability, playables and categories use the Rust spellings', () => {
    const states = sample.extras_index_states as IndexState[];
    expect(states.map((s) => s.state)).toEqual(INDEX_STATES);
    expect(states[2]).toEqual({
      state: 'malformed',
      bad_records: 2,
      unreadable: null,
    });
    expect(states[3]).toEqual({ state: 'newer', version: 2 });
    expect(
      (sample.extras_writabilities as Writability[]).map((w) => w.kind),
    ).toEqual(WRITABILITY_KINDS);
    expect(sample.extras_playables).toEqual(PLAYABLES);
    expect(sample.extras_categories).toEqual(EXTRAS_CATEGORIES);
    expect(sample.extra_types).toEqual(EXTRA_TYPES);
    expect(sample.extra_formats).toEqual(EXTRA_FORMATS);
    expect(requests.extras_category_refs as CategoryRef[]).toEqual([
      { kind: 'fixed', name: 'soundtrack' },
      { kind: 'user', name: 'Remixes' },
      { kind: 'root' },
    ]);
  });

  it('writes answer the job, the next listing and the notes', () => {
    // extras_write_views_match_the_shared_sample
    const write = sample.extras_write as ExtrasWriteView;
    expect(write.job).toBe('20261114T120000Z-1bfb-0001');
    expect(write.listing.rev).toBe(14);
    const notes = [
      ...write.notes,
      ...(sample.extras_add_started_done as AddStarted & { kind: 'done' }).write
        .notes,
    ];
    expect(notes.map((n) => n.kind)).toEqual(EXTRAS_NOTE_KINDS);
    expect(notes).toContainEqual({ kind: 'cancelled', copied: 3 });
    expect(notes).toContainEqual({ kind: 'keys-skipped', n: 2 });
    const nothing = sample.extras_write_nothing as ExtrasWriteView;
    expect([nothing.job, nothing.notes]).toEqual([null, []]);
    const undone = sample.extras_undone as ExtrasUndone;
    expect(Object.keys(undone).sort()).toEqual(
      ['job', 'removed', 'restored', 'kept', 'listing'].sort(),
    );
    // The counts Rust emits for the entry ride the usual update event.
    const updated = sample.entries_updated_addons as EntriesUpdated;
    expect(updated.entries[0]!.addons!.extras).toBe(4);
    const history = sample.history_item_extras as JobHistoryItem;
    expect([history.kind, history.game]).toEqual([
      'extras',
      'Resistance (USA)',
    ]);
    expect('game' in (sample.history_item as object)).toBe(false);
  });

  it('refusals and conflicts are error codes, with a kebab reason for refusals', () => {
    const errors = (sample.extras_errors as unknown[]).map(toBackendError);
    expect(errors.map((e) => [e.code, e.detail])).toEqual([
      ['extras-changed', undefined],
      ['extras-newer', undefined],
      ['extras-refused', 'taken'],
    ]);
    const refusals = (sample.extras_refusals as unknown[]).map(toBackendError);
    expect(refusals.every((e) => e.code === 'extras-refused')).toBe(true);
    expect(refusals.map((e) => e.detail)).toEqual(EXTRAS_REFUSALS);
    for (const code of ['extras-changed', 'extras-newer', 'extras-refused'])
      expect(ERROR_CODES).toContain(code);
  });

  it('adds go by plan, drop token and add id, never by path', () => {
    // extras_add_views_match_the_shared_sample
    const plan = sample.extras_add_plan as AddPlanView;
    expect(Object.keys(plan).sort()).toEqual(
      [
        ...(ADD_PLAN_KEYS satisfies AllKeys<AddPlanView, typeof ADD_PLAN_KEYS>),
      ].sort(),
    );
    expect(plan.files.map((f) => [f.index, f.category, f.rip])).toEqual([
      [0, 'soundtrack', { game: 'Super Metroid', title: 'Opening' }],
      [1, 'manuals', null],
    ]);
    const background = sample.extras_add_started_background as AddStarted;
    expect(background).toEqual({
      kind: 'background',
      add: 3,
      n: 12,
      total: 4_000_000_000,
    });
    const progress = sample.extras_add_progress as AddProgressEvent;
    expect(Object.keys(progress).sort()).toEqual(
      ['add', 'done', 'entry_id', 'i', 'n', 'total'].sort(),
    );
    const failed = sample.extras_added_failed as AddFinishedEventWire;
    expect(failed.end).toEqual({
      kind: 'failed',
      error: { code: 'extras-refused', detail: { why: 'too-many' } },
    });
    expect((sample.extras_added_done as AddFinishedEventWire).end.kind).toBe(
      'done',
    );
    const drop = sample.extras_drop as ExtrasDropEvent;
    expect(drop.token).toBe(9);
    expect(drop.items.map((i) => i.name)).toEqual(['01 Opening.flac', 'Scans']);
    for (const i of drop.items) expect(i.name).not.toMatch(/[/\\]/);
    expect(requests.extras_add_choices).toEqual([
      { index: 0, category: { kind: 'fixed', name: 'soundtrack' } },
      { index: 1, category: { kind: 'user', name: 'Escaneos' } },
    ]);
  });

  it('a granted media file and a text view use the Rust spellings', () => {
    const media = sample.extras_media as ExtrasMediaWire;
    expect(Object.keys(media).sort()).toEqual(['kind', 'mime', 'src_path']);
    expect(sample.extras_media_kinds).toEqual(EXTRAS_MEDIA_KINDS);
    const text = sample.extras_text as ExtrasTextView;
    expect(text).toEqual({
      text: 'Tidewalker\n',
      truncated: false,
      encoding: 'cp437',
    });
    expect(sample.extras_text_encodings).toEqual(TEXT_ENCODINGS);
  });

  it('an extra row, its reasons and notes use the Rust spellings', () => {
    // extras_organize_and_media_values_match_the_shared_sample
    const item = sample.extra_item as OrganizeItem;
    expect(item.game!.role).toBe('extra');
    expect(item.game!.extra).toEqual({
      category: 'themes',
      format: 'ps3-p3t',
      provenance: 'official',
      via: 'key',
    } satisfies ExtraLink);
    // `content_type` and `rip` are left out when absent.
    expect('content_type' in item.game!.extra!).toBe(false);
    expect('addon' in item.game!).toBe(false);
    expect(JSON.parse(JSON.stringify(item))).toEqual(sample.extra_item);
    expect(sample.extra_reasons as LeftReason[]).toEqual([
      { kind: 'extra-without-game', category: 'soundtrack' },
      { kind: 'extras-index-newer' },
    ]);
    expect(sample.extra_notes as ItemNote[]).toEqual([
      {
        kind: 'extra-of',
        category: 'themes',
        of: 'Tidewalker',
        format: 'ps3-theme-pkg',
        content_type: 9,
      },
      {
        kind: 'extra-rip',
        of: 'Super Metroid',
        format: 'spc',
        tag: 'Super Metroid',
      },
      { kind: 'extras-backup-first' },
    ]);
  });

  it('the shared tag table is well formed (Rust checks it against its rule)', () => {
    const cases = requests.extras_tag_cases as {
      input: string[];
      tags?: string[];
      refused?: 'empty' | 'too-long' | 'too-many';
    }[];
    expect(cases.length).toBeGreaterThanOrEqual(5);
    for (const c of cases) expect('tags' in c !== 'refused' in c).toBe(true);
    expect(new Set(cases.flatMap((c) => c.refused ?? []))).toEqual(
      new Set(['empty', 'too-long', 'too-many']),
    );
  });
});

describe('art slots requests', () => {
  it('candidate options, game picks and the eight media', () => {
    expect(requests.candidate_opts).toEqual({ page: 1, style: 'white' });
    expect(requests.sgdb_game_pick_id).toEqual({ id: 5248 });
    expect(requests.sgdb_game_pick_steam).toEqual({ steam: '620' });
    expect(requests.art_media).toEqual([...MEDIA]);
  });
});

describe('game sheet (tanda B §7.2)', () => {
  it('the sheet answers use the Rust spellings', () => {
    const sheet = sample.game_sheet as unknown as GameSheetView;
    expect(sheet.request).toBe(4);
    expect(sheet.fields.map((f) => f.origin)).toEqual([
      'nointro',
      'user',
      'gametdb',
      'libretro',
      'igdb',
      'screenscraper',
      'user',
      null,
    ]);
    const dev = sheet.fields[1]!;
    expect(dev.alternatives).toEqual([
      { source: 'gametdb', value: { kind: 'list', items: ['Harbor Works'] } },
    ]);
    expect(sheet.fields[2]!.value).toEqual({ kind: 'date', date: '2003-11' });
    expect(sheet.fields[4]!.live).toBe(true);
    // Optional fields are left out, never null; live only when set.
    expect('live' in sheet.fields[0]!).toBe(false);
    expect('fetched_at' in sheet.fields[7]!).toBe(false);
    expect('title_id' in sheet).toBe(false);
    expect(sheet.kept_art[0]).toEqual({
      slot: 'logo',
      source: 'steamgriddb',
      asset_id: 7001,
      author: 'lantern',
      language: 'en',
      bytes: 48213,
      size: [1600, 600],
      chosen_at: 1766100100,
      animated: false,
      stored: true,
    });
    expect(sheet.art_origins[0]).toMatchObject({
      slot: 'cover',
      source: 'gametdb',
      language: 'en',
      changed: false,
      link: true,
    });
    expect(sheet.art_origins[1]!.changed).toBe(true);
    expect(sheet.notes).toEqual({
      gametdb: 'ok',
      libretro: 'not-found',
      titledb: 'error',
      screenscraper: 'offline',
      igdb: 'off',
    });
    expect(sheet.ext_ids[1]).toEqual({
      kind: 'store',
      value: null,
      origin: null,
      edited: false,
      link: false,
    });
    const offline = sample.game_sheet_offline as unknown as GameSheetView;
    expect(offline.readonly_reason).toBe('offline');
    expect(offline.editable).toBe(false);
    expect(sample.game_sheet_readonly_reasons).toEqual([
      'offline',
      'not-in-library',
      'unknown-system',
    ]);
  });

  it('its errors are known codes', () => {
    for (const e of sample.game_sheet_errors)
      expect(ERROR_CODES).toContain(e.code);
    expect(sample.game_sheet_errors.map((e) => e.code)).toEqual([
      'bad-field',
      'bad-ext-id',
      'no-game-id',
      'art-store-full',
    ]);
  });

  it('the values Rust reads', () => {
    const values = requests.sheet_field_values as FieldValueView[];
    expect(values.map((v) => v.kind)).toEqual([
      'text',
      'list',
      'date',
      'players',
      'score',
      'series',
    ]);
  });
});

describe('collections (tanda 3.3 §7.1)', () => {
  it('views keep the Rust shape', () => {
    const view = sample.collections_view as unknown as CollectionsView;
    expect(view.collections.map((c) => c.kind)).toEqual([
      'system',
      'manual',
      'smart',
      'smart',
    ]);
    expect(view.collections[0]!.system_key).toBe('favorites');
    expect(view.collections[0]!.name).toBe('');
    expect(view.collections[1]!.members).toEqual(['g-2', 'g-1']);
    expect(view.collections[2]!.members).toBeUndefined();
    expect(view.collections[2]!.rule!.all.map((c) => c.field)).toEqual([
      'system',
      'art',
      'favorite',
      'region',
      'year',
      'players',
    ]);
    expect(view.collections[3]!.rule_unreadable).toBe(true);
    expect(view.collections[3]!.rule).toBeUndefined();
    expect(Object.keys(view.collections[1]!).sort()).toEqual(
      [
        'id',
        'kind',
        'name',
        'icon',
        'color',
        'cover_game_id',
        'sort',
        'pinned',
        'position',
        'members',
      ].sort(),
    );
    expect(view.shelves[1]).toEqual({
      key: 'c:c-rpg',
      collection_id: 'c-rpg',
      sort: { field: 'name', dir: 'asc' },
      position: 1,
    });
    const change = sample.collection_change as unknown as CollectionChange;
    expect(change.undo).toBe(17);
    const facts = sample.game_facts as Record<string, GameFactsView>;
    expect(facts['g-1']).toEqual({
      genres: ['RPG'],
      year: 1995,
      players: 1,
      languages: ['en', 'ja'],
    });
    expect(facts['g-2']).toEqual({});
    const entry = sample.library_entry_with_game as unknown as EntryView;
    expect(entry.game_id).toBe('g-1');
    expect(entry.added).toBe(1_766_100_000);
  });

  it('import and export reports', () => {
    const preview = sample.import_preview as unknown as ImportPreviewView;
    const items = preview.collections[0]!.items;
    expect(items.map((i) => i.method ?? null)).toEqual(['path', 'name', null]);
    expect(items.map((i) => i.ticked)).toEqual([true, false, false]);
    expect(preview.collections[0]!.final_name).toBe('RPG (2)');
    const report = sample.export_report as unknown as ExportReportView;
    expect(Object.keys(report).sort()).toEqual(
      [
        'files',
        'games',
        'skipped_offline',
        'skipped_no_folder',
        'skipped_bad_path',
        'renamed',
      ].sort(),
    );
  });

  it('its errors are known codes', () => {
    for (const e of sample.collection_errors)
      expect(ERROR_CODES).toContain(e.code);
    const offline = toBackendError(sample.collection_errors.at(-1));
    expect(offline.code).toBe('location-offline');
    expect(offline.detail).toBe('TinyExt');
  });

  it('the requests Rust reads', () => {
    const patch = requests.collection_patch as CollectionPatch;
    expect(patch.icon).toBeNull();
    expect('color' in patch).toBe(false);
    const shelves = requests.showcase_shelves as ShelfInput[];
    expect(shelves.map((s) => s.key)).toEqual(['recent', 'c:c-rpg']);
    const targets = requests.import_targets as ImportTarget[];
    expect(targets[0]!.exclude).toEqual(['g-2']);
    expect(requests.export_options).toEqual({ rom_path: '/userdata/roms' });
  });
});

describe('tags, player state and play import (tanda C §7.2)', () => {
  it('views keep the Rust shape', () => {
    const tags = sample.tag_list as TagView[];
    expect(tags.map((t) => Object.keys(t).sort())).toEqual([
      ['id', 'name'],
      ['id', 'name'],
    ]);
    const change = sample.tag_change as TagChange;
    expect(change.undo).toBe(4);
    const facts = sample.game_facts_c as Record<string, GameFactsView>;
    expect(facts['g-1']!.tags).toEqual(['t-2']);
    expect(facts['g-1']!.variants).toEqual(['translation']);
    expect(facts['g-1']!.play).toEqual({
      status: 'completed',
      rating: 5,
      last_played: 1_796_242_509,
      play_time: 45_600,
      play_count: 9,
    });
    const player = sample.player_view as PlayerView;
    expect(player.fields.map((f) => f.field)).toEqual([...PLAYER_FIELDS]);
    expect(player.fields[0]!.source).toBe('user');
    expect(player.fields[0]!.others).toEqual([
      { source: 'esde', value: 'played' },
    ]);
    expect(player.fields[2]!.value).toBeNull();
    expect('source' in player.fields[2]!).toBe(false);
    expect(player.editable).toBe(true);
    expect('offline_volume' in player).toBe(false);
    const offline = sample.player_view_offline as PlayerView;
    expect(offline.editable).toBe(false);
    expect(offline.offline_volume).toBe('TinyExt');
    const variants = sample.variants_view as VariantsView;
    expect(variants.source).toBe('user');
    expect(variants.others[0]!.variants).toEqual(['hack', 'not-game']);
    for (const v of variants.others[0]!.variants) expect(VARIANTS).toContain(v);
  });

  it('play import preview and apply', () => {
    const preview = sample.play_preview as PlayPreviewView;
    expect(preview.items.map((i) => i.method ?? null)).toEqual([
      'path',
      'name',
      null,
    ]);
    expect(preview.items[1]!.offline).toBe(true);
    expect('offline' in preview.items[0]!).toBe(false);
    expect(preview.items[1]!.history_rank).toBe(1);
    expect(preview.local_time_note).toBe(true);
    expect(preview.offline).toBe(1);
    const apply = sample.play_apply as PlayApplyView;
    expect(Object.keys(apply).sort()).toEqual(
      ['applied', 'offline_skipped', 'undo'].sort(),
    );
  });

  it('its errors are known codes', () => {
    for (const e of sample.player_errors) expect(ERROR_CODES).toContain(e.code);
  });

  it('the requests Rust reads', () => {
    expect(requests.tag_games.add).toEqual(['Difícil', 'Con amigos']);
    expect(requests.player_field_set.mode).toBe('set');
    expect(requests.player_field_clear.value).toBeNull();
    expect(requests.game_variants_revert.variants).toBeNull();
    expect(PLAY_IMPORT_KINDS).toContain(requests.play_import_preview.kind);
    expect(requests.play_import_apply.include).toEqual(['g-3']);
  });
});

describe('the tanda D sample', () => {
  it('achievements views have the documented shape', () => {
    const full = sample.achievements_view as AchievementsView;
    expect(RA_STATES).toContain(full.state);
    expect(Object.keys(full).sort()).toEqual(
      [
        'account',
        'enabled',
        'state',
        'ra_game_id',
        'ra_title',
        'source',
        'total',
        'points_total',
        'earned',
        'earned_hardcore',
        'points_earned',
        'points_earned_hardcore',
        'last_unlock',
        'achievements',
        'resolved_at',
        'progress_at',
        'hashed',
      ].sort(),
    );
    const a: AchievementView = full.achievements![0]!;
    expect(Object.keys(a).sort()).toEqual(
      ['id', 'title', 'description', 'points', 'badge_url', 'earned_at'].sort(),
    );
    const version = sample.achievements_view_version as AchievementsView;
    expect(version.offline).toBe(true);
    expect(version.compatible).toHaveLength(1);
    expect(sample.achievements_view_none).toEqual({
      account: false,
      enabled: false,
      state: 'not-hashed',
    });
    expect((sample.ra_connected as RaConnected).name).toBe('MaxMilyin');
  });

  it('integrity and check views have the documented shape', () => {
    const bad = sample.integrity_view_bad as IntegrityView;
    expect(bad.files[0]).toEqual({
      rel_path: 'SFC/Chrono Test (USA).sfc',
      state: 'mismatch',
      crc32: '1a2b3c4d',
      expected_crc32: 'deadbeef',
    });
    expect((sample.integrity_view_stale as IntegrityView).stale).toBe(true);
    expect(sample.integrity_view_unchecked).toEqual({
      files: [{ rel_path: 'GBA/Zelda.gba', state: 'unknown' }],
    });
    const progress = sample.check_progress as CheckProgressEvent;
    expect(progress.phase).toBe('files');
    const done = sample.check_done as CheckDoneEvent;
    expect(Object.keys(done.summary).sort()).toEqual(
      [
        'checked',
        'good',
        'bad',
        'unknown',
        'offline_skipped',
        'ra_hashed',
        'cancelled',
      ].sort(),
    );
    expect(done.ra_error).toBe('offline');
    expect((sample.check_started as CheckStarted).task).toBe(3);
    const scopes = requests.library_check_start.scopes as CheckScope[];
    expect(scopes.map((s) => s.kind)).toEqual(['all', 'games', 'location']);
  });

  it('library copy views have the documented shape', () => {
    const preview = sample.library_import_preview as LibraryImportPreviewView;
    expect(Object.keys(preview).sort()).toEqual(
      [
        'token',
        'library_name',
        'created_at',
        'app_version',
        'counts',
        'locations',
        'art_bad',
        'devices',
        'devices_here',
      ].sort(),
    );
    expect(preview.locations.map((l) => l.state)).toEqual([
      'connected',
      'found',
      'offline',
    ]);
    expect(preview.locations[1]!.path).toBe('/Volumes/SD/Roms');
    const applied = sample.library_import_applied as ImportAppliedView;
    expect(applied.aside).toContain('.replaced-');
    const exported = sample.library_export as LibraryExportView;
    expect(Object.keys(exported).sort()).toEqual(
      ['path', 'bytes', 'games', 'art', 'devices'].sort(),
    );
  });

  it('its errors are known codes', () => {
    for (const e of sample.library_d_errors)
      expect(ERROR_CODES).toContain(e.code);
  });
});

it('an image of the library says only what is known of it', () => {
  const [known, bare] = sample.library_images as LibraryImage[];
  const all: Required<Omit<LibraryImage, 'before'>> = {
    entry: 0,
    slot: 'cover-wide',
    mine: true,
    source: 'steamgriddb',
    added_at: 1766100200,
    width: 920,
    height: 430,
    bytes: 48213,
    format: 'png',
  };
  expect(known).toEqual(all);
  expect(bare).toEqual({
    entry: 2,
    slot: 'cover',
    mine: false,
    before: true,
  });
  const removed: RemovedImage = sample.removed_image;
  expect(removed.ticket).toBe(3);
  expect(removed.in_jobs).toBe(true);
});
