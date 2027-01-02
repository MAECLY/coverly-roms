/**
 * The one door from the UI to a backend: the Tauri app, or — in a plain
 * browser (`pnpm dev`) — the deterministic mock.
 */
import type { LibraryImage, RemovedImage } from './imageTypes';
import { hasTauriIpc, type AppInfo } from './appInfo';
import type { DropPoint } from './dropTarget';
import type {
  LocationProblems,
  MovePreview,
  ReclaimItem,
  StorageView,
} from './storageTypes';
import type {
  AddDevice,
  CardFileAction,
  DeviceAnswer,
  DeviceChange,
  DevicePlace,
  DeviceProbe,
  DeviceReadEvent,
  DeviceRows,
  DeviceRowsQuery,
  DeviceAnswers,
  DeviceTemplates,
  GameOnDevice,
  DeviceChoice,
  DeviceChoiceOf,
  DeviceDraft,
  DeviceDraftSpace,
  DeviceSpace,
  DeviceTake,
  DecideGames,
  DecidedGames,
  PickedGames,
  PickGames,
  DeviceSystem,
  DevicesView,
  OnDevicesView,
  OverviewPage,
  OverviewQuery,
} from './deviceTypes';
import type {
  DeviceCopyAnswer,
  DeviceCopyPlan,
  DeviceCopyView,
  DeviceJobRequest,
} from './deviceCopyTypes';
import type {
  DeviceOutAnswer,
  DeviceOutGames,
  DeviceRemoval,
  DeviceVersionChange,
  EmptiedKept,
  KeptCard,
} from './deviceOutTypes';
import type {
  BothAnswers,
  DeviceBothWays,
  DeviceBringGames,
  DeviceImport,
} from './deviceBringTypes';
import type {
  AddChoice,
  AddFinishedEvent,
  AddPlanView,
  AddProgressEvent,
  AddStarted,
  ArtImage,
  CategoryRef,
  CandidateOpts,
  CandidateView,
  SgdbGamePick,
  SgdbGameView,
  ChildArtReadView,
  ChildMedia,
  ChildView,
  CatalogStatus,
  CreditLink,
  CredentialKey,
  CredentialStatus,
  DecisionIn,
  DedupeJobView,
  DedupePlanView,
  DedupeProgressEvent,
  DedupeRequest,
  EntriesUpdated,
  EntryArtUpdate,
  ExportFormat,
  LibraryBackup,
  LibraryHome,
  ExtrasDropEvent,
  ExtrasMedia,
  ExtrasTextView,
  ExtrasUndone,
  ExtrasView,
  ExtrasWriteView,
  FillRequest,
  FolderProbe,
  GameDetailsView,
  GameIdKind,
  GameSheetView,
  FieldId,
  FieldValueView,
  IdentityView,
  IntegrationTestResult,
  IntegrationView,
  ServiceCheck,
  ItemFilter,
  ArtPlaces,
  CoversProgress,
  JobHistoryItem,
  MovedCovers,
  JobItemView,
  JobProgressEvent,
  JobView,
  KeyCheck,
  LargeConfirm,
  LibrarySettings,
  LibraryView,
  LinkId,
  MediaView,
  Media,
  OrganizeDecision,
  OrganizeJobView,
  OrganizePlanView,
  OrganizeProgressEvent,
  OrganizeRequest,
  OrganizeUndoView,
  PreviewExample,
  ProfileFile,
  ProfileInfo,
  SystemInfo,
  ProfilePreview,
  ProfileSaveOutcome,
  RecentLibrary,
  ScanProgress,
  Settings,
  SettingsPatch,
  SettingsUpdate,
  SettingsView,
  SourceId,
  SourceAnswer,
  SourceInfo,
  UndoView,
  UpdateCheck,
  UpdateInstall,
  UpdateProgress,
  UpdateTrigger,
  Volume,
  LocationsEvent,
  PathCheck,
  ProbeView,
  StructureHome,
  StructureUndo,
} from './types';
import type {
  CollectionChange,
  CollectionPatch,
  CollectionRule,
  CollectionsView,
  CollectionExportFormat,
  ExportReportView,
  GameFactsView,
  CollectionImportFormat,
  ImportPreviewView,
  ImportTarget,
  ShelfInput,
} from './collectionTypes';
import type {
  PlayApplyView,
  PlayerField,
  PlayerFieldMode,
  PlayerView,
  PlayImportKind,
  PlayPreviewView,
  TagChange,
  TagView,
  VariantKey,
  VariantsView,
} from './playerTypes';
import type {
  AchievementsView,
  CheckDoneEvent,
  CheckProgressEvent,
  CheckScope,
  CheckStarted,
  ImportAppliedView,
  IntegrityView,
  LibraryExportView,
  LibraryImportPreviewView,
  RaConnected,
} from './libraryDTypes';

/** How a collection export writes (K20, Miguel Q3). */
export interface ExportOptions {
  /** Written before each path in ES-DE and RetroArch files. */
  rom_path?: string;
  /** Replace files that are there; otherwise a «name (2).ext» is written. */
  overwrite?: boolean;
}

