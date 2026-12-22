# Devices: compare the library with a handheld and sync it

- **Date:** 2026-12-22
- **Branch:** `feat/devices` (documents only; no code yet)
- **Scope:** all of block 4 of [TODO.md](../../../TODO.md) («Sincronizar con dispositivos»), plus the RetroAchievements rule that [TRACKER.md](../../TRACKER.md) leaves for this block. Saves are block 5: this spec keeps their place and designs nothing else about them.
- **Reads:** [what exists in the code](../../02-research/devices-code-map.md), [how other programs do it](../../02-research/devices-sync-ux.md), [what each frontend expects](../../02-research/devices-storage-layouts.md), [Android over USB](../../02-research/devices-android-access.md), and the [storage spec](2026-12-22-storage-design.md) (S1–S31), whose identity and safety rules apply here unchanged.
- **Written against:** PR #83 (`fix/storage-safety`, `c7d63987`) and PR #84 (`feat/sources-2`, `3079f085`), both open. Both must be merged before tanda A starts. Names marked **new** do not exist; every other type, function and file was looked up in a local merge of the two, which was not compiled.
- **Not tested on hardware.** Nothing here has been tried on a console, a card or a phone. The external facts live in the research documents with their URL and reading date; the few repeated here link to them.

## 1. What the user gets

Miguel has a library and two handhelds. He connects a card and Coverly says, game by game, what is on both sides, what is only on one, and what is a different version. He chooses once what each console carries, sees whether it fits, and presses one button to copy. Nothing on the card is deleted or replaced without its own confirmation, and what Coverly did can be undone.

Words used in the app: **dispositivo** (a console or card the user added), **qué se lleva** (the choice), **comparar** (read only), **copiar** (add files), **quitar** (remove from the device). «Sincronizar» names the area, never a button, because it does not say what will happen.

### Tandas

Each one can be merged alone and is useful alone.

| Tanda | What it adds | Writes on the device? | Useful alone because |
|---|---|---|---|
| **A. Devices and comparison** | Add a card or folder, nickname, icon, profile, recognition, comparison and its view, CLI | No | Answers «what do I have there?» |
| **B. What goes** | Correct folders per frontend, three-level choice, single items, collections, templates, space | No | Answers «does it fit?» |
| **C. Copy** | Preview, copy, art and game lists, update a version, remove, undo, resume | Yes | The main job |
| **D. Bring back, both ways, several devices** | Import device-only games, conflicts, overview, library filter | Yes | Two consoles, one library |
| **E. Android over USB, reading** | Connect with MTP, recognise, compare | No | Consoles with no removable card |
| **F. Android over USB, writing** | Copy over MTP with its own record of steps | Yes | Same as C with a cable |

E does not start until Miguel has run the checks of §16.2, and F not until E has worked on his consoles. If they fail, the card reader (A–D) still covers every console with a removable card.

### Every open task of block 4, and where it goes

| Task in TODO.md | Tanda | Section |
|---|---|---|
| Add a device: path | A | §3, §11.2 |
| Add a device: Android over USB-C | E | §12 |
| Nickname, only in Coverly | A | V3 |
| Icon | A | V4 |
| Recognise it again (volume; USB or MTP id) | A; E | §4; V37 |
| Profile per device, detected and corrected by hand | A | V5 |
| Where it keeps saves | A stores the folder, block 5 uses it | V6 |
| Android over MTP, permissions per system | E, F | §12 |
| Alternatives: SMB, WebDAV, ADB | Decided: a shared folder already mounted works in A; no ADB for now | V41 |
| Three inherited levels, matrix, back to inherited | B | §6, §11.5 |
| Single items (this DLC, that update) | B | V23 |
| Space per choice, warning | B | V25 |
| Respect what the emulator can use | B | V24 |
| Choice kept by identity | A, B | §3 |
| Templates | B | V26 |
| Compare by content | A | §5 |
| Differences view | A | §11.3 |
| Choose by collection, system or game | B | V21 |
| Copy in the device's format, art, game lists, conversion | C | §7 |
| Bring back device-only games | D | §9.1 |
| Direction, conflicts, no deletion without confirmation, undo, history | C, D | §8, §9 |
| Several devices at a glance | D | §9.3 |
| RetroAchievements rule | C | V31 |

## 2. What the code has today

Verified in the merged tree. Paths are under `crates/coverly-core/src/` unless they start otherwise.

| Piece | Where | Use here |
|---|---|---|
| Volume identity | `volumes/mod.rs`: `VolumeIdentity`, `VolumeResolver`, `OsVolumeResolver`, `mounted_volumes`; `volumes/watch.rs`: `MountWatcher` | As is |
| Telling two disks without an identity apart | `library/job_disks.rs`: `job_disks`, `check_job_disks`; the sampler and matcher are private | Expose them to the crate |
| Reading a folder of games | `library/snapshot.rs`: `scan_root` gives a `ScannedRoot` without touching the database | As is |
| Same game, other version, other format | `dedupe/keys.rs`: `ExactKey`, `VersionKey`, `FormatKey`, `level_two`, `level_three` | Types and rules; not `level_one` (below) |
| Copying with a journal | `organize/plan.rs`: `OrganizePlan`; `organize/apply.rs`: `apply_organize`, `resume_organize`, `gate`; `write/mod.rs`: `Writer`, `undo_group_with` | As is, with a new plan builder |
| Building a plan from database rows | `library/moves.rs`: `plan_leg` (private), `check_place` | The model to follow |
| Where each file goes for an emulator | `translate/mod.rs`: `translate`, `TranslateScope::Full` | As is |
| Frontends | `profiles/`: `Profile`, `detect`, `system_folder`, `render` | Corrected in B |
| Art and game lists | `library/art_store.rs`: `chosen_art`; `image/mod.rs`: `process_image`; `gamelist.rs`: `merge_into` | As is |
| Sizes by part | `library/sizes.rs`: `Part`, `game_parts` table | As is |
| Import | `library/import.rs`: `preset`, `check_source`; `OrganizeOptions::only` | As is |
| Licences | `consoles/mod.rs`: `is_key_material` | As is |

What is missing or does not serve:

1. **`level_one` cannot compare a card.** It groups files by size and then hashes them whole. Between a library and its copy on a card nearly every file has a twin, so it would read both sides from end to end.
2. **`games.title_id` and `games.content_key` are always empty after a scan** (`snapshot.rs` stores `None`). This block does not fill them: `sync` uses `content_key` to follow a moved game, and evidence that only covers the start of a file must not feed that.
3. **`translate` needs a `MasterGame`,** and today it is only built from a survey of folders. Building it from library rows is new.
4. **Nothing knows art folder names per frontend.** ES-DE and muOS slots render the Coverly system id, which is wrong for several systems (§6.1).
5. **`transfer::copy_dir` copies everything in a folder,** licences and saves included. It is never used here.
6. **A paused organise job cannot continue if the disk returns at another path** (V34).
7. **There is no MTP code,** and `Writer`, `OrganizePlan` and the undo work only on paths.

## 3. Data

**V1. Devices have their own tables; a device is never a row of `roots`.** A root is part of the library: its games count in totals, duplicates and collections. A device's copy is not one more game.

**V2. A device has one or more storages** (`device_storages`): muOS and Knulli use two cards, ES-DE on Android two places. The first version adds one; «Añadir otra tarjeta a este dispositivo» adds the rest.

**V3. The nickname lives only in Coverly.** The volume, folder and console are never renamed. The volume label is proposed as the first name.

**V4. The icon is any id `SystemIcon` accepts, or `handheld`** (**new** asset of the same pack style). When the profile names no console, `handheld` is the default.

**V5. The profile is detected and can always be corrected.** `detect_with_fallback` proposes; the user can change the frontend, and per system whether it is accepted, its folder and its emulator (`device_systems`). A table of **markers** is added to help detection: files or folders that only one firmware has, listed with sources in the [layouts dossier](../../02-research/devices-storage-layouts.md). Two markers that disagree mean «no estamos seguros», and the user chooses.

