import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open } from '@tauri-apps/plugin-dialog';

import type { AppInfo } from './appInfo';
import type { LibraryImage, RemovedImage } from './imageTypes';
import type { Backend } from './backend';
import { dropIsNotALibrary, toCssPoint } from './dropTarget';
import { BackendError, toBackendError } from './errors';
import {
  normalizeDedupeJob,
  normalizeDedupePlanView,
  normalizeOrganizeJob,
  normalizeOrganizePlanView,
  normalizeOrganizeUndo,
} from './organizeWire';
import { sniffImageMime } from './sniff';
import type {
  CollectionChange,
  CollectionsView,
  ExportReportView,
  GameFactsView,
  ImportPreviewView,
} from './collectionTypes';
import type {
  PlayApplyView,
  PlayerView,
  PlayPreviewView,
  TagChange,
  TagView,
  VariantsView,
} from './playerTypes';
import type {
  AchievementsView,
  CheckDoneEvent,
  CheckProgressEvent,
  CheckStarted,
  ImportAppliedView,
  IntegrityView,
  LibraryExportView,
  LibraryImportPreviewView,
  RaConnected,
} from './libraryDTypes';
import type {
  LocationProblems,
  MovePreview,
  ReclaimItem,
  StorageView,
} from './storageTypes';
import type {
  DeviceProbe,
  DeviceReadEvent,
  DeviceRows,
  DeviceAnswers,
  DeviceTemplates,
  GameOnDevice,
  OnDevicesView,
  OverviewPage,
  DeviceChoice,
  DeviceDraftSpace,
  DeviceSpace,
  DecidedGames,
  PickedGames,
  DevicesView,
} from './deviceTypes';
import type {
  DeviceCopyAnswer,
  DeviceCopyPlan,
  DeviceCopyView,
} from './deviceCopyTypes';
import type {
  DeviceOutAnswer,
  DeviceRemoval,
  DeviceVersionChange,
  EmptiedKept,
  KeptCard,
} from './deviceOutTypes';
import type { DeviceBothWays, DeviceImport } from './deviceBringTypes';
import type {
  AddFinishedEvent,
  AddFinishedEventWire,
  AddPlanView,
  AddProgressEvent,
  AddStarted,
  ArtImage,
  CandidateView,
  SgdbGameView,
  ChildArtReadView,
  ChildView,
  CatalogStatus,
  CredentialStatus,
  DedupeJobView,
  DedupePlanViewWire,
  DedupeProgressEvent,
  EntriesUpdated,
  EntryArtUpdate,
  ExtrasDropEvent,
  ExtrasMediaWire,
  ExtrasTextView,
  ExtrasUndone,
  ExtrasView,
  ExtrasWriteView,
  FolderProbe,
  GameDetailsView,
  GameSheetView,
  IdentityView,
  IntegrationTestResult,
  IntegrationView,
  ServiceCheck,
  ArtPlaces,
  CoversProgress,
  JobHistoryItem,
  MovedCovers,
  JobItemView,
  JobProgressEvent,
  JobView,
  KeyCheck,
  LibraryBackup,
  LibraryHome,
  LibrarySettings,
  LibraryView,
  OrganizeJobViewWire,
  OrganizePlanViewWire,
  OrganizeProgressEvent,
  OrganizeUndoViewWire,
  ProfileInfo,
  SystemInfo,
  ProfilePreview,
  ProfileSaveOutcome,
  RecentLibrary,
  ScanProgress,
  Settings,
  SettingsUpdate,
  SettingsView,
  SourceAnswer,
  SourceInfo,
  UndoView,
  UpdateCheck,
  UpdateInstall,
  UpdateProgress,
  Volume,
  LocationsEvent,
  PathCheck,
  ProbeView,
  StructureHome,
  StructureUndo,
} from './types';

export const SCAN_PROGRESS_EVENT = 'library-scan-progress';
/** Drives coming and going while the library is open (A.2 §6.2). */
export const LOCATIONS_EVENT = 'library-locations';
export const DEVICES_EVENT = 'devices';
export const DEVICE_READ_EVENT = 'device-read';
export const DEVICE_COPY_EVENT = 'device-copy';
export const JOB_PROGRESS_EVENT = 'fill-job-progress';
export const JOB_CHANGED_EVENT = 'fill-job-changed';
export const ENTRIES_UPDATED_EVENT = 'library-entries-updated';
export const SETTINGS_CHANGED_EVENT = 'settings-changed';
export const UPDATE_PROGRESS_EVENT = 'update-progress';
export const ORGANIZE_PROGRESS_EVENT = 'organize-progress';
export const ORGANIZE_CHANGED_EVENT = 'organize-changed';
export const DEDUPE_PROGRESS_EVENT = 'dedupe-progress';
export const DEDUPE_CHANGED_EVENT = 'dedupe-changed';
/** Tanda D: a library check's progress and end. */
export const LIBRARY_CHECK_PROGRESS_EVENT = 'library-check-progress';
export const LIBRARY_CHECK_DONE_EVENT = 'library-check-done';
/** Rust's `ipc::INTEGRATIONS_EVENT`. */
export const INTEGRATIONS_CHANGED_EVENT = 'integrations-changed';
export const ACHIEVEMENTS_CHANGED_EVENT = 'library-achievements-changed';
export const CATALOG_PROGRESS_EVENT = 'catalog-progress';
/** An OS drop Rust recorded under a token (part D D11). */
export const EXTRAS_DROP_EVENT = 'extras://drop';
/** Where a background Extras add is (part D D13). */
export const EXTRAS_PROGRESS_EVENT = 'extras://progress';
/** A background Extras add ended. */
export const EXTRAS_ADDED_EVENT = 'extras://added';