export interface Backend {
  readonly kind: 'tauri' | 'mock';
  /** Product name and the app and core versions. */
  appInfo(): Promise<AppInfo>;
  /** Whether the app's window is full screen. */
  windowFullscreen(): Promise<boolean>;
  /** Makes the app's window full screen, or gives it back. */
  setWindowFullscreen(on: boolean): Promise<void>;
  openLibrary(path: string, profileId?: string): Promise<LibraryView>;
  onScanProgress(cb: (p: ScanProgress) => void): Promise<() => void>;
  recentLibraries(): Promise<RecentLibrary[]>;
  forgetRecentLibrary(path: string): Promise<RecentLibrary[]>;
  /** Drives and SD cards connected now (a read-only listing). */
  mountedVolumes(): Promise<Volume[]>;
  /** Inicio's library: roots and their state, the shelf, the last
   * imports (library spec §7.2). Never creates the database. */
  libraryHome(): Promise<LibraryHome>;
  /** Creates the one library; the first root is the main one. */
  createLibrary(
    name: string,
    layout: string,
    roots: string[],
  ): Promise<LibraryHome>;
  addLibraryRoot(path: string): Promise<LibraryHome>;
  /** Only a root with no games. */
  removeLibraryRoot(rootId: string): Promise<LibraryHome>;
  /** Points a root that was not found at `path` (`root-mismatch` when it
   * does not hold the root's games). */
  locateLibraryRoot(rootId: string, path: string): Promise<LibraryHome>;
  /** Which of two identical volumes holds the root (`path`: one of its
   * `candidates`). */
  pickLibraryRoot(rootId: string, path: string): Promise<LibraryHome>;
  /** Opens a root: scanned when connected, else its snapshot (the view
   * then carries `offline`). */
  openLibraryRoot(rootId: string): Promise<LibraryView>;
  /** Opens the whole library as one view (library A.2 D27): connected
   * locations scanned, the others from their snapshot. */
  openMyLibrary(): Promise<LibraryView>;
  /** Reads one location again after its drive came back: a new
   * generation that keeps the other locations. */
  refreshLocation(generation: number, locationId: string): Promise<LibraryView>;
  /** Drives coming and going while the library is open. */
  onLibraryLocations(cb: (e: LocationsEvent) => void): Promise<() => void>;
  /** The onboarding's read of a folder; writes nothing. */
  probeLibraryFolder(path: string): Promise<ProbeView>;
  /** «Empiezo de cero»: system folders in an empty folder, then the
   * library on it (`structure-exists` when the folder has files). */
  createLibraryStructure(
    name: string,
    layout: string,
    location: string,
    systems: string[],
  ): Promise<StructureHome>;
  /** `location-matches` when the folder holds an offline location;
   * `disk-has-location` when its disk already has one. */
  addLibraryLocation(path: string): Promise<LibraryHome>;
  /** Takes a location out of the library; its files are not touched.
   * `forgetGames`: also when it has games (a backup is made first). */
  removeLibraryLocation(id: string, forgetGames: boolean): Promise<LibraryHome>;
  // «Dispositivos» (devices spec §13).
  /** The user's consoles and cards, and the connected ones to add. */
  listDevices(): Promise<DevicesView>;
  /** What a folder has that may be added, with what the user chose of it. */
  probeDevice(
    path: string,
    choice?: {
      profileId?: string | null;
      places?: DevicePlace[];
      systems?: DeviceSystem[];
    },
  ): Promise<DeviceProbe>;
  /** Adds it and reads it. `device-needs-answer` when it may be the
   * library or a known card and the request does not say which. */
  addDevice(request: AddDevice): Promise<DevicesView>;
  updateDevice(id: string, patch: DeviceChange): Promise<DevicesView>;
  /** None of its files is touched. */
  forgetDevice(id: string, cardFile: boolean): Promise<DevicesView>;
  /** Coverly's own file on the card; `create` and `update` read it first. */
  deviceCardFile(id: string, action: CardFileAction): Promise<DevicesView>;
  answerDevice(id: string, answer: DeviceAnswer): Promise<DevicesView>;
  /** Reads it in the background (`onDeviceRead`); `all`, every file again. */
  readDevice(id: string, all: boolean): Promise<void>;
  stopDeviceRead(id: string): Promise<void>;
  /** A page of its table, as it was last read. */
  /** `fresh`: what it follows is worked out again. */
  deviceComparison(
    id: string,
    query: DeviceRowsQuery,
    fresh?: boolean,
  ): Promise<DeviceRows>;
  /** Chooses games for a device, or stops taking them; nothing is copied. */
  pickDeviceGames(id: string, request: PickGames): Promise<PickedGames>;
  /** Keeps what the device has, or has both; nothing is copied. */
  decideDeviceGames(id: string, request: DecideGames): Promise<DecidedGames>;
  /** Some games, with what may go with each one. */
  deviceChoice(id: string, of: DeviceChoiceOf): Promise<DeviceChoice>;
  /** The space that everything would take with a draft; nothing is stored. */
  deviceDraftSpace(id: string, draft: DeviceDraft): Promise<DeviceDraftSpace>;
  /** Stores a draft, all or nothing; nothing is copied. */
  takeDeviceDraft(id: string, draft: DeviceDraft): Promise<PickedGames>;
  /** What a device says of all that goes, and who says another thing. */
  deviceAnswers(id: string): Promise<DeviceAnswers>;
  /** `take` null: as inherited. Without `game`, of the device. */
  setDeviceRule(
    id: string,
    game: string | null,
    part: string,
    take: DeviceTake | null,
  ): Promise<void>;
  /** One part of every game of a system; `take` null: as the device says. */
  setDeviceSystemRule(
    id: string,
    system: string,
    part: string,
    take: DeviceTake | null,
  ): Promise<void>;
  /** Whether the games of a system go. */
  setDeviceSystemGoes(id: string, system: string, goes: boolean): Promise<void>;
  /** The system goes as its device says; its games keep their answers. */
  forgetDeviceSystem(id: string, system: string): Promise<void>;
  /** Without `take`, as its part says. `item`: its path in the game. */
  setDeviceItem(
    id: string,
    game: string,
    item: string,
    take: boolean | null,
  ): Promise<void>;
  /** Which games of the library each device has. */
  gamesOnDevices(): Promise<OnDevicesView>;
  /** A page of the table of all the devices, as they were last read;
   * `token`, the one of the page before. */
  devicesOverview(
    query: OverviewQuery,
    offset: number,
    limit: number,
    token: number | null,
  ): Promise<OverviewPage>;
  /** One game on every device. */
  gameOnDevices(game: string): Promise<GameOnDevice[]>;
  /** The game goes as its device says. */
  forgetDeviceAnswers(id: string, game: string): Promise<void>;
  /** The space of everything with the whole library; nothing is stored. */
  wholeLibrarySpace(id: string): Promise<DeviceSpace>;
  /** The templates, and what each one would do to a device. */
  deviceTemplates(id: string): Promise<DeviceTemplates>;
  applyDeviceTemplate(
    id: string,
    template: string,
    dropExceptions: boolean,
  ): Promise<void>;
  /** Keeps what the device says now with a name. */
  saveDeviceTemplate(id: string, name: string): Promise<void>;
  deleteDeviceTemplate(template: string): Promise<void>;
  takeWholeLibrary(id: string, on: boolean): Promise<void>;
  /** The device follows these collections and no other. */
  followDeviceCollections(id: string, collections: string[]): Promise<void>;
  /** Reads one game whole, on both sides. */
  checkDeviceGame(id: string, game: string): Promise<void>;
  /** `libraryGame` null: it is none of the library's. */
  pairDeviceGame(game: string, libraryGame: string | null): Promise<void>;
  onDevices(cb: (view: DevicesView) => void): Promise<() => void>;
  onDeviceRead(cb: (event: DeviceReadEvent) => void): Promise<() => void>;
  /** What the device would get now; `allCovers`: also the covers that lack
   * the games that were there before. The card is held until it is applied
   * or `closeDeviceSync` lets go of it. */
  planDeviceSync(id: string, allCovers: boolean): Promise<DeviceCopyPlan>;
  /** Copies that list (`onDeviceCopy`); `large`: it was asked twice. */
  applyDeviceSync(
    id: string,
    token: string,
    saidYes: boolean,
    large: boolean,
  ): Promise<DeviceCopyAnswer>;
  /** What removing those games would do (`closeDeviceSync` lets go of the
   * card, as with a copy). */
  planDeviceRemoval(id: string, of: DeviceOutGames): Promise<DeviceRemoval>;
  /** Removes that list; how it goes is told by `onDeviceCopy`. */
  applyDeviceRemoval(
    id: string,
    token: string,
    saidYes: boolean,
  ): Promise<DeviceOutAnswer<DeviceRemoval>>;
  /** What changing those games, by their ids there, for the library's
   * version would do. */
  planDeviceChange(id: string, games: string[]): Promise<DeviceVersionChange>;
  applyDeviceChange(
    id: string,
    token: string,
    saidYes: boolean,
  ): Promise<DeviceOutAnswer<DeviceVersionChange>>;
  /** What bringing those games to the library would do. */
  planDeviceImport(id: string, of: DeviceBringGames): Promise<DeviceImport>;
  /** Brings that list; how it goes is told by `onDeviceCopy`. */
  applyDeviceImport(
    id: string,
    token: string,
    large: boolean,
  ): Promise<DeviceOutAnswer<DeviceImport>>;
  /** What both directions would do with those answers. They are not kept
   * until it is applied. */
  planDeviceBoth(id: string, answers: BothAnswers): Promise<DeviceBothWays>;
  /** `kept`: there was nothing to do but to keep the answers. */
  applyDeviceBoth(
    id: string,
    token: string,
    saidYes: boolean,
    large: boolean,
  ): Promise<DeviceOutAnswer<DeviceBothWays> | { kind: 'kept' }>;
  /** What this computer keeps of games that left a card, the newest first. */
  keptFiles(): Promise<KeptCard[]>;
  /** Deletes for good what those jobs keep; what has no other copy stays
   * unless it is asked for. */
  emptyKeptFiles(jobs: string[], alsoOnlyCopies: boolean): Promise<EmptiedKept>;
  /** Of two versions, the one that works with RetroAchievements goes. */
  preferDeviceRa(id: string, on: boolean): Promise<void>;
  closeDeviceSync(): Promise<void>;
  stopDeviceSync(): Promise<void>;
  resumeDeviceSync(request: DeviceJobRequest): Promise<DeviceCopyAnswer>;
  undoDeviceSync(request: DeviceJobRequest): Promise<DeviceCopyAnswer>;
  /** «Darlo por terminado»: nothing is written on the card. */
  closeDeviceJob(job: string): Promise<DevicesView>;
  /** The copy that runs, or how the last one ended. */
  deviceCopy(): Promise<DeviceCopyView | null>;
  /** Resolves when the card can be taken out. */
  ejectDevice(id: string): Promise<void>;
  /** The folder of a system that the device has none for. */
  setDeviceFolder(id: string, system: string, folder: string): Promise<void>;
  onDeviceCopy(cb: (view: DeviceCopyView) => void): Promise<() => void>;
  // «Almacenamiento» (storage spec §6).
  libraryStorage(): Promise<StorageView>;
  setMainLocation(id: string): Promise<StorageView>;
  /** New games of `system` go to location `id`; games already in the
   * library stay where they are. */
  setLocationRule(system: string, id: string): Promise<StorageView>;
  clearLocationRule(system: string): Promise<StorageView>;
  dismissDiskNotice(volumeId: string): Promise<StorageView>;
  /** What the last scan and the last check found missing or changed. */
  locationProblems(id: string): Promise<LocationProblems>;
  planMove(games: string[], to: string): Promise<MovePreview>;
  /** Runs as an organise job (`onOrganizeChanged`); `large-transfer`
   * without the confirmation the preview's `large` asks for. */
  applyMove(planId: number, confirm?: LargeConfirm): Promise<OrganizeJobView>;
  reclaimSuggestions(): Promise<ReclaimItem[]>;
  /** Sets the suggestions `ids` aside, as an organise job. */
  applyReclaim(ids: string[], trash: boolean): Promise<OrganizeJobView>;
  /** «Actualizar ruta» of an offline or missing location. */
  updateLocationPath(id: string, path: string): Promise<LibraryHome>;
  /** What «Actualizar ruta» would check for `path` (nothing written;
   * `location-online` while the location is connected). */
  checkLocationPath(id: string, path: string): Promise<PathCheck>;
  /** «Deshacer las carpetas creadas» of structure job `job`. */
  undoLibraryStructure(job: string): Promise<StructureUndo>;
  /** Where «Empiezo de cero» proposes the library (never looked at). */
  defaultFreshLocation(): Promise<string>;
  libraryBackups(): Promise<LibraryBackup[]>;
  /** Restores a backup; the current database is kept aside. */
  restoreLibraryBackup(name: string): Promise<LibraryHome>;
  librarySettings(): Promise<LibrarySettings>;
  setLibrarySettings(s: LibrarySettings): Promise<LibrarySettings>;
  /** `still`: a kept animated image as its first frame. */
  readArt(
    generation: number,
    entryId: number,
    media: Media,
    still?: boolean,
  ): Promise<ArtImage>;
  identifyEntry(generation: number, entryId: number): Promise<IdentityView>;
  revealEntry(generation: number, entryId: number): Promise<void>;
  /** The game panel's lazy, offline facts (part C D3). `request` comes
   * back in the answer: drop one that is not the latest. */
  gameDetails(
    generation: number,
    entryId: number,
    request: number,
  ): Promise<GameDetailsView>;
  /** A game's sheet (tanda B §7.2): local data only, never a request.
   * `request` comes back: drop an answer that is not the latest. */
  gameSheet(
    generation: number,
    entryId: number,
    request: number,
  ): Promise<GameSheetView>;
  /** «Actualizar desde las fuentes»: the sources that are on, online;
   * a source that fails is a note on the sheet. */
  refreshGameSheet(
    generation: number,
    entryId: number,
    request: number,
  ): Promise<GameSheetView>;
  /** The person's own value (`null`: empty by choice). */
  setGameField(
    generation: number,
    entryId: number,
    field: FieldId,
    qualifier: string,
    value: FieldValueView | null,
  ): Promise<GameSheetView>;
  /** Back to the sources' value. */
  revertGameField(
    generation: number,
    entryId: number,
    field: FieldId,
    qualifier: string,
  ): Promise<GameSheetView>;
  /** The person's own id (`null`: no id). */
  setGameExtId(
    generation: number,
    entryId: number,
    kind: GameIdKind,
    value: string | null,
  ): Promise<GameSheetView>;
  /** Back to the sources' id. */
  revertGameExtId(
    generation: number,
    entryId: number,
    kind: GameIdKind,
  ): Promise<GameSheetView>;
  /** Opens the provider's game page (the URL is built in Rust). */
  openExtId(kind: GameIdKind, value: string): Promise<void>;
  /** Opens the image of a slot at the server it came from. */
  openArtOrigin(
    generation: number,
    entryId: number,
    media: Media,
  ): Promise<void>;
  /** The image the library keeps for a slot, connected or not. */
  /** How many images Coverly wrote or was given («Imágenes»). */
  countLibraryImages(generation: number): Promise<number>;
  /** Every image of the connected locations, and what is known of each. */
  libraryImages(generation: number): Promise<LibraryImage[]>;
  /** One image, its digest checked: what the viewer says of it. */
  libraryImage(
    generation: number,
    entryId: number,
    media: Media,
  ): Promise<LibraryImage>;
  /** A small picture of an image, at most 640 × 480. */
  libraryImageThumb(
    generation: number,
    entryId: number,
    media: Media,
  ): Promise<ArtImage>;
  removeLibraryImage(
    generation: number,
    entryId: number,
    media: Media,
  ): Promise<RemovedImage>;
  /** Brings back the last image removed; `nothing-to-undo` once something
   * newer was written. */
  undoRemoveLibraryImage(
    generation: number,
    ticket: number,
  ): Promise<EntryArtUpdate[]>;
  readKeptArt(
    generation: number,
    entryId: number,
    media: Media,
  ): Promise<ArtImage>;
  /** Makes this revision the default of its group in this library (D7);
   * answers the library's choices (version group → `rel_path`). */
  setDefaultRevision(
    generation: number,
    entryId: number,
  ): Promise<Record<string, string>>;
  /** «Leer el arte incluido»: the art the game's updates and DLC carry in
   * the clear, into their empty slots (an undoable job, D11 b). */
  readChildArt(generation: number, entryId: number): Promise<ChildArtReadView>;
  /** «Buscar arte» on an update or DLC: a title search for child
   * `childIndex` (ScreenScraper and SteamGridDB results only). Nothing is
   * written. */
  searchChildArt(
    generation: number,
    entryId: number,
    childIndex: number,
    query: string,
  ): Promise<CandidateView[]>;
  /** A child search result, as it would be written. */
  childSearchArt(
    generation: number,
    entryId: number,
    childIndex: number,
    candidate: number,
  ): Promise<ArtImage>;
  /** Writes result `candidate` of the child's last search into its
   * `slot`, on an explicit pick only. Answers the game's children again. */
  setChildArtFromSearch(
    generation: number,
    entryId: number,
    childIndex: number,
    slot: ChildMedia,
    candidate: number,
  ): Promise<ChildView[]>;
  /** One art slot of an update or DLC, by index (never a path). */
  readChildArtBytes(
    generation: number,
    entryId: number,
    childIndex: number,
    slot: ChildMedia,
  ): Promise<ArtImage>;
  pickFolder(): Promise<string | null>;
  /** One file, or `null` when the person cancels. */
  pickFile(extensions?: readonly string[]): Promise<string | null>;
  // Collections and the Vitrina (tanda 3.3 §7.1): kept by game id; the
  // webview counts members and evaluates smart rules itself.
  libraryCollections(): Promise<CollectionsView>;
  libraryGameFacts(): Promise<Record<string, GameFactsView>>;
  createCollection(req: {
    name: string;
    kind: 'manual' | 'smart';
    rule?: CollectionRule;
    icon?: string;
    color?: string;
    games?: string[];
  }): Promise<CollectionChange>;
  updateCollection(
    id: string,
    patch: CollectionPatch,
  ): Promise<CollectionChange>;
  deleteCollection(id: string): Promise<CollectionChange>;
  /** Refused with `location-offline` for a game whose drive is away. */
  setCollectionMembers(
    id: string,
    add: string[],
    remove: string[],
  ): Promise<CollectionChange>;
  orderCollection(id: string, games: string[]): Promise<CollectionChange>;
  orderCollections(ids: string[]): Promise<CollectionChange>;
  convertCollection(id: string, games: string[]): Promise<CollectionChange>;
  setShowcaseShelves(shelves: ShelfInput[]): Promise<CollectionChange>;
  undoCollectionChange(undo: number): Promise<CollectionsView>;
  exportCollections(
    ids: string[],
    format: CollectionExportFormat,
    dest: string,
    options?: ExportOptions,
  ): Promise<ExportReportView>;
  /** The files that export would replace; nothing is written. */
  exportConflicts(
    ids: string[],
    format: CollectionExportFormat,
    dest: string,
    options?: ExportOptions,
  ): Promise<string[]>;
  previewCollectionImport(
    path: string,
    format: CollectionImportFormat,
  ): Promise<ImportPreviewView>;
  applyCollectionImport(
    token: string,
    targets: ImportTarget[],
  ): Promise<CollectionChange>;
  locationCollectionCount(id: string): Promise<number>;
  // Tags, variants and player state (tanda C §7.1): kept by game id; a
  // change to a game whose drive is away is refused (`location-offline`).
  libraryTags(): Promise<TagView[]>;
  /** An existing name (case folded) returns it with `undo: 0`. */
  createTag(name: string): Promise<TagChange>;
  renameTag(id: string, name: string): Promise<TagChange>;
  deleteTag(id: string): Promise<TagChange>;
  /** Adds tags by name (new names make new tags) and removes by id, on
   * every game, as one undoable change. */
  tagGames(
    games: string[],
    add: string[],
    remove: string[],
  ): Promise<TagChange>;
  undoTagChange(undo: number): Promise<TagView[]>;
  gamePlayer(game: string): Promise<PlayerView>;
  setPlayerField(
    game: string,
    field: PlayerField,
    value: unknown,
    mode: PlayerFieldMode,
  ): Promise<PlayerView>;
  gameVariants(game: string): Promise<VariantsView>;
  /** `null` goes back to the sources. */
  setGameVariants(
    game: string,
    variants: VariantKey[] | null,
  ): Promise<VariantsView>;
  previewPlayImport(
    kind: PlayImportKind,
    path: string,
    utcOffsetMinutes: number,
  ): Promise<PlayPreviewView>;
  applyPlayImport(
    token: string,
    exclude: string[],
    include: string[],
  ): Promise<PlayApplyView>;
  undoPlayImport(undo: number): Promise<void>;
  // Tanda D (§7.1): RetroAchievements, the library check, the copy.
  /** «Guardar y probar»: asks the profile and keeps the account's id and
   * the key in the keychain (never the name). */
  raConnect(user: string, key: string): Promise<RaConnected>;
  /** The sheet's «Logros» block, from what the library knows. */
  gameAchievements(game: string): Promise<AchievementsView>;
  /** «Actualizar logros»: asks RetroAchievements about one game. */
  refreshAchievements(game: string): Promise<AchievementsView>;
  /** The image (PNG) of a badge the sheet shows, through Coverly. */
  achievementBadge(url: string): Promise<ArrayBuffer>;
  /** The background pass after a scan changed the achievements. */
  onAchievementsChanged(cb: () => void): Promise<() => void>;
  /** One check at a time (`busy` otherwise); its progress and end come
   * through `onLibraryCheck`. */
  startLibraryCheck(
    scope: CheckScope,
    integrity: boolean,
    ra: boolean,
    downloadDats: boolean,
  ): Promise<CheckStarted>;
  cancelLibraryCheck(task: number): Promise<void>;
  onLibraryCheck(
    progress: (e: CheckProgressEvent) => void,
    done: (e: CheckDoneEvent) => void,
  ): Promise<() => void>;
  gameIntegrity(game: string): Promise<IntegrityView>;
  /** About how many bytes an export writes. */
  libraryExportSize(withArt: boolean, withDevices: boolean): Promise<number>;
  /** The save dialog, then the export; `null` when it was cancelled. */
  exportLibrary(
    withArt: boolean,
    withDevices: boolean,
  ): Promise<LibraryExportView | null>;
  inspectLibraryImport(path: string): Promise<LibraryImportPreviewView>;
  applyLibraryImport(token: string): Promise<ImportAppliedView>;
  /** The last import of this session only. */
  undoLibraryImport(): Promise<LibraryHome>;
  /**
   * A folder dropped from the OS, to open as a library, with where it
   * landed (CSS pixels). Drops over the Extras section or while a dialog
   * or the viewer is open are not reported (part D D11).
   */
  onFolderDrop(
    cb: (path: string, point: DropPoint) => void,
  ): Promise<() => void>;
  /* A game's Extras/ (part D). Files by `(rev, index)` of the last
   * listing, drops by token, adds by plan: never a path (D22). A write
   * answers the next listing; a stale `rev` is `extras-changed`. */
  extrasList(generation: number, entryId: number): Promise<ExtrasView>;
  /** Renames file `index` to the typed `stem`; its extension stays. */
  extrasRename(
    generation: number,
    entryId: number,
    rev: number,
    index: number,
    stem: string,
  ): Promise<ExtrasWriteView>;
  extrasMove(
    generation: number,
    entryId: number,
    rev: number,
    files: number[],
    to: CategoryRef,
  ): Promise<ExtrasWriteView>;
  /** To the Trash, or set aside where the drive has none; never deleted. */
  extrasTrash(
    generation: number,
    entryId: number,
    rev: number,
    files: number[],
  ): Promise<ExtrasWriteView>;
  extrasSetTags(
    generation: number,
    entryId: number,
    rev: number,
    index: number,
    tags: string[],
  ): Promise<ExtrasWriteView>;
  /** «Olvidar» record `missing` of «No encontrados». */
  extrasForget(
    generation: number,
    entryId: number,
    rev: number,
    missing: number,
  ): Promise<ExtrasWriteView>;
  extrasCategoryCreate(
    generation: number,
    entryId: number,
    rev: number,
    name: string,
  ): Promise<ExtrasWriteView>;
  extrasCategoryRename(
    generation: number,
    entryId: number,
    rev: number,
    from: string,
    to: string,
  ): Promise<ExtrasWriteView>;
  /** Its files to the Trash, then its emptied folder. */
  extrasCategoryRemove(
    generation: number,
    entryId: number,
    rev: number,
    name: string,
  ): Promise<ExtrasWriteView>;
  /** Undoes Extras job `job` of this game; answers its listing after. */
  extrasUndo(
    generation: number,
    entryId: number,
    job: string,
  ): Promise<ExtrasUndone>;
  /** «Añadir archivos»: the native picker (opened by Rust), then the plan
   * the add dialog shows; `null` when cancelled. */
  extrasAddPick(
    generation: number,
    entryId: number,
  ): Promise<AddPlanView | null>;
  /** The plan of OS drop `token` (a drop on no category). */
  extrasAddPlan(
    generation: number,
    entryId: number,
    token: number,
  ): Promise<AddPlanView>;
  /** Copies the chosen files of `plan`, each to its category. */
  extrasAddCommit(
    generation: number,
    entryId: number,
    rev: number,
    plan: number,
    choices: AddChoice[],
  ): Promise<AddStarted>;
  /** Copies what OS drop `token` recorded into `category`. */
  extrasAddDropped(
    generation: number,
    entryId: number,
    rev: number,
    token: number,
    category: CategoryRef,
  ): Promise<AddStarted>;
  /** «Cancelar» on background add `add`: stops after the current file. */
  extrasAddCancel(add: number): Promise<boolean>;
  /** Grants file `index` to the viewer and answers its URL. */
  extrasMedia(
    generation: number,
    entryId: number,
    rev: number,
    index: number,
  ): Promise<ExtrasMedia>;
  extrasReadText(
    generation: number,
    entryId: number,
    rev: number,
    index: number,
  ): Promise<ExtrasTextView>;
  extrasReveal(
    generation: number,
    entryId: number,
    rev: number,
    index: number,
  ): Promise<void>;
  /** Allow-listed types only; anything else is refused (reveal-only). */
  extrasOpenExternal(
    generation: number,
    entryId: number,
    rev: number,
    index: number,
  ): Promise<void>;
  /** OS drops Rust recorded by token, `position` in CSS pixels (D11). */
  onExtrasDrop(cb: (e: ExtrasDropEvent) => void): Promise<() => void>;
  /** Where an OS drag is over the window, in CSS pixels; `null` when it
   * left or dropped. HTML5 `dragover` never fires while Tauri handles
   * drops, so this drives the drop zones' highlight (D11). */
  onExtrasDragOver(cb: (point: DropPoint | null) => void): Promise<() => void>;
  onExtrasProgress(cb: (e: AddProgressEvent) => void): Promise<() => void>;
  /** A background add ended. */
  onExtrasAdded(cb: (e: AddFinishedEvent) => void): Promise<() => void>;
  startFill(generation: number, request: FillRequest): Promise<JobView>;
  /** Asks these sources now about what `job` left waiting for them. */
  checkFillSources(job: number, sources: string[]): Promise<SourceAnswer[]>;
  fillJob(): Promise<JobView | null>;
  fillJobItems(job: number, filter: ItemFilter): Promise<JobItemView[]>;
  decideFill(job: number, decisions: DecisionIn[]): Promise<JobView>;
  runFill(job: number): Promise<JobView>;
  resumeFill(job: number): Promise<JobView>;
  /** «Continuar sin {disco}»: leaves the paused location and goes on
   * with the others (library A.2 D56). */
  skipFillLocation(job: number): Promise<JobView>;
  cancelFill(job: number): Promise<JobView>;
  candidateArt(
    job: number,
    index: number,
    candidate: number,
  ): Promise<ArtImage>;
  undoLastJob(generation: number): Promise<UndoView>;
  jobHistory(): Promise<JobHistoryItem[]>;
  /** Moves the pictures location `location` (its index in the view) has
   * where its frontend does not look; answers when it ends. */
  moveMisplacedCovers(
    generation: number,
    location: number,
  ): Promise<MovedCovers>;
  /** Ends the running move after the picture it is on. */
  cancelMisplacedCovers(): Promise<void>;
  onCoversProgress(cb: (e: CoversProgress) => void): Promise<() => void>;
  /** The art of the open library read again (after an undo). */
  refreshArtPlaces(generation: number): Promise<ArtPlaces>;
  onJobProgress(cb: (e: JobProgressEvent) => void): Promise<() => void>;
  onJobChanged(cb: (v: JobView) => void): Promise<() => void>;
  onEntriesUpdated(cb: (e: EntriesUpdated) => void): Promise<() => void>;
  /** Every candidate (page 0), or one more SteamGridDB page / one style
   * (art slots D22). A new type the layout lacks is listed too (D26). */
  entryCandidates(
    generation: number,
    entryId: number,
    media: Media,
    opts?: CandidateOpts,
  ): Promise<CandidateView[]>;
  /** The candidate as it would be written, or its small preview. */
  entryCandidateArt(
    generation: number,
    entryId: number,
    media: Media,
    candidate: number,
    thumb?: boolean,
    /** The original bytes of an animated candidate (hover). */
    animated?: boolean,
  ): Promise<ArtImage>;
  /** SteamGridDB games for a title (default: the entry's). */
  sgdbGames(
    generation: number,
    entryId: number,
    query?: string,
  ): Promise<SgdbGameView[]>;
  /** Records (or forgets, with null) the SteamGridDB game of an entry. */
  setSgdbGame(
    generation: number,
    entryId: number,
    game: SgdbGamePick | null,
  ): Promise<SgdbGameView | null>;
  /** Drops the pinned image of a slot and restores the one before it;
   * with `forget` («Quitar»), drops both. */
  clearEntryChoice(
    generation: number,
    entryId: number,
    media: Media,
    forget?: boolean,
  ): Promise<EntryArtUpdate[]>;
  setEntryArt(
    generation: number,
    entryId: number,
    media: Media,
    candidate: number,
  ): Promise<EntryArtUpdate[]>;
  /** Opens a native image picker; null when the user cancels. */
  setEntryArtFromFile(
    generation: number,
    entryId: number,
    media: Media,
  ): Promise<EntryArtUpdate[] | null>;
  removeEntryArt(
    generation: number,
    entryId: number,
    media: Media,
  ): Promise<EntryArtUpdate[]>;
  /** Every connected location of an open library in one file. Saves
   * through a native dialog; the file name, or null when cancelled. */
  exportAudit(generation: number, format: ExportFormat): Promise<string | null>;
  exportJobReport(job: number, format: ExportFormat): Promise<string | null>;