**V6. The saves folder is shown and stored, nothing more.** `device_places` has the roles `saves` and `states`. Until block 5 no code opens, copies or lists files there, and the interface says so.

### Schema v8

PR #83 leaves the schema at 6 and PR #84 at 7; this is the next one. All tables are new, so the migration changes no existing data. It was run in SQLite over v1–v7, twice, with foreign keys on.

```sql
-- A device of the user: a console or a card, by the name they give it.
CREATE TABLE IF NOT EXISTS devices (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  position       INTEGER NOT NULL,
  nickname       TEXT NOT NULL,
  icon           TEXT NOT NULL,             -- a SystemIcon id or 'handheld'
  profile_id     TEXT NOT NULL,
  prefer_ra      INTEGER NOT NULL DEFAULT 0, -- V31, off by default
  added_at       INTEGER NOT NULL,
  last_read_at   INTEGER,                   -- last COMPLETE read
  last_sync_at   INTEGER
);

-- Each card or folder of it. The volume is the identity, never the path.
CREATE TABLE IF NOT EXISTS device_storages (
  id             TEXT PRIMARY KEY,
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  position       INTEGER NOT NULL,
  kind           TEXT NOT NULL CHECK (kind IN ('path','mtp')),
  volume_id      TEXT NOT NULL,
  volume_weak    INTEGER NOT NULL,
  volume_label   TEXT,
  rel_path       TEXT NOT NULL,             -- from the volume's root
  last_path      TEXT NOT NULL,             -- shown, never trusted
  sample_json    TEXT,                      -- up to 64 files (V7)
  disk_total     INTEGER,
  disk_free      INTEGER,
  last_seen_at   INTEGER,
  last_read_at   INTEGER,
  UNIQUE (device_id, position)
);
CREATE UNIQUE INDEX IF NOT EXISTS device_storages_place
  ON device_storages (device_id, volume_id, rel_path) WHERE volume_weak = 0;

-- The folders it uses. 'saves' and 'states' are stored for block 5 and
-- nothing reads or writes inside them before it.
CREATE TABLE IF NOT EXISTS device_places (
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  role           TEXT NOT NULL CHECK (role IN
                   ('roms','art','gamelists','emulator-data','saves','states')),
  emulator       TEXT NOT NULL DEFAULT '',
  rel_path       TEXT NOT NULL,
  by_user        INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (storage_id, role, emulator)
);

-- What the user corrected per system. No row: what the profile says.
CREATE TABLE IF NOT EXISTS device_systems (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  system_id      TEXT NOT NULL,
  accepted       INTEGER,
  emulator       TEXT,
  folder         TEXT,
  PRIMARY KEY (device_id, system_id)
);

-- What was on it at the last complete read.
CREATE TABLE IF NOT EXISTS device_games (
  id             TEXT PRIMARY KEY,
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  system_id      TEXT NOT NULL,
  title          TEXT NOT NULL,
  rel_path       TEXT NOT NULL,
  kind           TEXT NOT NULL,
  region         TEXT,
  version        TEXT,
  title_id       TEXT,
  game_id        TEXT REFERENCES games(id) ON DELETE SET NULL,
  relation       TEXT CHECK (relation IN
                   ('same','other-version','other-format','unsure')),
  by_user        INTEGER NOT NULL DEFAULT 0, -- the user paired or split it
  first_seen_at  INTEGER NOT NULL,
  missing_since  INTEGER,
  UNIQUE (storage_id, rel_path)
);
CREATE INDEX IF NOT EXISTS device_games_game ON device_games (game_id);

CREATE TABLE IF NOT EXISTS device_files (
  id             INTEGER PRIMARY KEY,
  device_game_id TEXT NOT NULL REFERENCES device_games(id) ON DELETE CASCADE,
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,
  part           TEXT NOT NULL,             -- the parts of game_parts
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  evidence_json  TEXT,                      -- V12, valid for size + mtime
  left_size      INTEGER,                   -- what Coverly last left there
  left_mtime_ns  INTEGER,
  left_crc32     TEXT,
  UNIQUE (storage_id, rel_path)
);
CREATE INDEX IF NOT EXISTS device_files_game ON device_files (device_game_id);

-- The same evidence for the library's own files.
CREATE TABLE IF NOT EXISTS file_evidence (
  root_id        TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  evidence_json  TEXT NOT NULL,
  PRIMARY KEY (root_id, rel_path)
);

-- What goes: device (both null), system or game. No row: inherited.
CREATE TABLE IF NOT EXISTS device_rules (
  id             INTEGER PRIMARY KEY,
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  system_id      TEXT,
  game_id        TEXT REFERENCES games(id) ON DELETE CASCADE,
  part           TEXT NOT NULL,             -- V22: 'base', 'mods', 'extras:manuals'
  take           INTEGER NOT NULL CHECK (take IN (0, 1)),
  CHECK (system_id IS NULL OR game_id IS NULL)
);
CREATE UNIQUE INDEX IF NOT EXISTS device_rules_scope ON device_rules
  (device_id, COALESCE(system_id, ''), COALESCE(game_id, ''), part);

-- One DLC, update or mod of one game, by its path inside the game.
CREATE TABLE IF NOT EXISTS device_item_rules (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  item           TEXT NOT NULL,
  take           INTEGER NOT NULL CHECK (take IN (0, 1)),
  PRIMARY KEY (device_id, game_id, item)
);

CREATE TABLE IF NOT EXISTS device_collections (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  collection_id  TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
  PRIMARY KEY (device_id, collection_id)
);

-- A game the user removed on the console: not copied again unasked (V29).
CREATE TABLE IF NOT EXISTS device_held (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  since          INTEGER NOT NULL,
  PRIMARY KEY (device_id, game_id)
);

CREATE TABLE IF NOT EXISTS device_templates (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  name           TEXT NOT NULL,
  rules_json     TEXT NOT NULL
);
```

Rules around it:

- Every table and index name joins `KNOWN_TABLES` in `library/export.rs`, or importing a library would refuse the file. Devices travel in the library export, and on another computer each one asks to be recognised (V7).
- All rows of one read are written in one transaction, in batches.
- `evidence_json` holds a list of `Evidence` (**new**, §5) and is ignored when size or date differ from the row's.
- An older Coverly cannot open a v8 library; that is how `SCHEMA_VERSION` works today.
- Removing a device from Coverly deletes these rows and touches no file. The text says so: «Se olvida el dispositivo. No se borra nada de él».

## 4. Identity

**V7. The volume says who it is; its content confirms it.**

| What is found | What Coverly does |
|---|---|
| Strong id (`weak = false`) known, and the content matches the stored sample | Recognised, no question |
| Strong id known, but little of the sample is there | «Esta tarjeta ha cambiado mucho» (§8.3). Nothing is taken as deleted |
| Weak id (only the mount path), one storage matches at least 80 % of its sample, with 3 files or more | Recognised |
| Weak id and two candidates, or too few matches | Ask which one it is |
| Two connected volumes with the same strong id (cloned cards) | Ask. Nothing is written to either until then |
| Nothing known | A disk that can be added |

The sample is the one `job_disks.rs` already uses: up to 64 files with path, size and date (`SAMPLE`, `ENOUGH`, `SAME_DISK_PERCENT`). It is refreshed after each complete read and each copy. On Windows the volume id is assigned by that computer, so on another PC the device arrives as unknown and its content answers.

**V8. Identity is checked again before each write:** when the plan is made, before each journal, on resume and on undo. A mount path, a drive letter or a folder number never identify a device, because FAT gives the same numbers on every card.