/** One Extras write of the listing `rev` names (part D D22). */
function extrasWrite(
  cmd: string,
  generation: number,
  entryId: number,
  rev: number,
  args: Record<string, unknown>,
) {
  return call<ExtrasWriteView>(cmd, { generation, entryId, rev, ...args });
}

/** A file of the listing `rev` names, by its index. */
function extrasFile(
  generation: number,
  entryId: number,
  rev: number,
  index: number,
) {
  return { generation, entryId, rev, index };
}

/** A failed background add carries the error a call would have thrown. */
function toAddFinished(e: AddFinishedEventWire): AddFinishedEvent {
  return e.end.kind === 'failed'
    ? { ...e, end: { kind: 'failed', error: toBackendError(e.end.error) } }
    : { ...e, end: e.end };
}

async function dedupePlanCall(cmd: string, args: Record<string, unknown>) {
  return normalizeDedupePlanView(await call<DedupePlanViewWire>(cmd, args));
}

async function dedupeJobCall(cmd: string, args?: Record<string, unknown>) {
  return normalizeDedupeJob(await call<DedupeJobView>(cmd, args));
}

async function call<T>(
  cmd: string,
  args?: Record<string, unknown>,
): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toBackendError(e);
  }
}

/** A command returning image bytes; only PNG/JPEG/WebP/GIF become images. */
async function image(
  cmd: string,
  args: Record<string, unknown>,
): Promise<ArtImage> {
  const buffer = await call<ArrayBuffer>(cmd, args);
  const bytes = new Uint8Array(buffer);
  const mime = sniffImageMime(bytes);
  if (!mime) throw new BackendError('art-unreadable');
  return { bytes, mime };
}