  /* Organising a loose pile (organise spec §4, §11): the backend keeps
   * each dry run; the UI sends back only its id and the decisions. */
  /** A quick, name-only look at a folder no layout was detected in. */
  probeFolder(path: string): Promise<FolderProbe>;
  /** Plans organising `request.source` (progress via `onOrganizeProgress`). */
  organizePlan(
    request: OrganizeRequest,
    decisions?: OrganizeDecision[],
  ): Promise<OrganizePlanView>;
  /** Stops planning `planId`; its `organizePlan` rejects with `cancelled`. */
  organizeCancel(planId: number): Promise<void>;
  /** Starts applying plan `planId`; the end arrives via `onOrganizeChanged`.
   * `job-running` while a fill job runs or is paused (and fills refuse meanwhile).
   * `large-transfer` (with the numbers, `huge` and `rest`) when the decided
   * plan writes 10 GB or more or has huge items, and `confirm` does not name
   * every huge item or is below its bytes (spec D23, adjustments D16). A
   * declined huge item is sent as a `decline` decision. */
  organizeApply(
    planId: number,
    decisions: OrganizeDecision[],
    confirm?: LargeConfirm,
  ): Promise<OrganizeJobView>;
  /** Continues a paused or interrupted organise job into its journal. */
  organizeResume(job: string): Promise<OrganizeJobView>;
  /** Stops the running organise apply before its next item. */
  organizeCancelApply(): Promise<void>;
  /** Undoes organise job `job`; newer jobs under it refuse with
   * `later-jobs` unless `includeLater`. */
  organizeUndo(job: string, includeLater: boolean): Promise<OrganizeUndoView>;
  /** Saves plan `planId` as JSON through a native dialog; null when cancelled. */
  organizeExportPlan(planId: number): Promise<string | null>;
  /** The icon a pile's update, DLC or demo carries in the clear, read
   * from its source file for its row (addon views D15); by plan and item
   * id, never a path. Nothing is written; rejects with `art-missing` when
   * the package has none in the clear. */
  organizeChildThumb(planId: number, itemId: number): Promise<ArtImage>;
  onOrganizeProgress(
    cb: (e: OrganizeProgressEvent) => void,
  ): Promise<() => void>;
  onOrganizeChanged(cb: (v: OrganizeJobView) => void): Promise<() => void>;

