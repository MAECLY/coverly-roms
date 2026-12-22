# Devices: compare the library with a handheld and sync it

- **Date:** 2026-12-22
- **Branch:** `feat/devices` (documents only; no code yet)
- **Scope:** all of block 4 of [TODO.md](../../../TODO.md) («Sincronizar con dispositivos»), plus the RetroAchievements rule that [TRACKER.md](../../TRACKER.md) leaves for this block. Saves are block 5: this spec keeps their place and designs nothing else about them.
- **Reads:** [what exists in the code](../../02-research/devices-code-map.md), [how other programs do it](../../02-research/devices-sync-ux.md), [what each frontend expects](../../02-research/devices-storage-layouts.md), [Android over USB](../../02-research/devices-android-access.md), and the [storage spec](2026-12-22-storage-design.md) (S1–S31), whose safety rules apply here. Its rule for telling disks apart is made stricter (§4).
- **Plan of the first tanda:** [2026-12-22-devices-1.md](../plans/2026-12-22-devices-1.md)
- **Written against:** PR #83 (`fix/storage-safety`, `c7d63987`) and PR #84 (`feat/sources-2`, `3079f085`), both open. Both must be merged before tanda A starts. Names marked **new** do not exist; every other type, function and file was looked up in a local merge of the two, which was not compiled.
- **Not tested on hardware.** Nothing here has been tried on a console, a card or a phone. The external facts live in the research documents with their URL and reading date; the few repeated here link to them.

## 1. What the user gets

Miguel has a library and two handhelds. He connects a card and Coverly says, game by game, what is on both sides, what is only on one, and what is a different version. He chooses once what each console carries, sees whether it fits, and presses one button to copy. Nothing on the card is deleted or replaced without its own confirmation, and what Coverly did can be undone. What Coverly is not sure about, it says or asks.

Words used in the app: **dispositivo** (a console or card the user added), **qué se lleva** (the choice), **comparar** (read only), **copiar** (add files), **quitar** (remove from the device). «Sincronizar» names the area, never a button, because it does not say what will happen.

### Tandas

Each one can be merged alone and is useful alone. They are listed in the order of work: adding games to a card arrives before the full matrix, and nothing removes or replaces anything on a card until C2.