export function createTauriBackend(): Backend {
  return {
    kind: 'tauri',
    appInfo: () => call<AppInfo>('app_info'),
    windowFullscreen: () => call<boolean>('window_fullscreen'),
    setWindowFullscreen: (on) => call<void>('set_window_fullscreen', { on }),
    openLibrary: (path, profileId) =>
      call<LibraryView>('open_library', { path, profileId: profileId ?? null }),
    onScanProgress: (cb) =>
      listen<ScanProgress>(SCAN_PROGRESS_EVENT, (e) => cb(e.payload)),
    recentLibraries: () => call<RecentLibrary[]>('recent_libraries'),
    forgetRecentLibrary: (path) =>
      call<RecentLibrary[]>('forget_recent_library', { path }),
    mountedVolumes: () => call<Volume[]>('mounted_volumes'),
    libraryHome: () => call<LibraryHome>('library_home'),
    createLibrary: (name, layout, roots) =>
      call<LibraryHome>('create_library', { name, layout, roots }),
    addLibraryRoot: (path) => call<LibraryHome>('add_library_root', { path }),
    removeLibraryRoot: (rootId) =>
      call<LibraryHome>('remove_library_root', { rootId }),
    locateLibraryRoot: (rootId, path) =>
      call<LibraryHome>('locate_library_root', { rootId, path }),
    pickLibraryRoot: (rootId, path) =>
      call<LibraryHome>('pick_library_root', { rootId, path }),
    openLibraryRoot: (rootId) =>
      call<LibraryView>('open_library_root', { rootId }),
    openMyLibrary: () => call<LibraryView>('open_my_library'),
    refreshLocation: (generation, locationId) =>
      call<LibraryView>('refresh_location', { generation, locationId }),
    onLibraryLocations: (cb) =>
      listen<LocationsEvent>(LOCATIONS_EVENT, (e) => cb(e.payload)),
    probeLibraryFolder: (path) =>
      call<ProbeView>('probe_library_folder', { path }),
    createLibraryStructure: (name, layout, location, systems) =>
      call<StructureHome>('create_library_structure', {
        name,
        layout,
        location,
        systems,
      }),
    addLibraryLocation: (path) =>
      call<LibraryHome>('add_library_location', { path }),
    updateLocationPath: (id, path) =>
      call<LibraryHome>('update_location_path', { id, path }),
    checkLocationPath: (id, path) =>
      call<PathCheck>('check_location_path', { id, path }),
    removeLibraryLocation: (id, forgetGames) =>
      call<LibraryHome>('remove_library_location', { id, forgetGames }),
    listDevices: () => call<DevicesView>('list_devices'),
    probeDevice: (path, choice) =>
      call<DeviceProbe>('probe_device', {
        path,
        profileId: choice?.profileId ?? null,
        places: choice?.places ?? [],
        systems: choice?.systems ?? [],
      }),
    addDevice: (request) => call<DevicesView>('add_device', { request }),
    updateDevice: (id, patch) =>
      call<DevicesView>('update_device', { id, patch }),
    forgetDevice: (id, cardFile) =>
      call<DevicesView>('forget_device', { id, cardFile }),
    deviceCardFile: (id, action) =>
      call<DevicesView>('device_card_file', { id, action }),
    answerDevice: (id, answer) =>
      call<DevicesView>('answer_device', { id, answer }),
    readDevice: (id, all) => call<void>('read_device', { id, all }),
    stopDeviceRead: (id) => call<void>('stop_device_read', { id }),
    deviceComparison: (id, query, fresh = false) =>
      call<DeviceRows>('device_comparison', { id, query, fresh }),
    decideDeviceGames: (id, request) =>
      call<DecidedGames>('decide_device_games', { id, request }),
    pickDeviceGames: (id, request) =>
      call<PickedGames>('pick_device_games', { id, request }),
    deviceChoice: (id, of) => call<DeviceChoice>('device_choice', { id, of }),
    deviceDraftSpace: (id, draft) =>
      call<DeviceDraftSpace>('device_draft_space', { id, draft }),
    takeDeviceDraft: (id, draft) =>
      call<PickedGames>('take_device_draft', { id, draft }),
    deviceAnswers: (id) => call<DeviceAnswers>('device_answers', { id }),
    setDeviceRule: (id, game, part, take) =>
      call<void>('set_device_rule', { id, game, part, take }),
    setDeviceSystemRule: (id, system, part, take) =>
      call<void>('set_device_system_rule', { id, system, part, take }),
    setDeviceSystemGoes: (id, system, goes) =>
      call<void>('set_device_system_goes', { id, system, goes }),
    forgetDeviceSystem: (id, system) =>
      call<void>('forget_device_system', { id, system }),
    setDeviceItem: (id, game, item, take) =>
      call<void>('set_device_item', { id, game, item, take }),
    gamesOnDevices: () => call<OnDevicesView>('games_on_devices'),
    devicesOverview: (query, offset, limit, token) =>
      call<OverviewPage>('devices_overview', { query, offset, limit, token }),
    gameOnDevices: (game) => call<GameOnDevice[]>('game_on_devices', { game }),
    forgetDeviceAnswers: (id, game) =>
      call<void>('forget_device_answers', { id, game }),
    wholeLibrarySpace: (id) => call<DeviceSpace>('whole_library_space', { id }),
    deviceTemplates: (id) => call<DeviceTemplates>('device_templates', { id }),
    applyDeviceTemplate: (id, template, dropExceptions) =>
      call<void>('apply_device_template', { id, template, dropExceptions }),
    saveDeviceTemplate: (id, name) =>
      call<void>('save_device_template', { id, name }),
    deleteDeviceTemplate: (template) =>
      call<void>('delete_device_template', { template }),
    takeWholeLibrary: (id, on) => call<void>('take_whole_library', { id, on }),
    followDeviceCollections: (id, collections) =>
      call<void>('follow_device_collections', { id, collections }),
    checkDeviceGame: (id, game) =>
      call<void>('check_device_game', { id, game }),
    pairDeviceGame: (game, libraryGame) =>
      call<void>('pair_device_game', { game, libraryGame }),
    onDevices: (cb) => listen<DevicesView>(DEVICES_EVENT, (e) => cb(e.payload)),
    onDeviceRead: (cb) =>
      listen<DeviceReadEvent>(DEVICE_READ_EVENT, (e) => cb(e.payload)),
    planDeviceSync: (id, allCovers) =>
      call<DeviceCopyPlan>('plan_device_sync', { id, allCovers }),
    applyDeviceSync: (id, token, saidYes, large) =>
      call<DeviceCopyAnswer>('apply_device_sync', {
        id,
        token,
        saidYes,
        large,
      }),
    planDeviceRemoval: (id, of) =>
      call<DeviceRemoval>('plan_device_removal', { id, of }),
    applyDeviceRemoval: (id, token, saidYes) =>
      call<DeviceOutAnswer<DeviceRemoval>>('apply_device_removal', {
        id,
        token,
        saidYes,
      }),
    planDeviceChange: (id, games) =>
      call<DeviceVersionChange>('plan_device_change', { id, games }),
    applyDeviceChange: (id, token, saidYes) =>
      call<DeviceOutAnswer<DeviceVersionChange>>('apply_device_change', {
        id,
        token,
        saidYes,
      }),
    planDeviceImport: (id, of) =>
      call<DeviceImport>('plan_device_import', { id, of }),
    applyDeviceImport: (id, token, large) =>
      call<DeviceOutAnswer<DeviceImport>>('apply_device_import', {
        id,
        token,
        large,
      }),
    planDeviceBoth: (id, answers) =>
      call<DeviceBothWays>('plan_device_both', { id, answers }),
    applyDeviceBoth: (id, token, saidYes, large) =>
      call<DeviceOutAnswer<DeviceBothWays> | { kind: 'kept' }>(
        'apply_device_both',
        { id, token, saidYes, large },
      ),
    keptFiles: () => call<KeptCard[]>('kept_files'),
    emptyKeptFiles: (jobs, alsoOnlyCopies) =>
      call<EmptiedKept>('empty_kept_files', { jobs, alsoOnlyCopies }),
    preferDeviceRa: (id, on) => call<void>('prefer_device_ra', { id, on }),
    closeDeviceSync: () => call<void>('close_device_sync'),
    stopDeviceSync: () => call<void>('stop_device_sync'),
    resumeDeviceSync: (request) =>
      call<DeviceCopyAnswer>('resume_device_sync', { request }),
    undoDeviceSync: (request) =>
      call<DeviceCopyAnswer>('undo_device_sync', { request }),
    closeDeviceJob: (job) => call<DevicesView>('close_device_job', { job }),
    deviceCopy: () => call<DeviceCopyView | null>('device_copy'),
    ejectDevice: (id) => call<void>('eject_device', { id }),
    setDeviceFolder: (id, system, folder) =>
      call<void>('set_device_folder', { id, system, folder }),
    onDeviceCopy: (cb) =>
      listen<DeviceCopyView>(DEVICE_COPY_EVENT, (e) => cb(e.payload)),
    libraryStorage: () => call<StorageView>('library_storage'),
    setMainLocation: (id) => call<StorageView>('set_main_location', { id }),
    setLocationRule: (system, id) =>
      call<StorageView>('set_location_rule', { system, id }),
    clearLocationRule: (system) =>
      call<StorageView>('clear_location_rule', { system }),
    dismissDiskNotice: (volumeId) =>
      call<StorageView>('dismiss_disk_notice', { volumeId }),
    locationProblems: (id) =>
      call<LocationProblems>('location_problems', { id }),
    planMove: (games, to) => call<MovePreview>('plan_move', { games, to }),
    applyMove: async (planId, confirm) =>
      normalizeOrganizeJob(
        await call<OrganizeJobViewWire>('apply_move', {
          planId,
          confirm: confirm ?? null,
        }),
      ),
    reclaimSuggestions: () => call<ReclaimItem[]>('reclaim_suggestions'),
    applyReclaim: async (ids, trash) =>
      normalizeOrganizeJob(
        await call<OrganizeJobViewWire>('apply_reclaim', { ids, trash }),
      ),
    undoLibraryStructure: (job) =>
      call<StructureUndo>('undo_library_structure', { job }),
    defaultFreshLocation: () => call<string>('default_fresh_location'),
    libraryBackups: () => call<LibraryBackup[]>('library_backups'),
    restoreLibraryBackup: (name) =>
      call<LibraryHome>('restore_library_backup', { name }),
    librarySettings: () => call<LibrarySettings>('library_settings'),
    setLibrarySettings: (s) =>
      call<LibrarySettings>('set_library_settings', {
        ignoredDirs: s.ignored_dirs,
      }),
    readArt: (generation, entryId, media, still) =>
      image('read_art', {
        generation,
        entryId,
        media,
        ...(still ? { still: true } : {}),
      }),
    identifyEntry: (generation, entryId) =>
      call<IdentityView>('identify_entry', { generation, entryId }),
    revealEntry: (generation, entryId) =>
      call<void>('reveal_entry', { generation, entryId }),
    gameDetails: (generation, entryId, request) =>
      call<GameDetailsView>('game_details', { generation, entryId, request }),
    gameSheet: (generation, entryId, request) =>
      call<GameSheetView>('game_sheet', { generation, entryId, request }),
    refreshGameSheet: (generation, entryId, request) =>
      call<GameSheetView>('refresh_game_sheet', {
        generation,
        entryId,
        request,
      }),
    setGameField: (generation, entryId, field, qualifier, value) =>
      call<GameSheetView>('set_game_field', {
        generation,
        entryId,
        field,
        qualifier,
        value,
      }),
    revertGameField: (generation, entryId, field, qualifier) =>
      call<GameSheetView>('revert_game_field', {
        generation,
        entryId,
        field,
        qualifier,
      }),
    setGameExtId: (generation, entryId, kind, value) =>
      call<GameSheetView>('set_game_ext_id', {
        generation,
        entryId,
        kind,
        value,
      }),
    revertGameExtId: (generation, entryId, kind) =>
      call<GameSheetView>('revert_game_ext_id', { generation, entryId, kind }),
    openExtId: (kind, value) => call<void>('open_ext_id', { kind, value }),
    openArtOrigin: (generation, entryId, media) =>
      call<void>('open_art_origin', { generation, entryId, media }),
    countLibraryImages: (generation) =>
      call<number>('count_library_images', { generation }),
    libraryImages: (generation) =>
      call<LibraryImage[]>('library_images', { generation }),
    libraryImage: (generation, entryId, media) =>
      call<LibraryImage>('library_image', { generation, entryId, media }),
    libraryImageThumb: (generation, entryId, media) =>
      image('library_image_thumb', { generation, entryId, media }),
    removeLibraryImage: (generation, entryId, media) =>
      call<RemovedImage>('remove_library_image', {
        generation,
        entryId,
        media,
      }),
    undoRemoveLibraryImage: (generation, ticket) =>
      call<EntryArtUpdate[]>('undo_remove_library_image', {
        generation,
        ticket,
      }),
    readKeptArt: (generation, entryId, media) =>
      image('read_kept_art', { generation, entryId, media }),
    setDefaultRevision: (generation, entryId) =>
      call<Record<string, string>>('set_default_revision', {
        generation,
        entryId,
      }),
    readChildArt: (generation, entryId) =>
      call<ChildArtReadView>('read_child_art', { generation, entryId }),
    searchChildArt: (generation, entryId, childIndex, query) =>
      call<CandidateView[]>('search_child_art', {
        generation,
        entryId,
        childIndex,
        query,
      }),
    childSearchArt: (generation, entryId, childIndex, candidate) =>
      image('child_search_art', {
        generation,
        entryId,
        childIndex,
        candidate,
      }),
    setChildArtFromSearch: (generation, entryId, childIndex, slot, candidate) =>
      call<ChildView[]>('set_child_art_from_search', {
        generation,
        entryId,
        childIndex,
        slot,
        candidate,
      }),
    readChildArtBytes: (generation, entryId, childIndex, slot) =>
      image('read_child_art_bytes', {
        generation,
        entryId,
        childIndex,
        slot,
      }),
    async pickFolder() {
      const picked = await open({ directory: true, multiple: false });
      return typeof picked === 'string' ? picked : null;
    },
    async pickFile(extensions) {
      const picked = await open({
        directory: false,
        multiple: false,
        ...(extensions && extensions.length > 0
          ? {
              filters: [
                { name: extensions.join(', '), extensions: [...extensions] },
              ],
            }
          : {}),
      });
      return typeof picked === 'string' ? picked : null;
    },
    libraryCollections: () => call<CollectionsView>('library_collections'),
    libraryGameFacts: () =>
      call<Record<string, GameFactsView>>('library_game_facts'),
    createCollection: (req) =>
      call<CollectionChange>('create_collection', { ...req }),
    updateCollection: (id, patch) =>
      call<CollectionChange>('update_collection', { id, patch }),
    deleteCollection: (id) =>
      call<CollectionChange>('delete_collection', { id }),
    setCollectionMembers: (id, add, remove) =>
      call<CollectionChange>('set_collection_members', { id, add, remove }),
    orderCollection: (id, games) =>
      call<CollectionChange>('order_collection', { id, games }),
    orderCollections: (ids) =>
      call<CollectionChange>('order_collections', { ids }),
    convertCollection: (id, games) =>
      call<CollectionChange>('convert_collection', { id, games }),
    setShowcaseShelves: (shelves) =>
      call<CollectionChange>('set_showcase_shelves', { shelves }),
    undoCollectionChange: (undo) =>
      call<CollectionsView>('undo_collection_change', { undo }),
    exportCollections: (ids, format, dest, options) =>
      call<ExportReportView>('export_collections', {
        ids,
        format,
        dest,
        options: options ?? {},
      }),
    exportConflicts: (ids, format, dest, options) =>
      call<string[]>('collection_export_conflicts', {
        ids,
        format,
        dest,
        options: options ?? {},
      }),
    previewCollectionImport: (path, format) =>
      call<ImportPreviewView>('preview_collection_import', { path, format }),
    applyCollectionImport: (token, targets) =>
      call<CollectionChange>('apply_collection_import', { token, targets }),
    locationCollectionCount: (id) =>
      call<number>('location_collection_count', { id }),
    libraryTags: () => call<TagView[]>('library_tags'),
    createTag: (name) => call<TagChange>('create_tag', { name }),
    renameTag: (id, name) => call<TagChange>('rename_tag', { id, name }),
    deleteTag: (id) => call<TagChange>('delete_tag', { id }),
    tagGames: (games, add, remove) =>
      call<TagChange>('tag_games', { games, add, remove }),
    undoTagChange: (undo) => call<TagView[]>('undo_tag_change', { undo }),
    gamePlayer: (game) => call<PlayerView>('game_player', { game }),
    setPlayerField: (game, field, value, mode) =>
      call<PlayerView>('set_player_field', {
        game,
        field,
        value: value ?? null,
        mode,
      }),
    gameVariants: (game) => call<VariantsView>('game_variants', { game }),
    setGameVariants: (game, variants) =>
      call<VariantsView>('set_game_variants', { game, variants }),
    previewPlayImport: (kind, path, utcOffsetMinutes) =>
      call<PlayPreviewView>('preview_play_import', {
        kind,
        path,
        utcOffsetMinutes,
      }),
    applyPlayImport: (token, exclude, include) =>
      call<PlayApplyView>('apply_play_import', { token, exclude, include }),
    undoPlayImport: (undo) => call<void>('undo_play_import', { undo }),
    raConnect: (user, key) => call<RaConnected>('ra_connect', { user, key }),
    gameAchievements: (game) =>
      call<AchievementsView>('game_achievements', { game }),
    refreshAchievements: (game) =>
      call<AchievementsView>('refresh_achievements', { game }),
    achievementBadge: (url) => call<ArrayBuffer>('achievement_badge', { url }),
    onAchievementsChanged: (cb) =>
      listen(ACHIEVEMENTS_CHANGED_EVENT, () => cb()),
    startLibraryCheck: (scope, integrity, ra, downloadDats) =>
      call<CheckStarted>('start_library_check', {
        scope,
        integrity,
        ra,
        downloadDats,
      }),
    cancelLibraryCheck: (task) => call<void>('cancel_library_check', { task }),
    onLibraryCheck: async (progress, done) => {
      const offProgress = await listen<CheckProgressEvent>(
        LIBRARY_CHECK_PROGRESS_EVENT,
        (e) => progress(e.payload),
      );
      const offDone = await listen<CheckDoneEvent>(
        LIBRARY_CHECK_DONE_EVENT,
        (e) => done(e.payload),
      );
      return () => {
        offProgress();
        offDone();
      };
    },
    gameIntegrity: (game) => call<IntegrityView>('game_integrity', { game }),
    libraryExportSize: (withArt, withDevices) =>
      call<number>('library_export_size', { withArt, withDevices }),
    exportLibrary: (withArt, withDevices) =>
      call<LibraryExportView | null>('export_library', {
        withArt,
        withDevices,
      }),
    inspectLibraryImport: (path) =>
      call<LibraryImportPreviewView>('inspect_library_import', { path }),
    applyLibraryImport: (token) =>
      call<ImportAppliedView>('apply_library_import', { token }),
    undoLibraryImport: () => call<LibraryHome>('undo_library_import'),
    onFolderDrop: (cb) =>
      getCurrentWebview().onDragDropEvent((event) => {
        if (event.payload.type !== 'drop') return;
        // A drop for the Extras section (or under a dialog) never opens a
        // library; the section adds it by the token Rust recorded (D11).
        const point = toCssPoint(event.payload.position);
        if (dropIsNotALibrary(point)) return;
        const first = event.payload.paths[0];
        if (first) cb(first, point);
      }),
    extrasList: (generation, entryId) =>
      call<ExtrasView>('extras_list', { generation, entryId }),
    extrasRename: (generation, entryId, rev, index, stem) =>
      extrasWrite('extras_rename', generation, entryId, rev, { index, stem }),
    extrasMove: (generation, entryId, rev, files, to) =>
      extrasWrite('extras_move', generation, entryId, rev, { files, to }),
    extrasTrash: (generation, entryId, rev, files) =>
      extrasWrite('extras_trash', generation, entryId, rev, { files }),
    extrasSetTags: (generation, entryId, rev, index, tags) =>
      extrasWrite('extras_set_tags', generation, entryId, rev, {
        index,
        tags,
      }),
    extrasForget: (generation, entryId, rev, missing) =>
      extrasWrite('extras_forget', generation, entryId, rev, { missing }),
    extrasCategoryCreate: (generation, entryId, rev, name) =>
      extrasWrite('extras_category_create', generation, entryId, rev, {
        name,
      }),
    extrasCategoryRename: (generation, entryId, rev, from, to) =>
      extrasWrite('extras_category_rename', generation, entryId, rev, {
        from,
        to,
      }),
    extrasCategoryRemove: (generation, entryId, rev, name) =>
      extrasWrite('extras_category_remove', generation, entryId, rev, {
        name,
      }),
    extrasUndo: (generation, entryId, job) =>
      call<ExtrasUndone>('extras_undo', { generation, entryId, job }),
    extrasAddPick: (generation, entryId) =>
      call<AddPlanView | null>('extras_add_pick', { generation, entryId }),
    extrasAddPlan: (generation, entryId, token) =>
      call<AddPlanView>('extras_add_plan', { generation, entryId, token }),
    extrasAddCommit: (generation, entryId, rev, plan, choices) =>
      call<AddStarted>('extras_add_commit', {
        generation,
        entryId,
        rev,
        plan,
        choices,
      }),
    extrasAddDropped: (generation, entryId, rev, token, category) =>
      call<AddStarted>('extras_add_dropped', {
        generation,
        entryId,
        rev,
        token,
        category,
      }),
    extrasAddCancel: (add) => call<boolean>('extras_add_cancel', { add }),
    async extrasMedia(generation, entryId, rev, index) {
      const granted = await call<ExtrasMediaWire>(
        'extras_media',
        extrasFile(generation, entryId, rev, index),
      );
      // Components get a URL of the asset protocol, never the path.
      return {
        url: convertFileSrc(granted.src_path),
        mime: granted.mime,
        kind: granted.kind,
      };
    },
    extrasReadText: (generation, entryId, rev, index) =>
      call<ExtrasTextView>(
        'extras_read_text',
        extrasFile(generation, entryId, rev, index),
      ),
    extrasReveal: (generation, entryId, rev, index) =>
      call<void>('extras_reveal', extrasFile(generation, entryId, rev, index)),
    extrasOpenExternal: (generation, entryId, rev, index) =>
      call<void>(
        'extras_open_external',
        extrasFile(generation, entryId, rev, index),
      ),
    onExtrasDrop: (cb) =>
      listen<ExtrasDropEvent>(EXTRAS_DROP_EVENT, (e) =>
        // Rust reports physical pixels; the section hit-tests in CSS ones.
        cb({ ...e.payload, position: toCssPoint(e.payload.position) }),
      ),
    onExtrasDragOver: (cb) =>
      getCurrentWebview().onDragDropEvent((event) => {
        const p = event.payload;
        // Rust reports physical pixels; the section hit-tests in CSS ones.
        if (p.type === 'enter' || p.type === 'over') cb(toCssPoint(p.position));
        else cb(null);
      }),
    onExtrasProgress: (cb) =>
      listen<AddProgressEvent>(EXTRAS_PROGRESS_EVENT, (e) => cb(e.payload)),
    onExtrasAdded: (cb) =>
      listen<AddFinishedEventWire>(EXTRAS_ADDED_EVENT, (e) =>
        cb(toAddFinished(e.payload)),
      ),
    startFill: (generation, request) =>
      call<JobView>('start_fill', { generation, request }),
    checkFillSources: (job, sources) =>
      call<SourceAnswer[]>('check_fill_sources', { job, sources }),
    fillJob: () => call<JobView | null>('fill_job'),
    fillJobItems: (job, filter) =>
      call<JobItemView[]>('fill_job_items', { job, filter }),
    decideFill: (job, decisions) =>
      call<JobView>('decide_fill', { job, decisions }),
    runFill: (job) => call<JobView>('run_fill', { job }),
    resumeFill: (job) => call<JobView>('resume_fill', { job }),
    skipFillLocation: (job) => call<JobView>('skip_fill_location', { job }),
    cancelFill: (job) => call<JobView>('cancel_fill', { job }),
    candidateArt: (job, index, candidate) =>
      image('candidate_art', { job, index, candidate }),
    undoLastJob: (generation) =>
      call<UndoView>('undo_last_job', { generation }),
    jobHistory: () => call<JobHistoryItem[]>('job_history'),
    moveMisplacedCovers: (generation, location) =>
      call<MovedCovers>('move_misplaced_covers', { generation, location }),
    cancelMisplacedCovers: () => call<void>('cancel_misplaced_covers'),
    onCoversProgress: (cb) =>
      listen<CoversProgress>('covers-progress', (e) => cb(e.payload)),
    refreshArtPlaces: (generation) =>
      call<ArtPlaces>('refresh_art_places', { generation }),
    onJobProgress: (cb) =>
      listen<JobProgressEvent>(JOB_PROGRESS_EVENT, (e) => cb(e.payload)),
    onJobChanged: (cb) =>
      listen<JobView>(JOB_CHANGED_EVENT, (e) => cb(e.payload)),
    onEntriesUpdated: (cb) =>
      listen<EntriesUpdated>(ENTRIES_UPDATED_EVENT, (e) => cb(e.payload)),
    entryCandidates: (generation, entryId, media, opts) =>
      call<CandidateView[]>('entry_candidates', {
        generation,
        entryId,
        media,
        ...(opts ? { opts } : {}),
      }),
    entryCandidateArt: (
      generation,
      entryId,
      media,
      candidate,
      thumb,
      animated,
    ) =>
      image('entry_candidate_art', {
        generation,
        entryId,
        media,
        candidate,
        ...(thumb ? { thumb } : {}),
        ...(animated ? { animated } : {}),
      }),
    sgdbGames: (generation, entryId, query) =>
      call<SgdbGameView[]>('sgdb_games', {
        generation,
        entryId,
        query: query ?? null,
      }),
    setSgdbGame: (generation, entryId, game) =>
      call<SgdbGameView | null>('set_sgdb_game', { generation, entryId, game }),
    clearEntryChoice: (generation, entryId, media, forget) =>
      call<EntryArtUpdate[]>('clear_entry_choice', {
        generation,
        entryId,
        media,
        ...(forget ? { forget } : {}),
      }),
    setEntryArt: (generation, entryId, media, candidate) =>
      call<EntryArtUpdate[]>('set_entry_art', {
        generation,
        entryId,
        media,
        candidate,
      }),
    setEntryArtFromFile: (generation, entryId, media) =>
      call<EntryArtUpdate[] | null>('set_entry_art_from_file', {
        generation,
        entryId,
        media,
      }),
    removeEntryArt: (generation, entryId, media) =>
      call<EntryArtUpdate[]>('remove_entry_art', {
        generation,
        entryId,
        media,
      }),
    exportAudit: (generation, format) =>
      call<string | null>('export_audit', { generation, format }),
    exportJobReport: (job, format) =>
      call<string | null>('export_job_report', { job, format }),
    probeFolder: (path) => call<FolderProbe>('probe_folder', { path }),
    organizePlan: async (request, decisions) =>
      normalizeOrganizePlanView(
        await call<OrganizePlanViewWire>('organize_plan', {
          request,
          decisions: decisions ?? null,
        }),
      ),
    organizeCancel: (planId) => call<void>('organize_cancel', { planId }),
    organizeApply: async (planId, decisions, confirm) =>
      normalizeOrganizeJob(
        await call<OrganizeJobViewWire>('organize_apply', {
          planId,
          decisions,
          confirm: confirm ?? null,
        }),
      ),
    organizeResume: async (job) =>
      normalizeOrganizeJob(
        await call<OrganizeJobViewWire>('organize_resume', { job }),
      ),
    organizeCancelApply: () => call<void>('organize_cancel_apply'),
    organizeUndo: async (job, includeLater) =>
      normalizeOrganizeUndo(
        await call<OrganizeUndoViewWire>('organize_undo', {
          job,
          includeLater,
        }),
      ),
    organizeExportPlan: (planId) =>
      call<string | null>('organize_export_plan', { planId }),
    organizeChildThumb: (planId, itemId) =>
      image('organize_child_thumb', { planId, itemId }),
    onOrganizeProgress: (cb) =>
      listen<OrganizeProgressEvent>(ORGANIZE_PROGRESS_EVENT, (e) =>
        cb(e.payload),
      ),
    onOrganizeChanged: (cb) =>
      listen<OrganizeJobViewWire>(ORGANIZE_CHANGED_EVENT, (e) =>
        cb(normalizeOrganizeJob(e.payload)),
      ),
    dedupePlan: (root, opts) =>
      dedupePlanCall('dedupe_plan', { root, opts: opts ?? null }),
    dedupeCancel: (planId) => call<void>('dedupe_cancel', { planId }),
    dedupeRegroup: (planId, opts) =>
      dedupePlanCall('dedupe_regroup', { planId, opts }),
    dedupeSetKeeper: (planId, group, member) =>
      dedupePlanCall('dedupe_set_keeper', { planId, group, member }),
    dedupeSkipGroup: (planId, group, skip) =>
      dedupePlanCall('dedupe_skip_group', { planId, group, skip }),
    dedupeSkipSystem: (planId, system, skip) =>
      dedupePlanCall('dedupe_skip_system', { planId, system, skip }),
    dedupeResetChoices: (root, systems) =>
      call<number>('dedupe_reset_choices', { root, systems: systems ?? null }),
    dedupeApply: (planId, keepers) =>
      dedupeJobCall('dedupe_apply', { planId, keepers }),
    dedupeCancelApply: () => call<void>('dedupe_cancel_apply'),
    dedupeJob: async () => {
      const view = await call<DedupeJobView | null>('dedupe_job');
      return view ? normalizeDedupeJob(view) : null;
    },
    dedupeResume: (job) => dedupeJobCall('dedupe_resume', { job }),
    dedupeExportPlan: (planId) =>
      call<string | null>('dedupe_export_plan', { planId }),
    revealPath: (path) => call<void>('reveal_path', { path }),
    // Library files are untrusted: only sniffed PNG/JPEG/WebP/GIF, never SVG.
    dedupeArt: async (planId, group, member, media) =>
      (await image('dedupe_art', { planId, group, member, media })).bytes
        .buffer as ArrayBuffer,
    onDedupeProgress: (cb) =>
      listen<DedupeProgressEvent>(DEDUPE_PROGRESS_EVENT, (e) => cb(e.payload)),
    onDedupeChanged: (cb) =>
      listen<DedupeJobView>(DEDUPE_CHANGED_EVENT, (e) =>
        cb(normalizeDedupeJob(e.payload)),
      ),
    getSettings: () => call<SettingsView>('get_settings'),
    updateSettings: (patch) =>
      call<SettingsUpdate>('update_settings', { patch }),
    resetSettings: () => call<SettingsView>('reset_settings'),
    onSettingsChanged: (cb) =>
      listen<Settings>(SETTINGS_CHANGED_EVENT, (e) => cb(e.payload)),
    openConfigFolder: () => call<void>('open_config_folder'),
    openLogsFolder: () => call<void>('open_logs_folder'),
    openLink: (link) => call<void>('open_link', { link }),
    openCredit: (id, which) => call<void>('open_credit', { id, which }),
    catalogStatus: (locale) =>
      call<CatalogStatus>('catalog_status', { locale: locale ?? null }),
    catalogUpdate: (locale) =>
      call<CatalogStatus>('catalog_update', { locale: locale ?? null }),
    onCatalogProgress: (cb) =>
      listen<CatalogStatus>(CATALOG_PROGRESS_EVENT, (e) => cb(e.payload)),
    catalogCancel: () => call<void>('catalog_cancel'),
    catalogRemove: () => call<CatalogStatus>('catalog_remove'),
    // Only sniffed PNG/JPEG/WebP/GIF become images, like library art.
    catalogIcon: (tid) => image('catalog_icon', { tid }),
    cacheUsage: () => call<number>('cache_usage'),
    clearCache: () => call<number>('clear_cache'),
    listProfiles: () => call<ProfileInfo[]>('list_profiles'),
    listSystems: () => call<SystemInfo[]>('list_systems'),
    saveProfile: (profile, replaces) =>
      call<ProfileSaveOutcome>('save_profile', { profile, replaces }),
    deleteProfile: (id) => call<ProfileInfo[]>('delete_profile', { id }),
    previewProfile: (profile, example) =>
      call<ProfilePreview>('preview_profile', { profile, example }),
    credentialStatus: () => call<CredentialStatus>('credential_status'),
    setCredential: (key, value) =>
      call<CredentialStatus>('set_credential', { key, value }),
    clearCredential: (key) =>
      call<CredentialStatus>('clear_credential', { key }),
    sourcesInfo: () => call<SourceInfo[]>('sources_info'),
    testSourceKey: (source) => call<KeyCheck>('test_source_key', { source }),
    integrationsView: () => call<IntegrationView[]>('integrations_view'),
    integrationsStatus: () => call<IntegrationView[]>('integrations_status'),
    checkService: (id) => call<ServiceCheck>('check_service', { id }),
    onIntegrationsChanged: (cb) =>
      listen(INTEGRATIONS_CHANGED_EVENT, () => cb()),
    testIntegration: (id) =>
      call<IntegrationTestResult>('test_integration', { id }),
    forgetIntegration: (id) =>
      call<IntegrationView[]>('forget_integration', { id }),
    openIntegrationHelp: (id) => call<void>('open_integration_help', { id }),
    searchEntryArt: (generation, entryId, media, query) =>
      call<CandidateView[]>('search_entry_art', {
        generation,
        entryId,
        media,
        query,
      }),
    entrySearchArt: (generation, entryId, media, candidate) =>
      image('entry_search_art', { generation, entryId, media, candidate }),
    setEntryArtFromSearch: (generation, entryId, media, candidate) =>
      call<EntryArtUpdate[]>('set_entry_art_from_search', {
        generation,
        entryId,
        media,
        candidate,
      }),
    clearIdentityOverride: (generation, entryId) =>
      call<void>('clear_identity_override', { generation, entryId }),
    checkForUpdates: (trigger) =>
      call<UpdateCheck>('check_update', { trigger }),
    downloadUpdate: () => call<void>('download_update'),
    onUpdateProgress: (cb) =>
      listen<UpdateProgress>(UPDATE_PROGRESS_EVENT, (e) => cb(e.payload)),
    installUpdate: () => call<UpdateInstall>('install_update'),
    restartApp: () => call<void>('restart_app'),
  };
}