  /* Duplicates (duplicates spec §11, §12): the backend keeps each plan
   * under its id; the UI sends back only the id and its picks. Undo goes
   * through `organizeUndo`. */
  /** Looks for duplicates in the library at `root`, or in every connected
   * location of the library with null (a dry run; progress
   * via `onDedupeProgress`). Missing options take `settings.dedupe`. */
  dedupePlan(
    root: string | null,
    opts?: DedupeRequest,
  ): Promise<DedupePlanView>;
  /** Stops planning `planId`; its `dedupePlan` rejects with `cancelled`. */
  dedupeCancel(planId: number): Promise<void>;
  /** Plan `planId` with other levels, rules or destination (nothing is
   * read again). */
  dedupeRegroup(planId: number, opts: DedupeRequest): Promise<DedupePlanView>;
  /** Keeps member `member` of group `group` (remembered for next time). */
  dedupeSetKeeper(
    planId: number,
    group: number,
    member: number,
  ): Promise<DedupePlanView>;
  /** Leaves group `group` alone (or takes it back). */
  dedupeSkipGroup(
    planId: number,
    group: number,
    skip: boolean,
  ): Promise<DedupePlanView>;
  /** Leaves every group of `system` alone (or takes them back). */
  dedupeSkipSystem(
    planId: number,
    system: string,
    skip: boolean,
  ): Promise<DedupePlanView>;
  /** Forgets the keepers chosen for `root` (`systems`, or all); how many. */
  dedupeResetChoices(root: string | null, systems?: string[]): Promise<number>;
  /** Sets the extras of plan `planId` aside; the end arrives via
   * `onDedupeChanged`. `job-running` while a fill or organise job writes.
   * `keepers` are the groups that act on the screen, each with the copy
   * that stays: `dedupe-plan-changed` when the plan has others. */
  dedupeApply(
    planId: number,
    keepers: [group: number, member: number][],
  ): Promise<DedupeJobView>;
  /** Stops the running duplicates apply between groups. */
  dedupeCancelApply(): Promise<void>;
  /** The current (or last) duplicates apply of this session. */
  dedupeJob(): Promise<DedupeJobView | null>;
  /** Continues a paused or interrupted duplicates job into its journal. */
  dedupeResume(job: string): Promise<DedupeJobView>;
  /** Saves plan `planId` as JSON through a native dialog; null when cancelled. */
  dedupeExportPlan(planId: number): Promise<string | null>;
  /** Shows `path` in Finder / Explorer: only inside the open library or a
   * duplicates plan's library or quarantine. */
  revealPath(path: string): Promise<void>;
  /** A duplicate group's cover (`member` null) or a copy's own art;
   * rejects `art-missing` when there is none. Offline only. */
  dedupeArt(
    planId: number,
    group: number,
    member: number | null,
    media: MediaView,
  ): Promise<ArrayBuffer>;
  onDedupeProgress(cb: (e: DedupeProgressEvent) => void): Promise<() => void>;
  onDedupeChanged(cb: (v: DedupeJobView) => void): Promise<() => void>;