**V9. The same place reached by two routes is one storage.** Before adding, the new place is compared with the library's locations and the other devices. A folder that is, holds, or is inside a library location is refused, with the check `check_source` applies today. A card reader and a cable to the same console cannot be told apart by their ids; if the content sample matches, Coverly asks «¿Es la misma tarjeta que Mi Anbernic?».

**V10. Nothing of Coverly's own is left on the device.** Only games, art and game list entries are written. While a file is being copied it has a temporary name, `.coverly-<job>-<n>.tmp`, and is renamed when it is complete. There is no marker file, settings folder or trash on the card: the frontend could show it, and a cloned card would carry it along. The cost is that a card without its own id is recognised by content. A marker file is question 3 for Miguel.

## 5. Comparison

**V11. Reading a device never changes it,** and a read that is not complete changes nothing in the database. `ScannedRoot` already says which folders could not be read; if there is any, or a device that had games now lists none, the last complete read stays and the screen says why. «No se pudo leer» and «está vacío» are different states.

**V12. Evidence, from cheap to expensive.** For each file on either side Coverly keeps what it knows (`Evidence`, **new**) and compares the strongest kind both sides have.

| Step | Evidence | Reads from the card | What it proves |
|---|---|---|---|
| 1 | Same path, size and date as the last read | The listing | Nothing changed since |
| 2 | It is as Coverly left it (`left_*`) | The listing | Same bytes that were copied and verified |
| 3 | What the container says of its content: checksums listed by zip and 7z, the SHA-1 in a CHD header, title id and version, disc serial | A few KB per file | Same declared content, or same game and which version |
| 4 | Same system, same size and same first 128 KiB (`PREFIX`) | 128 KiB | Very likely the same; shown as such |
| 5 | The whole file | All of it | The same bytes |

Step 5 runs only when the user asks («Comprobar del todo»), or on the files about to be replaced or removed. When only one side needs a full read, such as a zip on the card and the loose ROM in the library, the library side is read and never the card.

**V13. What each pair is.** The first rule that applies wins.

| State | Rule | Text |
|---|---|---|
| Same | Steps 1–3 or 5 agree | «Al día» |
| Probably the same | Only step 4 agrees | «Al día, sin comprobar del todo» |
| Other format | Same disc or same content in another container (`FormatKey`, or the listed checksum of a zip against the loose ROM) | «Mismo juego, otro formato» with both |
| Other version | Same game by catalogue or title id, other region, revision or number (`VersionKey`) | «Otra versión» with both |
| Changed there | Coverly left it and it is now different | «Cambió en {dispositivo}» |
| Unsure | Same system and same clean name, and nothing above settles it | «Puede ser el mismo» |
| Only in the library, only on the device | No candidate | «Solo en la biblioteca», «Solo en {dispositivo}» |

A name alone never makes two games the same: it only suggests a candidate. The user can pair or split two rows by hand (`device_games.by_user`), and later reads respect it.

**V14. A game is compared by parts.** The base can match while the device lacks an update. The row says «Faltan una actualización y 2 DLC», counting only the parts the user wants there (§6).

**V15. Dates never decide by themselves.** They only allow skipping a read. FAT keeps local time in steps of two seconds, so a difference of up to 2 s, or of a whole number of hours up to 14, with the same size counts as the same date. A different date with the same size means reading steps 3 and 4 again, not «changed».

**V16. The first read has a ceiling.** For 12,000 games with one main file each, step 4 reads about 1.5 GB in the worst case, and step 3 avoids it for zip, 7z and CHD. It runs in the background after the listing. The table can be used at once, with «Sin comprobar» on what is pending, and can be stopped and continued.

**V17. Not chosen is not pending.** A library game the user never picked is «No elegido», hidden by default and outside every counter.

### Interfaces (new module `devices/`)

```rust
// crates/coverly-core/src/devices/mod.rs  (new)
pub struct Device { pub id: String, pub nickname: String, pub icon: String,
    pub profile_id: String, pub prefer_ra: bool, pub storages: Vec<DeviceStorage> }
pub enum StorageState { Connected { path: PathBuf }, Offline, Ambiguous { ids: Vec<String> },
    Changed { found: usize, sample: usize }, ReadOnly { path: PathBuf } }

// devices/evidence.rs  (new)
pub enum Evidence { Exact(ExactKey), Listed { crc32: u32, size: u64 },
    Title { id: String, version: Option<String> }, Prefix { crc32: u32, size: u64 } }
pub fn cheap_evidence(system: &str, name: &str, bytes: &mut dyn ReadAt, size: u64) -> Vec<Evidence>;

// devices/compare.rs  (new, pure: no disk and no database)
pub enum PairState { Same { checked: bool }, OtherFormat, OtherVersion, ChangedThere,
    Unsure, OnlyLibrary, OnlyDevice }
pub fn compare(library: &[SideGame], device: &[SideGame], hints: &PairHints) -> Vec<GamePair>;

// devices/read.rs  (new)
pub fn read_storage(root: &Path, profile: &Profile, before: &DeviceSnapshot,
    progress: &dyn Fn(usize, usize), cancel: &AtomicBool) -> Result<DeviceRead, DeviceError>;
```

`compare` receives facts and returns facts, so every row of V13 is tested without a disk, and Android (tanda E) uses it unchanged.

## 6. What goes on each device

### 6.1 First, correct the frontends (start of tanda B)

Copying to the wrong folder is worse than not copying. The [layouts dossier](../../02-research/devices-storage-layouts.md) found gaps to close first:

**V18. Art goes to the folder each frontend uses.**

- ES-DE keeps media under its own system names (`atari2600`, `gameandwatch`, `neogeocd`…), while the profile renders Coverly's id (`a2600`, `gw`, `neocd`…). The slots change to the frontend's system name through `system_folder`.
- muOS keeps it under catalogue names such as `Nintendo SNES - SFC`. The profile gets its own table of art folder names. A system without a confirmed name copies no art and says so.
- Covers Coverly already wrote in the wrong folder are found and offered as a move with undo. They are never moved unasked.

**V19. Knulli becomes its own profile,** separate from Batocera, whose names changed in recent versions. A device of the shared profile is detected again, and asks when that is not clear.

**V20. Playlists only where they work.** Some systems on some frontends do not list `.m3u`; for those no playlist is written and the discs are copied as they are.

### 6.2 The choice

**V21. Which games go.** «Va o no va» is the part `base`, and follows this order, where the first that says something wins:

1. The game: «este sí» or «este no».
2. The system: «PS2 no». An explicit no beats a collection, because copying less is safer.
3. A collection the device follows. Smart collections are evaluated with `members_of` at each comparison, so a game that enters later is offered and never copied by itself.
4. The device: everything, or only what is chosen. It starts at **only what is chosen**.

The first time, the choice is what is already on both sides. The screen therefore starts with nothing to copy and nothing to remove.

**V22. What of each game goes.** Three levels, device then system then game, over these parts:

| Part | «Normal» at the start | Note |
|---|---|---|
| `base` | See V21 | Always with its discs and tracks |
| `updates` | Yes, only the newest | «Solo la última» or «todas» |
| `dlc` | Yes | |
| `demo` | No | |
| `mods` | No | |
| `cheats` | No | |
| `art` | Yes, in the frontend's place | |
| `extras:soundtrack`, `extras:manuals`, `extras:artwork`, `extras:videos`, `extras:themes`, `extras:guides` | No | One tick for all of `extras` that opens into the six |
| `saves` | Cannot be chosen yet | «Llegará con las partidas» |

`resolve(rules, device, system, game, part) -> Resolved { take, from }` (**new**, pure) returns the value **and where it comes from**. The interface always shows both, as in «No, como en PS2». «Volver a lo de PS2» deletes the row, so nothing is stored for what is inherited. Changing the value of the device never touches the exceptions, which are counted and listed: «12 juegos y 1 sistema con su propia elección».