| Tanda | What it adds | Writes on the device? | Useful alone because |
|---|---|---|---|
| **A. Devices and comparison** | Add a card or folder, nickname, icon, profile, recognition, comparison and its view, CLI | No | Answers «what do I have there?» |
| **B1. Correct frontends** | ROM and art folder tables, formats, Knulli apart, playlists, move misplaced covers | No (only today's fills change) | Today's fills go to the right folder |
| **B2. Choose, simple** | Which games go, followed collections, parts per device, space | No | Answers «does it fit?» |
| **C1. Copy** | Add games, art and list entries; undo, pause, continue | Yes, only adds | The main use |
| **B3. Choose, in detail** | System and game levels, single items, templates | No | Fine control |
| **C2. Change and remove** | Another version, remove, RetroAchievements rule | Yes | Making room, updating |
| **D. Bring back, both ways, several devices and cards** | Import, conflicts, overview, library filter, second card, devices in the library export | Yes | Two consoles, one library |
| **E. Android over USB, reading** | Connect with MTP, recognise, compare | No | Consoles with no removable card |
| **F. Android over USB, writing** | Copy over MTP with its own record of steps | Yes | Same as C with a cable |

E does not start until Miguel has run the checks of §16.2, and F not until E has worked on his consoles. If they fail, the card reader still carries the **games** of any console with a removable card. It does not always carry the art: ES-DE and RetroArch on Android keep it in internal memory by default (V18).

Until D, a device has one card. A console with two is added as the card that holds its games, or as two devices.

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
| Android over MTP, permissions per system | E, F | §12, V39 |
| Alternatives: SMB, WebDAV, ADB | Decided: a shared folder already mounted works in A; no ADB for now | V41 |
| Three inherited levels, matrix, back to inherited | B2 (device), B3 (system, game) | §6, §11.5 |
| Single items (this DLC, that update) | B3 | V23 |
| Space per choice, warning | B2 | V25 |
| Respect what the emulator can use | B2 | V24 |
| Choice kept by identity | A, B2 | §3 |
| Templates | B3 | V26 |
| Compare by content | A | §5 |
| Differences view | A | §11.3 |
| Choose by collection, system or game | B2, B3 | V21 |
| Copy in the device's format, art, game lists, conversion | C1 | §7 |
| Bring back device-only games | D | §9.1 |
| Direction, conflicts, no deletion without confirmation, undo, history | C1, C2, D | §8, §9 |
| Several devices at a glance | D | §9.3 |
| RetroAchievements rule | C2 | V31 |
| Art of updates and DLC on the device (left by 2.1, `Profile.child_art`) | Decided: only the game's own art is copied. No built-in profile shows the other. It is copied when a profile has `child_art` on | V28 |

## 2. What the code has today

Verified in the merged tree. Paths are under `crates/coverly-core/src/` unless they start otherwise.

| Piece | Where | Use here |
|---|---|---|
| Volume identity | `volumes/mod.rs`: `VolumeIdentity`, `VolumeResolver`, `OsVolumeResolver`, `mounted_volumes`; `volumes/watch.rs`: `MountWatcher` | As is |
| Telling two disks without an identity apart | `library/job_disks.rs`: `same_time`, `is_there`, the 80 % rule (private) | The time rule and the figures; **not** its verdict (below) |
| Reading a folder of games | `scan/mod.rs`: `scan_library`; `library/snapshot.rs`: `ScannedRoot::from_scan` | With a listing of our own beside it (V11) |
| Same game, other version, other format | `dedupe/keys.rs`: `ExactKey`, `VersionKey`, `FormatKey` | Types and rules; not `level_one` (below) |
| Copying with a journal | `organize/plan.rs`: `OrganizePlan`; `organize/apply.rs`: `apply_organize`, `resume_organize`, `gate`; `write/mod.rs`: `Writer`, `undo_group_with` | The engine, with a new plan builder and stricter rules (V34) |
| Building a plan from database rows | `library/moves.rs`: `plan_leg` (private), `check_place` | The model to follow |
| Where each file goes for an emulator | `translate/mod.rs`: `translate`, `TranslateScope::Full` | As is |
| Frontends | `profiles/`: `Profile`, `detect`, `system_folder`, `render` | Tables completed in B1 |
| Art and game lists | `library/art_store.rs`: `chosen_art`; `image/mod.rs`: `process_image`; `gamelist.rs`: `merge`, `remove_games` | As is |
| Sizes by part | `library/sizes.rs`: `Part`, `game_parts` table | As is |
| Import | `library/import.rs`: `preset`, `check_source`; `OrganizeOptions::only` | With an option to leave saves (V36) |
| Licences | `consoles/mod.rs`: `is_key_material` | Behind a stricter rule (V35) |

What is missing or does not serve:

1. **`level_one` cannot compare a card.** It groups files by size and then hashes them whole. Between a library and its copy on a card nearly every file has a twin, so it would read both sides from end to end.
2. **`games.title_id` and `games.content_key` are always empty after a scan** (`snapshot.rs` stores `None`). This block does not fill them: `sync` uses `content_key` to follow a moved game, and evidence that only covers the start of a file must not feed that.
3. **`translate` needs a `MasterGame`,** and today it is only built from a survey of folders. Building it from library rows is new.
4. **The folder tables are incomplete.** `SYSTEM_FOLDERS` in `profiles/builtin.rs` has no row for the systems older than the batches (`a2600`, `gw`, `neocd`, `lynx`, `wonderswan`…), so `system_folder` falls back to Coverly's id. ES-DE, Batocera and Knulli do not know those folders. ES-DE and muOS art slots also render Coverly's id.
5. **`transfer::copy_dir` copies everything in a folder,** licences and saves included. It is never used here.
6. **A paused organise job cannot continue if the disk returns at another path** (V34). `rebase_journal` also refuses a journal whose root is not the card, which is every removal.
7. **There is no MTP code,** and `Writer`, `OrganizePlan` and the undo work only on paths.
8. **The scan hides read errors inside a folder game.** `files_below` returns silently when a folder cannot be listed, and `meta_size_mtime` gives size 0 and date 0.
9. **Undo trusts size and date.** `matches_fp` in `write/undo_organize.rs` compares the checksum only when the date changed.
10. **`check_job_disks` accepts a look-alike.** A strong id is accepted without looking at any file, an empty card is accepted when the journal's sample was empty, and two cards with the same games both pass.
11. **`prune_jobs_at` decides a whole group by its newest journal,** and a fill is kept only while it is among the newest 10.
12. **`is_key_material` misses copies.** `prod.keys.txt`, `prod.keys.bak` and `prod (1).keys` are not recognised, and `organize/extract.rs` does not look for licences inside an archive.
13. **The import carries saves.** `is_companion` in `organize/walk.rs` counts them as part of their game.
14. **A `.cue` or `.m3u` can name any path.** `scan/multifile.rs` follows absolute paths and `..` without a limit.

## 3. Data

**V1. Devices have their own tables; a device is never a row of `roots`.** A root is part of the library: its games count in totals, duplicates and collections. A device's copy is not one more game.

**V2. A device has one or more storages** (`device_storages`), each with its own read, its own «missing» and its own completeness. Nothing is «of the device» that is really of one card. The interface offers one storage until tanda D (V42).

**V3. The nickname lives only in Coverly.** The volume, folder and console are never renamed. The volume label is proposed as the first name.

**V4. The icon is any id `SystemIcon` accepts, or `handheld`** (**new** asset of the same pack style). When the profile names no console, `handheld` is the default.

**V5. The profile is detected and can always be corrected.** Detection is `detect` plus a table of **markers**: files or folders that only one firmware has, with their sources in the [layouts dossier](../../02-research/devices-storage-layouts.md) (§10). It includes the ES-DE marks that live in the ROM folder (`systems.txt`, `<system>/systeminfo.txt`), because its `ES-DE` folder is often in internal memory. `detect_with_fallback` is **not** used: with system folders and no marker it answers Anbernic stock, which would be a guess. No marker means «No sabemos qué usa». Two markers that disagree mean «No estamos seguros». In both cases the user chooses. The user can also correct, per system, whether it is accepted, its folder and its emulator (`device_systems`).

A console card can show several disks. A partition with boot marks (label `BATOCERA`, `boot/knulli.board`, `knulli-boot.conf`, or a small one with `bootlogo.bmp` and no system folder) is listed without a button: «Es la partición de arranque. Los juegos están en otra».

**V6. The saves folder is shown and stored, nothing more.** `device_places` has the roles `saves` and `states`. Until block 5 no code opens, copies or lists files there, and the interface says so.

### Schema v8

PR #83 leaves the schema at 6 and PR #84 at 7; this is the next one. It holds only what tanda A uses. Each later tanda adds its tables in its own version, so that nothing is fixed before it is tried. All tables are new and no existing data changes.

```sql
-- A device of the user: a console or a card, by the name they give it.
CREATE TABLE IF NOT EXISTS devices (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  position       INTEGER NOT NULL,
  nickname       TEXT NOT NULL,
  icon           TEXT NOT NULL,             -- a SystemIcon id or 'handheld'
  profile_id     TEXT NOT NULL,
  added_at       INTEGER NOT NULL
);

-- Each card or folder of it. The path is never the identity (V7).
CREATE TABLE IF NOT EXISTS device_storages (
  id             TEXT PRIMARY KEY,
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  position       INTEGER NOT NULL,
  kind           TEXT NOT NULL CHECK (kind IN ('path','mtp')),
  volume_id      TEXT NOT NULL,
  volume_weak    INTEGER NOT NULL,
  volume_shared  INTEGER NOT NULL DEFAULT 0, -- a clone was seen: always ask
  volume_label   TEXT,
  rel_path       TEXT NOT NULL,             -- from the volume's root
  last_path      TEXT NOT NULL,             -- shown, never trusted
  sample_json    TEXT NOT NULL DEFAULT '[]', -- up to 64 game files (V7)
  before_json    TEXT,                      -- the last sure read (V7)
  apart_ok       INTEGER NOT NULL DEFAULT 0, -- looks like the library, is not (V9)
  disk_total     INTEGER,
  disk_free      INTEGER,
  fat32          INTEGER,
  last_seen_at   INTEGER,
  last_read_at   INTEGER,                   -- last COMPLETE read
  UNIQUE (device_id, position)
);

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
  odd_sheet      INTEGER NOT NULL DEFAULT 0, -- a sheet names files it should not (V11)
  game_id        TEXT REFERENCES games(id) ON DELETE SET NULL,
  relation       TEXT CHECK (relation IN
                   ('same','other-version','other-format','unsure')),
  proof          TEXT CHECK (proof IN ('full','prefix','declared','title')),
  by_user        INTEGER NOT NULL DEFAULT 0, -- the user paired or split it
  first_seen_at  INTEGER NOT NULL,
  missing_since  INTEGER,
  UNIQUE (storage_id, rel_path)
);
CREATE INDEX IF NOT EXISTS device_games_game ON device_games (game_id);

-- A disc shared by two playlists has a row for each game.
CREATE TABLE IF NOT EXISTS device_files (
  id             INTEGER PRIMARY KEY,
  device_game_id TEXT NOT NULL REFERENCES device_games(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,             -- from the storage
  role           TEXT NOT NULL,             -- the roles of files.role
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  evidence_json  TEXT,                      -- V12, valid for size + mtime
  UNIQUE (device_game_id, rel_path)
);

-- The same evidence for the library's own files.
CREATE TABLE IF NOT EXISTS file_evidence (
  root_id        TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  evidence_json  TEXT NOT NULL,
  PRIMARY KEY (root_id, rel_path)
);
```

### Tables of later tandas

Drafts; each one is settled in its tanda.

```sql
-- B2. Does this game go? Apart from the exceptions on parts (V21).
CREATE TABLE IF NOT EXISTS device_picks (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  take           INTEGER NOT NULL CHECK (take IN (0, 1)),
  as_is          INTEGER NOT NULL DEFAULT 0, -- was already there: do not complete it unasked
  PRIMARY KEY (device_id, game_id)
);
-- B2 for the device, B3 for system and game. No row: inherited.
CREATE TABLE IF NOT EXISTS device_rules (
  id             INTEGER PRIMARY KEY,
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  system_id      TEXT,
  game_id        TEXT REFERENCES games(id) ON DELETE CASCADE,
  part           TEXT NOT NULL,             -- V22
  take           INTEGER NOT NULL CHECK (take IN (0, 1)),
  CHECK (system_id IS NULL OR game_id IS NULL)
);
CREATE UNIQUE INDEX IF NOT EXISTS device_rules_scope ON device_rules
  (device_id, COALESCE(system_id, ''), COALESCE(game_id, ''), part);
CREATE TABLE IF NOT EXISTS device_collections (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  collection_id  TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
  PRIMARY KEY (device_id, collection_id)
);
-- C1. What Coverly left there, and what is not copied again unasked (V29).
CREATE TABLE IF NOT EXISTS device_left (
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,
  game_id        TEXT REFERENCES games(id) ON DELETE SET NULL,
  part           TEXT NOT NULL,             -- 'art' included
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  crc32          TEXT NOT NULL,
  verified       INTEGER NOT NULL,          -- 0: only its size was checked (MTP)
  PRIMARY KEY (storage_id, rel_path)
);
CREATE TABLE IF NOT EXISTS device_held (
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  since          INTEGER NOT NULL,
  PRIMARY KEY (storage_id, game_id)
);
-- B3. One DLC, update or mod of one game, by its path inside the game.
CREATE TABLE IF NOT EXISTS device_item_rules (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  item           TEXT NOT NULL,
  take           INTEGER NOT NULL CHECK (take IN (0, 1)),
  PRIMARY KEY (device_id, game_id, item)
);
CREATE TABLE IF NOT EXISTS device_templates (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  name           TEXT NOT NULL,
  rules_json     TEXT NOT NULL
);
-- C2. V31, off by default.
ALTER TABLE devices ADD COLUMN prefer_ra INTEGER NOT NULL DEFAULT 0;
```

Rules around them:

- Every table and index name joins `KNOWN_TABLES` in `library/export.rs`, or importing a library would refuse the file.
- All rows of one read are written in one transaction, in batches.
- `evidence_json` holds a list of `Evidence` (**new**, §5) and is ignored when size or date differ from the row's.
- An older Coverly cannot open a v8 library; that is how `SCHEMA_VERSION` works today.
- Every path read from these tables passes `stays_inside` each time a path is built from it, not only when it is stored.

**V43. Devices do not travel in the library export.** The file may be shared, and these tables hold a nickname, a volume id and paths with the user's name. The exported copy leaves out every device row and `file_evidence`, and is compacted so that the deleted rows are not left inside. An imported file that brings device rows loses them before it is used. The import screen says «Tus dispositivos no viajan en este archivo. Añádelos otra vez». Tanda D adds a tick, off by default, that includes them without `last_path` or volume id. A device imported that way is «sin confirmar»: it can be read, but nothing is written to it until the user points to its card on this computer. Its paths are all checked with `stays_inside`, and `device_left` is not imported.

**V44. Forgetting a device** deletes its rows and touches no file: «Se olvida el dispositivo. No se borra nada de él». It is refused while it has a paused job, with «Continuar» and «Deshacer» first. If `devices-kept` holds files of it, the text says how many; they and their manifest stay reachable from Settings under the old nickname.

## 4. Identity

**V7. No single clue says which card it is. One function weighs them against every stored storage.** `resolve_storage` (**new**, `devices/identity.rs`) is the only way to go from a stored storage to a path. Reading, planning, each journal, continuing and undoing all call it.

Clues:

- The volume id, when the volume has its own. It is one clue, not a verdict: a card copied sector by sector has the same one.
- The **sample**: up to 64 game files with path, size and date, stored at the last sure read. Dates use the tolerance of `same_time` in `job_disks.rs`. At least 3 files must be found, and at least 80 % of the sample.
- The size of the volume and whether it is FAT32. A different total size rules a storage out.

The connected place is scored against **all** stored storages, connected or not.

| What is found | What Coverly does |
|---|---|
| One storage reaches 80 %, no other comes within 20 points, and the volume id agrees or neither has one of its own | Recognised, no question |
| Two storages reach 80 %, or the second is within 20 points | Ask: «¿Es Mi Anbernic o Mi Ayaneo?» No answer is preselected |
| The volume id is known, but under 80 % of its sample is there | Ask: «Esta tarjeta ha cambiado mucho» (§8.3). Nothing is taken as deleted |
| The volume id says one storage and the content another | Ask |
| The volume id is marked `volume_shared` | Ask every time, even with one card connected |
| The card has no games, or the stored sample is empty | Ask, with its name and size shown: «Esta tarjeta está vacía. ¿Es la de Mi Anbernic?» |
| Nothing known | A disk that can be added |

- `volume_shared` is set on every storage with that id when two mounted volumes have it at once, or when a card is added whose id belongs to another device. Adding it asks «¿Es una copia de esa tarjeta?».
- **An answer lasts while that card stays mounted.** The app forgets it when the volume disappears from the mounted list, and the command line asks for it in each command. Before each use the content is compared with what it was when the user answered.
- **What the sample holds.** Only files that belong to a recognised game, inside the system folders. Licences, saves and anything unrecognised never enter it, so a card that also has photos or documents leaves no trace of them. Files that no other stored storage has are taken first, because they are the ones that tell two cards apart.
- **When it is replaced.** After a complete read of a card recognised without a question. After a read that followed an answer, the previous sample and rows are kept in `before_json` and nothing is marked as missing or held. «No era esta tarjeta» puts them back. They are dropped at the next recognition without a question, or when the user confirms «Sí, es esta».
- On Windows the volume id is assigned by that computer, so on another PC the content answers.

A twin that Coverly has never seen, such as a full copy of a card kept in a drawer, cannot be told apart. §17 lists what limits the damage.

**V8. Identity is checked again before each write:** when the plan is made, before each journal, on continuing and on undoing. `check_job_disks` is not enough (§2), so device journals carry the device and storage ids and go through `resolve_storage`. A plan belongs to one mount: if the volume left since the preview, identity is resolved again and the plan is shown again. A mount path, a drive letter or a folder number never identify a device, because FAT gives the same numbers on every card.

For a job, the sample is made of files the job will **not** touch, and is stored in the journal. If they are fewer than 3, `resolve_storage` asks. After a removal the stored sample is made again, without what left. Otherwise, removing 60 of 120 games would make the right card fail its own undo.

**V9. The same place reached by two routes is one storage.** A folder cannot be added when:

- it is, holds, or is inside a library location (`check_source`);
- it is, or holds, the user's home folder or the root of the system volume;
- it is, holds, or is inside Coverly's data folder.

A folder inside the home folder is allowed.

Paths do not catch a network folder mounted twice. So the new place is also compared with each library location by content: if 80 % of the location's sample is there with the same size and date, Coverly asks «Esto parece tu biblioteca vista por otro camino. ¿Es otra carpeta?». Until the user says it is another one (`apart_ok`), it can be read but never written to. Before each removal, the card's file and the library's file are also checked not to be the same file, by device and file number and by link count, as the storage spec does (S30). If they may be, nothing is removed.

A card reader and a cable to the same console cannot be told apart by their ids; if the sample matches, Coverly asks «¿Es la misma tarjeta que Mi Anbernic?».

**V10. Nothing of Coverly's own is left on the device.** Only games, art and game list entries are written. While a file is being copied it has a temporary name, `.coverly-<job>-<n>.tmp`, and is renamed when it is complete. There is no marker file, settings folder or trash on the card: the frontend could show it, and a cloned card would carry it along. The cost is that a card without its own id is recognised by content. A marker file is question 3 for Miguel. If a cut leaves a temporary behind, the next sure read lists it and offers to delete it, but only when its job id is one of this installation. Any other is left alone.

## 5. Comparison

**V11. Reading a device never changes it, and a read that is not complete changes nothing in the database.** The scan alone cannot say whether it is complete (§2), so `read_storage` does this:

1. It resolves the identity (V7).
2. It lists the storage itself, once, and notes **every** error of listing or of reading a size (`devices/listing.rs`, **new**). A file whose size is unknown is unknown, never 0.
3. It scans for games with the same profile, and checks the result against the listing. Each file of a game must be in the listing with the same size, and a folder game must have exactly the files the listing has below it.
4. It resolves the identity again. If the volume left, or is another one, the read is thrown away.

Any error or difference makes the read incomplete, and so does a storage that had games and now lists none. The last complete read then stays and the screen says why. «No se pudo leer» and «está vacío» are different states.

**Sheets from a card are not trusted.** A name inside a `.cue`, `.m3u` or `.gdi` counts only if it leads, without links, to a file inside the same system folder (`ScanOptions.confine_references`, **new**). A sheet that names anything else, or a file that is not there, marks its game with `odd_sheet`: «Su lista de discos nombra archivos que no están en su carpeta». It is compared, and never copied, removed or imported. Nothing outside the storage is opened. The readers that run on card data have limits of size, number of entries and depth.

**V12. Evidence, from cheap to expensive.** For each file on either side Coverly keeps what it knows (`Evidence`, **new**) and compares the strongest kind both sides have. If the strongest kind says they differ, a weaker one cannot say they are the same.

| Step | Evidence | Reads from the card | What it proves |
|---|---|---|---|
| 1 | Same path, size and date as the last read | The listing | Only that reading can wait. Never that the bytes are the same |
| 2 | Size and date as Coverly left them (`device_left`, from C1) | The listing | The same as step 1 |
| 3 | What the container says of its content: checksums listed by zip and 7z, the SHA-1 in a CHD header, title id with version | A few KB per file | The same **declared** content, not the bytes |
| 4 | Same system, same size and same first 128 KiB (`PREFIX`) | 128 KiB | Very likely the same |
| 5 | The whole file, in this connection | All of it | The same bytes |

Rules:

- **Only step 5 gives «comprobado»,** and only while the card stays connected. Later it reads «comprobado el 14 de diciembre».
- **Steps 1 to 4 never authorise** a replacement, a deletion, «ya está en la biblioteca», or leaving out the only-copy warning.
- The first time a card is seen after it was away, or whenever the tolerance of dates was used, steps 3 and 4 run again in the background. Meanwhile the row says «Igual que en la última lectura».
- **CHD.** The header survives a cut copy. Its SHA-1 counts only when the file also reaches the end of the map and the metadata the header points to ([MAME `chd.h`](https://github.com/mamedev/mame/blob/master/src/lib/util/chd.h), read 2026-12-22). Otherwise the file goes to step 4.
- **Title id and version** also cover a repack or a modified build. They give their own proof, «mismo juego y versión». A title id without a version, or a disc serial, gives at most «Otra versión», «Mismo juego, otro formato» or «Puede ser el mismo», never «Al día». Revisions often share a serial. The disc reader gives no serial for a CHD today, so a CHD and a CUE of the same disc show «Puede ser el mismo» until the user pairs them.
- **Folder games** are compared by the names and sizes of all their files and the first 128 KiB of the 8 largest. That is the proof of step 4, never more.
- **Other version** needs a catalogue name on both sides (from a checksum that is already known) or a title id. With neither, two regions of one cartridge game show «Puede ser el mismo», until «Comprobar del todo» gives their checksums.
- When only one side needs a full read, such as a zip on the card and the loose ROM in the library, the library side is read and never the card.

Step 5 runs when the user asks («Comprobar del todo»), and always on the files about to be replaced or removed, and on the ones an undo would delete.

**V13. What each pair is.** The first rule that applies wins.

| State | Rule | Text |
|---|---|---|
| Same, checked | Step 5 agrees | «Al día, comprobado» |
| Same, declared | Step 3 agrees with a checksum or a complete CHD | «Al día, según el propio archivo» |
| Same, by title | Title id and version agree | «Mismo juego y versión, sin comprobar» |
| Same, by its start | Only step 4 agrees | «Al día, sin comprobar del todo» |
| Other format | Same disc or same content in another container (`FormatKey`, or the listed checksum of a zip against the loose ROM) | «Mismo juego, otro formato» with both |
| Other version | Same game by catalogue or title id, other region, revision or number (`VersionKey`) | «Otra versión» with both |
| Changed there (from C1) | Coverly left it and its bytes are now different | «Cambió en {dispositivo}» |
| Unsure | Same system and same clean name, and nothing above settles it | «Puede ser el mismo» |
| Only in the library, only on the device | No candidate | «Solo en la biblioteca», «Solo en {dispositivo}» |

The four «same» states share one filter, «Al día», and each row says how it is known. A name alone never makes two games the same: it only suggests a candidate. The user can pair or split two rows by hand (`device_games.by_user`), and later reads respect it. A pair made by hand proves nothing about the bytes.

**V14. A game is compared by parts.** The base can match while the device lacks an update. From B2 the row says «Faltan una actualización y 2 DLC», counting only the parts the user wants there and the device can hold (§6). A part that stays in the library because the emulator installs it (V24) is never missing. **Art** is present when the slot has any image: `process_image` rewrites it, so its bytes are not compared with the library's. Art alone never makes a game «Por actualizar».

**V15. Dates never decide by themselves.** They only allow a read to wait. FAT keeps local time in steps of two seconds, so `same_time` accepts 2 s and whole quarters of an hour up to a day. A different date with the same size means running steps 3 and 4 again, not «changed».

**V16. The first read has a ceiling.** For 12,000 games with one main file each, step 4 reads about 1.5 GB in the worst case, and step 3 avoids it for zip, 7z and CHD. It runs in the background after the listing. The table can be used at once, with «Sin comprobar» on what is pending, and can be stopped and continued.

**V17. Only in the library is an answer, not a pending task.** «Solo en la biblioteca» is a normal filter with its count: it is the question this block was born from. «Por copiar» exists from B2 and counts only chosen games. Tanda A has no choice yet, so it shows no pending count.

### Interfaces (new module `devices/`)

```rust
// crates/coverly-core/src/devices/mod.rs  (new)
pub struct Device { pub id: String, pub nickname: String, pub icon: String,
    pub profile_id: String, pub storages: Vec<DeviceStorage> }

// devices/identity.rs  (new)
pub enum StorageMatch { Sure { path: PathBuf }, Ask { why: AskWhy, path: PathBuf, options: Vec<String> },
    Offline }
pub enum AskWhy { Alike, ChangedALot { found: usize, sample: usize }, IdAndContentDisagree,
    SharedId, Empty }
pub fn resolve_storage(db: &LibraryDb, r: &dyn VolumeResolver, storage_id: &str,
    answers: &Answers) -> Result<StorageMatch, DeviceError>;

// devices/evidence.rs  (new)
pub enum Evidence { Full { crc32: u32, read_at: i64 }, Listed { crc32: u32, size: u64 },
    Chd { sha1: String }, Title { id: String, version: Option<String> },
    Serial { id: String, disc: Option<u8> }, Prefix { crc32: u32 } }
pub fn cheap_evidence(system: &str, name: &str, bytes: &mut dyn ReadAt, size: u64) -> Vec<Evidence>;

// devices/compare.rs  (new, pure: no disk and no database)
pub enum Proof { Full, Declared, Title, Prefix }
pub enum PairState { Same(Proof), OtherFormat, OtherVersion, Unsure, OnlyLibrary, OnlyDevice }
pub fn compare(library: &[SideGame], device: &[SideGame], hints: &PairHints) -> Vec<GamePair>;
```

`compare` receives facts and returns facts, so every row of V13 is tested without a disk, and Android (tanda E) uses it unchanged. The exact signatures of tanda A are in its [plan](../plans/2026-12-22-devices-1.md).

## 6. What goes on each device

### 6.1 First, correct the frontends (tanda B1)

Copying to the wrong folder is worse than not copying. The [layouts dossier](../../02-research/devices-storage-layouts.md) found gaps to close first:

**V18. Games and art go to the folder each frontend uses.**

- **ROM folders.** `SYSTEM_FOLDERS` gets the rows it lacks for ES-DE, Batocera and Knulli (dossier §3.1). A folder already on the card that resolves to the same system wins over the table. Systems with no match (`hbmame`, `ons`, `pgm2`, `varcade`) are `Absent`: they are not copied, and the reason is shown.
- **Art folders** are a separate table, because ES-DE and muOS name them apart (dossier §3.2, §3.3). A system without a confirmed name copies no art and says so. On muOS, several systems share one catalogue folder: two games that would write the same picture are listed, and the second keeps the first one's.
- **Art and lists can live in another root.** ES-DE reads `ES-DE/downloaded_media/<system>` and `ES-DE/gamelists/<system>/gamelist.xml`, and RetroArch on Android reads `RetroArch/thumbnails`. By default those folders are in the console's internal memory, not on the card. The slots render from the device's `art` and `gamelists` places. If that place is not known or not connected, no art is copied and it is left out of the total: «Las carátulas de esta consola están en su memoria interna. Se copiarán con el cable».
- Covers Coverly already wrote in the wrong folder are found and offered as a move with undo. They are never moved unasked.

**V19. Knulli becomes its own profile,** separate from Batocera, whose names changed in recent versions. A device of the shared profile is detected again, and asks when that is not clear.

**V20. Formats and playlists only where they work.** Each profile gets a table of formats its frontend does **not** list, per system (dossier §4): for example `cia` for 3DS, `nsz` for Switch and `vpk` for Vita on ES-DE for Android, or `cue` for PS2 on Knulli. A game that only exists in one of them is not copied, and the reason is shown. Where nothing is known (Anbernic stock), it is copied and says «No sabemos si esta consola lo abre». The same table says where an `.m3u` is not listed: there none is written and the discs are copied as they are.

### 6.2 The choice

**V21. Which games go** (tanda B2; the system level is B3). The first that says something wins:

1. The game: «este sí» or «este no» (`device_picks`).
2. The system: «PS2 no». An explicit no beats a collection, because copying less is safer.
3. A collection the device follows. Smart collections are evaluated with `members_of` at each comparison, so a game that enters later is offered and never copied by itself.
4. The device: everything, or only what is chosen. It starts at **only what is chosen**.

**The first time,** the games that are on both sides are picked with `as_is`: they stay as they are. If some lack an update, a DLC or art, one line outside the main count offers it: «A 340 juegos les falta algo. Verlo», with nothing ticked. So the screen really starts with nothing to copy and nothing to remove. Accepting the offer for a game clears its `as_is`.

**Choosing from the table.** Ticking a row of «Solo en la biblioteca» is a lasting choice: «Llevar a Mi Anbernic». Unticking a row of «Por copiar» only leaves it out of this copy; «No llevarlo más» is in its menu. The library's multiple selection and context menu get «Llevar a…» with the devices.

**V22. What of each game goes.** Device in B2, then system and game in B3, over these parts:

| Part | «Normal» at the start | Note |
|---|---|---|
| `updates` | Yes, only the newest | «Solo la última» or «todas» |
| `dlc` | Yes | |
| `demo` | No | |
| `mods` | No | |
| `cheats` | No | |
| `art` | Yes, in the frontend's place | |
| `extras:soundtrack`, `extras:manuals`, `extras:artwork`, `extras:videos`, `extras:themes`, `extras:guides` | No | One tick for all of `extras` that opens into them |
| `extras:user:<name>`, `extras:root` | No | The user's own categories and the files directly in `Extras/`. «Otras categorías tuyas» for device and system, each by name in a game. The general tick includes them |
| `saves` | Cannot be chosen yet | «Llegará con las partidas» |

The base always goes with its discs and tracks; whether the game goes is V21, and is not a part.

`resolve(rules, device, system, game, part) -> Resolved { take, from }` (**new**, pure) returns the value **and where it comes from**. The interface always shows both, as in «No, como en PS2». «Volver a lo de PS2» deletes the row, so nothing is stored for what is inherited. Changing the value of the device never touches the exceptions, which are counted and listed: «12 juegos y 1 sistema con su propia elección». Exceptions are rules on parts or items, and an explicit «este no». A pick is not one, or the count would be the whole card from the first day.

An extras category marked `sync: Some(true)` or `Some(false)` in its own file wins over the device and the system, and loses to the game. `None` means «like the device». Names are matched as `sync_for` does.

**V23. Single items** (B3). Inside an opened game each update, DLC, mod or extra has its own tick (`device_item_rules`). A new DLC that arrives later follows the general rule. If a chosen item disappears from the library, the choice is kept and shown as «ya no está en la biblioteca».

**V24. What the console cannot use is explained, not hidden.** The plan asks `translate` with `TranslateScope::Full` and the emulator of the device, and follows its answer.

- `NotSupported`: the option stays visible with its reason and copies nothing: «Este dispositivo no usa mods en SNES. No se copiarán».
- `InstallInEmulator`: the translator keeps the file in the library, and so does the copy: «Se instala dentro del emulador. Se queda en la biblioteca». Beside the game it would do nothing, and could show up as another game. It is never counted as missing. An explicit option can put these files in a folder the user picks **outside** the ROM folders, to install them by hand.
- `Destination::EmulatorData`: mods and cheats need the emulator's own folder. It is asked for only when the user turns such a part on. Without a known and reachable one, the part shows a dash and «No sabemos dónde guarda sus datos este emulador» [Elegir carpeta], and takes no space in the total. On Android no emulator is assumed where the profile has no confirmed one.

**V25. Space before anything else.** The bar shows what is used now, what will be added and what will be left. The figure on screen and the check before copying are the **same function** (`device_space_needed`, **new**): sizes rounded up to whole blocks (`cluster_size`), new folders, art, lists, temporaries, the reserve (`SPACE_RESERVE`), and for each version change the larger of its two orders (V30). It counts the whole group before the first journal, and what is left of it before each one. `check_space` of organising is not enough: it adds 1 % to the plain bytes and looks at one journal.

If it does not fit, the button to copy is disabled and the text says how much is missing and what takes the most. If the free space is unknown it says so, and copying asks first. What will pass to the computer (V33) is checked against the computer's disk in the same way.

**V26. Templates are starting points** (B3). «Mínimo» (only the game; saves when block 5 arrives), «Completo» (everything the console can use) and «Poca tarjeta» (the game and its newest update, no art except the cover) are built in. The user can save their own. Applying one copies its values and shows first what changes; it is not a link, so editing a template later changes no device. A template never changes which games go, and says so. Exceptions are kept unless the user ticks «quitar también las excepciones».

**V27. One version of each game.** With several revisions in the library, the one that goes is the default the user chose (`revision_default`), or the newest without one. V31 can change it.

## 7. Copying to the device (tandas C1 and C2)

**V28. One plan, the same one that is shown and applied.** `plan_sync` (**new**, `devices/plan.rs`) builds one `OrganizePlan` per library location and storage from the rows, as `plan_leg` does for moves: mode `TransferMode::Copy`, `OnTaken::Refuse`, and a list of exact files. It names its target storage. All its journals share one group (`new_group_id`), so the history shows one job and undoes it whole. The plan is made again if the device, the library or the choice changed since it was shown.

Every path in it is relative to the storage, and the builder refuses one that leaves it, that is a save, a licence or a BIOS file, or whose type the plan does not know. A folder game is planned from a fresh listing, never from stored rows.

What each game brings:

- Its files, placed by `translate` for the device's emulator, in the folder of V18.
- A container the frontend does not open is extracted while copying (`Transfer::Extract`). There is no other conversion: Coverly does not make CHD.
- Its art, from `chosen_art` through `process_image`, at the size and place of the slot. The art of updates and DLC goes only if the profile has `child_art`.
- Its entry in the frontend's list, with `merge`. Entries are added only for games that finished copying.

**Art and lists do not replace what the user has.** A picture is written only where the slot is empty, or where the file is byte for byte what Coverly left. Any other stays, and the preview counts it: «6 ya tienen otra carátula. Se quedan como están». A list is edited entry by entry, on the file as it is at that moment.

**New journal kind, `JobKind::Device`.** It is used for every journal of the group. An older Coverly does not know it and refuses to undo it, which is what we want: its undo trusts size and date (§2). `JournalTag` gets `device` (**new**), with the device and storage ids and the nickname.

**A device group is kept whole while any of these is true:** it is among the newest 10 device jobs, it is younger than 90 days, it is paused, or its `devices-kept` folder has files. Its backups of lists and pictures live as long as it does. `prune_jobs_at` changes to decide by all the members of a group.

**V29. What was removed on the console is not copied back unasked.** It rests on the last complete read, not on who put the game there. A picked game that was present and is missing at the next complete read, on a card recognised without a question, goes to `device_held` and shows as «Lo quitaste de {dispositivo}», with «Volver a copiarlo» and «No llevarlo más». «Quitar» from Coverly writes «este no» in the same transaction, and its undo takes it back.

**V30. Changing a version** (C2). «Otra versión» and «Mismo juego, otro formato» start at **leave both as they are**. If the user picks the library's, first the library's file is read whole and its checksum kept, and every reason to refuse the new file is looked at (name taken, over 4 GB, licence inside, format). Then:

- **If both fit,** the new one is copied under its temporary name and verified, the old one is set aside (V33), and the new one is renamed into place. The console never lacks the game.
- **If they do not,** the old one is set aside first and the preview says so: «No caben los dos a la vez. Durante la copia, el juego no estará en la tarjeta».

If the copy fails with the card still there, the old one is put back and it is reported. If the card leaves in the middle, the game appears as «Falta terminar», with «Continuar» and «Deshacer». If there is no room even so, that game is skipped with its old version in place.

The new entry in the game list takes the favourite, the play count and the last played of the old one. A change of format warns that some consoles name the save after the whole file name, so an existing save could stop appearing. Coverly does not rename saves before block 5.

**V31. RetroAchievements, optional and off** (C2). With «Preferir la versión compatible con RetroAchievements», when a game has several versions in the library and one is known to be compatible, that one goes. It uses only what is already known (`game_achievements.compatible`); it downloads nothing and hashes nothing. With no information, or if the user chose a version by hand for that game, V27 applies. The preview names each game this changes.

**V32. Small rules that avoid a half-done copy.**

- One damaged or missing file does not stop the rest: it is listed at the end with its reason.
- A name already taken on the card is never overwritten. It is shown as a conflict.
- Every copied file is verified as organising does, and its size, date and checksum are stored in `device_left`.
- Very large jobs ask the existing question (`large_transfer`, `LargeConfirm`).
- At the end it says «Ya puedes expulsar la tarjeta» only after everything is written. Coverly does not eject it by itself. If the profile has a step to do on the console, from a confirmed source, it follows. On Knulli: «En la consola, elige «Update gamelists» para ver los juegos nuevos» (dossier §5.3).

### Order of a job

1. Check identity, space for the whole group, and that the plan is still valid.
2. Copy the new games, system by system.
3. Version changes, one game at a time (V30).
4. Art and game lists.
5. Read again only the touched folders, and store the result and the new sample.

Removals never belong to this job (§8.1).

## 8. Removing, interruptions and surprises

### 8.1 Removing

**V33. Removing is a separate action, with its own confirmation, and never loses the only copy.** The main button never removes. «Quitar de {dispositivo}…» (C2) lists the games and their space, and can be undone.

What happens to each file is decided right then, with both files read whole:

| The file on the card | What is done |
|---|---|
| The library has the same bytes, now, in a connected location, and it is another file (V9) | Removed. The journal notes where the library's is, and undo copies it back from there |
| It is one of the game's own files (ROM, disc, update, DLC), and the library has not the same bytes or could not be checked | Moved to the computer with a verified copy |
| Anything else beside it: saves, states, licences, unknown files | Stays, and is listed |

- The confirmation says it with three counts: «48 están iguales en tu biblioteca. De 2 guardamos una copia en este ordenador (900 MB). 1 de ellos es la única copia que conocemos». What is not proved counts with the only copies, with its reason: the library's disk is not connected, the file is gone, the bytes differ, or the pair was made by hand.
- **Folder games** (DOS, PC ports, engines) write their saves with any name inside their own folder. If one has files Coverly did not leave there and does not find in the library, the default is **not to remove it**: «Esta carpeta tiene 3 archivos que no conocemos. Pueden ser tus partidas». The user can keep it, or remove only what is known.
- Saves are recognised with `is_save_suffix`, which includes states, plus the game's `Saves/` folder and the `saves` and `states` places. The text does not promise that every save was recognised: «Lo que Coverly no reconoce se queda en la tarjeta».
- A file that another game on the card also uses stays.
- The picture Coverly left goes too, if its bytes are still the same. The game's entry in the list is taken out with `remove_games` and kept for the undo.
- Un-choosing a game never removes it: it shows as «Ya no lo has elegido» and can be selected for removal. Removing a game from the library never removes it from a device, and the reverse.
- If the computer has no room for what must be kept, those games are not removed, and the text says so.

**What is kept on the computer** goes to `devices-kept/<device>/<job>` inside Coverly's data folder (**new**), with a `manifest.json` beside it: device, card, original place, checksum, game, list entry, and whether another copy is known. Putting a file back needs only the manifest, not the journal. The folder never empties by itself. Settings shows what it takes and has «Vaciar…», which lists apart the games with no other known copy and asks about them separately. It refuses while the job is paused.

### 8.2 Interruptions

**V34. A job that stops waits for the user.** If the card leaves, the job pauses at once and says what was copied. It never continues by itself on reconnection: it shows «Continuar» and «Deshacer». The unfinished file has its temporary name and is redone. If the card is full, the job pauses with the same options. Continuing and undoing go through `resolve_storage` (V8), so another card with the same games makes Coverly ask, never act.

**Undoing a copy reads each file whole before deleting it** and compares it with the checksum stored when it was copied. It also reads the library's file:

- Other bytes: the file stays and is listed. It may be the user's own.
- The library no longer has the same bytes: the copy stays, with «Es la única copia».
- The game list is edited entry by entry, taking out only the entries Coverly added. The whole file is never restored over one that changed. What could not be edited is reported.

**The card returns at another path** (`/Volumes/SD 1`, another drive letter). After `resolve_storage` answers, `rebase_device_job` (**new**) moves the group to the new path:

1. It writes a small record beside the journals: storage, old path, new path.
2. It rewrites each journal of the group, whether the card is its root or its source, and its plan, tag and disks. Each file is replaced in one step, and doing it twice changes nothing.
3. It deletes the record.

A record found at the next start is finished first. A job does not run while its plan and its journal name different places. Neither path may be inside the other.

If the right card cannot be confirmed for undoing a removal, the user can still put the files back on the card they name, without overwriting, or «Guardar en otra carpeta».

### 8.3 Surprises

| What happened | What Coverly does |
|---|---|
| The card was changed outside Coverly | The next read finds it: added, missing and changed files. Nothing is copied over a changed one without asking |
| Many games are missing at once: 20 % or more of the last read of that storage, with a minimum of 10, or a system folder that had 10 or more and now has none | Stops before drawing conclusions: «Faltan 340 de los 900 juegos que había. ¿Los quitaste tú?». Until answered nothing is held and nothing copied |
| The card is another one, in the same slot | V7: it is not taken as the first |
| The card was formatted | Usually it has a new id, so it is unknown. «Es la tarjeta de Mi Anbernic, la formateé» links it, keeping the choice and dropping the old read |
| Another program is writing | The files that differ from the plan are left out and listed |
| The card is read-only (lock tab, damaged) | It compares; copying is disabled with the reason |
| The console and Coverly changed the same game list | Edited entry by entry on the current file, with a backup |
| A symbolic link in the way | Refused, as moves do today |
| The library location is disconnected | Its games show the last known state and are left out of the copy: «En un disco sin conectar» |
| The device's other card is not connected | Its games show «En la otra tarjeta, sin conectar» and are never offered for copying (V42) |

### 8.4 Limits of the card

- **4 GB per file on FAT32.** `file_system_is_fat32` decides, and each larger file is refused before starting, with its name. It suggests exFAT only when the profile says that firmware reads it; Onion asks for FAT32 ([Onion, "Fresh install"](https://github.com/OnionUI/Onion/blob/main/website/docs/02-installation/01-fresh-install.mdx), read 2026-12-22).
- **Names.** The characters FAT and exFAT do not accept are replaced by `safe_file_name`, and two names that differ only in case count as the same (`name_key`). A track named inside a `.cue` is never renamed: that game is refused with the reason.
- **Files per folder.** `fat_dir_slots` limits a FAT32 folder, as when organising.
- **macOS companions** (`._*`) that a copy creates are cleaned with `clean_apple_doubles`.
- **ext4 cards.** macOS and Windows do not mount them. Coverly explains it and suggests no driver.

### 8.5 Licences, keys and BIOS

**V35. They never travel by themselves.** Files recognised by name (`prod.keys`, `.rap`, `.tik`, `.zrif`…) are not read, copied, moved or compared. The preview counts them: «2 archivos de licencia se quedan en la biblioteca. Cópialos tú si tu consola los necesita».

- For devices the name rule is stricter than `is_key_material`: `never_travels` (**new**) also catches copies and added endings, such as `prod (1).keys`, `prod.keys.bak` and `prod.keys.txt`.
- Only file types the plan knows are copied. An unknown file, such as a text that holds a zRIF, is never opened to find out; it stays.
- **Archives.** Every name listed inside is checked when planning and again when extracting. An archive that would travel whole and has a licence inside is not copied, with the reason. One that is extracted leaves that entry out and says so.
- Content that carries its ticket inside its own file is copied unchanged, and Coverly does not look for it.
- A game folder that contains them is copied file by file without them. BIOS files are left out the same way, by the rule organising uses (`LeftReason::Bios`).
- On the device they are neither listed nor touched, and removing a game leaves them in place. The same rule applies when bringing a game back (V36).

## 9. Bringing back, both ways, several devices (tanda D)

### 9.1 From the device to the library

**V36. It is the import that already exists,** started from the comparison with the chosen games: `preset` in copy mode, `OrganizeOptions::only` with their paths, `check_source` and the duplicates check. The device keeps its files. The user sees which library location each game goes to, by the library's rules. Then the pair is linked, and shows «Al día, comprobado» because the copy was read whole.

Today that import takes saves along with their ROM. It gets an option, `OrganizeOptions.leave_saves` (**new**), that takes saves and states out of the companions and counts them as left. The preview says «Su partida se queda en Mi Anbernic». Licences stay by V35. A game with `odd_sheet` is not imported.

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
| Another picture in the slot | Leave it; use the library's |

An answer can be used for all of the same kind («Hacer lo mismo con los otros 14»), always visible in the preview before anything runs. There is no mirror mode: no option makes one side equal to the other by deleting.

**Both ways** is one preview with two lists, «Se copiará a Mi Anbernic» and «Se traerá a la biblioteca», run as two jobs in that order, each with its own undo.

### 9.3 Several devices, and devices with several cards

- The «Dispositivos» section of the start screen shows each device with its state, how much is pending and its space.
- «Ver todos» opens one table by game with a column per device, from what is stored, with no card connected. Each column says when it was last read.
- The library gets the filter «En {dispositivo}» and «En ningún dispositivo», and the game sheet a line «Está en Mi Anbernic y Mi Ayaneo».
- Two connected devices have a plan and a job each. Jobs run one after another, as today.
- Copying one device's choice to another shows the differences first, as with a template.

**V42. Each firmware has its own rule for two cards** (dossier §8), stored in the profile. «Añadir otra tarjeta» is offered only where it makes sense.

| Firmware | Rule | What Coverly does |
|---|---|---|
| muOS | ROMs of all cards are shown together. Each `MUOS/<x>` folder is taken whole from the second card if it exists there, even if empty | From C1 on, it never creates a missing `MUOS/<x>` folder without asking. On a second card it would hide the one on the first. The default is to copy the games without art and say why. With only one card connected, it says that the other may have the art that is shown |
| Knulli | One card at a time, each complete | A second card is another device. «Añadir otra tarjeta» is not offered |
| Anbernic stock | Not confirmed (§16.2) | One storage until Miguel's check answers |
| ES-DE and RetroArch on Android | One folder of ROMs, and the app's data elsewhere | Two places of one device (V18) |

With several storages:

- A new game goes to the storage that already has its system. If both or neither have it, the user picks.
- A game last seen on a card that is not connected is «En la otra tarjeta, sin conectar»: not missing, not pending.
- A game on both cards is removed from the one the user names.
- Two devices that are the two cards of one console can be joined: the picks are added together, and rules that disagree are asked about.

## 10. Place for saves (block 5)

Ready for it, with no behaviour: the roles `saves` and `states` in `device_places`, the part `saves` in the matrix with its text, a last column in the comparison that is not drawn yet, and `save_files`, which already exists.

What this block does guarantee: no plan copies, overwrites, renames or removes a file that `is_save_suffix` recognises, that is in a game's `Saves/` folder, or that is in the `saves` or `states` places. Saves with other names (memory cards, folder games) cannot be recognised by a list, so the guarantee for them is the general one of V33: what Coverly does not know, stays.

## 11. Screens (tandas A to D)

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
        BATOCERA           256 MB       Es la partición de arranque. Los
                                        juegos están en otra.
```

| State | What it shows |
|---|---|
| Empty | «Conecta la tarjeta de tu consola y compárala con tu biblioteca.» [Añadir dispositivo] |
| Not connected | Last read, still opens |
| Reading | «Leyendo… 340 de 900 juegos» in the row |
| Needs an answer | Manila tag «¿Qué tarjeta es?» and [Resolver] |
| Paused job | «Copia a medias» and [Ver] |
| No library | «Primero elige tu biblioteca», with its button |

Disks with games go first. Under the list, one line: «Si tu ordenador ofrece inicializar o formatear la tarjeta, di que no». In tanda A the column «12 por copiar» says how many games there are instead («903 juegos»).

Connecting a card only notifies and reads. It never opens a window nor copies. Importing from a disk and opening it on its own stay where they are today.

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
| It looks like the library by another route | «Esto parece tu biblioteca vista por otro camino» [Es otra carpeta] (V9) |
| It is a boot partition | «Es la partición de arranque. Los juegos están en otra» and no button |
| Its id is that of another device | «¿Es una copia de la tarjeta de Mi Anbernic?» [Es la misma] [Es una copia] (V7) |
| Already added | «Ya está añadida como Mi Anbernic» [Abrirla] |
| Seems to be a known one | «Se parece a Mi Anbernic» [Es la misma] [Es otra] |
| No permission | The system's reason and how to give it |

### 11.3 A device: compare

One table by game, not two file trees.

```
< Inicio   [icon] Mi Anbernic   muOS   Conectado      [Qué se lleva…] [...]

 [=========================######..........]  40 GB usados, 6 GB por copiar,
                                              18 GB quedarán libres

 [Por copiar 12] [Por actualizar 3] [Solo en la biblioteca 4.210]
 [Solo en Mi Anbernic 31] [Al día 856] [Otra versión 4]  Más v
 A 340 juegos les falta algo. Verlo           [Buscar…]  [Sistema v]

 [ ] Juego                 En la biblioteca  En Mi Anbernic   Qué pasará      Tamaño
 [x] Chrono Trigger        USA, zip          No está          Se copiará      3 MB
 [x] Metroid Fusion        Europa            Europa           Falta 1 DLC     8 MB
 [ ] Final Fantasy VII     3 discos, PBP     3 discos, CUE    Nada. Decidir…  1,3 GB
 [ ] Mi homebrew           No está           nes              Nada. Traer…    40 KB

 12 juegos, 6 GB.                                        [Copiar 12 juegos…]
```

At 900 the two «En…» columns move into the opened row:

```
 v [ ] Final Fantasy VII     Mismo juego, otro formato               1,3 GB
       En la biblioteca   3 discos en PBP, 1,3 GB
       En Mi Anbernic     3 discos en CUE y BIN, 2,1 GB
       (o) Dejar los dos como están
       ( ) Usar el de la biblioteca. Del otro guardamos una copia aquí.
       [Comprobar del todo]   [No son el mismo juego]
```

«Más» holds «Puede ser el mismo», «Otro formato», «Cambió en Mi Anbernic», «Lo quitaste», «Sin comprobar», «Su lista de discos no cuadra», «En la otra tarjeta» and «En un disco sin conectar». Each «Al día» row says how it is known (V13).

**In tanda A** the screen has no ticks, no space to be added and no «Qué pasará»: only the filters «Solo en la biblioteca», «Solo en Mi Anbernic», «Al día», «Otra versión», «Otro formato», «Puede ser el mismo» and «Sin comprobar», the opened row, «Comprobar del todo» and pairing by hand. «Por copiar», «Por actualizar» and the line of missing parts arrive with B2, and the copy button with C1.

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
| Which card is it? | «¿Es Mi Anbernic o Mi Ayaneo?» with one button for each, above the last known table. Nothing is read into it until then |
| Read after an answer | «Has dicho que es Mi Anbernic.» [No era esta tarjeta] [Sí, es esta] |
| Filter without results | «Ningún juego coincide» [Quitar filtros] |

### 11.4 Copy: preview, progress and end

```
Copiar a Mi Anbernic                                                  [x]

 Se copiarán 12 juegos y 9 carátulas, 6 GB. Quedarán 18 GB libres.
 3 juegos ya tienen otra carátula. Se quedan como están.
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
| Finished | «12 juegos copiados. Ya puedes expulsar la tarjeta.» [Deshacer] [Ver detalles], and the step to do on the console, if the profile has one (V32) |
| Finished with problems | «Se copiaron 11 de 12.» and the one that failed, with why and [Reintentar] |

### 11.5 What goes

```
< Mi Anbernic      Qué se lleva                       [Plantilla v]

 Se llevan  (o) Solo lo que elija   ( ) Toda la biblioteca
 Colecciones que sigue   Favoritos, Para el tren              [Cambiar…]

                 Va    Act.   DLC   Mods  Trucos Extras  Arte   Ocupa
 Mi Anbernic      -    [x]    [x]   [ ]   [ ]    [ ]     [x]    46 GB
 SNES            sí     x      x     no    no     [-]     x      1,2 GB
 PS2             [no]   x      x     [x]   no     no      x      0
 ...
 Marcado en negrita lo que cambiaste. El resto es como en Mi Anbernic.

 12 juegos y 2 sistemas con su propia elección   [Verlos]
 [================######..........]  Cabe. Quedarán 18 GB libres.
```

- An inherited value is plain text, an own one is a box. Its accessible name says it whole: «Mods en PS2: sí, elegido aquí».
- Focusing a cell shows the origin and «Volver a lo de Mi Anbernic».
- «Va» is whether the games of that system go (V21). It is not a part.
- A part the console cannot use has a dash and its reason on focus. So has one whose folder is not known, with [Elegir carpeta] (V24).
- B2 draws only the row of the device; B3 adds systems and games.
- «Extras» opens the six categories, the user's own and the loose files. «Partidas» is the last row: «Llegará con las partidas».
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
Quitar 5 juegos de Mi Anbernic                                         [x]
 Se liberan 2,1 GB. Puedes deshacerlo.
 3 están iguales en tu biblioteca.
 De 2 guardamos una copia en este ordenador (900 MB).
   1 no está en tu biblioteca: es la única copia que conocemos.
 Lo que Coverly no reconoce se queda en la tarjeta. Pueden ser partidas.
 > No se quitará 1 más: su carpeta tiene 3 archivos que no conocemos.
                                                 [Cancelar]  [Quitar 5]
```

```
Todos los dispositivos                              [Buscar…] [Sistema v]
 Juego                    Mi Anbernic          Mi Ayaneo
                          Leído hoy            Leído el 14 de dic
 Chrono Trigger           Al día               Al día
 Final Fantasy VII        Otro formato         No está
```

The «...» menu of a device has: Nombre e icono, Qué usa, Carpetas, Sistemas y emuladores, Añadir otra tarjeta (tanda D), Leer otra vez, Historial, Quitar juegos…, Olvidar este dispositivo…. The history uses `JobHistoryView` filtered by the device.

### 11.7 Texts

They live in `locales/{es,en}/ui.json` under `devices.*`, with the plural forms i18next uses. The base words:

| Spanish | English |
|---|---|
| Dispositivo | Device |
| Qué se lleva | What goes on it |
| Por copiar / Por actualizar | To copy / To update |
| Otra versión / Otro formato | Different version / Different format |
| Solo en la biblioteca / Solo en {name} | Only in the library / Only on {name} |
| Al día, comprobado / Al día, sin comprobar del todo | Up to date, checked / Up to date, not fully checked |
| Al día, según el propio archivo | Up to date, according to the file itself |
| Mismo juego y versión, sin comprobar | Same game and version, not checked |
| Igual que en la última lectura | Same as the last time it was read |
| Llevar a {name} | Take to {name} |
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

**V38. Tanda E only reads.** It lists with one request per folder, reads the 128 KiB of step 4 only for what listing does not settle, and keeps one connection. MTP dates are not reliable, so they never let a read wait. If a folder cannot be read, V11 applies.

- `DeviceFs::list` returns the entries **and how many it could not read**. It is built on `collect_objects`, because the other listing of `mtp-rs` can leave objects out without saying so ([`Storage`](https://docs.rs/mtp-rs/latest/mtp_rs/mtp/struct.Storage.html), read 2026-12-22). One unreadable object makes the read incomplete.
- Every call has a time limit. The USB device is never reset by Coverly: `mtp-rs` warns that it can leave the console unreachable until it is plugged in again ([`MtpDevice`](https://docs.rs/mtp-rs/latest/mtp_rs/mtp/struct.MtpDevice.html), read 2026-12-22).

**V39. When another program has the console,** Coverly explains and offers to retry. On macOS it is usually the system's camera service, or an open photo or transfer program. On Linux it is the file manager. Coverly closes no other program. The other obstacles have their own message, because closing programs does not solve them:

- **Linux without permission.** The user needs write access to the USB node. «Linux no deja a Coverly usar este aparato», with the steps. The `.deb` ships a rule limited to MTP interfaces that gives access to the person at the computer (`uaccess`); an AppImage cannot install it, so it shows how to.
- **Windows, slow to answer.** The dossier describes waits of several minutes. After 20 seconds: «Windows sigue esperando a la consola. Puede tardar unos minutos» [Cancelar].

`mtp-rs` may bring a second copy of the `windows` crate; the size it adds is measured before question 10 is settled. Asking macOS to release it through its own image capture service is a prototype for tanda E; ending the service is not proposed.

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

- The research has two versions of what Android does with a name already taken: refuse it, or write over it. So Coverly never sends one: it looks first, uploads with a temporary name, checks it and renames.
- **After a cut, the temporary is deleted and sent again.** Its size does not prove its content. It is kept only if it is read back whole and matches.
- MTP gives no checksum. A file checked only by its size is stored with `verified = 0`, and nothing calls it the same bytes. «Comprobar lo copiado» reads the files back; it is slow, so it is off by default.
- **Undo, removal and version changes read the file back whole** and compare the checksum before deleting or replacing it. If that cannot be done, the file stays and is listed.
- Each job is tied to the hash of the serial number, the storage and its sample. On another console it refuses, even with the same games.
- On Knulli it does not write over MTP: its documentation reports damaged file systems ([Knulli, USB](https://knulli.org/play/add-games/accessing-via-usb/), read 2026-12-22). The card is used.

**V41. No SMB, WebDAV or ADB client.** A shared folder already mounted in the system is a folder and works from tanda A, with the note that it is slower and has a weak identity. The note on weak identity matters: V7 and V9 apply to it. ADB would need Google's program, which Coverly may not redistribute, and developer mode on the console. It is only reconsidered if MTP fails in §16.2.

## 13. Command line

Everything is a dry run until `--apply`, as today. `--json` everywhere. New group `coverly device`:

| Command | Does | Tanda |
|---|---|---|
| `device list` | Devices, connected or not, last read | A |
| `device add PATH [--name N] [--profile ID] [--icon ID]` | Adds it; without a sure profile it refuses and lists the possible ones | A |
| `device set ID [--name] [--icon] [--profile] [--folder SYSTEM=NAME]` | Corrects it | A |
| `device forget ID` | Deletes it from Coverly only | A |
| `device compare ID [--status S] [--system X] [--check] [--stored]` | Reads the card and shows the table; `--check` reads whole files, `--stored` shows the last read | A |
| `device pair ID GAME LIBRARY-GAME`, `device split ID GAME` | They are, or are not, the same game | A |
| `device rules ID [--system X] [--game G] [--take PART] [--skip PART] [--inherit PART]` | Reads or changes what goes; `--system`, `--game` from B3 | B2 |
| `device template list`, `apply ID NAME`, `save ID NAME` | Templates | B3 |
| `device sync ID [--apply] [--resume JOB] [--large]` | Copies. Conflicts stay as they are; it never removes | C1 |
| `device remove ID --game G… [--apply]` | Removes; what the library does not have is copied to the computer first | C2 |
| `device import ID --game G… [--apply]` | Brings to the library | D |

Undo is the existing `coverly undo`. Exit codes are the ones in use: 2 for a wrong command, 3 for not connected. A device that needs an answer (V7, §8.3) ends with an error and says which option answers it (`--same-as ID`, `--is-copy`, `--other-folder`, `--accept-missing`); no command assumes it, and the answer is only for that command.

### App commands (new, in `src-tauri/src/devices.rs`)

Tanda A: `list_devices`, `probe_device`, `add_device`, `update_device`, `forget_device`, `read_device`, `stop_device_read`, `check_device_game`, `answer_device`, `device_comparison`, `pair_device_game`. Later: `device_rules`, `set_device_rule`, `device_space`, `device_templates`, `plan_device_sync`, `apply_device_sync`, `plan_device_removal`, `devices_overview`. Every one enters `contract.sample.json`, `contract.requests.json` and the mock (`src/ipc/mock/mockDevices.ts`, new). Card arrivals reuse `LocationMonitor`. The table travels in pages, already filtered and sorted by the core.

## 14. Errors

`DeviceError` (**new**) in the core; the texts are the interface's.

| Error | Text |
|---|---|
| `NotConnected` | «Conecta {name} para continuar.» |
| `NeedsAnswer` | The question of V7 or §8.3, with its options |
| `NotTheSame` | «Esta no es la tarjeta de {name}. No hemos escrito nada.» |
| `Incomplete` | «No pudimos leer toda la tarjeta. No hemos cambiado nada.» |
| `Changed` | «La tarjeta cambió mientras la leíamos. Vuelve a intentarlo.» |
| `IsLibrary` | «Esta carpeta es de tu biblioteca.» |
| `LooksLikeLibrary` | The question of V9 |
| `NotAllowed` | «Esta carpeta no puede ser un dispositivo.» with the reason of V9 |
| `Busy` | «{name} tiene una copia a medias. Continúala o deshazla primero.» (V44) |
| `ReadOnly` | «La tarjeta está protegida contra escritura. Mira su pestaña de bloqueo.» |
| `NoSpace` | «Faltan {size}.» |
| `NoRoomToKeep` | «Este ordenador no tiene sitio para guardar la copia. No hemos quitado {count} juegos.» |
| `PlanExpired` | The new list is shown, not an error |
| `LibraryFileMissing` | «{game} ya no está en la biblioteca como en la última lectura.» |

## 15. Performance

Targets for 12,000 games and 40,000 files. They are goals, **not measurements**; each tanda measures them and writes the figure in TRACKER.md, as `src-tauri/tests/library_scale.rs` does.

| What | Target | How |
|---|---|---|
| Open a known device, not connected | 300 ms | Stored rows, one page |
| Compare facts already in memory (`compare`) | 500 ms | Hash maps, never pairs against pairs |
| Filter, sort or search | 100 ms | In SQL, by pages |
| Read again with no changes | The two listings (V11) plus 2 s until the table is usable | Step 1; steps 3 and 4 run again in the background |
| First read | Usable after the listing; at most 1.5 GB in the background | V16 |
| Resolve what goes for everything | 200 ms | Rules once in memory, pure function |
| Change one tick | 100 ms until the new space figure | Totals per game kept in memory |
| Plan | 2 s | One query per table, not per game |
| Database after a read | 3 s | One transaction |
| Scroll | No long frames | The virtual list the library uses |

A copy of thousands of small files is limited by the safe write of each one: the [code map](../../02-research/devices-code-map.md) gives around a minute for 12,000. A card will probably be slower, and the interface shows no estimate until it has measured. Removing and undoing read files whole, so they take about as long as copying them; the confirmation says so when it is more than a few GB.

## 16. Tests

### 16.1 Without hardware

| What | How |
|---|---|
| Rules of V13, V21 and V22 | Tables of cases over the pure functions. For inheritance, also random rules checked against a simple slow version |
| Identity | `FakeResolver`: strong, weak, changed path, another card on the same mount, Windows ids. **Two weak cards with the same games:** reading, undo and continuing A with B inserted ask. **A clone with only one card connected** asks. Two new empty cards ask |
| Identity after a removal | Remove 60 of 120 games on a weak card, then undo |
| Reading | Temporary folders per frontend; a nested folder without permission inside a folder game; the volume gone in the middle; an empty listing after a full one |
| Sheets | `..`, absolute paths, links, missing tracks, two playlists that share a disc, sheets that name each other |
| Cheap evidence | A `ReadAt` that counts bytes: asserts that no card file is read whole, and the ceiling of V16. A cut CHD is not «al día» |
| Undo and same-size twins | A file replaced by another of the same size and date survives the undo and is listed. If the library's file is gone, the copy stays |
| Removing | A DOS folder with a save of an odd name stays. The same file seen by two paths is not removed |
| Held games | A game that was there before Coverly and disappears is not offered again. Nor is one removed from Coverly; undoing the removal brings it back |
| Keeping the undo | 11 fills after a version change: its journal, backups and kept files are still there |
| Game list | Copy, change the list as a console would, undo: favourites and other entries stay |
| Two cards | One of two connected: nothing of the other is pending or missing |
| Export and import | The exported file has no text of a device, not even in its free pages. A crafted file with `..` in a device path is harmless |
| Frontend tables | For every system a profile accepts, the folder is in that frontend's list, and `Absent` for those with no match. One format per gap |
| FAT32 | `set_fat32_override`; on macOS also a real FAT32 and an exFAT image, as `src-tauri/tests/move_dmg.rs` does, always in a temporary folder. Space with thousands of small files |
| Copy and undo | The tree before and after is identical, byte by byte. Journals written today can still be undone |
| Interruptions | A failure injected at each step, then continue and undo, also at another path and with a cut in the middle of the change of path. The result is always the old state, the new one or a listed «falta terminar» |
| What must never happen | One test per promise: no recognised save, licence or BIOS copied or removed, also from inside an archive; nothing outside the plan touched; no file of Coverly's left; the library's bytes intact; nothing deleted by the main button; no picture of the user replaced |
| Migration | A real v7 library opens as v8 with the same data |
| Interface | Mock with every state of §11 at 900 and 1440, both languages, light and dark, keyboard and reading names |
| Scale | 12,000 generated games against §15 |
| MTP | A fake `DeviceFs` that also refuses repeated names, changes ids between connections, cuts the upload, loses dates and **drops objects from a listing**, because the virtual device of `mtp-rs` does not reproduce all of it |

No test names, lists or opens a real disk or device.

### 16.2 Checks for Miguel's consoles

Only Miguel runs them, on a spare card or in a test folder, with a backup made first. Each tanda delivers a script with the steps, as he prefers, and that script writes only inside the folder it is given.

**After tanda A, reading only**

1. Which system does the Anbernic RG SP run, and does Coverly recognise it when the card is connected?
2. How many disks appear for its card? Does Coverly show the games one first, and the boot one without a button? Does the computer offer to initialise any of them? **Say no.**
3. How many cards does it use, and which one holds the games? With two, does it join both, or take the folders of one?
4. Is the card FAT32 or exFAT? Does the second slot read exFAT?
5. Is the saves folder where the profile says?
6. Does the Ayaneo Pocket DS have a removable card? Which folders do ES-DE or RetroArch use on it, and where is the `ES-DE` folder: on the card or inside the console?

**Before merging C1**

7. Copy one game of three systems with its cover. Do they appear, with the cover and once each?
8. A game of several discs: does it appear as one?
9. Mark a favourite on the console, copy another game, and check the favourite is still there.
10. Pull the card out in the middle of a copy. Does it say what is missing, and does «Continuar» finish?
11. Undo everything. Is the card as it was?

**Before merging C2**

12. Change the version of a game with a save. Does the save still appear?
13. Remove a game and undo it.

**Ayaneo Pocket DS over the cable, before starting E**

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
11. On Linux, does it need the permission rule of V39? Is ejecting it in the file manager enough?
12. Does macOS release it when asked through its image capture service?

## 17. Risks

| Risk | What reduces it |
|---|---|
| Losing something of the user's on the card | No deletion in the main job, files read whole before any deletion, copies of what the library does not have, undo, conflicts that start at «leave it» |
| Taking one card for another | §4, checked before each write |
| A twin card Coverly has never seen | It cannot be told apart. The preview shows what will be written, nothing taken is overwritten, and undo and removal compare the bytes of each file |
| Saying «up to date» when it is not | Each row says how it is known, and only a whole read in this connection is «comprobado» |
| Saves with names no list knows | What is unknown stays; folder games are not removed by default |
| A profile with a wrong folder | B1 before copying, small fixtures per frontend, Miguel's test |
| Losing saves when changing the format | Warning in V30; saves are not touched |
| An older Coverly opened on the same computer | It cannot open the library or undo a device job. It could still prune an old journal; the manifest in `devices-kept` is enough to put files back |
| `mtp-rs` changes or stops | One file uses it, exact version, and the card is always an alternative |
| Too much in one screen | Rare states inside «Más», one main button |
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

**A. Devices and comparison** ([plan](../plans/2026-12-22-devices-1.md))

1. Schema v8, `KNOWN_TABLES`, and nothing of devices in the export (V43).
2. The rows of devices, and what can be one (V9, V44).
3. The stricter licence rule (V35).
4. Markers and detection; fixtures per frontend.
5. Identity: sample and `resolve_storage`.
6. The listing that reports every error, and sheets that stay in their folder (V11).
7. Cheap evidence, with the byte-counting reader.
8. `compare`, pure, with the table of cases.
9. Reading, storing, and the rule of the incomplete read.
10. `coverly device list|add|set|forget|compare`.
11. App commands, contract and mock.
12. Screens 11.1, 11.2 and 11.3 without actions that write.
13. Scale test at 12,000.

*Done when* a card can be added, removed, connected again and compared, and a test proves that no byte of it changed.

**B1. Correct frontends**

1. The ROM folder table, and the art folder table apart (V18).
2. Art and lists in another root.
3. Knulli apart (V19). Formats and playlists (V20).
4. The offer to move misplaced covers, with undo.

*Done when* every system of every profile has a folder that frontend knows, or a reason.

**B2. Choose, simple**

1. `device_picks`, `device_rules` for the device, followed collections; the first time with `as_is`.
2. `resolve`, with its random test already for three levels.
3. `device_space_needed`.
4. `coverly device rules`.
5. Counters «Por copiar» and «Por actualizar», «Llevar a…», and 11.5 with the row of the device only.

*Done when* the space figure matches a real copy within 1 %.

**C1. Copy**

1. `MasterGame` from library rows, compared in tests with the one from the survey.
2. `JobKind::Device`, its tag, how long a group is kept, and the undo that reads whole.
3. `plan_sync`; what is left out: licences (also inside archives), saves, BIOS, unknown types.
4. Copy, `device_left`, `device_held`, new read of the touched folders.
5. Art and game lists, entry by entry.
6. Continue and undo at another path (`rebase_device_job`).
7. `coverly device sync`.
8. Screen 11.4, history.
9. Failures injected at each step; disk images on macOS.

*Done when* every promise of §16.1 about copying has its test and Miguel has passed the second list of §16.2. Nothing here removes or replaces a file of the user's.

**B3. Choose, in detail.** 1. System and game levels. 2. Single items. 3. Templates. 4. `coverly device template`. 5. The full matrix of 11.5 and the block in the game sheet.

*Done when* each value says where it comes from.

**C2. Change and remove**

1. `devices-kept`, its manifest, putting back, emptying.
2. Removing, with its three outcomes (V33), and its undo.
3. Changing versions and «falta terminar» (V30).
4. RetroAchievements rule.
5. `coverly device remove`, screen 11.6.
6. Failures injected at each step.

*Done when* no test finds a way to lose the only copy, and Miguel has passed the third list.

**D. Bring back, both ways, several devices and cards**

1. Import of chosen games, `leave_saves`, and linking.
2. Conflicts and «hacer lo mismo con los otros».
3. Both ways in one preview.
4. Second card and joining two devices (V42).
5. Overview, library filter, game sheet.
6. `coverly device import`.
7. Devices in the library export, with its tick (V43).

*Done when* a game made only on one console reaches the other through the library, with no file lost in any conflict.

**E. Android, reading.** 1. The last list of §16.2 with a script. 2. Approval of the dependency, with its measured size. 3. `DeviceFs`, the fake one and the real one. 4. Identity. 5. Connection screens and permissions. 6. Reading and comparing.

**F. Android, writing.** 1. The record of steps. 2. Upload, rename, recover. 3. Undo. 4. Remove and change versions. 5. The cut tests over the fake device. 6. Miguel's test in a folder made for it.

## 20. Questions for Miguel

In Spanish because they are for him. Each says what is done if there is no answer.

1. **¿Copiar otra vez un juego que borraste en la consola?** Si no dices nada: no, te lo enseña y tú decides.
2. **Al quitar un juego de la tarjeta, ¿guardamos una copia en el ordenador aunque ya esté igual en tu biblioteca?** Si no dices nada: no. Si está igual, lo comprobamos entero y se quita sin ocupar más sitio. Si no está igual, siempre guardamos una copia.
3. **¿Podemos dejar un archivo pequeño en la tarjeta para reconocerla mejor?** Si no dices nada: no, no dejamos nada nuestro. La reconocemos por lo que contiene, y si dos tarjetas se parecen mucho, te preguntamos.
4. **Al conectar una tarjeta, ¿solo avisar y leer?** Si no dices nada: sí. Nunca copia sola.
5. **¿Qué viene elegido al añadir una consola?** Si no dices nada: lo que ya está en los dos sitios, tal como está. Si a alguno le falta una actualización o la carátula, te lo ofrecemos aparte.
6. **¿Desde cuántos juegos desaparecidos paramos a preguntarte?** Si no dices nada: el 20 %, y al menos 10 juegos.
7. **¿Movemos las carátulas que Coverly dejó en una carpeta equivocada en ES-DE y muOS?** Si no dices nada: te lo ofrecemos y se puede deshacer, pero no se hace solo.
8. **Si hay varias versiones de un juego, ¿preferir la que funciona con RetroAchievements?** Si no dices nada: apagado. Se enciende por consola.
9. **¿Seguimos este orden: tarjetas de Anbernic, muOS y Knulli, y después ES-DE y RetroArch en Android?** Si no dices nada: sí.
10. **Para conectar Android con el cable hace falta una pieza nueva, gratuita y mantenida por una sola persona. ¿La aceptas?** Si no dices nada: no se añade, y se usa la tarjeta en el ordenador.
11. **¿Puedes hacer las pruebas de tus dos consolas (§16.2)?** Sin las de la Ayaneo no empezamos con el cable. ¿Qué sistema lleva tu Anbernic, el de fábrica u otro? ¿Y dónde tiene la Ayaneo la carpeta `ES-DE`?
12. **¿Qué se copia de cada juego nuevo al principio?** Si no dices nada: el juego, su última actualización, sus DLC y la carátula. Sin mods, trucos ni extras.
13. **Las actualizaciones y DLC de 3DS, Switch, Wii U, Vita y PS3 se instalan dentro del emulador. ¿Las copiamos a una carpeta aparte para que las instales tú?** Si no dices nada: no, se quedan en la biblioteca.
14. **¿Primero copiar juegos, y después cambiar versiones y quitar?** Si no dices nada: sí. Así puedes usarlo antes, y lo que borra se revisa aparte.

BIOS and licence files are not a question: the rule in TODO.md is that they never travel by themselves.

## 21. Reviews of this spec

**First pass,** by the same author:

| Found | Changed |
|---|---|
| Storing the start-of-file evidence in `games.content_key` would make `sync` join two different games as one that moved | Own table, `file_evidence` (§2) |
| A collection could bring a game of a system the user had said no to | The system's «no» wins (V21) |
| «Continuar» was promised for a card that returns at another path, which the code cannot do today | Work of tanda C1 (V34) |
| Setting old versions aside on the card itself frees nothing | They go to the computer (V33) |
| «Many games are missing» with 3 games on the card would ask every time | A minimum of 10 (§8.3) |
| Copying a game folder whole would take saves and licences | A list of exact files (V28, V35) |

**Independent review,** two reviewers, on safety and on use. Each finding was checked against the merged code before changing anything. All of them were real; the changes are in the decisions named.

| Subject | Changed |
|---|---|
| Twin and cloned cards, empty cards, evidence destroyed by a removal, a mistake that becomes the reference | V7, V8 |
| Saying «al día» from size and date, or from a header | V12, V13 |
| Undo that trusts size and date | V34, `JobKind::Device` |
| Saves with odd names, folder games | V33, §10 |
| How long the undo and the kept files last | V28, V33 |
| Card at another path during a removal | V34 |
| Reads that hide errors, sheets that name other paths | V11 |
| Writing over MTP by size | V38, V40 |
| Replacing the user's pictures and lists | V28, V34 |
| Licences inside archives and with other names | V35 |
| The library seen by another route | V9 |
| The only-copy warning, the order of a version change, the space check | V25, V30, V33 |
| Two cards | V2, V42 |
| Private data in the sample and the export; crafted imports | V7, V43 |
| Forgetting a device with work pending | V44 |
| Folders, art roots, formats, detection | V5, V18, V20 |
| What the first screen shows, how to choose, what counts as an exception | V17, V21, V22 |
| Updates that install in the emulator, mods without a place | V24 |
| Size of the tandas | §1, §19 |

Parts of the proposed fixes that were not taken, with the reason:

- **Storing the sample as salted hashes of path, size and date.** The date needs a tolerance (FAT), which a hash does not allow. Limited to recognised games, the sample holds the same names `device_files` already has. The leak is closed by not exporting it (V43).
- **Refusing any folder inside the home folder.** It would forbid a normal folder such as `~/Tarjetas/RG`, which V41 needs. The home folder itself, and what holds it, are refused.
- **Storing device paths in journals as storage and relative path.** `Writer` and the undo work with absolute paths, and changing them would touch the code #83 has just made safe. The other option the review gave, a change of path that can be repeated, is the one in V34.
- **Scoring by a weight for each file.** Files that no other storage has go first into the sample, and a lead of 20 points is required. That gives the same protection with a rule that can be explained.

Not settled here, to be proven in its tanda: whether the content sample is enough for cards whose games change a lot, the real cost of the first read on a slow card, and all of §16.2.