  /* Settings (§9): field problems come back as data, not errors. */
  getSettings(): Promise<SettingsView>;
  updateSettings(patch: SettingsPatch): Promise<SettingsUpdate>;
  /** Defaults again; the recent libraries are kept. */
  resetSettings(): Promise<SettingsView>;
  onSettingsChanged(cb: (s: Settings) => void): Promise<() => void>;
  /** Folders and links are fixed ids: the webview never names a path or URL. */
  openConfigFolder(): Promise<void>;
  openLogsFolder(): Promise<void>;
  openLink(link: LinkId): Promise<void>;
  /** Opens the site or licence of credit entry `id` (the URL comes from
   * the compiled-in credits file); `bad-request` for an unknown id or a
   * missing link (adjustments D27). */
  openCredit(id: string, which: CreditLink): Promise<void>;

  /* The optional Switch name catalogue (adjustments D2–D10). `locale` is
   * the language the UI shows (the region file follows it while the
   * language setting is automatic). */
  catalogStatus(locale?: string): Promise<CatalogStatus>;
  /** Downloads now or refreshes when due (progress via
   * `onCatalogProgress`); `bad-request` while the setting is off. */
  catalogUpdate(locale?: string): Promise<CatalogStatus>;
  onCatalogProgress(cb: (s: CatalogStatus) => void): Promise<() => void>;
  /** Stops a running catalogue download. */
  catalogCancel(): Promise<void>;
  /** «Borrar catálogo»; the status after it. */
  catalogRemove(): Promise<CatalogStatus>;
  /** The cached eShop icon of title `tid` (16 hex digits), fetched on
   * demand while «Iconos de Switch» is on; `art-missing` otherwise. */
  catalogIcon(tid: string): Promise<ArtImage>;
  /** Bytes used by the downloaded-art cache. */
  cacheUsage(): Promise<number>;
  /** Clears the cache (refused while a job runs); the bytes freed. */
  clearCache(): Promise<number>;