An extras category marked `sync: Some(true)` or `Some(false)` in its own file wins over the device and the system, and loses to the game. `None` means «like the device».

**V23. Single items.** Inside an opened game each update, DLC, mod or extra has its own tick (`device_item_rules`). A new DLC that arrives later follows the general rule. If a chosen item disappears from the library, the choice is kept and shown as «ya no está en la biblioteca».

**V24. What the console cannot use is explained, not hidden.** The plan asks `translate` with `TranslateScope::Full` and the emulator of the device. A `TranslateNote::NotSupported` leaves the option visible with its reason and copies nothing: «Este dispositivo no usa mods en SNES. No se copiarán». `InstallInEmulator` is copied and says «Habrá que instalarlo en la consola».

**V25. Space before anything else.** The bar shows what is used now, what will be added and what will be left. Sizes come from `game_parts`; files on the card take whole blocks, so the sum uses the block size (`cluster_size`) with the 1 % margin and the reserve (`SPACE_RESERVE`) that organising uses. If it does not fit, the button to copy is disabled and the text says how much is missing and what takes the most. If the free space is unknown it says so, and does not promise.

**V26. Templates are starting points.** «Mínimo» (base; saves when block 5 arrives), «Completo» (everything the console can use) and «Poca tarjeta» (base and newest update, no art except the cover) are built in. The user can save their own. Applying one copies its values and shows first what changes; it is not a link, so editing a template later changes no device. Exceptions of systems and games are kept unless the user ticks «quitar también las excepciones».

**V27. One version of each game.** With several revisions in the library, the one that goes is the default the user chose (`revision_default`), or the newest without one. V31 can change it.

## 7. Copying to the device (tanda C)

**V28. One plan, the same one that is shown and applied.** `plan_sync` (**new**, `devices/plan.rs`) builds one `OrganizePlan` per library location and storage from the rows, as `plan_leg` does for moves: mode `TransferMode::Copy`, `OnTaken::Refuse`, and a list of exact files. All its journals share one group (`new_group_id`), so the history shows one job and undoes it whole. The plan is made again if the device, the library or the choice changed since it was shown.

What each game brings:

- Its files, placed by `translate` for the device's emulator, in the folder `system_folder` gives.
- A container the frontend does not open is extracted while copying (`Transfer::Extract`). There is no other conversion: Coverly does not make CHD. If the only copy is in a format the device does not open, the game is listed with the reason.
- Its art, from `chosen_art` through `process_image`, at the size and place of the slot.
- Its entry in the frontend's list, with `merge_into`, which respects favourites and play counts written by the console. Entries are added only for games that finished copying.

Art and lists go last, in a journal of kind `JobKind::Fill`, because they overwrite with a backup. No new `JobKind` is added: older builds could not undo it. An optional `device` field (**new**) in `JournalTag` carries the id and nickname for the history, and older builds ignore it.

**V29. What the user removed on the console is not copied back unasked.** If Coverly left a game there and it is gone at the next complete read, it goes to `device_held` and shows as «Lo quitaste de {dispositivo}», with «Volver a copiarlo» and «No llevarlo más».

**V30. Changing a version is add, then set aside.** «Otra versión» and «Mismo juego, otro formato» start at **leave both as they are**. If the user picks the library's:

1. The library's file is checked to be there and unchanged.
2. The old one is moved to the computer (V33) with a verified copy, which frees its space.
3. The new one is copied.

If it stops between 2 and 3 the game appears as «Falta terminar», with «Continuar» and «Deshacer». A change of format warns that some consoles name the save after the whole file name, so an existing save could stop appearing. Coverly does not rename saves before block 5.

**V31. RetroAchievements, optional and off.** With «Preferir la versión compatible con RetroAchievements», when a game has several versions in the library and one is known to be compatible, that one goes. It uses only what is already known (`game_achievements.compatible`); it downloads nothing and hashes nothing. With no information, or if the user chose a version by hand for that game, V27 applies. The preview names each game this changes.

**V32. Small rules that avoid a half-done copy.**

- One damaged or missing file does not stop the rest: it is listed at the end with its reason.
- A name already taken on the card is never overwritten. It is shown as a conflict.
- Every copied file is verified as organising does, and its size, date and checksum are stored as «what Coverly left» (`left_*`), which makes the next comparison immediate.
- Very large jobs ask the existing question (`large_transfer`, `LargeConfirm`).
- At the end it says «Ya puedes expulsar la tarjeta» only after everything is written. Coverly does not eject it by itself.

### Order of a job

1. Check identity, space and that the plan is still valid.
2. Copy the new games, system by system.
3. Version changes, one game at a time (V30).
4. Art and game lists.
5. Read again only the touched folders, and store the result.

Removals never belong to this job (§8.1).

## 8. Removing, interruptions and surprises

### 8.1 Removing

**V33. Removing is a separate action, with its own confirmation, and always leaves a copy on the computer.** The main button never removes. «Quitar de {dispositivo}…» lists the games and their space, moves the files to a folder on the computer and can be undone.

- That folder is `devices-kept/<device>/<job>` inside Coverly's data folder (**new**). It never empties by itself. Settings shows what it takes and has «Vaciar…», with a confirmation.
- If the computer has no room for it, nothing is removed, and the text says so.
- There is no «delete without a copy» in this block.
- Un-choosing a game never removes it: it shows as «Ya no lo has elegido» and can be selected for removal.
- Removing a game from the library never removes it from a device, and the reverse.
- If the library no longer has that game, the confirmation says «Es la única copia que conoce Coverly».
- Saves beside a game are never removed with it. They stay where they are, and the confirmation says it.

### 8.2 Interruptions

**V34. A job that stops waits for the user.** If the card leaves, the job pauses at once and says what was copied. It never continues by itself on reconnection: it shows «Continuar» and «Deshacer». The unfinished file has its temporary name and is redone. On another card, `check_job_disks` refuses. If the card is full, the job pauses with the same options.

A card often returns at another path (`/Volumes/SD 1`, another drive letter). Today a paused organise job cannot continue there: `rebase_journal` rewrites the journal, but `resume_organize` also reads the saved plan, which holds absolute paths. Tanda C moves both to the new path, after V7 and `check_job_disks` agree that it is the same card. Undo gets the same treatment.

### 8.3 Surprises

| What happened | What Coverly does |
|---|---|
| The card was changed outside Coverly | The next read finds it: added, missing and changed files. Nothing is copied over a changed one without asking |
| Many games are missing at once (20 % or more of the last read, with a minimum of 10) | Stops before drawing conclusions: «Faltan 340 de los 900 juegos que había. ¿Los quitaste tú?». Until answered nothing is held and nothing copied |
| The card is another one, in the same slot | V7: it is not taken as the first |
| The card was formatted | Usually it has a new id, so it is unknown. «Es la tarjeta de Mi Anbernic, la formateé» links it, keeping the choice and dropping the old read |
| Another program is writing | The files that differ from the plan are left out and listed |
| The card is read-only (lock tab, damaged) | It compares; copying is disabled with the reason |
| The console and Coverly changed the same game list | `merge_into` on the current file at the time of writing, with a backup |
| A symbolic link in the way | Refused, as moves do today |
| The library location is disconnected | Its games show the last known state and are left out of the copy: «En un disco sin conectar» |

### 8.4 Limits of the card

