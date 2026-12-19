# Coverly ROMs — One library, many locations: merged view, live drives, «Actualizar ruta» and first-run onboarding (Design Spec, block 3, tanda A.2)

> Status: **Design spec, not implemented** · Date: 2026-12-19 · Owner: Miguel Angel Esparza Calero (MAECLY)
> Roadmap item: `TODO.md` §3 «Biblioteca», **Tanda A.2** (the five tasks under «Modelo decidido: una biblioteca con ubicaciones, como Steam», decided by Miguel on 2026-12-18), plus two follow-ups of tanda A. §3.2 «Almacenamiento» is a boundary, not a task here.
> Branch: `feat/library-a2` (worktree `../coverly-roms-library-a2`), from `main` at `859e05d1` (tanda A, PR #67, and block 3.1 tanda 1, PR #68).
> Builds on: tanda A ([`2026-12-18-library-a-design.md`](2026-12-18-library-a-design.md), decisions D1–D23, questions Q1–Q6; plan [`../plans/2026-12-18-library-a.md`](../plans/2026-12-18-library-a.md)); the research [`../../02-research/library-locations.md`](../../02-research/library-locations.md) (32 products; this spec follows its §5 recommendation); the journal and undo ([ADR 0010](../../adr/0010-safe-writes-backups-and-journal.md)); the library database ([ADR 0012](../../adr/0012-library-database-apart-from-cache.md)).

## 1. Purpose

Tanda A gave Coverly a library of its own: a database, roots identified by volume UUID, snapshots that survive a disconnected drive, import by copy or move with undo, and an Inicio built around it. But the library screen still opens **one root at a time** behind a switcher (D19), because the open `Session` and every job are single-root. Miguel's decision of 2026-12-18 is that this does not feel like one library: Steam's model wins. **One library; folders and drives are locations where games are stored.**

Tanda A.2 delivers that model end to end:

1. **Locations instead of roots**, in every word of the UI and the CLI. One **main location** (star) is created with the library; «Añadir ubicación» is optional, for an external drive. Creating a library asks for **one** folder.
2. **One merged view** of every location: all systems, all games, with a filter and a group-by «Ubicación». The root switcher goes away. The open session and the jobs (fill, organise, duplicates, extras, art) work **library-wide**, with journals and undo still correct per location.
3. **Live drive detection** while the app is open (macOS, Windows, Linux): a disconnected drive turns its games grey and read-only at once, jobs touching it pause without losing anything, and a reconnected drive is re-associated by volume UUID (never duplicating a game) and refreshed.
4. **«Actualizar ruta»**: relocate a whole location in one action when its volume cannot be found by UUID.
5. **First-run onboarding** with two paths, «Ya tengo juegos» and «Empiezo de cero», ending by pointing at where more locations are added.

Plus two tanda A follow-ups: `coverly organize --resume` of an import job records into the library like the app, and the organise report stops saying «already in your library» for a duplicate that is only inside the source.

The three standing rules carry over: **keys and licences are untouchable** (file name only), **nothing is overwritten**, **every change is undoable**. And the research's lesson becomes a fourth one here: **a disconnected drive never loses a game** (research §5.4).

## 2. The owner's asks (verbatim from `TODO.md` §3)

> - **Una sola biblioteca.** Las carpetas y los discos son **ubicaciones** donde se guardan los juegos (las «carpetas de biblioteca» de Steam), nunca bibliotecas distintas.
> - **Vista unida por defecto**, con filtro y agrupación por ubicación. Sin selector de carpeta.
> - **Una ubicación principal** al crearla, donde van los juegos nuevos. «Añadir ubicación» es opcional, para quien necesite un disco externo.
> - **Disco desconectado** (al abrir la app o con ella abierta): sus juegos siguen en la lista, en gris y en solo lectura, con el nombre del disco que hay que conectar. **Nunca se borran solos**: las limpiezas son manuales, enumeran lo que quitan y se niegan a correr sobre una ubicación desconectada. Al reconectar, la ubicación se reconoce por el UUID del volumen y sus juegos vuelven solos; si no aparece, «Actualizar ruta» la corrige entera de una vez.
> - **Importar copia por defecto**; mover es una opción, y las dos se pueden deshacer. Una carpeta que el usuario ya tiene se añade como ubicación y se lee donde está.
> - **Primer uso**: una guía para quien ya tiene juegos y otra para quien empieza sin ninguna ROM, que explica cómo se organizan las carpetas y crea la estructura de la ubicación principal.
>
> Tanda A.2 (justo después de la A, antes de cualquier release):
>
> - [ ] Ubicaciones en lugar de raíces en la interfaz: una principal por defecto y «Añadir ubicación» opcional.
> - [ ] Vista unida de todas las ubicaciones, con filtro y agrupación por ubicación; quitar el selector de raíz (una sesión y unos trabajos que abarcan la biblioteca, no una sola raíz).
> - [ ] Detectar en vivo que un disco se conecta o se desconecta: pasar sus juegos a gris y solo lectura, pausar o cancelar sin perder nada los trabajos que lo usaban, y reactivarlos al reconectar.
> - [ ] «Actualizar ruta» para una ubicación que no aparece por UUID.
> - [ ] Guía de primer uso con los dos caminos («Ya tengo juegos» / «Empiezo de cero»).

Workflow brief for this run (2026-12-19): follow the research's §5; game detail shows its location and path with reveal in Finder/Explorer; onboarding copy explains the master structure (base game, updates, DLC, extras…) and an empty state per system says «Arrastra aquí tus archivos»; **never suggest where to get ROMs**; keep CLI parity with «location» wording (old subcommand names as aliases); tick the A.2 tasks with the PR number; record the resolution of tanda A's Q2 in its spec. Out of scope: the §3.2 Storage screen (sizes, moving between locations, rules), tandas B/C/D, art model changes.

## 3. What tanda A left in the code (read for this spec)

| Area | Today (`main` at `859e05d1`) | What A.2 has to change |
|---|---|---|
| Library DB (`coverly_core::library`) | `libraries`, `roots` (position 0 = main), `games`, `files`, `imports`; schema v1; `resolve_root` (D5), `locate_root` (D6, 80 % sample, **any state**, but with `ForbiddenDirs::default()`), `pick_root` | Nothing in the schema. «Actualizar ruta» reuses `locate_root` with the real forbidden dirs (§8). The word «root» stays inside the database and core; «location» is the word at every boundary a person sees (D24). |
| Volumes (`coverly_core::volumes`) | `volume_identity`, `VolumeResolver` (`mounted`, `identity`) with an OS impl and a `testing::FakeResolver` (`mount`/`unmount`) | A mount watcher that wakes the app when volumes change (§6). |
| App session (`src-tauri/src/library/mod.rs`, `state.rs`) | `AppState.session: Mutex<Option<Arc<Session>>>`; `Session { generation, root, root_canon, profile, systems, entries }`; ~45 commands take `(generation, entry id)` and index `session.entries[id]` | The slot holds an `OpenLibrary` of N **parts**, one per location; every command routes `(generation, id)` to its part (§5.2). |
| Offline view (`src-tauri/src/library_db.rs`) | `open_library_root(rootId)`: online → `open_scanned` + snapshot sync; offline → `snapshot_view` with **no session** and `LibraryView.offline` | One `open_my_library` that opens every location, online ones live and offline ones from their snapshot, into one view (§5.3). |
| Fill jobs (`src-tauri/src/jobs`) | `Job` holds one `Arc<Session>`; one plan; `env.apply(&plan, &profile, {root})`; one journal; pauses with `PauseKind::Volume` when the root vanishes (`volume_gone` per item) | One user-visible job split into per-location parts, each with its own journal, tied by a `group` id (§5.4). |
| Organise (`organize_plan`, `OrganizeRequest`) | Source is a folder; import target is a root (D23); pauses with `volume-gone` | Per location by nature (§5.5); loose files counted per location; `only` for dropped files (§9.6). |
| Duplicates (`dedupe_plan(root, …)`) | One root; quarantine under it; pauses with `VolumeGone` | Split per location under one plan (§5.6). |
| Extras, art drawer, identify, details, revisions | Per entry, against `session.root_canon` | Routed to the entry's part (§5.2). |
| Journals (`write::Line::Header`) | Absolute `root`, optional `import`, `created_roots`, `overrides_dir` | Two optional header fields: `group` and `location` (§5.7). |
| Undo last job | Newest not-undone **fill** journal whose `root == absolute(session.root)` | Across the online locations; a `group` is undone whole (§5.7). |
| UI | `Toolbar` root switcher; `OfflineBanner` per view; Inicio «Carpetas»; `CreateLibraryForm` with a list of folders | Locations, merged view, per-entry offline state, onboarding (§9). |
| CLI | `coverly library create --root… | list | status | add-root | scan --root | import --root` | Location wording with the old names as aliases, `update-path`, `--create-structure` (§11). |

## 4. Decisions

Numbered after tanda A's D1–D23, so both tandas share one log.

| # | Decision | Why |
|---|---|---|
| D24 | **«Ubicación» / «Location» everywhere a person reads**: UI, IPC names and wire types, CLI, docs. Inside the database and core the table stays `roots` and the types `RootStatus`/`RootState`; no schema migration. The IPC commands and types are renamed (`add_library_location`, `LocationView`…) because nothing of tanda A was released (A.2 is «antes de cualquier release»); the CLI keeps the old names as hidden aliases because scripts may already use them. | One word for one idea (research §5.1); renaming a SQLite table buys nothing and costs a migration. |
| D25 | **The main location is position 0**, shown with a star. A.2 does **not** add «Hacer principal»: choosing which location is main, and rules per system, belong to §3.2 («Ubicación principal (por defecto para lo nuevo) y reglas opcionales»). | Keeps the §3.2 boundary; tanda A's import already lets the user pick another location per import. |
| D26 | **Creating a library asks for one folder**, which becomes the main location. More locations are added afterwards with «Añadir ubicación…» (Inicio, and the CLI's repeatable `--location`). | Miguel: «Creating a library asks for ONE folder by default»; most people have one. |
| D27 | **The open library is an `OpenLibrary` of slots**, one per location, each holding an `Arc<Part>` that is either `Live { session, gone }` (the tanda A `Session`) or `Snapshot` (an offline location's games from the database). Entries keep **one global id space**: slot *k* owns the contiguous ids `[offset_k, offset_k + len_k)`, so every existing `(generation, id)` command keeps its signature and routes with one subtraction. The offset, the length and the local→merged system index map live in the **slot**, not in the part, so a part can be reused by a later generation whose offsets differ (D29). `Session.generation` is **removed**: the generation belongs to the `OpenLibrary` only, and a job records the generation it started with. «Abrir carpeta» is an `OpenLibrary` with one live slot and no library. | The least invasive shape for ~45 commands, the stores and the contract: no command needs a location argument, and folder mode is the same code path. A generation stored inside a reused `Session` would lie after a reconnect refresh (review F1). |
| D28 | **A drive that disconnects while the library is open keeps its part's entries as they were** (the live scan, fresher than the snapshot) and sets the part's `gone` flag: every file command on those ids answers `location-offline` with the drive's name, and the webview greys them. Ids do not change, so nothing reloads. Between the unplug and the monitor's next check, a **write** command also stats the part's root first; a root that is not a folder sets `gone` there and then and wakes the monitor (review F13). | «Pasar sus juegos a gris en el momento» without a reload that would lose the user's place, and without swapping in an older snapshot; the stat closes the window before the monitor notices. |
| D29 | **A drive that reconnects** is resolved by volume identity (D5) to **the same location id**; that location alone is rescanned and its snapshot synced, and a **new generation** of the open library is installed with the other parts reused (`Arc` clones, new offsets). The **webview drives the refresh**: on a `library-locations` event whose `changed` has a location going to `online`, it calls `refresh_location`; the backend never swaps the open library on its own. `refresh_location` scans outside the slot lock and installs with a compare-and-swap: only when the open library is still at the generation it was given and no other open began meanwhile, else `stale-library` (the webview asks again). While a job is gathering or applying it answers `job-running` and the webview retries when that job ends or pauses. The webview keeps selection, scroll and the open drawer by **(location id, `rel_path`)**. | Re-association by UUID is what guarantees no duplicate games (the snapshot matches by `(root_id, rel_path)`); the generation contract stays true (a new set of ids is a new generation); one place decides when the view changes (review F11). |
| D30 | **Jobs that write are split per location under one user-visible job.** A fill and a duplicates job keep one id, one progress, one review and one result for the person, and run their location parts **in sequence**, each part with **its own journal** whose header carries the same `group` id. Organise is per location by nature (a source and a target folder) and stays a single part. | Every journal keeps exactly one root, so the core writer, the no-clobber rules, `volume_gone` pauses and undo stay untouched (ADR 0010); the person still sees one job. |
| D31 | **Undo a grouped job as one**: «Deshacer el último trabajo» and the history's «Deshacer» undo every journal of the `group`, newest first. If any of them belongs to a location that is not connected, or whose root path now holds **another volume** (two cards both named `NO NAME`), the undo is **refused as a whole** with the drive to connect (`location-offline`); nothing is half undone. «Deshacer el último trabajo» takes the newest not-undone fill journal of **the whole library**, connected or not: when it is on a drive that is out, the undo is refused, never redirected to an older job on another location (review F4). The group logic lives in the core (`write::group_members`, `undo_group_with`), so `coverly undo --job` behaves the same; the core also refuses any journal (not only organise ones) whose root is not a folder (review F5). Pruning keeps or drops a group **whole** (review F6). | One action, one undo, as the person saw it; a stack never skips an entry silently; a fill undo against a missing root would otherwise find every file «already gone» and mark the job undone for nothing. |
| D32 | **A location going offline during a job pauses that job** (the existing `PauseKind::Volume` / `volume-gone` / `VolumeGone` pauses, which the cores already raise before touching an item on a vanished root) and the pause names the drive. Before **each part starts**, its location is resolved again; one that is no longer online at the same path and volume pauses the job before anything is written (review F9). Resume is enabled when the drive is back **at the same path with the same volume identity**; «Continuar sin {disco}» (fill and duplicates) leaves that part's journal as it is (incomplete, still undoable) and goes on with the other locations; «Cancelar» keeps what was written, undoable. | «Pausar o cancelar sin perder nada»: nothing is retried against a missing drive, nothing is written to a different card that took the same mount point, and every written file stays in a journal. |
| D33 | **Cross-location links are not made in A.2**: an update on one drive is not linked to its base on another, demos link within their location, and duplicates are found **within** each location. Finding the same game on two locations is §3.2's «Liberar espacio». | Each part's scan builds its links (`orphan_of`, `demo`, version groups) from its own files; merging them is a model change of its own. |
| D34 | **Version groups and revision defaults are scoped per location.** In a library view a version group id is prefixed with the location's index (opaque to the webview) and `revision_defaults` uses the prefixed ids; the settings keep storing defaults per absolute root path as today. | Two locations may each hold `Zelda (Rev 1)`; they are different files and different choices. |
| D35 | **Live detection = an OS wake-up plus a cheap poll.** macOS: `kqueue` `EVFILT_FS` (`VQ_MOUNT`, `VQ_UNMOUNT`, `VQ_DEAD`). Linux: `poll` on `/proc/self/mountinfo` for `POLLPRI`. Windows: the `GetLogicalDrives()` bit mask every second (no window message needed). Everywhere: a 5 s poll of `VolumeResolver::mounted()` and a check when the app window regains focus. A wake-up only means «look again»: the truth is always the resolver's answer, debounced 400 ms. | Event sources are fast but can be missed (sleep, a lost kevent); the poll makes correctness independent of them. Each check is a directory listing plus one `getattrlist`/`statfs`/`GetVolumeNameForVolumeMountPointW` per volume: microseconds. Only `libc` and `windows-sys`, already dependencies. |
| D36 | **Nothing ever removes a game because its drive is missing.** The snapshot sync (which marks unseen games `missing_since`) runs only through one core entry point, `snapshot::sync_checked(db, before: &RootStatus, scanned, resolver, now)`, used by **all three** callers (the app's open, the app's rescan after an import/undo, and the CLI's `library scan`/`import`): it re-resolves the location after the scan and skips unless it is still `Online` at the same path and volume id. Games under a **system folder the scan could not fully read** (a scan warning on that folder or below it) are never marked missing by that sync (review F3). Any cleanup that would mark or remove missing games goes through `LibraryDb::require_online(id, resolver)` and is refused with `location-offline` on an offline, missing or ambiguous location. A.2 adds no automatic cleanup at all. | Research §5.4 and P4: the products people complain about are the ones that purge entries while a drive is out (RetroArch, ES-DE, Plex, Jellyfin). One entry point means the CLI cannot skip the guard. |
| D37 | **«Actualizar ruta» relocates a whole location** whose volume cannot be found (state `offline` or `missing`): the user picks the folder, Coverly accepts it when ≥ 80 % of a sample of up to 200 snapshot files are there with the same size (tanda A D6), and the location's volume id, relative path, last path and label change in one transaction. Every game follows, because games store paths relative to their location. Refused on an online location (`location-online`); the D10 checks apply with the real forbidden dirs. The other direction is guarded too: «Añadir ubicación» first runs the same sample check against every offline or missing location and, on a match, answers `location-matches { id, label }` instead of adding, so the UI offers «Actualizar ruta de {label}» (a reformatted or cloned drive with a new UUID never becomes a second copy of every game; review F14). | Research §5.4 (digiKam «Update Path»), Playnite's «one at a time» complaint and its duplicated games. `locate_root` already does the work; A.2 exposes it for offline strong ids and fixes its forbidden dirs. |
| D38 | **Onboarding lives in Inicio, in the library block's place, not in a modal.** It shows while no library exists; «Abrir carpeta» stays available under it, so it never blocks anyone. No «dismissed» flag is stored: creating the library ends it. | Impeccable Operate guidance (no modal as first thought, optional, real functionality instead of a tutorial); no settings migration. |
| D39 | **«Ya tengo juegos» reads the folder before creating anything**: a read-only probe (`probe_library_folder`) scans it with the library layout and returns systems and game counts for the summary. Creating the library then writes only the database (tanda A D7). | The summary is the «aha»: «4 812 juegos en 61 sistemas» before committing. |
| D40 | **«Empiezo de cero» creates the main location folder and one folder per system the user picks**, with the master layout's folder names. The system folders are one journaled job of a new kind `structure` (root = the location folder, `created_roots` = the system folders); undo removes them innermost first, **only when still empty**. The location folder itself is created first (`create_dir_all`) and is **not** in `created_roots`: undoing the structure never leaves the library pointing at a folder that is gone (review F16). Order: create the location folder → write the structure job → create the library; if the library cannot be created, the structure job is undone at once and the error shown. Nothing is preselected and «Elegir todos» exists; no note file is written into the folders: what goes where is explained in the UI. | Every write is undoable; creating ~100 empty folders nobody asked for is clutter (Q7, Q8). The journal's `created_roots` machinery already removes created folders when empty. |
| D41 | **The proposed main location for «Empiezo de cero»** is `<Documents>/ROMs` (macOS and Windows: the user's Documents folder; Linux: `$XDG_DOCUMENTS_DIR`, else `~/Documents`; the folder is spelled `ROMs`, capital R and lowercase s, Miguel 2026-12-19), editable with «Cambiar…». The path is only **shown** until the person presses the create button: nothing stats it before (on macOS a read of Documents raises the system's privacy prompt, which must follow a deliberate action; review F17). If at that moment it exists and holds files, the flow says so and offers to use it as «Ya tengo juegos». | Research §5.7; never silently mixes a new structure into a folder with content; no surprise permission prompt. |
| D42 | **An empty system** in the library view shows an empty state, «Arrastra aquí tus archivos», with «Importar…». A drop is recorded by the window's native drop handler in the existing `DropTokens` (Extras D11); the webview sends only the **token**, and the backend starts the **import** (copy by default) with the dropped paths as an `only` list inside their common parent folder. `only` narrows the survey to those paths **plus their companions** (the files a `.cue`, `.gdi` or `.m3u` names, the other parts of a split archive), grouped as the survey always groups them; the planner decides each file's system as always, and the review shows where each goes (review F15). | Reuses the import (copy, review, undo); a dropped file is never written straight into a folder unchecked; the webview cannot name arbitrary paths; a dropped `.cue` brings its tracks. |
| D43 | **Copy never names download sources.** Onboarding, empty states and help text speak of «tus archivos», «tus juegos», «tus copias»; no site, no «dónde conseguir ROMs», no emulator links. | Standing rule. |
| D44 | **The follow-ups of tanda A**: `coverly organize --resume JOB` of a job whose plan carries an `ImportTag` reclaims the import under a lease, records its status and counts and syncs the target location's snapshot (through `sync_checked`), as the app's resume hook does; the CLI's import and resume share one `record_import_outcome` helper. The organise report gets `LeftReason::SameInSource { path, relation }` for a duplicate whose keeper is another file of the source (`!keeper.unit.in_library` in `duplicates_step`), worded «igual que {path}, también en esta carpeta» / «same as {path}, also in this folder»; `InLibrary` stays for keepers that are really in the library. The counter is split the same way: `OrganizeCounts.same_in_source` is new and `in_library` counts only real library keepers, so «Ya en tu biblioteca: {n}» stops counting pile copies (review F18). Older saved plans keep loading (new variant and a `#[serde(default)]` counter only). | Both reported after PR #67; the second was a wrong claim shown to the user, in the row and in the totals. |
| D45 | **Every journal the app writes into a library location is tagged** with `location` (fill parts, drawer art writes, Extras, organise and import, duplicates parts, structure) through two new `JobMeta` fields, `group` and `location`, carried by the apply options of each core (`ApplyOptions`, the organise and dedupe apply envs). Journals of «Abrir carpeta» have no tag (review F8). | Undo, history and pruning can tell a library's journals by tag instead of guessing by path; tanda A journals keep matching by path. |

## 5. The library-wide session and job model (the core risk)

### 5.1 Principle

**Library-wide for the person, per location for the disk.** Everything a person sees (the view, a job, a review, a result, an undo) spans the library. Everything that touches files (a scan, a journal, a writer, a quarantine, a resume) stays bound to exactly one location, as today. The seam between the two is a small routing layer in the app; the core's writers, planners and journals are not made multi-root.

### 5.2 `OpenLibrary` and routing (`src-tauri/src/library/open.rs`, new)

```rust
pub struct OpenLibrary {
    pub generation: u64,
    /// None for «Abrir carpeta».
    pub library: Option<LibraryRef>,          // { id, name, layout }
    pub systems: Vec<MergedSystem>,            // merged by system_id (unknown folders by name)
    pub slots: Vec<Slot>,                      // in location order, main first
}

/// Per generation: where a part's ids and systems sit in the merged view.
pub struct Slot {
    pub offset: u32,                           // first global entry id
    pub len: u32,
    pub system_map: Vec<u16>,                  // part-local system index → merged index
    pub part: Arc<Part>,                       // reused across generations (D29)
}

pub struct Part {
    pub location: LocationRef,                 // { id: Option<String>, label, path, main, volume_id }
    pub kind: PartKind,
}

pub enum PartKind {
    /// Scanned now. `gone` flips when the drive disconnects (D28).
    Live { session: Arc<Session>, gone: AtomicBool },
    /// Offline at open: the snapshot (D20), no files.
    Snapshot { read_at: i64, games: u32 },
}
```

- `AppState.session` becomes `Mutex<Option<Arc<OpenLibrary>>>`. `Session` keeps its fields **except `generation`**, which moves to `OpenLibrary` (D27). The location's index in a view is its slot index; it is not stored in the reusable `Part`.
- New routing helpers replace the direct indexing at every call site:
  - `fn part(&self, generation, id) -> Result<(Arc<OpenLibrary>, usize /*part*/, u32 /*local id*/), IpcError>` (`stale-library`, `no-library`, `bad-request` as today);
  - `fn live(&self, generation, id) -> Result<(Arc<Session>, u32), IpcError>`: answers `location-offline { volume }` for a `Snapshot` part or a `Live` part whose `gone` is set.
  - `fn live_for_write(&self, generation, id)`: `live`, plus a stat of the session's root; a root that is not a folder sets `gone`, wakes the monitor and answers `location-offline` (D28).
  - `known_entry` and the read paths call `live`; `writable_entry`, `art_target`, `inside_root` and the extras write handles call `live_for_write`; `revealable` accepts the roots of every live, not gone part. All keep their logic on the returned `Session` and local id.
- Ids that leave the backend are global: anything built from a session (`EntryView.id`, `orphan_of`, `demo.full`, `JobView` items, `written` events, `EntryArtUpdate.id`, child views) is offset by `slot.offset` at the boundary, and `EntryView.system` is mapped through `slot.system_map` (review F2), in one place per view builder (`views::globalize(slot, …)`), never in the core.
- Copy-on-write: `OpenLibrary` is immutable behind its `Arc`. `refresh_entries` (art updates after a write) builds a new `OpenLibrary` with the **same generation**, the touched slot's new `Part` (new `Session`, same `gone` value) and the other slots unchanged; entry counts do not change in a refresh (asserted), so offsets hold.
- Folder mode: one `Live` part, `location.id = None`, `library = None`; every behaviour of «Abrir carpeta» is unchanged.

### 5.3 Opening the library (`open_my_library`)

1. Read the library and every location's state (`db.roots(resolver)`).
2. For each **online** location in order: `open_session_scan(path, library layout)` with progress events that carry the location label («Leyendo TinyExt: PS4… 3 de 18 carpetas»); then the snapshot sync of §5.8. Online locations are opened **one after another** (one disk read at a time; two locations on one USB drive would only compete). Unlike `open_scanned`, this path installs nothing per location and remembers no recent folder; one generation is taken with `begin_open` before the first scan.
3. For each **offline / missing / ambiguous** location: `snapshot::load` into a `Snapshot` part (tanda A's `snapshot_view`, now per part).
4. Merge the parts into one `LibraryView` (§10.1): systems merged by `system_id` (unknown folders by folder name), entries concatenated in part order, each with its `location` index.
5. Install with a new generation (`begin_open` / `install` as today).

A location that fails to open (unreadable while «online») becomes a `Snapshot` part with a warning naming it; the library still opens (never an empty library because of one drive, research §5.4 «Calibre»).

### 5.4 Fill jobs across locations

`Job` changes from one session to parts:

```rust
struct Job {
    id: u64, generation: u64, group: String,      // group = new_job_id()-style string, D30
    parts: Vec<JobPart>,                          // only Live, not gone, at start
    skipped_offline: Vec<(LocationRef, usize)>,   // entries left out because their drive was offline
    ...
}
struct JobPart {
    part: usize, session: Arc<Session>, offset: u32,
    items: Range<usize>,                          // its slice of the merged plan items
    plan: Plan, entry_ids: Vec<Option<u32>>,
    journal: Option<String>, state: PartState,    // Pending | Applying | Paused | Done | Skipped | Failed
}
```

- **Start**: `FillRequest.entry_ids` (global) is partitioned by slot. Entries of offline parts are not planned; their count per location goes into `PlanSummaryView.offline` («{n} juegos de TinyExt no se incluyen: no está conectado»). Each part gets its own `FillSettings` from `settings_for(part.session, req, cfg)` (profiles are fitted per location).
- **Gather**: per part, sequentially, the existing gather on its `Session` (same `subset_scan`, `resolve_art`, sources). Items are concatenated; the review (`items`, `decide`, `candidate_art`) addresses items by global index and the job maps it to `(part, local)` through `items` ranges; `candidate_art` uses that part's profile. If a part's drive goes offline while gathering, its items that failed to read are marked `location-offline` and are not run; the plan says so.
- **Run**: parts in order. Before a part starts, its location is resolved again (D32); then it calls `env.apply(&part.plan, &session.profile, ApplyOptions { root: absolute(session.root), resume_job, meta: { group, location }, … })` exactly as today, so the part's journal has one root. The header gets `group = job.group` and `location = { library_id, root_id }`. Reports merge with the existing `merge_resumed` logic per part, then across parts into one `JobTotalsView`.
- **Pause**: a part that pauses (rate limit, offline network, volume) pauses the whole job; `PauseView` gains `location: Option<{ id, label }>` when the pause is a volume pause. Later parts stay `Pending`.
- **Resume**: continues the paused part's journal (`resume_job`) and then the pending parts. Refused with `location-offline` while the paused part's drive is offline **or its root path holds another volume**, and with `location-moved` when it is back at another path (the journal's root is absolute; D32, risk R3).
- **Skip location** (`skip_fill_location(job, location_id)`): the paused part's remaining items become `NotAttempted` with reason `location-offline`, its journal is left as written (no `Done` line, so it lists as incomplete; undo handles it like any paused journal; the journal file lives in the job data folder, not on the drive, so leaving it writes nothing to the location), and the job resumes with the next part.
- **Cancel**: as today, per part; every written file stays in its part's journal.
- **Written ids**: `events.written(job.generation, ids)` sends global ids of the generation the job started with. When that generation is no longer the open one (a reconnect refresh happened while the job was paused), the refresh answers `stale-library`; the job's view carries `locations_written: Vec<location id>` and, when the job ends, the webview calls `refresh_location` for each of them so the marks are never left stale (review F10).
- `JobView.journal` becomes `journals: Vec<String>` (one per part that wrote). Nothing was released, so the old field is removed in the same PR (D24) and the webview reads `journals`.

### 5.5 Organise and import

- Organise stays one location per run (D30). `LocationView.loose_files` counts each location's loose files; the toolbar's «Organizar {n} sueltos» opens Organizar for the location when only one has loose files, else a menu lists the locations with their counts. The Organise screen shows the location in its title («Organizar sueltos en TinyExt») and its `source`/`target` are that location's path, locked as today.
- Import (D13–D23 unchanged): the target select lists **online, writable** locations, main first. When the main location is offline, the first writable online location is preselected with a manila note «{principal} no está conectada: se importará en {otra}.»; when none is writable, Import is disabled with the reason (research §5.4: never block everything because the main drive is out).
- After an apply, a resume or an undo of an organise or import job, only the affected location is rescanned and synced (the import hook, through `sync_checked`), and the webview calls `refresh_location` for it on return to the library (D29), instead of reopening the whole library.
- Organise's own volume pause (`volume-gone`) is unchanged; its import row becomes `paused` (tanda A §9).

### 5.6 Duplicates across locations

- From the merged view, «Duplicados» opens a **library plan**: `dedupe_plan(target: Library | Folder { root })`. For `Library`, `plan_dedupe` runs per online location on that location's scan, with its own quarantine on its own volume (`<location>/_Duplicados`, or the user's custom quarantine), exactly as a single-root plan.
- `StoredDedupe` becomes `parts: Vec<StoredDedupePart { location, root, opts, plan, … }>`; the view concatenates groups with global group ids and a `location` per group. A global group id is `(part_index << 40) | local_id` (asserted `local_id < 2^40`; stays below 2^53 for the webview). Keeper and skip-group decisions route to their part by id; skip-system applies to every part; `forced_keepers` (absolute paths) route by the part whose root contains them; regroup and reset run per part.
- Apply runs parts in sequence, one journal each, sharing a `group`; pauses, resume, «Continuar sin {disco}» and cancel follow §5.4. Offline locations are listed under the plan as «No revisada: {disco} no está conectado».
- Duplicates **between** locations are not detected (D33).

### 5.7 Journals, history and undo across locations

Header additions (both optional, `#[serde(default, skip_serializing_if = "Option::is_none")]`; older journals parse unchanged, older builds ignore them):

```rust
/// The user-visible job this journal is one location of (D30).
group: Option<String>,
/// The library location the journal's root is (A.2).
location: Option<LocationTag { library_id: String, root_id: String }>,
```

`JobMeta` gains the same two fields (D45). `JobSummary` gains `group` and `location`. New core helpers in `write` (shared by the app and the CLI):

```rust
/// Every not-undone journal of `job`'s group (just `job` when it has none), newest first.
pub fn group_members(data_dir: &Path, job: &str) -> Result<Vec<JobSummary>, WriteError>;
/// Checks every member's root is a folder before touching anything, then undoes them newest first.
pub fn undo_group_with(data_dir: &Path, job: &str, trash: &dyn TrashBackend) -> Result<Vec<UndoReport>, WriteError>;
```

`undo_journal` refuses **any** journal whose root is not a folder with `WriteError::Denied(root)` (today only organise journals are refused; a fill undo against a pulled card would find every file gone and mark the job undone for nothing; review F5). `prune_jobs_at` counts a group as **one** job of its kind and keeps or deletes all its journals together; `JobKind::Structure` is kept like organise (newest `keep` or younger than 90 days; review F6).

Rules:

- **Undo last job** (fill only, as today): among not-undone fill journals **of the library** (tagged with its `library_id`, or, for untagged tanda A journals, whose `root` is a location's current or last path), take the newest, wherever it is (review F4); if it is untagged and none of these match, fall back to the open folder's root (folder mode, as today). Collect its `group_members`. For each member with a `location` tag, resolve the location: not online, or online at the journal root but `resolver.identity(root)` is not the location's volume id → refuse with `location-offline { volume }`; online at another path → `location-moved`. Else `undo_group_with`, then refresh the touched entries of every affected live part.
- **History**: rows of one `group` are folded into one row («Relleno de arte» with «2 ubicaciones» as a separate item, figures summed); each row names its location (label from the database by `location.root_id`, else the root path). «Deshacer» on a grouped row behaves like undo last for that group; organise and duplicates rows keep their screens' undo with the later-jobs check, now per group.
- **Tanda A journals** have neither field: they are matched by `root` path exactly as before.
- **Extras journals** keep their root = the location and their game folder (`job_game`) unchanged.
- **Structure journals** (D40, `JobKind::Structure`) have no entries and list the created folders in `created_roots`; undo removes them innermost first when empty and reports the ones kept because something is inside.

### 5.8 Snapshot sync, made safer (D36)

A new core entry point replaces the three direct `snapshot::sync` calls (`library_db.rs` `sync_from_scan` and `rescan_root`, CLI `sync_root`):

```rust
pub fn sync_checked(db: &mut LibraryDb, before: &RootStatus, scanned: &ScannedRoot,
                    r: &dyn VolumeResolver, now: i64) -> Result<SyncOutcome, LibraryDbError>;
```

After the scan, `resolve_root(location)` must still be `Online` at **the same path and volume id** as `before`, and the location folder must still be readable; else `SyncOutcome::Skipped` with a log line. `ScannedRoot` gains `unread: Vec<String>`: the location-relative folders the scan warned about (I/O on a system folder or below); `sync` never marks missing a game whose `rel_path` sits under one of them. Combined with tanda A's skip rules (unreadable ROMs folder, scan warning on the root), a drive pulled mid-scan, or a system folder that fails to list, never marks its games missing. `snapshot::sync` itself stays public for the tests and for `sync_checked`.

### 5.9 Every existing job, checked

| Job / command | Today | A.2 | Stays correct because |
|---|---|---|---|
| Fill (wizard, «Rellenar lo que falta») | one session, one journal | parts in sequence, a journal per location, one `group` | each `env.apply` still has one root; `volume_gone` still guards each item |
| Drawer art writes (`set_entry_art*`, `remove_entry_art`, gallery, search) | session root | `live(generation, id)` → the entry's part | same writer, same root, refused on `gone` before any write |
| Identify, details, revisions, children, child art | session | routed | reads only on live parts; revisions scoped (D34) |
| Extras (list, write, rename, move, trash, add, undo, media) | session root, journal per game folder | routed | the game folder is inside its location; handles validated against that part's `root_canon` |
| Organise / import | source + target folder | one location per run | unchanged core; target location chosen and checked online + writable |
| Duplicates | one root | parts in sequence, a journal per location | each part is a tanda A plan on one root with its own quarantine |
| Undo last / history undo | one root | group-aware | refuses whole when a member's drive is out (D31) |
| Export audit / job report | session root | audit per online location into one CSV with a `location` column | read-only |
| Reveal (`reveal_entry`, `reveal_path`) | session root | routed; `revealable` accepts every live part's root | disabled with the reason on offline entries |

### 5.10 Migration of tanda A data

- **Database**: schema v1 unchanged; `roots` rows are the locations, position 0 is main. No backup or migration step runs.
- **Settings**: none. Revision defaults stay keyed by absolute root path.
- **Webview view prefs** (`coverly.views.v1`, keyed by library path): a library view uses the key `library:<id>`; on its first open, the prefs of the main location's path are copied to it once.
- **Webview keys that assumed one root** (review F21): «Nuevo» (`coverly.seen.v1`, `byRoot`) is kept per **location path**, each entry's `rel_path` filed under its own location's path; the `folder` group key becomes `folder:{location}:{system}:{rel}` so two locations' `PS4/Game` folders are two sections; any map the stores key by `rel_path` alone is keyed by `(location, rel_path)`.
- **Journals and imports** of tanda A: read as they are (§5.7).
- **IPC**: renamed in one step (D24); the contract sample and the mock follow.

## 6. Live drive detection

### 6.1 Core (`coverly_core::volumes::watch`, new)

```rust
pub trait MountWatcher: Send {
    /// Blocks until something may have changed, or `timeout`; never errors (a broken
    /// source degrades to the timeout).
    fn wait(&mut self, timeout: Duration) -> Wake;      // Wake::Event | Wake::Timeout
}
pub fn os_watcher() -> Box<dyn MountWatcher>;           // kqueue / mountinfo / drive mask (D35)
pub fn fingerprint(mounted: &[MountedVolume]) -> u64;   // mounts + ids, order-free
```

- macOS: one `kqueue` with an `EVFILT_FS` filter (`libc::EVFILT_FS` exists in the locked `libc 0.2.190`; the `VQ_*` flags do not and are defined locally from `sys/mount.h`: `VQ_NOTRESP = 0x0001`, `VQ_MOUNT = 0x0008`, `VQ_UNMOUNT = 0x0010`, `VQ_DEAD = 0x0020`). Any `EVFILT_FS` event is a wake; the flags are only logged.
- Linux: `open("/proc/self/mountinfo")` and `poll(POLLPRI | POLLERR)`; re-read on each wake.
- Windows: `GetLogicalDrives()` every second; a change of the bit mask is an event.
- Tests use `testing::FakeWatcher` (wake on demand) with `FakeResolver::mount`/`unmount`.

### 6.2 App (`src-tauri/src/locations.rs`, new: `LocationMonitor`)

One thread started with the app:

1. `watcher.wait(5 s)`; on any wake (event, timeout, the window's `Focused(true)` event forwarded by `lib.rs`, or a nudge from `live_for_write`), debounce 400 ms.
2. Compute `fingerprint(resolver.mounted())`; if unchanged and this was a timeout, loop.
3. If a library exists: resolve each location from a **cached copy of the location rows** (`LibraryDb::root_rows` made public as `location_rows`), re-read only when the library changed (the app's library commands bump a `library_rev` counter) or the fingerprint changed. Opening the database runs `PRAGMA quick_check`, which reads the whole file: it must never run every 5 s (review F12).
4. Compare with the last states. For each location that **left** `online`: set `gone` on its live part (D28), tell the fill, organise and duplicates managers (`location_gone(root)`: a running part on that root is expected to pause by itself on its next item; the manager makes sure the pause names the drive), and emit. For each location that **became** `online`: emit (the webview asks for the D29 refresh).
5. Emit `library-locations` `{ generation, locations: LocationView[], changed: [{ id, from, to }] }`. Inicio and the library view update from it.

The monitor never writes to a drive. Its only database write is tanda A's `touch_root`, and only when a location resolved at a new path (`refresh_roots` semantics), never per tick. It never holds the session or job locks while it resolves volumes (a hung network mount or an empty Windows card reader may make `mounted()` slow; only the monitor thread waits). It stops with the app (a shutdown flag checked after each wake).

### 6.3 What the person sees

| Moment | Library view | Inicio | Jobs |
|---|---|---|---|
| Drive pulled | its games greyed at once, banner «TinyExt se ha desconectado. Sus 692 juegos siguen aquí, en gris; conéctalo para cambiarlos.» (`aria-live="polite"`) | its location «No conectada» | a running job pauses: «En pausa: TinyExt se ha desconectado. Conéctalo para continuar.» with «Continuar sin TinyExt» and «Cancelar» |
| Drive back, same path | banner «TinyExt conectado. Actualizando…», then gone; the view refreshes in place | «Conectada» | «Reanudar» enabled when the volume identity matches too (never auto-resumed, Q10) |
| Another drive takes the same mount point (two cards named `NO NAME`) | the location stays «No conectada» (D5 checks the identity) | «No conectada» | resume and undo refused with `location-offline` |
| Drive back, other mount point | as above (re-associated by UUID, D5) | as above | resume refused with `location-moved`; «Cancelar» keeps what was written |
| A clone with the same UUID also mounted | location «Hay dos discos iguales: elige cuál» | «Elige cuál» | unchanged |

## 7. Offline rules (one place for all of them)

1. **Listed, never hidden or removed**: offline games are in every view, greyed, with the drive's name (research P4).
2. **Read-only**: every action that needs files (fill, organise, duplicates, art, gallery, identify, extras, reveal, play/preview of media) is disabled on offline entries with «Conecta {disco} para hacerlo» in its tooltip; the backend refuses the same calls with `location-offline` (backstop).
3. **Selections that mix** online and offline entries: actions run on the online ones and say so before starting («Se rellenarán 210 de 250; 40 están en TinyExt, que no está conectado.»).
4. **Art**: offline snapshot entries have no art marks; art filters apply to online entries and the filter bar says «No incluye {n} juegos desconectados». Entries that went offline during the session keep their last marks, but images are no longer read (placeholder).
5. **Cleanups refuse offline locations** (D36); A.2 adds none, and the guard is tested.
6. **Imports** never target an offline location (§5.5).
7. **Undo** refuses a group with an offline member (D31).
8. **Inicio and the shelf** count offline games in their totals (they are part of the library), and the location row says when it was last read.

## 8. «Actualizar ruta» / «Update path»

- Shown on a location row in Inicio (and in the library's location filter menu) when the state is `offline` or `missing`; it replaces tanda A's «Localizar…» label (same command).
- Flow: native folder picker → `update_location_path(locationId, path)` → `locate_root` with the real `ForbiddenDirs` (home, app dirs, job data folder) and the other locations for nesting → the 80 % sample check → one `UPDATE` (volume id, weak flag, relative path, last path, label) → resolve → home view. A library view that is open gets the D29 refresh for that location.
- Errors: `location-mismatch` («Esa carpeta no parece la de antes: faltan la mayoría de sus juegos.»), `root-invalid { why }` (tanda A reasons), `location-online` («Esa ubicación ya está conectada en {ruta}.»).
- A location with no files in its snapshot (never scanned, or empty) skips the sample check, as today.
- Undo: the previous row is written to the database's daily backup before the update (tanda A D3 `backup_daily`), and the history gets nothing (it is not a file change). Q9 asks whether a one-step «Deshacer» is wanted.

## 9. UI

### 9.1 Design plan (impeccable Operate mode + frontend-design)

The surface is Operate: precision and restraint inside the incumbent system (no `PRODUCT.md`/`DESIGN.md`; [`docs/08-brand/brand.md`](../../08-brand/brand.md) and `design/tokens.json` play that role). No new tokens (`pnpm tokens:check`).

- **Colour**: greyboard neutrals for every surface; buckram only for the primary action, focus, selection and the main location's star; manila only for drive states («No conectada», the offline banner, «Continuar sin…» notes). Offline entries are not tinted: they lose saturation and contrast (cover `grayscale(1)` and 55 % opacity, text in the muted step), which reads as «not here» without a new colour.
- **Type**: Archivo only for the library's name and the onboarding heading; Atkinson Hyperlegible Next for everything else; Atkinson Hyperlegible Mono for paths and counts with tabular figures. No all-caps labels, no eyebrows, no middle-dot meta strings: figures are separate labelled items.
- **The one memorable element stays the shelf** (tanda A). Onboarding reuses it: in «Ya tengo juegos» the summary is the shelf of the folder just read, which is the moment that proves the product.
- **Structure as information**: the onboarding's steps are a real sequence, so a plain «Paso 2 de 3» text is used, not numbered badges. The master-structure preview is a real folder tree in mono, with the explanation aligned beside each line.
- **Motion**: none on load. State changes use the existing 150 ms transitions; a location going grey is immediate (motion would delay information).
- **Alignment**: left-aligned single column in Inicio (max 880 px, 32 px gutters, tanda A). The onboarding sits in the library block's raised surface; no modal (D38).

Reviewed against the generic defaults: no card grid for the two onboarding paths (two full-width choice rows with a sentence each, because they are a decision, not products); no hero stat block (the shelf is real data); no arrows appended to buttons.

### 9.2 Inicio with a library (locations)

```
│ Mi biblioteca                                                                           │
│ ┌──────────────────────────────────────────────────────────────────────────────────────┐ │
│ │ ROMs de Miguel                                                                        │ │
│ │ 4 812 juegos    61 sistemas    1,9 TB    Leída hace 2 h                               │ │
│ │ ▕PS4      ▕SFC     ▕GBA   ▕3DS  ▕MD ▕PS▕N64▕…▕+37▕                                     │ │
│ │                                                                                      │ │
│ │ Ubicaciones                                                                          │ │
│ │  ★ Macintosh HD   ~/Documents/ROMS                     4 120 juegos   Principal      │ │
│ │  ○ TinyExt        /Volumes/TinyExt/Arcade   No conectada   Leída el 12 dic  692 juegos│ │
│ │                                              [Actualizar ruta…]                      │ │
│ │                                                                                      │ │
│ │ [Abrir biblioteca]   [Importar…]                          [Añadir ubicación…]        │ │
│ └──────────────────────────────────────────────────────────────────────────────────────┘ │
```

«Añadir ubicación…» opens the native picker; the new location is read once and its systems join the shelf. When the picked folder matches an offline or missing location's snapshot (D37), nothing is added: the row of that location shows «Esta carpeta parece {label}. ¿Actualizar su ruta?» with «Actualizar ruta» and «Cancelar». At 900 × 700 the row puts state and actions under the path, as tanda A.

### 9.3 Library view (merged)

```
┌ Toolbar ───────────────────────────────────────────────────────────────────────────────┐
│ ROMs de Miguel   2 ubicaciones            [Buscar…]  [Agrupar: Sistema ▾] [Filtros (1)] │
├────────────────────────────────────────────────────────────────────────────────────────┤
│ ▌TinyExt no está conectado. Sus 692 juegos siguen aquí, en gris, tal como estaban el     │
│ ▌12 dic. Conéctalo para cambiarlos.                           [Actualizar ruta…]        │
├──────────┬─────────────────────────────────────────────────────────────────────────────┤
│ Sistemas │  Agrupado por ubicación                                                      │
│ PS4  212 │  ★ Macintosh HD   ~/Documents/ROMS                         4 120 juegos      │
│ SFC  640 │   [cover][cover][cover][cover][cover]…                                       │
│ …        │  TinyExt   /Volumes/TinyExt/Arcade   No conectada            692 juegos      │
│          │   [grey ][grey ][grey ]…   (each with a small unplugged-drive glyph)          │
└──────────┴─────────────────────────────────────────────────────────────────────────────┘
```

- The root switcher is removed. The title is the library's name; next to it, «{n} ubicaciones» opens a small menu listing locations with state (and «Actualizar ruta…» for offline ones).
- **Group by**: the existing grouping control gains «Ubicación» (`src/lib/grouping.ts`); group headers show the star, label, path (mono) and count.
- **Filter**: the filter panel gains a «Ubicación» facet with counts; offline ones are labelled «(no conectada)».
- **Entry state**: offline entries are greyed with the drive glyph (Lucide `Unplug`, 12 px) and `aria-description` «En {disco}, que no está conectado».
- **Detail drawer**: a «Ubicación» row: label (star if main), the absolute path in mono, «Mostrar en Finder» / «Mostrar en el Explorador» / «Mostrar en la carpeta» per OS (existing reveal). Offline: «En TinyExt, que no está conectado» and the actions disabled with the reason.
- **Status bar**: games and locations as separate items; «{n} sin conexión» when any.
- In folder mode («Abrir carpeta»), none of the location UI appears.

### 9.4 Onboarding (no library yet)

Step 1, the choice (in the library block, same place and size as tanda A's invitation):

```
│ Crea tu biblioteca                                                                      │
│ Tu biblioteca es una sola. Tus juegos pueden estar guardados en varias ubicaciones:      │
│ una carpeta del Mac, un disco externo… y aquí los ves todos juntos.                      │
│                                                                                          │
│ ( ) Ya tengo juegos                                                                     │
│     Elige la carpeta donde están. Coverly la lee donde está, sin mover nada.             │
│ ( ) Empiezo de cero                                                                     │
│     Coverly crea tu carpeta de juegos con una carpeta por sistema y te explica qué va    │
│     en cada una.                                                                         │
│                                                                    [Continuar]           │
```

The sentence names the machine per OS («del Mac», «del PC», «del ordenador»).

**Path A, «Ya tengo juegos»** (`Paso 2 de 3`): «Elegir carpeta…» (native picker; the recent-folder suggestion of D18 is offered as «Usar {ruta}») → a read-only probe with the existing scan progress → `Paso 3 de 3`, the summary:

```
│ ~/Documents/ROMS                                                                        │
│ 4 812 juegos    61 sistemas                                                             │
│ ▕PS4      ▕SFC     ▕GBA   ▕3DS  ▕MD ▕PS▕N64▕…▕+37▕                                       │
│ Nombre  [Mi biblioteca            ]                                                     │
│ ▸ Estructura: Estructura maestra de Coverly                                             │
│ Esta carpeta será tu ubicación principal: lo que importes irá aquí. No se mueve nada.   │
│                                         [Atrás]   [Crear biblioteca]                    │
```

A folder in a device layout gets tanda A's note («Esta carpeta sigue el formato de {perfil}…»). A folder with no games says «No hay juegos en esta carpeta todavía. Puedes crearla igual y añadirlos después.»

**Path B, «Empiezo de cero»** (`Paso 2 de 3`):

```
│ Dónde guardar tus juegos                                                                │
│ [~/Documents/ROMs                                   ]  [Cambiar…]                        │
│                                                                                          │
│ Qué sistemas tienes                               [Buscar sistema…]   Elegir todos      │
│  Nintendo   [ ] NES  [ ] SNES  [ ] N64  [ ] GameCube  [ ] Wii  [ ] Switch …              │
│  Sony       [ ] PlayStation  [ ] PS2  [ ] PS3  [ ] PSP  [ ] PS Vita  [ ] PS4 …          │
│  Sega       …                                                                            │
│                                                                                          │
│ Así se organiza cada juego                                                              │
│  PS4/                                                                                   │
│    Nombre del juego/             una carpeta por juego                                  │
│      Nombre del juego.pkg        el juego base                                          │
│      Updates/                    actualizaciones                                        │
│      DLC/                        contenido descargable                                  │
│      Mods/  Cheats/              mods, parches y trucos                                 │
│      Extras/                     banda sonora, manuales, arte                           │
│      Saves/                      partidas                                               │
│  SNES/                                                                                  │
│    Nombre del juego (USA).sfc    los juegos retro van sueltos en su sistema             │
│                                                                                          │
│                              [Atrás]   [Crear biblioteca y carpetas]                    │
```

The tree is generated from the chosen layout (`coverly-library`) for one game-folder system and one retro system among the picked ones (PS4 and SNES when none is picked). `Paso 3 de 3` after creation, for both paths:

```
│ Listo: tu biblioteca está en ~/Documents/ROMs.                                          │
│ Si un día no te cabe, añade un disco externo desde Inicio › Ubicaciones ›               │
│ «Añadir ubicación…». Todo se seguirá viendo como una sola biblioteca.                   │
│                                                       [Abrir biblioteca]                │
```

«Abrir carpeta» and «Carpetas recientes» stay visible under the block throughout (D38).

### 9.5 Empty system (D42)

```
│                         [SystemIcon PS4]                                                │
│                 Todavía no hay juegos de PlayStation 4                                  │
│        Arrastra aquí tus archivos o usa «Importar…». Se copian a tu biblioteca;          │
│        los originales no se tocan.                                                       │
│                              [Importar…]                                                │
```

While dragging over the empty state (or over the library view), the drop area gets the existing focus-ring style and «Suelta para importar». A drop opens the import review (copy mode) for the dropped paths; the target location is the one the system folder belongs to (the main location in a new library).

### 9.6 Copy (es / en), new and changed keys

Keys follow `locales/{es,en}/ui.json` (nested; a key is a string or an object, never both). Every new error code is added to `ERROR_CODES` in `src/ipc/errors.ts`. Tanda A keys whose words change (`start.library.roots`, `start.library.addRoot`, `start.library.locate`, `start.create.*` folder list) are renamed under `start.locations.*` and removed after `git grep` shows no user.

| Key | es | en |
|---|---|---|
| `start.locations.heading` | Ubicaciones | Locations |
| `start.locations.add` | Añadir ubicación… | Add location… |
| `start.locations.main` | Principal | Main |
| `start.locations.offline` | No conectada | Not connected |
| `start.locations.missing` | No encontrada | Not found |
| `start.locations.readAt` | Leída el {date} | Read on {date} |
| `start.locations.updatePath` | Actualizar ruta… | Update path… |
| `onboard.title` | Crea tu biblioteca | Create your library |
| `onboard.explain.mac` | Tu biblioteca es una sola. Tus juegos pueden estar guardados en varias ubicaciones: una carpeta del Mac, un disco externo… y aquí los ves todos juntos. | You have one library. Your games can be stored in several locations: a folder on your Mac, an external drive… and you see them all together here. |
| `onboard.explain.pc` | … una carpeta del PC, un disco externo… | … a folder on your PC, an external drive… |
| `onboard.explain.other` | … una carpeta del ordenador, un disco externo… | … a folder on your computer, an external drive… |
| `onboard.have.title` | Ya tengo juegos | I already have games |
| `onboard.have.body` | Elige la carpeta donde están. Coverly la lee donde está, sin mover nada. | Pick the folder they're in. Coverly reads it where it is, without moving anything. |
| `onboard.fresh.title` | Empiezo de cero | I'm starting from scratch |
| `onboard.fresh.body` | Coverly crea tu carpeta de juegos con una carpeta por sistema y te explica qué va en cada una. | Coverly creates your games folder with a folder per system and explains what goes in each. |
| `onboard.step` | Paso {n} de {total} | Step {n} of {total} |
| `onboard.continue` / `onboard.back` | Continuar / Atrás | Continue / Back |
| `onboard.pick` | Elegir carpeta… | Choose folder… |
| `onboard.useSuggested` | Usar {path} | Use {path} |
| `onboard.summary.mainNote` | Esta carpeta será tu ubicación principal: lo que importes irá aquí. No se mueve nada. | This folder becomes your main location: what you import goes here. Nothing is moved. |
| `onboard.summary.empty` | No hay juegos en esta carpeta todavía. Puedes crearla igual y añadirlos después. | There are no games in this folder yet. You can create it anyway and add them later. |
| `onboard.fresh.where` | Dónde guardar tus juegos | Where to keep your games |
| `onboard.fresh.change` | Cambiar… | Change… |
| `onboard.fresh.exists` | Esa carpeta ya tiene archivos. ¿La usamos como «Ya tengo juegos»? | That folder already has files. Use it as “I already have games”? |
| `onboard.fresh.systems` | Qué sistemas tienes | Which systems you have |
| `onboard.fresh.all` | Elegir todos | Select all |
| `onboard.fresh.search` | Buscar sistema… | Search systems… |
| `onboard.fresh.treeTitle` | Así se organiza cada juego | How each game is organised |
| `onboard.fresh.tree.folder` | una carpeta por juego | one folder per game |
| `onboard.fresh.tree.base` | el juego base | the base game |
| `onboard.fresh.tree.updates` | actualizaciones | updates |
| `onboard.fresh.tree.dlc` | contenido descargable | downloadable content |
| `onboard.fresh.tree.mods` | mods, parches y trucos | mods, patches and cheats |
| `onboard.fresh.tree.extras` | banda sonora, manuales, arte | soundtrack, manuals, art |
| `onboard.fresh.tree.saves` | partidas | saves |
| `onboard.fresh.tree.retro` | los juegos retro van sueltos en su sistema | retro games sit loose in their system |
| `onboard.fresh.submit` | Crear biblioteca y carpetas | Create library and folders |
| `onboard.done.title` | Listo: tu biblioteca está en {path}. | Done: your library is in {path}. |
| `onboard.done.more` | Si un día no te cabe, añade un disco externo desde Inicio › Ubicaciones › «Añadir ubicación…». Todo se seguirá viendo como una sola biblioteca. | If it ever runs out of space, add an external drive from Home › Locations › “Add location…”. Everything still shows as one library. |
| `library.locations.count` | {n} ubicaciones | {n} locations |
| `library.group.location` | Ubicación | Location |
| `library.filter.location` | Ubicación | Location |
| `library.offline.banner` | {volume} no está conectado. Sus {n} juegos siguen aquí, en gris, tal como estaban el {date}. Conéctalo para cambiarlos. | {volume} isn't connected. Its {n} games are still here, greyed out, as they were on {date}. Connect it to change them. |
| `library.offline.bannerMany` | {n} ubicaciones no están conectadas: {volumes}. | {n} locations aren't connected: {volumes}. |
| `library.offline.gone` | {volume} se ha desconectado. Sus {n} juegos siguen aquí, en gris; conéctalo para cambiarlos. | {volume} was disconnected. Its {n} games are still here, greyed out; connect it to change them. |
| `library.offline.back` | {volume} conectado. Actualizando… | {volume} connected. Updating… |
| `library.offline.entry` | En {volume}, que no está conectado | On {volume}, which isn't connected |
| `library.offline.artFilter` | No incluye {n} juegos desconectados | Doesn't include {n} disconnected games |
| `library.offline.mixed` | Se harán {done} de {total}; {skipped} están en {volume}, que no está conectado. | {done} of {total} will be done; {skipped} are on {volume}, which isn't connected. |
| `library.empty.title` | Todavía no hay juegos de {system} | No {system} games yet |
| `library.empty.body` | Arrastra aquí tus archivos o usa «Importar…». Se copian a tu biblioteca; los originales no se tocan. | Drag your files here or use “Import…”. They're copied into your library; the originals stay as they are. |
| `library.empty.drop` | Suelta para importar | Drop to import |
| `game.location.label` | Ubicación | Location |
| `jobs.pause.location` | En pausa: {volume} se ha desconectado. Conéctalo para continuar. | Paused: {volume} was disconnected. Connect it to continue. |
| `jobs.skipLocation` | Continuar sin {volume} | Continue without {volume} |
| `jobs.offlineNotPlanned` | {n} juegos de {volume} no se incluyen: no está conectado. | {n} games on {volume} aren't included: it isn't connected. |
| `jobs.history.locations` | {n} ubicaciones | {n} locations |
| `jobs.history.structure` | Estructura de la biblioteca | Library structure |
| `organize.import.mainOffline` | {main} no está conectada: se importará en {other}. | {main} isn't connected: importing into {other}. |
| `organize.looseIn` | Organizar sueltos en {location} | Organise loose files in {location} |
| `organize.left.sameInSource` | Igual que {path}, también en esta carpeta | Same as {path}, also in this folder |
| `errors.location-offline` | {volume} no está conectado. Conéctalo para hacerlo. | {volume} isn't connected. Connect it to do this. |
| `errors.location-moved` | {volume} está conectado en otra ruta ({path}). Cancela el trabajo; lo escrito se puede deshacer cuando vuelva a la ruta de antes. | {volume} is connected at another path ({path}). Cancel the job; what was written can be undone once it's back at the old path. |
| `errors.location-online` | Esa ubicación ya está conectada en {path}. | That location is already connected at {path}. |
| `errors.location-mismatch` | Esa carpeta no parece la de antes: faltan la mayoría de sus juegos. | That folder doesn't look like the one before: most of its games are missing. |
| `errors.structure-exists` | Esa carpeta ya tiene archivos. | That folder already has files. |
| `errors.location-matches` | Esta carpeta parece {label}. ¿Actualizar su ruta? | This folder looks like {label}. Update its path? |
| `organize.counts.sameInSource` | Repetidos en esta carpeta: {count} | Repeated in this folder: {count} |

## 10. Interfaces

### 10.1 Wire types (`src/ipc/types.ts`, Rust `library/view.rs`)

- `LibraryView` gains `library?: { id, name }` (replaces `library_root`) and `locations: LocationRef[]` (`index`, `id` or null in folder mode, `label`, `path`, `main`, `state`: `online` | `offline` | `missing` | `ambiguous`, `read_at`, `games`, `loose_files`, `writable`). `offline` (view-level) and `loose_files` (view-level) are removed; the view-level `root` stays for folder mode and is the main location's path in a library.
- `EntryView` gains `location: number` (index into `locations`).
- `SystemView` gains `location_dirs?: { location, dir }[]`, sent only when a merged system's folder differs between locations (`dir` = the first's); the webview's `relativeDir` uses the entry's own.
- `EntryView.system` is the **merged** system index (D27, `slot.system_map`).
- `JobView`: `journals: string[]` (replaces `journal`); `paused.location?: { id, label }`; `plan.offline?: { location, label, entries }[]`; `locations_written: string[]` (§5.4).
- Organise: `OrganizeCounts.same_in_source: number`; `LeftReason` gains `{ kind: 'same-in-source', path, relation }` (D44).
- `JobHistoryView`: `group?`, `location?: { id, label }`.
- `DedupePlanView` groups gain `location`; `offline_locations` listed.
- Event `library-locations`: `{ generation, locations: LocationView[], changed: { id, from, to }[] }`.

### 10.2 IPC commands

| Command | Arguments | Returns | Errors |
|---|---|---|---|
| `library_home` | — | `LibraryHomeView` with `locations` (was `roots`) | as tanda A |
| `probe_library_folder` (new) | `path` | `{ path, games, systems: ShelfSystem[], device_profile? }` (read-only scan, D39) | `not-a-folder`, `unreadable`, `root-invalid { why }` |
| `create_library` | `name`, `layout`, `location: string` (one, D26) | `LibraryHomeView` | as tanda A |
| `create_library_structure` (new) | `name`, `layout`, `location`, `systems: string[]` | `LibraryHomeView` + `job` | `structure-exists`, `root-invalid`, `write-denied`, `library-exists` |
| `add_library_location` (was `add_library_root`) | `path` | `LibraryHomeView` | as tanda A, + `location-matches { id, label }` (D37) |
| `remove_library_location` | `locationId` | `LibraryHomeView` | `root-has-games` (unchanged rule) |
| `update_location_path` (was `locate_library_root`) | `locationId`, `path` | `LibraryHomeView` | `location-mismatch`, `location-online`, `root-invalid` |
| `pick_library_location` (was `pick_library_root`) | `locationId`, `path` | `LibraryHomeView` | as tanda A |
| `open_my_library` (replaces `open_library_root`) | — | `LibraryView` (merged) | `library-corrupt`, `library-newer`, `library-busy`; never an error for offline locations |
| `refresh_location` (new) | `generation`, `locationId` | `LibraryView` (new generation, D29) | `location-offline`, `stale-library`, `job-running` |
| `skip_fill_location` / `skip_dedupe_location` (new) | `job`, `locationId` | `JobView` / `DedupeJobView` | `bad-request` (not paused on that location) |
| `dedupe_plan` | `target: { library: true } \| { root }`, `req` | `DedupePlanView` | as today |
| `organize_plan` | `request.drop?: number` (a `DropTokens` token, D42); the backend sets `source` to the dropped paths' common folder and `only` to the paths | as today | `bad-request` (unknown or expired token, paths on several volumes are split as in §12) |
| every `(generation, id)` command | unchanged | unchanged | + `location-offline { volume }` |

The shapes are pinned in `src/ipc/contract.sample.json`. The mock backend gets a library with two locations (`?mockLibrary=two-locations`, default; `none` shows onboarding; `fresh` an empty new library; `corrupt`) and a dev hook `window.__coverlyMock.setLocation(label, 'online' | 'offline')` that emits `library-locations`, for E2E of §6.3.

## 11. CLI (`crates/coverly-cli/src/library.rs`, `organize.rs`)

```
coverly library create --name NAME --location DIR [--location DIR…] [--layout PROFILE_ID]
                       [--create-structure SYSTEM[,SYSTEM…]]   # creates DIR and the system folders; journaled
coverly library locations                  # alias: list
coverly library status [--json]            # JSON key "locations" (was "roots")
coverly library add-location DIR           # alias: add-root
coverly library update-path LOCATION_ID DIR
coverly library scan [--location LOCATION_ID]            # alias: --root
coverly library import SOURCE [--location LOCATION_ID] [--move] [--apply] [--duplicates …]
coverly organize SOURCE --resume JOB       # an import job now records into the library (D44)
coverly undo --job JOB_ID                  # grouped journals: undoes the whole group (D31), refuses if a drive is out
```

- `--root` stays a hidden alias of `--location` (`#[arg(long = "location", alias = "root")]`); `list` and `add-root` are hidden aliases of `locations` and `add-location` (`#[command(alias = "…")]`; clap's `alias` is hidden, `visible_alias` would show it).
- `coverly library add-location` prints «this folder looks like location {label}: run `coverly library update-path {id} DIR`» and exits 2 on `location-matches` (D37).
- `coverly undo --job JOB` undoes the job's whole group through `undo_group_with`; when a library exists and a member is tagged, it also checks the location's volume identity and refuses as the app does (D31).
- `locations` prints label, state, path, games, «main» and the last read date; offline locations print the drive to connect.
- `update-path` prints the old and the new path and the sample figures («197 de 200 archivos encontrados»).
- `--create-structure` refuses a non-empty existing folder (`structure-exists`), prints the job id for `coverly undo`.
- `scan` on an offline location prints «skipped: {label} not connected» and exits 0 (nothing to do is not an error); `--location` on an offline one exits 2 with the message.

## 12. Error handling and edge cases

| Case | Behaviour |
|---|---|
| Drive pulled during the library open | That location's scan stops with a warning; the location becomes a `Snapshot` part; no sync (D36). |
| Drive pulled during a fill/duplicates part | The core pauses before the next item (`volume_gone`); job paused naming the drive; «Continuar sin…» or «Cancelar» (D32). |
| Drive pulled during organise/import | `volume-gone` pause as today; the import row `paused`. |
| Drive pulled during an extras or drawer write | The write fails with the existing error; its journal (if any) keeps what was done; the entry turns grey. |
| Drive back at another mount point | Location re-associated by UUID (D5, same id, no duplicates); paused job resume refused with `location-moved` (R3). |
| Two volumes with one UUID | `ambiguous`, «Elige cuál»; its games greyed until picked. |
| Main location offline | Library opens; import preselects another writable location (§5.5). |
| Every location offline | Library opens from snapshots, fully greyed, with the banner listing drives. |
| Watcher source broken (kqueue/poll error) | Logged once; the 5 s poll and focus checks keep working. |
| Sleep/wake | Focus check on wake; the poll catches the rest. |
| Onboarding: «Empiezo de cero» folder exists with files | `structure-exists`; offered as «Ya tengo juegos». |
| Onboarding: folder exists and is empty | Used; only the system folders are created (and only those are in `created_roots`). |
| Onboarding: no write permission | `write-denied` with the path; nothing created. |
| Undo of a structure job after files were added | Folders with content are kept and reported (`kept`). |
| A dropped file is outside the drop's common folder (several volumes) | One import per source folder, the first opened; the rest are listed «Importa {n} más desde {carpeta}». |
| `update_location_path` on a weak-id location | Same flow as tanda A «Localizar…». |
| Library database busy (CLI writing) | `library-busy` for writes; the monitor retries on its next tick. |
| Another drive mounts at the location's old path (two cards `NO NAME`) | Location stays offline (identity differs, D5); jobs, resume and undo refuse it (D31, D32). |
| A drive comes back with a new UUID (reformatted, cloned) and is added again | `add_library_location` matches it against the offline location's snapshot and answers `location-matches`; the UI offers «Actualizar ruta» (D37). No duplicate games. |
| A system folder fails to list during a scan | Its games are not marked missing (`ScannedRoot.unread`, D36). |
| Reconnect refresh while a fill job is paused | The refresh runs (the job keeps its own sessions); after resume, the job's writes refresh by location on its end (§5.4 «Written ids»). |
| Undo last when the newest fill job is on an unplugged drive | Refused with `location-offline`; never undoes an older job instead (D31). |
| Pruning while a group spans two journals | The group is kept or pruned whole (D31). |

## 13. Safety

- **No game is ever lost to a missing drive** (D36): every sync goes through `sync_checked`, which re-checks the location after the scan and never marks games under an unread folder; cleanups refuse offline locations; A.2 adds no automatic removal. Tests pull the fake drive mid-scan and assert no `missing_since` was set.
- **No write lands on the wrong card** (D31, D32): resume and undo compare the volume identity at the journal root with the location's, not only the path.
- **No undo is ever marked done for nothing**: the core refuses any journal whose root is missing (D31).
- **One root per journal** (D30): the writer, no-clobber, `ensure_within` and undo code are not touched; only two optional header fields are added.
- **Undo is whole or not at all** for a group (D31).
- **Copy never writes to the source** (tanda A D14) also for dropped files: `only` narrows the walk and never writes there; the byte-identical source test is extended to a drop import.
- **Creating a structure writes only folders**, journaled, removed by undo only when empty (D40).
- **Keys and licences**: untouched by A.2; the structure job and the probe never open files beyond what the scan already does.
- **No download sources anywhere** (D43); a Vitest test asserts the onboarding and empty-state copy has no URL.
- **Real data read-only** in development: tests use synthetic trees and the fake resolver/watcher; any real check runs on `cp -RXp` copies under `target/` with 0 `._*` files left; `/Volumes/TinyExt` only read.

## 14. Testing strategy

### 14.1 Rust (`cargo test --workspace --no-fail-fast`)

- `volumes::watch`: the fake watcher wakes; `fingerprint` is order-free and changes on mount/unmount; on macOS, a kqueue `EVFILT_FS` registration succeeds (no real mount needed); on Linux, `poll` on `mountinfo` arms; Windows formatter/bit-mask diff unit-tested, compile-checked with `scripts/dev/clippy-windows.sh`.
- `library::roots`: `update_location_path` accepts ≥ 80 %, refuses below, refuses an online location, uses forbidden dirs (home, app dir) and nesting; `require_online` refuses offline, missing, ambiguous.
- Sync safety: a location unmounted between scan and sync (fake resolver) → `Skipped`, no `missing_since`; remounted at `/Volumes/Card 1` → same root id, games keep their ids, no duplicate rows.
- `OpenLibrary`: offsets and routing (first, middle, last part; folder mode); `live` refuses snapshot and gone parts with the label; `refresh_entries` keeps counts and generation; globalized ids in `orphan_of`, `demo`, children.
- `open_my_library`: two online + one offline → one view, systems merged, entries carry locations; a location whose scan fails becomes a snapshot part with a warning.
- Fill across two locations: one job, two journals with one `group`, merged totals; review decision on an item of the second part lands there; offline part excluded with its count; unplug the second location mid-run (fake) → paused with location; «skip» finishes with the first part's writes intact; undo last undoes both journals; undo refused when one location is offline.
- Duplicates across two locations: two sub-plans, quarantine per location, groups tagged; apply and undo per group.
- Organise/import into a non-main location; main offline preselection rule; rescan only the affected location.
- Journal header: `group`/`location` round-trip; older journals parse; `JobKind::Structure` undo removes empty folders, keeps non-empty ones and never the location folder.
- Core undo and pruning: a fill journal whose root is gone is refused (`Denied`) and stays not undone; `undo_group_with` refuses the whole group when one root is gone and touches nothing; `prune_jobs_at` keeps both journals of a group or neither.
- Sync safety: `sync_checked` skips when the location moved or vanished during the scan; games under an `unread` folder keep `missing_since = NULL`; the CLI `library scan` goes through it.
- `add_library_location` on a folder that matches an offline location's sample → `location-matches`, no row added.
- Identity: a fake resolver mounting another volume id at the location's path → resume and undo refused with `location-offline`.
- Monitor: a fake unmount sets `gone` and emits; a fake remount emits and `refresh_location` produces a new generation with the other parts' `Arc`s reused (pointer equality) and new offsets; a refresh racing a full open answers `stale-library`; the monitor opens the database only on a fingerprint change (counted through a test hook).
- Follow-ups: `coverly organize --resume` of an import job sets the row `done`, counts and snapshot; `SameInSource` produced when the keeper is a pile file, `InLibrary` when it is in the target; older plan JSON with `InLibrary` loads.
- CLI: `locations`, aliases (`list`, `add-root`, `--root`), `update-path`, `--create-structure` + `coverly undo`, `status --json` shape pinned.
- `src-tauri/tests/contract.rs` checks the updated contract sample.

### 14.2 Vitest (`pnpm check-all`)

Onboarding (both paths, back/continue, existing-folder offer, empty-folder note, OS sentence variants, no URLs in copy); Inicio locations (states, star, update path, add location); library view (no switcher, group by location, location filter, offline greying and glyph, banners for gone/back/many, mixed-selection note, art filter note, empty system state and drop); drawer location row and reveal labels per OS; jobs (pause with location, skip, history folding); duplicates groups with location; organise loose-files menu and main-offline import note; i18n parity; mock `setLocation` hook.

### 14.3 E2E (Chrome DevTools MCP or Playwright, mock backend, `pnpm dev --port 1488 --strictPort`)

Onboarding «Ya tengo juegos» → summary → create → open library; onboarding «Empiezo de cero» → create → empty system → drop → import review; merged library grouped by location; `setLocation('TinyExt','offline')` mid-fill → greyed + paused → «Continuar sin TinyExt» → result; back online → refreshed; «Actualizar ruta…». Screenshots in es and en, light and dark, 1440 × 900 and 900 × 700, under `/private/tmp/claude-501/s/115731894289/scratchpad/library-a2/`. Port 1431 is never used.

### 14.4 Gates

`make check` (tokens, lint, types, format, Vitest, rustfmt, clippy `-D warnings`, cargo tests), plus `pnpm check-all`, `scripts/dev/clippy-windows.sh`, `pnpm build` and `impeccable detect --json --changed`. A read-only manual check with the real `/Volumes/TinyExt` (listing identical before and after) and a `cp -RXp` copy under `target/` for anything that writes. No test is weakened.

## 15. Risks

| # | Risk | Mitigation |
|---|---|---|
| R1 | The routing refactor touches ~45 commands; one missed `session.entries[id]` would index the wrong part | The old `Session` slot type disappears, so the compiler finds every call site; tests per part (first, last, folder mode) for each command family. |
| R2 | Global ids built in many view builders | One `globalize` helper per view type, unit-tested; ids never leave a part unconverted (a debug assertion checks ranges). |
| R3 | Journals store absolute paths: a drive back at another mount point cannot resume or undo in place | Detected and refused with `location-moved` (clear text); macOS and Linux usually remount at the same path. Rebasing journals is a follow-up (Q11), not done in A.2 because it touches the undo core. **Done for paused fill jobs in Part 3 (§29).** |
| R4 | Event sources miss a change | The 5 s poll and the focus check (D35). |
| R5 | A refresh while a paused job holds old sessions | Paused jobs keep their own `Arc<Session>`s and are addressed by job id; the refresh is queued while gathering or applying (D29). Tested. |
| R6 | Dedupe parts change a large screen | Groups keep their shape plus `location`; the screen's selection logic is per group id, which stays unique. |
| R7 | Onboarding copy suggests sources | D43 and a copy test. |
| R8 | Scanning several locations slows opening | Online locations are scanned in sequence with labelled progress; tanda A measured 176 ms for 7 473 entries cold; offline ones cost a database read. |
| R9 | Concurrent CLI and app on the library | Unchanged from tanda A (WAL, leases); the monitor only reads and `touch_root`s. |
| R10 | The monitor costs battery or blocks on a slow mount | Database opened only on change (quick_check is O(file)); resolution on its own thread with no app lock held (§6.2). |
| R11 | A reformatted drive added twice duplicates every game | `location-matches` guard on add (D37). |
| R12 | Webview code that keys by `rel_path` alone merges two locations' games | Keys audited and moved to `(location, rel_path)` (§5.10); Vitest with two locations holding the same `rel_path`. |

## 16. Owner questions (implemented with the safe default, listed in the PR)

- **Q7.** «Empiezo de cero»: create folders only for the systems the user picks, or for every system of the master layout? Default: **only the picked ones** (D40).
- **Q8.** Write a short note file (e.g. `LEEME.txt`) into the created folders explaining what goes where? Default: **no**, the explanation lives in the UI (D40).
- **Q9.** Should «Actualizar ruta» have its own one-step «Deshacer»? Default: **no**; the daily database backup keeps the previous row (§8).
- **Q10.** Resume a paused job automatically when its drive comes back? Default: **no**, «Reanudar» becomes available (§6.3).
- **Q11.** Rebase journals so undo and resume work when a drive comes back at another mount point? Default: **refuse with a clear message** (R3); rebasing later.
- **Q12.** Proposed folder for «Empiezo de cero»: `Documents/ROMs`, or `Documents/ROMS` like Miguel's own library? Default: **`ROMs`** (D41), editable. **Answered 2026-12-19: `Documents/ROMs`** (Part 3).
- Tanda A's **Q2 is resolved** by Miguel's decision of 2026-12-18: the merged view (this spec). Recorded in the tanda A spec §14.
- Still open from tanda A: Q1, Q3–Q6. §3.2's «¿una sola ubicación por disco?» stays open; A.2 allows several (nesting is refused, D10).

## 17. Non-goals (A.2)

- The §3.2 Storage screen: sizes per game/system/location, usage bars, moving games between locations, rules per system, «Hacer principal», «Quitar ubicación» with games, «Verificar ubicación», «Liberar espacio».
- Cross-location links and duplicates (D33).
- Tandas B (metadata), C (collections, player state), D (RetroAchievements, integrity, export).
- Any change to the art model (`Media`, slots, `art-choices.json`).
- Several libraries (tanda A D4 stays).
- Rebasing journals across mount points (Q11).

## 18. Tasks (granular conventional commits, `git push` after each)

The implementation plan (`../plans/2026-12-19-library-a2.md`) splits these into TDD tasks.

1. `docs: spec for library tanda A.2 (locations, merged view, live drives, onboarding)` (this file) and the Q2 resolution in the tanda A spec; `docs: adversarial review of the A.2 spec and its implementation plan`.
2. `feat(core): watch volume mounts with kqueue, mountinfo and the drive mask`
3. `feat(core): update a location's path with forbidden dirs and refuse online locations` (+ `location-matches` on add)
4. `feat(core): require online locations for cleanups and re-check before snapshot sync` (`sync_checked`, `unread`)
5. `feat(core): group and location fields in journal headers` (+ `group_members`, `undo_group_with`, refuse missing roots, prune groups whole)
6. `feat(core): structure jobs that create a library's system folders with undo`
7. `fix(organize): report duplicates inside the source as same-in-source`
8. `feat(organize): restrict a survey to dropped paths with only`
9. `feat(app): open the whole library as parts with global entry ids`
10. `refactor(app): route entry commands to their location part`
11. `feat(app): fill jobs across locations with one journal per location`
12. `feat(app): duplicates across locations with one plan per location`
13. `feat(app): undo and history for grouped jobs`
14. `feat(app): location monitor with live offline and reconnect refresh`
15. `feat(app): onboarding commands, probe and structure`
16. `feat(cli): location wording, update-path, create-structure and aliases`
17. `fix(cli): record imports resumed with organize --resume`
18. `feat(ui): location types, backend, contract and mock with live drives`
19. `feat(ui): merged library view with location grouping, filter and offline state`
20. `feat(ui): locations in Inicio with update path`
21. `feat(ui): first-run onboarding with both paths and empty systems`
22. `feat(ui): jobs paused by a drive, skip location and grouped history`
23. `docs: desktop-app and library docs, TODO and tracker for tanda A.2`

## 19. Sources

- Research: [`../../02-research/library-locations.md`](../../02-research/library-locations.md) §1–§5 (P1–P6; §5.1 model, §5.3 view, §5.4 offline and reconnect, §5.7 first run, §5.8 phases).
- Tanda A: [`2026-12-18-library-a-design.md`](2026-12-18-library-a-design.md) (D5, D6, D10, D11, D12, D13–D23, D19, D20, §9).
- macOS `kqueue(2)` `EVFILT_FS` and `sys/mount.h` `VQ_MOUNT`/`VQ_UNMOUNT`/`VQ_DEAD`; Linux `proc(5)` (`/proc/[pid]/mountinfo`, `poll` with `POLLPRI` on mount changes); Windows [`GetLogicalDrives`](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getlogicaldrives).
- Code read for this spec: `crates/coverly-core/src/{volumes.rs, library/{mod,roots,snapshot,import,schema}.rs, write/mod.rs (Line::Header, JobMeta, JobKind, undo_jobs_in_order), jobs/mod.rs (volume_gone, PauseKind::Volume), organize/{plan.rs (duplicates_step, LeftReason::InLibrary), walk.rs (WalkOptions), apply.rs}, dedupe/apply.rs (VolumeGone pauses), progress.rs}`; `crates/coverly-cli/src/{library,organize}.rs`; `src-tauri/src/{state.rs, library_db.rs, library/{mod,view}.rs, jobs/{mod,view}.rs, organize/view.rs, ipc.rs}`; `src/{stores/navStore.ts, screens/LibraryScreen.tsx, components/library/Toolbar.tsx, components/start/*, lib/grouping.ts, lib/scope.ts, components/fill/JobsPanel.tsx}`.

## 20. Self-review

- **Placeholders**: none; every command, type, key, test and commit is named.
- **Contradictions checked**: «one job» (D30) vs «one root per journal» (the job is split, the journals are not merged); «never lose anything» (D32, D36) vs «Continuar sin…» (only stops further work; written files stay journaled); «ids stable on unplug» (D28) vs «new generation on reconnect» (D29: only a rescan changes ids); «no settings migration» vs view prefs (webview-only key copy, §5.10); folder mode («Abrir carpeta») vs locations UI (one part, no library, no location UI).
- **Scope**: §3.2 items listed as non-goals, including «Hacer principal» (D25); art model untouched.
- **Ambiguities resolved**: which jobs span (fill, duplicates) and which stay per location (organise, import, extras, drawer); undo of a group with an offline member (refused whole); what «Actualizar ruta» accepts (offline/missing, 80 %); what the onboarding writes (folders only, journaled); where dropped files go (import review, copy).
- **Adversarial pass**: `locate_root` used default forbidden dirs (fixed by D37); a sync after a mid-scan unplug could mark games missing (D36 re-check); paused jobs vs reconnect refresh (D29, R5); version-group collisions across locations (D34); absolute journal roots after a remount (R3, Q11).

## 21. Stage 2: adversarial review (2026-12-19)

Every file, type and function named in §3 and §19 was checked against `main` at `859e05d1`. Confirmed as written: `Session { generation, root, root_canon, profile, systems, entries }`; 45 `generation: u64` IPC arguments and 26 direct `session.entries[…]` indexings; `open_library_root` + `snapshot_view` with no session offline; `locate_root` calling `check_folder` with `ForbiddenDirs::default()`; `Ctx::volume_gone` (fill), `PauseKind::Volume` (organise `pause_as`), `ItemErrorKind::VolumeGone` (dedupe); `LeftReason::InLibrary` set in `duplicates_step` for keepers that are pile files; the CLI `organize --resume` path (`resume_organize` then `finish`) never touching the library; `libc::EVFILT_FS` present, `VQ_*` absent; `src/lib/grouping.ts`, `ERROR_CODES`, `locales/{es,en}/ui.json`, `coverly.views.v1`, `?mockLibrary=`. Findings, all fixed above:

| # | Finding | Fixed in |
|---|---|---|
| F1 | Reusing parts across generations (D29) while `Part` held its offset and `Session` held a generation: offsets shift after a rescan and the reused `Session.generation` would be stale. | D27, §5.2 (`Slot` holds offset, length, system map; `Session.generation` removed) |
| F2 | Merged systems need entries' `system` index remapped; not specified. | §5.2, §10.1 |
| F3 | The sync guard was only in the app's `sync_from_scan`; `rescan_root` (import/undo hook) and the CLI `sync_root` call `snapshot::sync` directly. A system folder that fails to list marked all its games missing. | D36, §5.8 (`sync_checked`, `unread`) |
| F4 | «Undo last» skipped journals on offline locations and would undo an older job instead: out of order, the silent skip D31 itself forbids. | D31, §5.7 |
| F5 | Core `undo_journal` only refuses a missing root for organise journals: a fill undo against a pulled card marks the job undone for nothing; the CLI has no app guard. Two cards with the same name mount at the same path: path checks alone would undo/resume against the wrong card. | D31, D32, §5.4, §5.7, §11 |
| F6 | `prune_jobs_at` counts journals: it could delete one journal of a group, leaving a half-undoable job; `JobKind::Structure` needs a prune rule. | D31, §5.7 |
| F7 | Group undo existed only in the app; `coverly undo --job` would undo one location of a group. | §5.7 (`group_members`, `undo_group_with`), §11 |
| F8 | Only fill parts were said to carry `location`; drawer, Extras, organise, dedupe and structure journals did not. | D45 |
| F9 | A part that starts minutes after the job (sequential parts) could start on a drive pulled meanwhile with no check before its first item's network work. | D32, §5.4 |
| F10 | After a reconnect refresh, a resumed job's `written` ids belong to an old generation and are dropped: marks left stale. | §5.4 «Written ids», §10.1 |
| F11 | «Refresh at once if the library view is open» needs the backend to know the webview's screen; concurrent refresh vs full open had no install rule. | D29 (webview-driven, compare-and-swap) |
| F12 | The monitor would open the database every 5 s; `LibraryDb::open` runs `PRAGMA quick_check` (reads the whole file). | §6.2 (cached rows), R10 |
| F13 | Up to 5 s (Windows without an event: up to the poll) between an unplug and `gone`: writes in that window hit I/O errors mid-way. | D28, §5.2 (`live_for_write`) |
| F14 | A drive with a new UUID (reformatted, cloned) added again as a location duplicated every game: the Playnite failure the research warns about. | D37, §9.2, §10.2, §11 |
| F15 | Drops sent webview path strings (the app already has native `DropTokens`); `only` without companions would import a `.cue` without its tracks. | D42, §10.2 |
| F16 | Undoing the structure job removed the main location folder too, leaving the library pointing at nothing; the create order and rollback were not stated. | D40 |
| F17 | Statting `~/Documents/ROMs` while showing the proposal raises the macOS privacy prompt before any deliberate action. | D41 |
| F18 | The organise totals «Ya en tu biblioteca: {n}» also counted pile copies. | D44, §10.1 |
| F19 | The clap alias wording was wrong (`visible_alias = false` does not exist). | §11 |
| F20 | Dedupe group ids collide across parts; the encoding and the routing of skip-system, forced keepers and regroup were unstated. | §5.6 |
| F21 | Webview keys by `rel_path` alone («Nuevo», folder sections) merge two locations' identical paths. | §5.10, R12 |
| F22 | Per-part fill settings and the review's candidate image need the part's fitted profile. | §5.4 |

Checked and kept: the research §5 recommendation (one library, merged view, star main location, offline greyed with the drive's name, never purge, UUID + relative path, «Actualizar ruta» whole, onboarding's two paths, no download sites) and the TODO decision of 2026-12-18 are each covered by a decision (D24–D45); §3.2 items stay non-goals.

---

# Part 2 — finishing tanda A.2 (branch `feat/library-a2b`, 2026-12-19)

> Status: **Implemented in PR #72.** Branch `feat/library-a2b` (worktree `../coverly-roms-library-a2b`) from `main` at `b8319397` (PR #70 merged). Plan: [`../plans/2026-12-19-library-a2b.md`](../plans/2026-12-19-library-a2b.md).
> Covers the A.2 tasks PR #70 left open (`TODO.md` «Tanda A.2», tasks 2, 4 and 5): location filter and grouping, «Actualizar ruta» in the interface, the first-run screens, one fill job across every connected location, and pausing a job the moment its drive leaves. §3.2 «Almacenamiento» (storage screen, sizes, moving between locations, choosing the main location, duplicates between locations) stays out.

## 22. What PR #70 left, read in the code

| Area | `main` at `b8319397` | Part 2 changes |
|---|---|---|
| Fill (`src-tauri/src/jobs/mod.rs`, `state.rs::start_fill`) | `Job` holds **one** `Arc<Session>`, one `offset`, one `JournalTag`; `start_fill` picks the chosen games' location or «the first connected one, main first», and answers `IpcError::MixedLocations` for a selection spanning two | `Job` holds `parts: Vec<JobPart>`, one per connected location, run in sequence under one `group` (D30 made real) |
| Wizard (`FillWizard.tsx`) | `fill.scope.oneLocation` note («Se rellenará solo {location}…») | Note removed; the plan step names the locations left out because they are not connected |
| Undo (`state.rs::undo_last_job`) | Already group-aware: `group_members` + per-member location checks + `undo_group` | Unchanged; tests extended to a two-part job |
| Monitor (`locations.rs`) | A location that leaves → `AppState::location_gone(id)` → `Part::set_gone()`; a running fill pauses only when the core's per-item `Ctx::volume_gone()` stat fails | `location_gone` also tells the fill, organise and duplicates managers, which stop the run **before the next item** (D56) |
| Core pauses | Fill `Ctx::volume_gone` (stat per item, `PauseKind::Volume`); organise between items checks `cancel`, per item the roots (`ItemErrorKind::VolumeGone`); dedupe between groups checks `cancel` | A `volume_lost` flag read at those same points |
| «Actualizar ruta» | Core `LibraryDb::update_location_path`, IPC `update_location_path`, backend `updateLocationPath`; the webview still calls tanda A's `locateLibraryRoot` from `RootList` «Localizar…», only for `missing` | A read-only check (`check_location_path`), a dialog, both entry points (Inicio, offline banner) for `offline` and `missing` |
| Onboarding | IPC `probe_library_folder`, `create_library_structure`, `default_fresh_location`; core `library::structure::create_structure` (journal `JobKind::Structure`); the webview shows tanda A's invitation + `CreateLibraryForm` | The two-path screens; an undo command for the structure job; `structure` rows in the history |
| Empty systems | `Sidebar` hides systems with no games; no empty state; organise has core `OrganizeOptions.only` but the app's `OrganizeRequest` has no drop field | Empty system folders listed; «Arrastra aquí tus archivos» empty state; a dropped-files import through the existing drop tokens |
| Grouping / filter | `GroupBy` = none/system/folder/region/art/letter; `Filters` has no location; `Scope` has no location; the `folder:` key and `buildFolderTree` ignore the location (F21 still open) | `GroupBy 'location'`, a «Ubicación» facet, a «Ubicaciones» sidebar tab, folder keys per location |
| Other library-wide actions | «Organizar sueltos» and «Duplicados» open on one connected location (`looseFilesRoot`, `duplicatesRoot`); `export_audit` uses `AppState::session(generation)`, i.e. the **first** slot, and fails with `no-library` when that one is offline | Loose files: a menu per location (cheap, done). Export audit: the main or first connected location, named in the file name (cheap, done). Duplicates across locations in one plan (§5.6): **not cheap, listed** |

## 23. Decisions (Part 2)

| # | Decision | Why |
|---|---|---|
| D46 | **Location filter and grouping follow the existing patterns, shown only when the view has two or more locations.** (a) A «Ubicaciones» sidebar tab next to Carpetas/Sistemas/Fecha/Todo: «Todas» plus one row per location with its count; scope `{ kind: 'location', location: number }`. (b) A «Ubicación» facet in the filter panel (`Filters.locations: number[]`, empty = any) with counts, combinable with the other facets. (c) «Ubicación» in «Agrupar por» (`GroupBy 'location'`), sections keyed `location:{index}`, in location order (main first). Offline locations: row and section header greyed (the offline-entry treatment: muted text), the `Unplug` glyph, and «No conectada» as its own item; the drive name is the label. Counts are games (the sidebar's existing rule: representative entries). | Same three controls a person already uses for systems; nothing new to learn; folder mode and one-location libraries look exactly as today. |
| D47 | **Folder identity includes the location** (closes F21): the `folder` group key becomes `folder:{location}:{system}:{rel}`; with two or more locations, the Carpetas tree's first level is the locations (`buildFolderTree` gets the entry's location), and `Scope { kind: 'folder' }` gains `location?: number`. | Two locations' `PS4/Game` were one section and one tree node. |
| D48 | **«Actualizar ruta» checks before it changes anything.** A new read-only core call, `LibraryDb::check_location_path(id, path, forbidden, r) -> Result<PathCheck, LibraryDbError>`, runs the same validation as `relocate` (`check_folder` with the real `ForbiddenDirs`, nesting, the 80 % sample) and writes nothing; `relocate` is refactored to use it. `PathCheck { found, sampled, accepted, old_path, new_path, same_volume, volume_label }`. The dialog shows the sample («197 de 200 archivos de muestra están ahí») and the drive («El mismo disco: TinyExt» / «Otro disco: {label}. Es normal si lo formateaste o lo copiaste a otro.»), then «Actualizar ruta» (disabled with the reason when `accepted` is false). Refused while connected: the entry point is not offered on an `online` location and the backend answers `location-online { path }`, shown as text. | The person sees what Coverly will check before it decides; one decision rule in one place. |
| D49 | **«Actualizar ruta» has no one-step undo** (Q9 default): the dialog says «No se puede deshacer desde aquí. Coverly guarda una copia de la biblioteca cada día.» Entry points: the location row in Inicio (states `offline` and `missing`, replacing «Localizar…»), the offline banner when exactly one location is away, and the `location-matches` answer of «Añadir ubicación…» (opens the dialog with that folder already chosen). After the update, if the library view is open, the webview calls `refresh_location` for it. | Q9; every place where a person learns a drive is missing leads to the fix. |
| D50 | **Onboarding = the two-path screens in Inicio's library block** (D38: no modal). Steps: *Elegir* (radio pair, «Continuar»), then path A (*Elegir carpeta* → read with progress → *Resumen* with name and «Crear biblioteca»), or path B (*Dónde y qué sistemas* with the per-game tree → «Crear biblioteca y carpetas»), then *Listo* pointing at «Añadir ubicación…». «Paso {n} de 3» as text. **Skippable**: «Ahora no» shows tanda A's short invitation instead, remembered in the webview's `localStorage` (`coverly.onboarding.v1 = "skipped"`); a «Ver la guía de primer uso» link in Inicio brings the screens back. With a library already there, the guide opens in **tour mode**: the same explanation and tree, «Ya tengo juegos» leads to «Añadir ubicación…» and «Empiezo de cero» shows the tree only (one library per computer, tanda A D4). | Never blocks anyone; nothing written to settings; reachable again as the brief asks. |
| D51 | **«Empiezo de cero» lists systems by family** (Consolas, Portátiles, Ordenadores, Arcade, Motores, from `SystemInfo.family`) with a search field; nothing preselected; «Elegir todos» selects every visible system (Q7). The tree («Así se organiza cada juego») is built in the webview from fixed rows (base, Updates, DLC, Mods/Cheats, Extras, Saves, and one loose retro example) using the first picked game-folder system and the first picked retro system (PS4 and SNES when none). No note file (Q8). After creation, *Listo* offers «Deshacer las carpetas creadas» (new IPC `undo_library_structure(job)` → removes the empty system folders only; the library and its main folder stay) and the history shows `structure` rows with that same undo, never «Reanudar». | The system database has families, not makers (Q17). The tree explains a shape, so it uses the systems' display names; the real folder names are the ones `create_structure` writes, shown afterwards in the library. Undo keeps the D40 rule: only empty folders go. |
| D52 | **Empty systems and the drop.** In a library view, system folders with no games are listed in «Sistemas» with count 0 (muted). The body shows `EmptySystem` when the scope is a system with no games, and `EmptyLibrary` (same component, library wording) when the library has no games. Copy: «Todavía no hay juegos de {system}» / «Arrastra aquí tus archivos o usa «Importar…». Se copian a tu biblioteca; los originales no se tocan.» While empty states are shown, an OS drop (already recorded by `lib.rs` into `DropTokens`, event `extras://drop`) starts an **import**: `organize_plan` with `request.drop = token` and `request.import = { location }` (the location holding the system folder; the main one for an empty library); the backend takes the paths from the token, sets `source` to their common parent and `only` to the paths (companions included by the core), and the organise screen opens on the review in copy mode. Paths under different parents: the first parent is used and the review says «Importa {n} más desde {carpeta}» (spec §12). | D42 delivered on the existing tokens and the existing import review. |
| D53 | **One fill job spans every connected location** (D30, D32 made real). `FillRequest.entry_ids` (global) is partitioned by slot (`OpenLibrary::group_ids`); `None` takes every slot. Slots whose part is a snapshot or gone become `skipped_offline { location_id, label, entries }` and are never planned. Each remaining slot becomes a `JobPart` with its own `Arc<Session>`, offset, `JournalTag { group: same, location: its own }`, label, volume id, root and `FillSettings` (`settings_for` per part; a part whose layout stores none of the chosen media is skipped with a plan warning; all parts unusable → `bad-request` as today). No live part → `location-offline { volume: first offline label }`. **`IpcError::MixedLocations` is removed** (no caller is left; nothing released). | One job, one progress, one review, one summary for the person; one root per journal for the disk. |
| D54 | **Gather, review, run, pause, resume, skip and cancel across parts.** Gather runs parts in order; each part's plan items get a global index `item_base + local`; review commands (`items`, `decide`, `candidate_image`) route by that index; `PlanSummaryView` sums totals and merges `per_system` by folder name. Run: one worker thread walks parts from `cursor`; before a part starts, the app's place check (today's `check_job_place`, now per part) runs; failure pauses the job as `Volume` naming that location before anything is written. A part that pauses stops the job (`paused.location = { id, label }`). Resume: the paused part's journal continues with its resumable items, then the pending parts; a gather pause re-gathers from the paused part. **«Continuar sin {disco}»** (`skip_fill_location(job)`, only on a `Volume` pause of a library location) marks that part skipped (its journal stays as written: incomplete, undoable) and continues with the next part; on the last part the job ends `done`. Cancel: as today. `JobView.journal` becomes `journals: string[]` (one per part that wrote); `JobView.locations: { id, label, state }[]` (`pending` / `done` / `paused` / `skipped`); `plan.offline: { id, label, entries }[]`; `result` is the sum. `written` events carry global ids of the job's generation; `JobView.locations_written: string[]` lets the webview call `refresh_location` for each when the job ends and its generation is no longer the open one (F10). The job report export concatenates the parts' items in global order. | Every behaviour a single-location job had stays, per part; the person sees one job. |
| D55 | **Undo of a multi-location fill is the existing group undo**: all parts share one `group`, so «Deshacer el último trabajo» undoes every part's journal newest first and refuses as a whole when one of their drives is out or moved (D31, already implemented). The history folds the rows of one `group` into one («Relleno de arte», «{n} ubicaciones», entries summed); `JobHistoryView` gains `group?` and `location?: { id, label }`. | Undo is whole or not at all, as the person saw the job. |
| D56 | **Proactive pause.** When the monitor marks a location gone (`AppState::location_gone(id)`), the app also calls `jobs.location_lost(id, root)`, `organize.location_lost(root)` and `dedupe.location_lost(root)`. Each sets a `volume_lost` flag on a **running** job that touches it: the fill part now gathering or applying on that location; an organise apply whose source or target is inside `root` (component-wise); a duplicates apply whose root or quarantine is inside `root`. The cores read the flag where they already check `cancel`/the volume: fill `Ctx::volume_gone()` (new `ApplyOptions.volume_lost: Option<Arc<AtomicBool>>`), organise between items (new `ApplyEnv.volume_lost: Option<&AtomicBool>` → `pause(ItemErrorKind::VolumeGone)`), duplicates between groups (new `DedupeApplyEnv.volume_lost: Option<&AtomicBool>` → `pause_all(…, VolumeGone)`). Fill gather (network and hashing) is halted through a per-job `halt` flag passed to `FillEnv::plan` as its cancel: `cancel()` sets `cancel` and `halt`, `location_lost` sets `halt` and the part's `lost`; when the gather returns, `cancel` → `cancelled`, `lost` → `paused { phase: gather, kind: volume, location }`. A **pending** part on the lost location is not paused early: its pre-start check (D54) pauses it when its turn comes. | The person sees the pause when the drive leaves, not one item (or one minute of downloads) later; journals stay correct because the pause is the cores' own. |
| D57 | **«Reanudar» after a reconnect is manual** (Q10). In the jobs panel, a `Volume` pause with a location shows «En pausa: {disco} se ha desconectado. Conéctalo para continuar.»; «Reanudar» is disabled with the reason («Conecta {disco} para continuar») while that location's state in the open view is not `online`, and enabled once the reconnect refresh (`refresh_location`, already allowed while a job is paused) shows it online. The backend's checks (`check_job_place`) stay the backstop. «Continuar sin {disco}» and «Cancelar» are always available. | Q10; the button tells the truth about when it can work. |
| D58 | **Other library-wide actions.** «Organizar sueltos»: with two or more connected locations holding loose files, the toolbar button opens a menu listing them with counts (`organize.looseIn`); one → opens directly (today). «Exportar auditoría»: uses the main location when connected, else the first connected one (today: the first slot, which fails when it is offline), and the suggested file name includes the location label. **Not built, listed**: duplicates in one plan across locations (§5.6: `StoredDedupe` parts, group-id encoding, per-part quarantine; a change to a large screen), and an audit export that merges every location (needs a CSV column decision, Q15). | «If cheap» per the brief: the two cheap ones are done; the expensive one stays visible. |

## 24. UI (Part 2)

Design rules are §9.1 (impeccable Operate mode + frontend-design, no new tokens, Archivo only for the library name and the onboarding heading, Atkinson Hyperlegible Next elsewhere, Mono for paths and figures, buckram only for primary/focus/selection/main star, manila only for drive states, no card grids, no modal for onboarding). Every screen is checked in es/en, light/dark, 1440 × 900 and 900 × 700.

### 24.1 Library view: location tab, facet and grouping

```
┌ Sidebar ──────────────────┐┌ Grouped by «Ubicación» ─────────────────────────────────────────┐
│ Carpetas Sistemas Fecha   ││ ★ Macintosh HD   ~/Documents/ROMS                   4 120 juegos │
│ Ubicaciones Todo          ││   [cover][cover][cover][cover]…                                  │
│ ─────────────────────     ││ ⏏ TinyExt   /Volumes/TinyExt/Arcade   No conectada    692 juegos │  (muted)
│ Todas            4 812    ││   [grey ][grey ][grey ]…                                         │
│ ★ Macintosh HD   4 120    │└──────────────────────────────────────────────────────────────────┘
│ ⏏ TinyExt          692    │  Filter panel: «Ubicación»  [ ] Macintosh HD 4 120  [ ] TinyExt 692 · No conectada
│   No conectada            │
└───────────────────────────┘
```

At 900 px the five tabs keep `truncate`; the tab list wraps to two rows only when the labels do not fit (Ubicaciones is the longest). The tab, the facet and the «Ubicación» group option are absent in folder mode and with one location.

### 24.2 «Actualizar ruta» dialog (AlertDialog: it is a confirmation, not onboarding)

```
│ Actualizar la ruta de TinyExt                                                      │
│ Antes: /Volumes/TinyExt/Arcade                                                    │
│ Nueva: /Volumes/TinyExt 1/Arcade                         [Elegir otra carpeta…]    │
│                                                                                    │
│ Lo que Coverly ha comprobado                                                       │
│  ✓ 197 de 200 archivos de muestra están ahí, con el mismo tamaño.                  │
│  ✓ El mismo disco: TinyExt.            (or) ! Otro disco: NO NAME. Es normal si…   │
│                                                                                    │
│ No se puede deshacer desde aquí. Coverly guarda una copia de la biblioteca cada día.│
│                                                     [Cancelar]  [Actualizar ruta]  │
```

Below 80 %: the first line is «Solo 12 de 200 archivos de muestra están ahí: no parece la misma carpeta.» with the warning glyph, and «Actualizar ruta» is disabled with that reason in its tooltip. While checking: «Comprobando…» with `aria-busy`. Paths in mono, figures tabular.

### 24.3 Onboarding

Step 1 (*Elegir*), path A summary, path B and *Listo* follow the sketches of §9.4 with these changes: the two choices are a radio group (`role=radiogroup`, arrow keys move, Space selects), «Continuar» is disabled until one is chosen, and «Ahora no» is a link under the block. Systems in path B are grouped by family (D51):

```
│ Qué sistemas tienes                        [Buscar sistema…]   [Elegir todos]   │
│ Consolas      [ ] NES  [ ] SNES  [ ] N64  [ ] PlayStation  [ ] PS4 …           │
│ Portátiles    [ ] Game Boy  [ ] GBA  [ ] PSP  [ ] Switch …                     │
│ Ordenadores   …          Arcade   …          Motores   …                        │
│ 3 sistemas elegidos                                                             │
```

*Listo* for path B adds «Deshacer las carpetas creadas» (ghost button) and, after it, «Se han quitado {n} carpetas vacías{kept, select, 0 {} other {; {kept} tenían archivos y se han dejado}}.» Focus moves to each step's heading (`tabIndex=-1`); the probe progress is `aria-live="polite"`; every control has a visible label; the order is heading → explanation → choices → primary → secondary.

### 24.4 Empty system

As §9.5; the drop area takes the existing focus-ring style and «Suelta para importar» while a drag is over the window (`onDragEnter`/`onDragLeave` on the empty state; the OS drop itself arrives through the token event).

### 24.5 Jobs panel

```
│ Relleno de arte — 2 ubicaciones                                               │
│ Macintosh HD   Hecho                                                          │
│ TinyExt        En pausa                                                       │
│ ┌ En pausa: TinyExt se ha desconectado. Conéctalo para continuar. ─────────┐  │
│ │ [Cancelar]  [Continuar sin TinyExt]  [Reanudar] (disabled: Conecta…)      │  │
│ └───────────────────────────────────────────────────────────────────────────┘  │
```

The per-location list appears only for jobs with two or more parts. The plan step lists `plan.offline` as «{n} juegos de {disco} no se incluyen: no está conectado.» (`jobs.offlineNotPlanned`).

### 24.6 Copy (new keys; es / en)

| Key | es | en |
|---|---|---|
| `views.locations` | Ubicaciones | Locations |
| `views.allLocations` | Todas | All |
| `library.group.location` | Ubicación | Location |
| `library.filter.location` | Ubicación | Location |
| `library.locationOffline` | No conectada | Not connected |
| `library.updatePath` | Actualizar ruta… | Update path… |
| `updatePath.title` | Actualizar la ruta de {label} | Update the path of {label} |
| `updatePath.before` | Antes | Before |
| `updatePath.after` | Nueva | New |
| `updatePath.pickAgain` | Elegir otra carpeta… | Choose another folder… |
| `updatePath.checked` | Lo que Coverly ha comprobado | What Coverly checked |
| `updatePath.checking` | Comprobando… | Checking… |
| `updatePath.sampleOk` | {found} de {sampled} archivos de muestra están ahí, con el mismo tamaño. | {found} of {sampled} sample files are there, with the same size. |
| `updatePath.sampleLow` | Solo {found} de {sampled} archivos de muestra están ahí: no parece la misma carpeta. | Only {found} of {sampled} sample files are there: it doesn't look like the same folder. |
| `updatePath.sampleNone` | Esta ubicación no tenía juegos leídos: no hay nada que comparar. | This location had no games read: there is nothing to compare. |
| `updatePath.sameVolume` | El mismo disco: {label}. | The same drive: {label}. |
| `updatePath.otherVolume` | Otro disco: {label}. Es normal si lo formateaste o lo copiaste a otro. | Another drive: {label}. That's expected if you formatted it or copied it to another one. |
| `updatePath.noUndo` | No se puede deshacer desde aquí. Coverly guarda una copia de la biblioteca cada día. | This can't be undone from here. Coverly keeps a copy of the library every day. |
| `updatePath.confirm` | Actualizar ruta | Update path |
| `onboard.*` | as §9.6 | as §9.6 |
| `onboard.skip` | Ahora no | Not now |
| `onboard.reopen` | Ver la guía de primer uso | See the first-run guide |
| `onboard.tourHave` | Añade la carpeta como otra ubicación con «Añadir ubicación…». | Add the folder as another location with “Add location…”. |
| `onboard.probing` | Leyendo {path}… | Reading {path}… |
| `onboard.fresh.chosen` | {count, plural, one {# sistema elegido} other {# sistemas elegidos}} | {count, plural, one {# system chosen} other {# systems chosen}} |
| `onboard.family.{console,handheld,computer,arcade,engine}` | Consolas / Portátiles / Ordenadores / Arcade / Motores | Consoles / Handhelds / Computers / Arcade / Engines |
| `onboard.done.undo` | Deshacer las carpetas creadas | Undo the created folders |
| `onboard.done.undone` | Se han quitado {removed} carpetas vacías. | {removed} empty folders were removed. |
| `onboard.done.kept` | {kept} tenían archivos y se han dejado. | {kept} had files and were left. |
| `library.empty.title` / `.body` / `.drop` / `.libraryTitle` | as §9.6; `libraryTitle`: Todavía no hay juegos en tu biblioteca | as §9.6; `libraryTitle`: No games in your library yet |
| `organize.dropMore` | Importa {n} más desde {folder} | Import {n} more from {folder} |
| `jobs.pause.location` / `jobs.skipLocation` / `jobs.offlineNotPlanned` / `jobs.history.locations` / `jobs.history.structure` | as §9.6 | as §9.6 |
| `jobs.resumeNeeds` | Conecta {volume} para continuar. | Connect {volume} to continue. |
| `jobs.partState.{pending,done,paused,skipped}` | Pendiente / Hecho / En pausa / Sin hacer | Pending / Done / Paused / Not done |
| `jobs.locationsTitle` | {kind} — {n} ubicaciones | {kind} — {n} locations |

Removed: `fill.scope.oneLocation`, `errors.mixed-locations` (and `mixed-locations` in `ERROR_CODES`), `start.library.locate`. A Vitest copy test asserts no onboarding, empty-state or dialog string contains `http`, `www.` or a domain (D43).

## 25. Interfaces (Part 2)

| Layer | Item | Shape |
|---|---|---|
| Core `library::roots` | `LibraryDb::check_location_path(&self, id: &str, path: &Path, forbidden: &ForbiddenDirs, r: &dyn VolumeResolver) -> Result<PathCheck, LibraryDbError>` | `pub struct PathCheck { pub found: usize, pub sampled: usize, pub accepted: bool, pub old_path: PathBuf, pub new_path: PathBuf, pub same_volume: bool, pub volume_label: Option<String> }`; `LocationOnline` on an online location; `RootInvalid` as `relocate` |
| Core `jobs` | `ApplyOptions.volume_lost: Option<Arc<AtomicBool>>` (default `None`) | read first in `Ctx::volume_gone()` |
| Core `organize::apply` | `ApplyEnv.volume_lost: Option<&'a AtomicBool>` | between items, after the `cancel` check |
| Core `dedupe::apply` | `DedupeApplyEnv.volume_lost: Option<&'a AtomicBool>` | between groups, after the `cancel` check |
| App IPC | `check_location_path(id, path) -> PathCheckView` | `{ found, sampled, accepted, old_path, new_path, same_volume, volume_label }` |
| App IPC | `undo_library_structure(job) -> StructureUndoView` | `{ removed: number, kept: number }`; `bad-request` when the journal is not a `structure` job |
| App IPC | `skip_fill_location(job) -> JobView` | `bad-request` unless paused on a library location's volume |
| App IPC | `organize_plan` request | `OrganizeRequest.drop?: number` |
| Wire `JobView` | `journals: string[]` (replaces `journal`), `locations: JobLocationView[]`, `locations_written: string[]`; `PauseView.location?: { id, label }`; `PlanSummaryView.offline: { id, label, entries }[]` | |
| Wire `JobHistoryView` | `group?: string`, `location?: { id, label }`; `JobKind` gains `'structure'` | |
| Webview | `Scope` `{ kind: 'location'; location: number }`; `{ kind: 'folder'; path; location?: number }`; `Filters.locations: number[]`; `GroupBy` `'location'` | |

## 26. Risks (Part 2)

| # | Risk | Mitigation |
|---|---|---|
| R13 | The fill job refactor (one session → parts) breaks single-location behaviour (folder mode, resume into a journal, decisions) | Every existing `src-tauri/tests/fill_job.rs`/`fill_state.rs` test keeps passing unchanged (folder mode = one part); new tests only add. |
| R14 | Review item indices shift when an earlier part re-gathers after a gather pause | Decisions are kept per part; a re-gather of part *k* clears only part *k*'s decisions and later parts' bases are recomputed; review is only allowed in `planned`, after every part gathered. |
| R15 | The proactive flag pauses a job on the wrong drive (a path prefix that is not a parent: `/Volumes/Tiny` vs `/Volumes/TinyExt`) | Component-wise `Path::starts_with`, tested with those two names. |
| R16 | A paused job and a reconnect refresh: the job holds old sessions and an old generation | Jobs keep their own `Arc<Session>`s (R5); `locations_written` refreshes at the end (F10); resume checks the current part by location id. |
| R17 | Onboarding «Empiezo de cero» on macOS triggers the Documents privacy prompt before a deliberate action | Only `default_fresh_location` (string, no stat) before the button (D41); the probe of an existing folder only after «Usar como "Ya tengo juegos"». |
| R18 | A drop on the library window meant for Extras starts an import, or the reverse | The import listener is active only while an empty state is mounted and the Extras panel is closed; a token is used once (`DropTokens::take`). |
| R19 | Five sidebar tabs at 900 × 700 | Tabs truncate (existing classes); the Ubicaciones tab exists only with ≥ 2 locations; checked in screenshots at 900 px es/en. |
| R20 | `MixedLocations` removal leaves a caller in the webview | `git grep mixed-locations` is empty after the change; the copy parity test catches the removed key. |

## 27. Owner questions (Part 2, implemented with the safe default)

- **Q13.** The first-run guide once a library exists (tour mode): show the screens without creating anything, «Ya tengo juegos» → «Añadir ubicación…». Default: **yes, tour mode** (D50).
- **Q14.** «Ahora no» on the onboarding: remembered in the webview (`localStorage`) or shown again at every start? Default: **remembered**, with «Ver la guía de primer uso» to bring it back (D50).
- **Q15.** An audit export of every location in one file: an extra `location` column in the CSV (changes the format) or one file per location? Default: **not built**; the export uses the main or first connected location and says which in the file name (D58).
- **Q16.** Duplicates across all connected locations in one plan (§5.6): build now or with §3.2? Default: **later**; today it opens on the main or first connected location.
- **Q17.** «Empiezo de cero» groups systems by family (console, handheld…) because the system database has no maker field. Default: **by family** (D51).
- Q7–Q12 keep their defaults (§16).

## 28. Self-review and adversarial pass against the code (Part 2)

Checked at `b8319397`: `Job { session, offset, tag, label, volume_id }`, `JobManager::start_in`, `JobScope`, `JobPlace`, `JobManager::place`, `spawn_gather`/`spawn_apply`, `pause_view`, `settings_for`, `add_folder_peers` (`src-tauri/src/jobs/mod.rs`); `AppState::start_fill` with `IpcError::MixedLocations` and the «first connected» rule, `check_job_place`, `location_dir_gone`, `undo_last_job` with `group_members` and `undo_group`, `location_gone`, `open_locations`, `nudge_monitor`, `export_audit` via `AppState::session` (first slot), `writes_running` excluding paused jobs (`state.rs`, `library_db.rs`); `OpenLibrary::{build, slot_of, group_ids, refreshed, slot_of_root, location_views}`, `Part::{session, any_session, set_gone, is_gone}` (`library/open.rs`); `Looper::{check, reconcile, announce}` (`locations.rs`); core `apply_plan`, `Ctx::{halted, pause, volume_gone, pause_gone}`, `ApplyOptions` (`jobs/mod.rs`), `FillEnv::{plan, apply}` (`fill/mod.rs`), organise `ApplyEnv` and its item loop (`cancel` → `Skipped::Cancelled`, `Step::Pause` → `pause`), `roots_state`, dedupe `DedupeApplyEnv`, its group loop and `pause_all(…, VolumeGone)`, `LibraryDb::{relocate, sample_counts, update_location_path, find_matching_location, add_location, location_rows, resolve_rows, require_online}`, `structure::{create_structure, is_empty_or_absent}`, `write::{JournalTag, LocationTag, JobKind::Structure, group_members, undo_group, undo_group_with, new_group_id}`, `OrganizeOptions.only` / `WalkOptions.only`, `DropTokens::{record, take}`, `EXTRAS_DROP_EVENT`; webview `GroupBy`, `Filters`, `Scope`, `buildFolderTree`, `groupEntries` (`folder:${system}:${rel}`), `Sidebar` hiding zero-count systems, `RootList` «Localizar…» only for `missing`, `myLibraryStore.locate` → `locateLibraryRoot`, `OfflineBanner`, `FillWizard` `fill.scope.oneLocation`, `JobsPanel` history (non-fill rows get organise resume/undo: a `structure` row would wrongly offer them), `looseFilesRoot`/`duplicatesRoot`, `libraryStore.refreshLocation` on `library-locations`, mock `__coverlyMock.setLocation`.

Findings fixed above:

| # | Finding | Fixed in |
|---|---|---|
| F23 | `structure` journals would show «Reanudar» and the organise undo in the history (the panel treats every non-fill kind as organise). | D51, §25 (`JobKind 'structure'`, `undo_library_structure`) |
| F24 | The webview's «Localizar…» still calls tanda A's `locate_library_root` (default forbidden dirs, no online refusal) and only for `missing`. | D48, D49 |
| F25 | After a reconnect the part stays gone until `refresh_location`; enabling «Reanudar» on the raw `library-locations` event would resume into a refusal. | D57 (enabled from the refreshed view's state) |
| F26 | Halting the gather with the job's `cancel` flag would end the job `cancelled`, not paused. | D56 (separate `halt` flag) |
| F27 | `export_audit` fails with `no-library` when the first location is offline even if another is connected. | D58 |
| F28 | Empty system folders are hidden, so the per-system empty state could never be reached. | D52 |
| F29 | Pausing a whole job when a drive of a *pending* part leaves would stop work on a connected drive for nothing. | D56 (pending parts pause at their start) |
| F30 | `Scope { kind: 'folder' }` without a location would keep merging two locations' folders after D47. | D47 |

Scope: §3.2 items stay non-goals; no schema or settings migration; no new crate or npm package.

# Part 3 — follow-ups (branch `fix/library-a2-followups`, 2026-12-19)

> Owner answers of 2026-12-19 to the A.2 questions: Q11 becomes **yes** (rebind a paused job to a drive that came back at a new mount point); single-location fill keeps refusing a missing folder; the onboarding default folder is `Documents/ROMs`; the engines group name is researched ([`docs/02-research/engine-group-names.md`](../../02-research/engine-group-names.md)); the library tabs fit one row.

## 29. Rebinding a paused fill job to a drive at a new mount point (Q11, R3)

**Case.** A fill job paused on location *L* (its drive left, or its folder was missing when the part's turn came). The drive comes back, but the OS mounts it elsewhere (`/Volumes/TinyExt` → `/Volumes/TinyExt 1`, a Windows letter change). The monitor re-associates *L* by volume UUID (D5) and the reconnect refresh (D29) gives *L* a live session at the new path. Until now «Reanudar» answered `location-moved` because the part's journal and plan keep absolute paths under the old root, and the only ways out were «Continuar sin {disco}» or «Cancelar».

**Rule.** «Reanudar» (and «Aplicar» of a planned single-location job) first runs the place check (D32). It answers `location-moved` when *L* is live at another root and either the part's old root is no longer a folder or **another drive now sits at the old root** (two drives with one label: the original back at `/Volumes/X 1` while another card with the same layout took `/Volumes/X`). When it answers `location-moved`, the app tries to **rebind** the job's current part; only when every check below passes does anything change, then the place check runs again and the job resumes. When any check fails, nothing is written anywhere (not the journal, not the drive) and the answer stays `location-moved`, as before.

Checks, in order (all read-only):

1. The part belongs to a library location (`location_id`) and the job recorded the drive's volume identity when it started (`volume_id`). Folder mode and weak identities never rebind.
2. The open library has *L* live (not gone) at a root that differs from the part's root and is a folder.
3. `resolver.identity(new root)` is the job's `volume_id` (the same drive, not another card that took the name).
4. **ROM sample** (like «Actualizar ruta», D48): up to `LOCATE_SAMPLE` (200) of the part's own games, each at the same relative path under the new root: a file game is there with the same size (single-file games), a folder game is a folder. At least `LOCATE_PERCENT` (80 %) must be there; a part with no games skips this check.
5. **Written sample**: up to 200 files the part's journal says it wrote (`created` / `replaced` with a SHA-1, the latest line per target, removed targets left out) are at the same relative path under the new root with the same SHA-1. At least 80 %; a journal with nothing written yet (paused before its first item) skips it.

Rebind (only after 1–5), holding the job's lock, the job paused or planned:

- **Journal** (core `write::rebase_journal(data_dir, job, from, to)`): every absolute path string under `from` (component-wise `strip_prefix`, never a byte slice) becomes the same relative path under `to`; anything else (backups in the data folder, emulator folders elsewhere, ids, dates, unknown fields) is kept byte-for-byte as JSON. The header's `root` must be `from`; an undone journal, a journal with an op this build does not know, or a bad line (other than a torn last line, which is dropped as resume does) is refused. The rewrite is atomic (temp file in the data folder, fsync, rename). The journal lives in the job data folder, so the rebind never writes to the drive.
- **Memory**: the part's session is replaced by a copy rebased the same way (root, canonical root, system folders, game paths, companions, children, art), the plan (`root`, each item's `target` and `system_dir`) and the partial report (`target`, replaced `path`) likewise. Ids, decisions, the generation and the journal tag do not change.

**Undo.** The rebased journal's root is the live root, so «Deshacer el último trabajo» and the history undo work against the new path through the existing group undo (D55) — the D31 checks (connected, same path, same drive) now pass. A journal that was **not** rebased (a finished job whose drive later moved) still answers `location-moved`; only a paused job rebinds.

**Scope.** Fill jobs only (the jobs panel). Organise and duplicates keep their own pauses and refusals; their resume on a moved drive stays `location-moved` (listed in the PR as a follow-up). Parts other than the current one rebind when their turn comes (their place check pauses them first).

**Risks.**

| # | Risk | Mitigation |
|---|---|---|
| R21 | Another drive with the same UUID (a clone) mounted at the new path | Location resolution already marks two same-UUID drives `ambiguous` (not live): check 2 fails. |
| R22 | The new path holds the same drive but a different folder layout | Checks 4 and 5 sample real files at the same relative paths; < 80 % refuses. |
| R23 | Crash during the journal rewrite | Atomic rename: the old journal or the new one, never half. Memory is changed after the file. |
| R24 | A string field that is not a path starts with the old root | Only absolute paths under the old root are rewritten; the journal's non-path strings are ids, dates, archive entry names and temp names, none absolute. |
| R25 | The job resumes while a rebind runs | The rebind holds the job's lock and requires it paused or planned with no manual write running. |

## 30. A missing folder at «Aplicar» on one location (owner answer, 2026-12-19)

Unchanged by decision: a fill planned on **one** location is refused with `location-offline` when its folder is missing as «Aplicar» is pressed (`run_fill` checks the only place first; there is nothing else to run, so no pause and no «Continuar sin {disco}»); a fill on **several** locations starts and pauses on the part whose folder is missing when its turn comes (D54). Documented in [`docs/04-architecture/desktop-app.md`](../../04-architecture/desktop-app.md). A one-location job whose drive came back at another mount point is rebound at «Aplicar» the same way as at «Reanudar» (§29).