  /* Layout profiles: built-ins read-only, custom ones editable. */
  listProfiles(): Promise<ProfileInfo[]>;
  /** The systems Coverly knows, by name (organise pickers). */
  listSystems(): Promise<SystemInfo[]>;
  /** `replaces` = the id the profile had (a rename), null for a new one. */
  saveProfile(
    profile: ProfileFile,
    replaces: string | null,
  ): Promise<ProfileSaveOutcome>;
  deleteProfile(id: string): Promise<ProfileInfo[]>;
  previewProfile(
    profile: ProfileFile,
    example: PreviewExample,
  ): Promise<ProfilePreview>;

  /* Source credentials: values go in once and never come back. */
  credentialStatus(): Promise<CredentialStatus>;
  setCredential(key: CredentialKey, value: string): Promise<CredentialStatus>;
  clearCredential(key: CredentialKey): Promise<CredentialStatus>;

  /* Sources (M6): which are built/ready, and a cheap key check; keys never come back. */
  sourcesInfo(): Promise<SourceInfo[]>;
  testSourceKey(source: SourceId): Promise<KeyCheck>;

  /* «Integraciones» (integrations spec): one view per working integration
   * of the registry, with presence flags and a state, never a value.
   * Opening the tab sends nothing over the network (D9). */
  integrationsView(): Promise<IntegrationView[]>;
  /** The same views plus the services without a card, for the status
   * item. It never sends anything nor reads the keychain. */
  integrationsStatus(): Promise<IntegrationView[]>;
  /** «Comprobar»: like `testIntegration`, but a service rests for a
   * minute, or for as long as it asked. */
  checkService(id: string): Promise<ServiceCheck>;
  /** Something the status item shows changed. */
  onIntegrationsChanged(cb: () => void): Promise<() => void>;
  /** «Probar conexión»: one cheap request with the stored keys; the
   * verdict and any quota become the card's state for the session. */
  testIntegration(id: string): Promise<IntegrationTestResult>;
  /** «Olvidar credenciales»: clears every field of `id`; the fresh view. */
  forgetIntegration(id: string): Promise<IntegrationView[]>;
  /** Opens the service's official account or API page (the URL comes from
   * the registry in Rust, never from the webview). */
  openIntegrationHelp(id: string): Promise<void>;