- **4 GB per file on FAT32.** `file_system_is_fat32` decides, and each larger file is refused before starting, with its name. It suggests exFAT only when the profile says that firmware reads it; Onion asks for FAT32 ([Onion, "Fresh install"](https://github.com/OnionUI/Onion/blob/main/website/docs/02-installation/01-fresh-install.mdx), read 2026-12-22).
- **Names.** The characters FAT and exFAT do not accept are replaced by `safe_file_name`, and two names that differ only in case count as the same (`name_key`). A track named inside a `.cue` is never renamed: that game is refused with the reason.
- **Files per folder.** `fat_dir_slots` limits a FAT32 folder, as when organising.
- **macOS companions** (`._*`) that a copy creates are cleaned with `clean_apple_doubles`.
- **ext4 cards.** macOS and Windows do not mount them. Coverly explains it and suggests no driver.

### 8.5 Licences, keys and BIOS

**V35. They never travel.** Files recognised by name with `is_key_material` (`prod.keys`, `.rap`, `.tik`, zRIF…) are not read, copied, moved or compared. The preview counts them: «2 archivos de licencia se quedan en la biblioteca. Cópialos tú si tu consola los necesita». A game folder that contains them is copied file by file without them. BIOS files are left out the same way, by the rule organising uses (`LeftReason::Bios`). On the device they are neither listed nor touched, and removing a game leaves them in place.

## 9. Bringing back, both ways, several devices (tanda D)

### 9.1 From the device to the library

**V36. It is the import that already exists,** started from the comparison with the chosen games: `preset` in copy mode, `OrganizeOptions::only` with their paths, `check_source` and the duplicates check. The device keeps its files. The user sees which library location each game goes to, by the library's rules. Then the pair is linked and shows as «Al día». Saves and licences beside the game do not come along.

### 9.2 Conflicts

Each one starts at the option that changes nothing.

| Conflict | Options (first is the default) |
|---|---|
| Other version | Leave both; use the library's; bring the device's to the library as another version |
| Other format | Leave both; use the library's |
| Changed on the device after Coverly copied it | Leave it; keep it in the library too; put back the library's |
| Changed on both sides | Leave both; choose one by one |
| Name taken by a different game | Do not copy; copy with another name |
| May be the same | Not decided; they are the same; they are different |
| Removed on the console | Do not copy; copy again |
| Removed from the library, still there | Leave it; bring it back; remove it (§8.1) |

An answer can be used for all of the same kind («Hacer lo mismo con los otros 14»), always visible in the preview before anything runs. There is no mirror mode: no option makes one side equal to the other by deleting.

**Both ways** is one preview with two lists, «Se copiará a Mi Anbernic» and «Se traerá a la biblioteca», run as two jobs in that order, each with its own undo.

### 9.3 Several devices

- The «Dispositivos» section of the start screen shows each device with its state, how much is pending and its space.
- «Ver todos» opens one table by game with a column per device, from what is stored, with no card connected. Each column says when it was last read.
- The library gets the filter «En {dispositivo}» and «En ningún dispositivo», and the game sheet a line «Está en Mi Anbernic y Mi Ayaneo».
- Two connected devices have a plan and a job each. Jobs run one after another, as today.
- Copying one device's choice to another shows the differences first, as with a template.

## 10. Place for saves (block 5)

Ready for it, with no behaviour: the roles `saves` and `states` in `device_places`, the part `saves` in the matrix with its text, a last column in the comparison that is not drawn yet, and `save_files`, which already exists. What this block does guarantee is that no save is copied, overwritten, renamed or removed. Every plan is checked against `SAVE_EXTS` and the `saves` and `states` folders, and a file found there is left out.

## 11. Screens (tandas A–D)

The look is the current one: `--cr-*` tokens, petrol for the main action, the manila tag only for a short notice, the slot mark (`slot-mark.tsx`) for the state of each game. Tables and lines, not a grid of cards. No capitals for labels. State is always written and never only a colour. Everything works at 900 × 600 and with the keyboard. Below are the sketches at that width; the wide window only adds air and the columns named.

`Screen` in `navStore.ts` gains `'device'`. New components go in `src/components/devices/`.

### 11.1 Start: «Dispositivos»

Replaces the text `start.devices.soon`.

```
Dispositivos                                        [Añadir dispositivo]

 [icon] Mi Anbernic        Conectado    12 por copiar      18 GB libres   [Abrir]
 [icon] Mi Ayaneo          Sin conectar Leído el 14 de dic 212 GB libres  [Abrir]

 Conectado y sin añadir
 [disk] SIN TITULO         64 GB        Parece muOS                       [Añadir]
```

| State | What it shows |
|---|---|
| Empty | «Conecta la tarjeta de tu consola y compárala con tu biblioteca.» [Añadir dispositivo] |
| Not connected | Last read, still opens |
| Reading | «Leyendo… 340 de 900 juegos» in the row |
| Needs an answer | Manila tag «¿Qué tarjeta es?» and [Resolver] |
| Paused job | «Copia a medias» and [Ver] |
| No library | «Primero elige tu biblioteca», with its button |

Connecting a card only notifies and reads. It never opens a window nor copies.

### 11.2 Add a device

One window with everything detected, not a series of steps.

```
Añadir dispositivo                                                    [x]

 Dónde      /Volumes/SIN TITULO                             [Cambiar…]
 Nombre     [ Mi Anbernic              ]   Solo se usa en Coverly.
 Icono      [icon v]
 Usa        [ muOS                    v]   Lo hemos reconocido por su
                                           carpeta MUOS.
 Juegos en  ROMS                                            [Cambiar…]
 Partidas   MUOS/save      Coverly no las toca todavía.

 Encontrado: 903 juegos de 14 sistemas.
                                          [Cancelar]  [Añadir y comparar]
```

| State | What it shows |
|---|---|
| Frontend not recognised | «No sabemos qué usa. Elígelo para copiar cada cosa en su sitio.» The button waits |
| Two possible | Both, with why |
| Empty card | «No hay juegos todavía.» It can be added |
| It is a library location | «Esta carpeta es de tu biblioteca» and no button |
| Already added | «Ya está añadida como Mi Anbernic» [Abrirla] |
| Seems to be a known one | «Se parece a Mi Anbernic» [Es la misma] [Es otra] |
| No permission | The system's reason and how to give it |

### 11.3 A device: compare

One table by game, not two file trees.

```
< Inicio   [icon] Mi Anbernic   muOS   Conectado      [Qué se lleva…] [...]

 [=========================######..........]  40 GB usados, 6 GB por copiar,
                                              18 GB quedarán libres

 [Por copiar 12] [Por actualizar 3] [Otra versión 4] [Solo en Mi Anbernic 31]
 [Al día 856] [Puede ser el mismo 5]  Más v        [Buscar…]  [Sistema v]

 [ ] Juego                 En la biblioteca  En Mi Anbernic   Qué pasará      Tamaño
 [x] Chrono Trigger        USA, zip          No está          Se copiará      3 MB
 [x] Metroid Fusion        Europa            Europa           Falta 1 DLC     8 MB
 [ ] Final Fantasy VII     3 discos, CHD     3 discos, CUE    Nada. Decidir…  1,3 GB
 [ ] Mi homebrew           No está           nes              Nada. Traer…    40 KB

 12 juegos, 6 GB.                                        [Copiar 12 juegos…]
```

At 900 the two «En…» columns move into the opened row:

```
 v [ ] Final Fantasy VII     Mismo juego, otro formato               1,3 GB
       En la biblioteca   3 discos en CHD, 1,3 GB
       En Mi Anbernic     3 discos en CUE y BIN, 2,1 GB
       (o) Dejar los dos como están
       ( ) Usar el de la biblioteca. El otro pasa a este ordenador.
       [Comprobar del todo]   [No son el mismo juego]
```

«Más» holds «Cambió en Mi Anbernic», «Lo quitaste», «Sin comprobar», «No elegido» and «En un disco sin conectar».

| State | What it shows |
|---|---|
| First read | The table fills by system; «Leyendo SNES, 3 de 14 sistemas» [Parar] |
| Checking contents | The table works; one line at the foot with the progress |
| Everything up to date | «Mi Anbernic está al día.» and how many games it has |
| Nothing chosen | «Todavía no has elegido qué llevar.» [Elegir qué se lleva] |
| Empty library | «Tu biblioteca no tiene juegos. Puedes traer los de Mi Anbernic.» |
| Not connected | «Esto es lo que había el 14 de diciembre.» The choice can be edited, copying waits |
| Could not be read whole | «No pudimos leer 2 carpetas de la tarjeta. No sacamos conclusiones de lo que falta.» [Ver carpetas] [Reintentar] |
| It changed a lot | The question of §8.3, above the last known table |
| Filter without results | «Ningún juego coincide» [Quitar filtros] |

### 11.4 Copy: preview, progress and end

```
Copiar a Mi Anbernic                                                  [x]

 Se copiarán 12 juegos y 9 carátulas, 6 GB. Quedarán 18 GB libres.
 Se cambiará 1 juego de versión. El anterior pasa a este ordenador.
 No se quitará nada más.

 v SNES, 8 juegos                  a ROMS/SNES                       22 MB
 > PlayStation, 4 juegos           a ROMS/PS                         5,9 GB
 > No se copiarán 2                Un archivo pasa de 4 GB, y esta
                                   tarjeta no lo admite
 > Se quedan en la biblioteca      2 archivos de licencia

                                       [Cancelar]  [Copiar 12 juegos]
```

| State | What it shows |
|---|---|
| Copying | `ApplyProgress`: game, count, bytes, time left once there is a measure. [Parar] «No desconectes la tarjeta» |
| Card removed | «Se desconectó Mi Anbernic. Se copiaron 7 de 12 juegos.» [Continuar] (when it returns) [Deshacer] |
| Card full | «No queda sitio. Se copiaron 7 de 12.» [Continuar] [Deshacer] |
| Does not fit | «Faltan 3 GB. Lo que más ocupa: PlayStation, 5,9 GB.» [Cambiar qué se lleva] |
| The plan expired | «Mi Anbernic cambió. Esta es la lista nueva.» with what changed marked |
| Finished | «12 juegos copiados. Ya puedes expulsar la tarjeta.» [Deshacer] [Ver detalles] |
| Finished with problems | «Se copiaron 11 de 12.» and the one that failed, with why and [Reintentar] |

### 11.5 What goes

```
< Mi Anbernic      Qué se lleva                       [Plantilla v]

 Se llevan  (o) Solo lo que elija   ( ) Toda la biblioteca
 Colecciones que sigue   Favoritos, Para el tren              [Cambiar…]

                 Juego Act.   DLC   Mods  Trucos Extras  Arte   Ocupa
 Mi Anbernic      -    [x]    [x]   [ ]   [ ]    [ ]     [x]    46 GB
 SNES            [x]    x      x     no    no     [-]     x      1,2 GB
 PS2             [ ]    x      x     [x]   no     no      x      0
 ...
 Marcado en negrita lo que cambiaste. El resto es como en Mi Anbernic.

 12 juegos y 2 sistemas con su propia elección   [Verlos]
 [================######..........]  Cabe. Quedarán 18 GB libres.
```

- An inherited value is plain text, an own one is a box. Its accessible name says it whole: «Mods en PS2: sí, elegido aquí».
- Focusing a cell shows the origin and «Volver a lo de Mi Anbernic».
- A part the console cannot use has a dash and its reason on focus.
- «Extras» opens the six categories. «Partidas» is the last row: «Llegará con las partidas».
- In the sheet of a game the same list has one more level, with its items:

```
 En Mi Anbernic
 Juego            Sí, por la colección Favoritos            [Cambiar v]
 Actualizaciones  La última, como en Mi Anbernic            [Cambiar v]
 DLC              2 de 3, elegido aquí          [Volver a lo de PS2]
    [x] Mapas extra   [x] Traje dorado   [ ] Banda sonora
 Mods             No, como en PS2                           [Cambiar v]
```

| State | What it shows |
|---|---|
| Not connected | Everything can be edited; space uses the last figure, with its date |
| It does not fit | The bar goes past its end, with «Faltan 3 GB» and the three systems that take the most |
| Sizes still being measured | «Calculando…» instead of a number that would change |
| Template | A window with what changes, before applying it |

### 11.6 Remove, all devices, settings of one

```
Quitar 5 juegos de Mi Anbernic                                        [x]
 Se liberan 2,1 GB. Una copia pasa a este ordenador y puedes deshacerlo.
 Sus partidas se quedan en la tarjeta.
 1 de ellos no está en tu biblioteca: es la única copia que conocemos.
                                                 [Cancelar]  [Quitar 5]
```

```
Todos los dispositivos                              [Buscar…] [Sistema v]
 Juego                    Mi Anbernic          Mi Ayaneo
                          Leído hoy            Leído el 14 de dic
 Chrono Trigger           Al día               Al día
 Final Fantasy VII        Otro formato         No está
```

The «...» menu of a device has: Nombre e icono, Qué usa, Carpetas, Sistemas y emuladores, Añadir otra tarjeta, Leer otra vez, Historial, Quitar juegos…, Olvidar este dispositivo…. The history uses `JobHistoryView` filtered by the device.

### 11.7 Texts

They live in `locales/{es,en}/ui.json` under `devices.*`, with the plural forms i18next uses. The base words:

| Spanish | English |
|---|---|
| Dispositivo | Device |
| Qué se lleva | What goes on it |
| Por copiar / Por actualizar | To copy / To update |
| Otra versión / Otro formato | Different version / Different format |
| Solo en la biblioteca / Solo en {name} | Only in the library / Only on {name} |
| Al día / Al día, sin comprobar del todo | Up to date / Up to date, not fully checked |
| Puede ser el mismo | May be the same game |
| Cambió en {name} | Changed on {name} |
| Como en {name} / Elegido aquí | Same as {name} / Chosen here |
| Copiar {count} juegos | Copy {count} games |
| Quitar de {name}… | Remove from {name}… |
| Traer a la biblioteca | Bring to the library |
| Falta terminar | Not finished |
| Ya puedes expulsar la tarjeta | You can eject the card now |

## 12. Android over USB (tandas E and F)

Facts and sources: [devices-android-access](../../02-research/devices-android-access.md). Nothing was tried on an Android console.

**V37. MTP with `mtp-rs`, behind a small trait.** `DeviceFs` (**new**, modelled on `ListingFs`) lists, opens for reading, and in tanda F uploads, renames and deletes. The comparison (§5) and the choice (§6) do not change. The crate is at [0.43.1](https://crates.io/crates/mtp-rs) (read 2026-12-22), MIT or Apache-2.0, with one maintainer and no stable version, so it is pinned to an exact version and used from one file only. TODO.md names 0.32.0, which is old. It is a new dependency and needs Miguel's approval (question 10).

- **Identity:** the serial number the console gives, stored only as a hash with a salt of this installation (`mtp:<hash>`). It is never logged or exported in clear. The same console seen over MTP and as a card is asked about (V9).
- A storage inside the console has no usable id of its own, so changing the card inside is detected with the content sample.

**V38. Tanda E only reads.** It lists with one request per folder, reads the 128 KiB of step 4 only for what listing does not settle, and keeps one connection. MTP dates are not reliable, so size and what Coverly left weigh more. If a folder cannot be read, V11 applies.

**V39. When another program has the console,** Coverly explains and offers to retry. On macOS it is usually the system's camera service, or an open photo or transfer program. On Linux it is the file manager. Coverly closes no other program. Asking macOS to release it through its own image capture service is a prototype for tanda E; ending the service is not proposed.

```
Mi Ayaneo está conectada, pero otro programa la está usando.
 Cierra Fotos y cualquier programa que copie archivos del móvil, y
 vuelve a intentarlo.
                                                       [Reintentar]

No vemos ninguna consola.
 1. Conéctala con un cable que pase datos.
 2. Desbloquéala.
 3. En el aviso de USB, elige «Transferencia de archivos».
                                                       [Reintentar]
```

Other states: locked («Desbloquéala para seguir»), permission refused, disconnected, slow («Va más despacio que con la tarjeta en el ordenador»), and `Android/data` not reachable («Coverly no puede entrar en la carpeta de este emulador. Los mods de sus juegos no se copiarán»).

**V40. Tanda F writes with its own record.** `Writer` needs paths, so an MTP job keeps its own list of steps on the computer: before each step it writes what it is about to do, and after it what happened.

- Android does not replace a file with the same name, so it uploads with a temporary name, checks the size, and renames. If it was cut between the two, the next connection finds the temporary by name and size and finishes or removes it.
- MTP gives no checksum. Files are checked by size; «Comprobar lo copiado» reads them back and is slow, so it is off by default.
- Undo removes only what still has the size and name Coverly left.
- Changing versions and removing need a verified copy on the computer first (V33), as with a card.
- On Knulli it does not write over MTP: its documentation reports damaged file systems ([Knulli, USB](https://knulli.org/play/add-games/accessing-via-usb/), read 2026-12-22). The card is used.

**V41. No SMB, WebDAV or ADB client.** A shared folder already mounted in the system is a folder and works from tanda A, with the note that it is slower and has a weak identity. ADB would need Google's program, which Coverly may not redistribute, and developer mode on the console. It is only reconsidered if MTP fails in §16.2.

## 13. Command line

Everything is a dry run until `--apply`, as today. `--json` everywhere. New group `coverly device`:

| Command | Does | Tanda |
|---|---|---|
| `device list` | Devices, connected or not, last read | A |
| `device add PATH [--name N] [--profile ID] [--icon ID]` | Adds it; without a sure profile it refuses and lists the possible ones | A |
| `device set ID [--name] [--icon] [--profile] [--folder SYSTEM=NAME]` | Corrects it | A |
| `device forget ID` | Deletes it from Coverly only | A |
| `device compare ID [--status S] [--system X] [--check]` | The table; `--check` reads whole files | A |
| `device rules ID [--system X] [--game G] [--take PART] [--skip PART] [--inherit PART]` | Reads or changes what goes | B |
| `device template list`, `apply ID NAME`, `save ID NAME` | Templates | B |
| `device sync ID [--apply] [--resume JOB] [--large]` | Copies. Conflicts stay as they are; it never removes | C |
| `device remove ID --game G… [--apply]` | Removes with a copy on the computer | C |
| `device import ID --game G… [--apply]` | Brings to the library | D |

Undo is the existing `coverly undo`. Exit codes are the ones in use: 2 for a wrong command, 3 for not connected. A device that needs an answer (V7, §8.3) ends with an error and says which option answers it (`--same-as ID`, `--accept-missing`); no command assumes it.

### App commands (new, in `src-tauri/src/devices.rs`)

`list_devices`, `add_device_probe`, `add_device`, `update_device`, `forget_device`, `read_device`, `device_comparison`, `pair_device_game`, `device_rules`, `set_device_rule`, `device_space`, `device_templates`, `plan_device_sync`, `apply_device_sync`, `plan_device_removal`, `devices_overview`. Every one enters `contract.sample.json`, `contract.requests.json` and the mock (`src/ipc/mock/mockDevices.ts`, new). Card arrivals reuse `LocationMonitor`. The table travels in pages, already filtered and sorted by the core.

## 14. Errors

`DeviceError` (**new**) in the core; the texts are the interface's.

| Error | Text |
|---|---|
| `NotConnected` | «Conecta {name} para continuar.» |
| `Ambiguous` | «Hay dos tarjetas que podrían ser {name}. ¿Cuál es?» |
| `NotTheSame` | «Esta no es la tarjeta de {name}. No hemos escrito nada.» |
| `ChangedALot` | §8.3 |
| `Incomplete` | «No pudimos leer toda la tarjeta. No hemos cambiado nada.» |
| `IsLibrary` | «Esta carpeta es de tu biblioteca.» |
| `ReadOnly` | «La tarjeta está protegida contra escritura. Mira su pestaña de bloqueo.» |
| `NoSpace` | «Faltan {size}.» |
| `NoRoomToKeep` | «Este ordenador no tiene sitio para guardar la copia. No hemos quitado nada.» |
| `PlanExpired` | The new list is shown, not an error |
| `LibraryFileMissing` | «{game} ya no está en la biblioteca como en la última lectura.» |

## 15. Performance

Targets for 12,000 games and 40,000 files. They are goals, **not measurements**; each tanda measures them and writes the figure in TRACKER.md, as `src-tauri/tests/library_scale.rs` does.

| What | Target | How |
|---|---|---|
| Open a known device, not connected | 300 ms | Stored rows, one page |
| Compare facts already in memory (`compare`) | 500 ms | Hash maps, never pairs against pairs |
| Filter, sort or search | 100 ms | In SQL, by pages |
| Read again with no changes | The listing plus 2 s | Step 1 reads no file |
| First read | Usable after the listing; at most 1.5 GB in the background | V16 |
| Resolve what goes for everything | 200 ms | Rules once in memory, pure function |
| Change one tick | 100 ms until the new space figure | Totals per game kept in memory |
| Plan | 2 s | One query per table, not per game |
| Database after a read | 3 s | One transaction |
| Scroll | No long frames | The virtual list the library uses |

A copy of thousands of small files is limited by the safe write of each one: the [code map](../../02-research/devices-code-map.md) gives around a minute for 12,000. A card will probably be slower, and the interface shows no estimate until it has measured.

## 16. Tests

### 16.1 Without hardware

| What | How |
|---|---|
| Rules of V13, V21 and V22 | Tables of cases over the pure functions. For inheritance, also random rules checked against a simple slow version |
| Identity | `FakeResolver`: strong, weak, cloned, changed path, another card on the same mount, Windows ids |
| Reading | Temporary folders per frontend, folders without permission, an empty listing after a full one |
| Cheap evidence | A `ReadAt` that counts bytes: asserts that no card file is read whole, and the ceiling of V16 |
| FAT32 | `set_fat32_override`; on macOS also a real FAT32 and an exFAT image, as `src-tauri/tests/move_dmg.rs` does, always in a temporary folder |
| Copy and undo | The tree before and after is identical, byte by byte. Journals written today can still be undone |
| Interruptions | A failure injected at each step, then continue and undo. The result is always the old state, the new one or a listed «falta terminar» |
| What must never happen | One test per promise: no save, licence or BIOS copied or removed; nothing outside the plan touched; no file of Coverly's left; the library's bytes intact; nothing deleted by the main button |
| Migration | A real v7 library opens as v8 with the same data; export and import with devices |
| Interface | Mock with every state of §11 at 900 and 1440, both languages, light and dark, keyboard and reading names |
| Scale | 12,000 generated games against §15 |
| MTP | A fake `DeviceFs` that also refuses repeated names, changes ids between connections, cuts the upload and loses dates, because the virtual device of `mtp-rs` does not reproduce the first |

No test names, lists or opens a real disk or device.

### 16.2 Checks for Miguel's consoles

Only Miguel runs them, on a spare card or in a test folder, with a backup made first. Each tanda delivers a script with the steps, as he prefers, and that script writes only inside the folder it is given.

**Anbernic RG SP, before merging B and C**

1. Which system does it run, and does Coverly recognise it when the card is connected?
2. How many cards does it use, and which one holds the games?
3. With two cards: does it join both, or take the folders of one?
4. Is the card FAT32 or exFAT? Does the second slot read exFAT?
5. Is the saves folder where the profile says?
6. Copy one game of three systems with its cover. Do they appear, with the cover and once each?
7. A game of several discs: does it appear as one?
8. Mark a favourite on the console, copy another game, and check the favourite is still there.
9. Pull the card out in the middle of a copy. Does it say what is missing, and does «Continuar» finish?
10. Undo everything. Is the card as it was?

**Ayaneo Pocket DS, before starting E**

1. Does the USB notice offer «Transferencia de archivos», and does it open on the Mac?
2. Which program has it, when it does not open?
3. Does it list `Android/data`? Does it read it? Does it write there?
4. Is its serial number the same after restarting, and on another computer?
5. If the same file is sent twice, is the second refused?
6. Does a file over 4 GB arrive whole?
7. Is the date of the file kept?
8. How many MB per second does it really reach?
9. What happens when cancelling, unplugging and locking the screen?
10. On Windows, does it stall for minutes?
11. On Linux, is ejecting it in the file manager enough?
12. Does macOS release it when asked through its image capture service?
13. Does it have a removable card, and which folders does ES-DE or RetroArch use on it?

## 17. Risks

| Risk | What reduces it |
|---|---|
| Losing something of the user's on the card | No deletion in the main job, copies on the computer, undo, conflicts that start at «leave it» |
| Taking one card for another | §4, checked before each write |
| Saying «up to date» when it is not | Step 4 is shown as not fully checked, and before replacing or removing the file is read whole |
| A profile with a wrong folder | V18–V20 before copying, small fixtures per frontend, Miguel's test |
| Losing saves when changing the format | Warning in V30; saves are not touched |
| `mtp-rs` changes or stops | One file uses it, exact version, and the card is always an alternative |
| Too much in one screen | «No elegido» and rare states hidden, one main button |
| PR #83 or #84 change before merging | Tanda A starts by checking §2 again |

## 18. Left for later

- Saves and states on devices (block 5).
- A device connected to another linked computer (block 10, approved and not to be built yet).
- Making CHD or other formats.
- Copying by itself when a card is connected.
- ADB, SMB and WebDAV clients.
- Sending the BIOS files.

## 19. Order of work

Each step ends with its tests green, and each tanda with its measured figures, its Spanish and English texts, and its entry in TRACKER.md.

**A. Devices and comparison**

1. Schema v8, `KNOWN_TABLES`, and the rows of devices.
2. Identity: expose the sampler of `job_disks.rs` to the crate; `StorageState`.
3. Markers and detection; fixtures per frontend.
4. Cheap evidence, with the byte-counting reader.
5. `compare`, pure, with the table of cases.
6. Reading, storing, and the rule of the incomplete read.
7. `coverly device list|add|set|forget|compare`.
8. App commands, contract and mock.
9. Screens 11.1, 11.2 and 11.3 without actions that write.
10. Scale test at 12,000.

*Done when* a card can be added, removed, connected again and compared, and a test proves that no byte of it changed.

**B. What goes**

1. Art folders of ES-DE and muOS (V18), Knulli apart (V19), playlists (V20). Can be its own PR, because it also corrects today's fills.
2. The offer to move misplaced covers, with undo.
3. `resolve` with its random test; picks, collections, items.
4. Space per choice.
5. Templates.
6. `coverly device rules|template`.
7. Screen 11.5 and the block in the game sheet.

*Done when* each value says where it comes from, and the space figure matches a real copy within the 1 % margin.

**C. Copy**

1. `MasterGame` from library rows, compared in tests with the one from the survey.
2. `plan_sync`; exclusions of licences, saves and BIOS.
3. Copy, evidence left, new read of the touched folders.
4. Art and game lists.
5. Changing versions and «falta terminar».
6. Removing, `devices-kept`, emptying it.
7. RetroAchievements rule.
8. `coverly device sync|remove`.
9. Screens 11.4 and 11.6, history.
10. Continue and undo when the card returns at another path (V34).
11. Failures injected at each step; disk images on macOS.

*Done when* every promise of §16.1 has its test and Miguel has passed the first list of §16.2.

**D. Bring back, both ways, several devices**

1. Import of chosen games and linking.
2. Conflicts and «hacer lo mismo con los otros».
3. Both ways in one preview.
4. Overview, library filter, game sheet.
5. `coverly device import`.

*Done when* a game made only on one console reaches the other through the library, with no file lost in any conflict.

**E. Android, reading.** 1. The second list of §16.2 with a script. 2. Approval of the dependency. 3. `DeviceFs`, the fake one and the real one. 4. Identity. 5. Connection screens. 6. Reading and comparing.

**F. Android, writing.** 1. The record of steps. 2. Upload, rename, recover. 3. Undo. 4. Remove and change versions. 5. The cut tests over the fake device. 6. Miguel's test in a folder made for it.

## 20. Questions for Miguel

In Spanish because they are for him. Each says what is done if there is no answer.

1. **¿Copiar otra vez un juego que borraste en la consola?** Si no dices nada: no, te lo enseña y tú decides.
2. **Al quitar o cambiar un juego de la tarjeta, ¿guardamos siempre una copia en el ordenador?** Si no dices nada: sí, siempre, y tú vacías esa carpeta cuando quieras.
3. **¿Podemos dejar un archivo pequeño en la tarjeta para reconocerla mejor?** Si no dices nada: no, no dejamos nada nuestro. La reconocemos por lo que contiene.
4. **Al conectar una tarjeta, ¿solo avisar y leer?** Si no dices nada: sí. Nunca copia sola.
5. **¿Qué viene elegido al añadir una consola?** Si no dices nada: lo que ya está en los dos sitios. Así no copia ni quita nada de entrada.
6. **¿Desde cuántos juegos desaparecidos paramos a preguntarte?** Si no dices nada: el 20 %, y al menos 10 juegos.
7. **¿Movemos las carátulas que Coverly dejó en una carpeta equivocada en ES-DE y muOS?** Si no dices nada: te lo ofrecemos y se puede deshacer, pero no se hace solo.
8. **Si hay varias versiones de un juego, ¿preferir la que funciona con RetroAchievements?** Si no dices nada: apagado. Se enciende por consola.
9. **¿Seguimos este orden: tarjetas de Anbernic, muOS y Knulli, y después ES-DE y RetroArch en Android?** Si no dices nada: sí.
10. **Para conectar Android con el cable hace falta una pieza nueva, gratuita y mantenida por una sola persona. ¿La aceptas?** Si no dices nada: no se añade, y se usa la tarjeta en el ordenador.
11. **¿Puedes hacer las pruebas de tus dos consolas (§16.2)?** Sin las de la Ayaneo no empezamos con el cable. ¿Qué sistema lleva tu Anbernic, el de fábrica u otro?
12. **¿Qué se lleva cada consola al principio?** Si no dices nada: el juego, su última actualización, sus DLC y la carátula. Sin mods, trucos ni extras.

BIOS and licence files are not a question: the rule in TODO.md is that they never travel by themselves.

## 21. Review of this spec

A pass over the draft against Miguel's rules, the mistakes listed in the [code map](../../02-research/devices-code-map.md) and the research, by the same author. An independent review is still to be done before tanda A.

| Found | Changed |
|---|---|
| Storing the start-of-file evidence in `games.content_key` would make `sync` join two different games as one that moved | Own table, `file_evidence` (§2) |
| A unique index on `volume_id` would refuse a second card without an id, because both have the same mount path | The index covers only strong ids |
| A collection could bring a game of a system the user had said no to | The system's «no» wins (V21) |
| «Continuar» was promised for a card that returns at another path, which the code cannot do today | Work of tanda C (V34) |
| Setting old versions aside on the card itself frees nothing | They go to the computer (V33) |
| «Many games are missing» with 3 games on the card would ask every time | A minimum of 10 (§8.3) |
| A new `JobKind` would leave older builds unable to undo | An optional field in `JournalTag` (V28) |
| Undoing a version change needs the copy on the computer, which the user may have emptied | «Vaciar» says which jobs can no longer be undone, and that undo reports what it lacks |
| Copying a game folder whole would take saves and licences | A list of exact files (V28, V35) |

Not settled here, to be proven in its tanda: whether the content sample is enough for cards whose games change a lot, the real cost of the first read on a slow card, and all of §16.2.