  /* Drawer "Search by title" (manual identity, D32). */
  searchEntryArt(
    generation: number,
    entryId: number,
    media: Media,
    query: string,
  ): Promise<CandidateView[]>;
  entrySearchArt(
    generation: number,
    entryId: number,
    media: Media,
    candidate: number,
  ): Promise<ArtImage>;
  setEntryArtFromSearch(
    generation: number,
    entryId: number,
    media: Media,
    candidate: number,
  ): Promise<EntryArtUpdate[]>;
  clearIdentityOverride(generation: number, entryId: number): Promise<void>;

  /* In-app updates (M7): driven from Rust, never from the webview. */
  /** Checks the channel's manifest; a `startup` check with "check on start"
   * off requests nothing and answers `skipped`. */
  checkForUpdates(trigger: UpdateTrigger): Promise<UpdateCheck>;
  /** Downloads and verifies the offered update (progress via `onUpdateProgress`). */
  downloadUpdate(): Promise<void>;
  onUpdateProgress(cb: (p: UpdateProgress) => void): Promise<() => void>;
  /** Installs the downloaded update; `job-running` while a fill job runs or is paused. */
  installUpdate(): Promise<UpdateInstall>;
  /** Restarts into the installed update; `job-running` while a fill job runs or is paused. */
  restartApp(): Promise<void>;
}

/** Dev helpers the mock puts on `window` (never in the app). */
type MockWindow = Window & {
  mockOrganizeTouch?: (
    path: string,
    change: import('./mock/mockOrganize').MockOrganizeTouch,
  ) => void;
  mockDedupeScenario?: (
    patch: Partial<import('./mock/mockDedupe').MockDedupeScenario>,
  ) => void;
  /** Paths the duplicates screen asked to reveal (a copy). */
  mockRevealedPaths?: () => string[];
  /** `dedupeArt` calls as `plan:group:member|g:media` (a copy). */
  mockDedupeArtCalls?: () => string[];
  /** A simulated OS drop over the Extras section (part D); its token. */
  mockExtrasDrop?: (drop: {
    names: string[];
    position: { x: number; y: number };
  }) => number;
  /** A simulated OS drag over the window (CSS pixels), `null` to leave. */
  mockExtrasDragOver?: (point: { x: number; y: number } | null) => void;
  /** Extras paths revealed and handed to another app (copies). */
  mockExtrasRevealed?: () => string[];
  mockExtrasOpened?: () => string[];
};

let current: Backend | null = null;
let pending: Promise<Backend> | null = null;

async function createBackend(): Promise<Backend> {
  if (hasTauriIpc()) {
    const { createTauriBackend } = await import('./tauriBackend');
    return createTauriBackend();
  }
  const { createMockBackend, readMockExtract } =
    await import('./mock/mockBackend');
  // `?mockExtract=fast|slow|<MB/s>`: how fast organise extracts (default 25 MB/s).
  // `?mockPauseAfter=none|<n>`: when the fill pauses on its rate limit
  // (default after 25 covers; `none` never, for long E2E runs).
  const pauseParam =
    typeof window === 'undefined'
      ? null
      : new URLSearchParams(window.location.search).get('mockPauseAfter');
  const mock = createMockBackend({
    extractRate: readMockExtract(),
    ...(pauseParam === 'none'
      ? { pauseAfter: null }
      : pauseParam && Number.isFinite(Number(pauseParam))
        ? { pauseAfter: Number(pauseParam) }
        : {}),
  });
  // The browser check changes a pile between scans from the console:
  // `mockOrganizeTouch('/Users/demo/Mixed', { add: 2, remove: 1 })`.
  // The duplicates screen's states from the console:
  // `mockDedupeScenario({ empty: true })`, `({ failPlan: 'volume-gone' })`,
  // `({ trashAvailable: false })`, `({ pauseAfter: 10 })`.
  // What the E2E checks: `mockRevealedPaths()`, `mockDedupeArtCalls()`.
  // An OS drop on the Extras section (CSS pixels):
  // `mockExtrasDrop({ names: ['Manual.pdf'], position: { x: 900, y: 400 } })`.
  if (typeof window !== 'undefined') {
    const w = window as MockWindow;
    w.mockOrganizeTouch = mock.organizeTouch;
    w.mockDedupeScenario = mock.dedupeScenario;
    w.mockRevealedPaths = () => [...mock.revealedPaths];
    w.mockDedupeArtCalls = () => [...mock.artCalls];
    w.mockExtrasDrop = mock.emitDrop;
    w.mockExtrasDragOver = mock.emitDragOver;
    w.mockExtrasRevealed = () => [...mock.extrasRevealed];
    w.mockExtrasOpened = () => [...mock.extrasOpened];
  }
  return mock;
}

/**
 * The Tauri backend inside the app, the mock in a plain browser. One
 * instance per page: concurrent first calls share the same promise (the
 * mock is stateful).
 */
export function getBackend(): Promise<Backend> {
  if (current) return Promise.resolve(current);
  if (pending) return pending;
  const created: Promise<Backend> = createBackend().then((backend) => {
    // A `setBackend` call while this was loading wins over it.
    if (pending !== created) return current ?? backend;
    current = backend;
    pending = null;
    return backend;
  });
  pending = created;
  return created;
}

/** Tests (and only tests) install a backend; `null` resets the choice. */
export function setBackend(backend: Backend | null): void {
  current = backend;
  pending = null;
}
