# Block 4 (devices): map of the existing code

Research note. Date of reading: 2026-12-22. No code was built or run, and no device was opened.

## 1. What was read

| Ref | Commit | What it is |
|---|---|---|
| `origin/main` | `dd1957ab` | Base of both branches |
| `origin/fix/storage-safety` | `80a82ea3` | [PR #83](https://github.com/MAECLY/coverly-roms/pull/83), open: storage safety, library schema v6 |
| `origin/feat/sources-2` | `3079f085` | [PR #84](https://github.com/MAECLY/coverly-roms/pull/84), open: sources, title ids, library schema v7 |

Paths are relative to the repo; `core/` means `crates/coverly-core/src/`. Line numbers are from #83 unless marked (84), and will move when the branches merge. An in-memory three-way merge of #83 and #84 has no text conflict in the 12 files both change; the result was **not compiled**.

External facts are in section 9, with URLs. Statements marked *(design)* are recommendations, not facts.

## 2. Summary

1. **There is no MTP or adb code** in the crates, the app or the UI.
2. **A device with a path (SD card, folder) can reuse almost everything**: planner, writer, journal, undo, resume, disk identity and space checks. The best model is `plan_leg` in `core/library/moves.rs`, which builds an `OrganizePlan` directly from library rows.
3. **An MTP device cannot use the writer, journal or undo as they are.** They need absolute paths, `canonicalize`, exclusive create, temp file plus rename, `fsync` and inodes.
4. **The pure pieces work for both**: emulator translation, game folder rules, collections, gamelist merge, image conversion, stream hashing, console readers over `ReadAt`.
5. **Do not convert the whole core to a virtual file system** *(design)*. Put a small file-access trait at the device edge, and leave the library side on `std::fs`.
6. **Main gap: content identity is only partly stored.** `games.title_id` and `games.content_key` exist but nothing fills them. `files.crc32` is filled only when the user runs a library check. #84 reads title ids, but keeps them in the disposable cache, keyed by absolute path.
7. **Two things to settle first**: the ES-DE and muOS art templates use `{system_id}` where the frontend's own folder name is needed (TODO section 6), and the meaning of an unset extras sync mark.

## 3. Piece by piece

Reuse: **Yes** = as is; **Partly** = an inner part, or after a small change; **Path only** = SD/folder devices, not MTP; **No** = a new piece is needed.

### 3.1 Volumes and locations

| Piece | Where | Reuse | What MTP breaks |
|---|---|---|---|
| Volume identity | `core/volumes/mod.rs`: `VolumeIdentity{id, weak, mount, label}`, `volume_identity` | Path only | Needs a mount and a volume UUID. Without a UUID the id is weak: `path:<mount>` |
| `VolumeResolver` | same file, 381: `mounted()`, `identity(&Path)`, `space(&Path)`; `testing::FakeResolver` | Path only; the trait-plus-fake pattern is reusable | All methods take or return paths |
| Mount watcher | `core/volumes/watch.rs`: `MountWatcher` | Path only | An MTP device causes no mount event. It needs USB hot-plug |
| Free space | `core/volumes/mod.rs`: `disk_space` | Path only | Space comes from the MTP storage info |
| Locations | `core/library/roots.rs`: `RootState`, `resolve`, `candidates`, `sample_counts` | Partly: state names and content sampling | Rows are `volume_id` + `rel_path` on a mounted disk |
| Location monitor | `src-tauri/src/locations.rs`: `LocationMonitor` | Pattern only | Watches mounts |

*(design)* **A device must not be a row of `roots`.** Its games would count as library games, duplicates, storage and collection members, and the "one location per disk" rule would apply. `check_source` in `core/library/import.rs` also refuses to import from a location. Use separate tables and a typed identity (kind, device id, storage id), never an invented path.

### 3.2 Profiles

| Piece | Where | Reuse | Notes |
|---|---|---|---|
| `Profile` | `core/profiles/mod.rs` 247 | Yes | Pure data: folders, art slots, disc layout, accepted containers |
| Detection | `core/profiles/detect.rs`: `detect` 33 | Partly, small change | Reads only names of shallow folders through `std::fs`. It needs just a "list names" function, so it is the easiest port |
| `fit_to_root` | `core/profiles/fit.rs` | Path only | Same reason |
| Templates | `core/profiles/template.rs`: `render` | Yes | Pure; gives a `PathBuf` that must be relative for a device |

Markers exist for Anbernic stock, Onion, muOS, MinUI, ES-DE, Batocera-style gamelists and RetroArch thumbnails. Gaps:

- No field for the saves folder, a maximum file size, or accepted ROM formats (only containers).
- Nothing separates Knulli from Batocera, and nothing detects Android frontends beyond ES-DE and RetroArch folders.
- **Template bug:** (84) `core/profiles/builtin.rs` 605-686 writes `MUOS/info/catalogue/{system_id}/...` and `downloaded_media/{system_id}/...`. A sync would put art where the frontend does not look.

### 3.3 Game folders, extras and selection

| Piece | Where | Reuse | Notes |
|---|---|---|---|
| Fixed folders | `core/game_folder.rs`: `FixedFolder`, `classify_listing` 117 | Yes | Works on a list of entries; opens nothing |
| Extras sync mark | `core/extras/mod.rs`: `CategoryMeta.sync: Option<bool>`, `sync_for` 404 | Partly | Sent over IPC (`src-tauri/src/library/extras.rs` 306, `src/ipc/types.ts` 2586). No screen shows it and no code acts on it |
| Extras index | `core/extras/index.rs`: `read_index`, `list` | Yes, library side | Capped at 10,000 entries and depth 4 |
| Size per part | `core/library/sizes.rs`: `Part`, `measure`, `game_parts` 351 | Yes | Gives "how much will it take". No saves part; extras are not split by category |
| Collections | `core/library/collections/evaluate.rs`: `members_of` | Yes | Database only. A natural way to choose what to take |
| Collection export | `core/library/collections/exchange.rs`: `write_esde`, `write_lpl` | Partly | Text export is reusable; the paths must be the device's |

The mark is one per game category for the whole library. It cannot express the inherited device, system and game selection that TODO section 4 asks for. Keep it as a default and store the selection per device *(design)*.

### 3.4 Content identity

| Piece | Where | Reuse | Notes |
|---|---|---|---|
| Stream hash | `core/identify/hash.rs`: `hash_stream<R: Read>` 380 | Yes | Works on any reader. `hash_rom_mode` opens a path |
| Random reads | `core/identify/sniff.rs`: `ReadAt` 35 | Yes | Can sit on an MTP partial read |
| Console readers | `core/consoles/mod.rs`: `identify` 587, `Budgeted` | Yes | Capped at 4 MiB and 16 seeks, which suits a slow link |
| Title ids (84) | `core/identify/title_ids.rs`: `read_title_ids(path, ...)` | Partly | Must accept a reader. Cache key is system + absolute path + size + mtime |
| Byte-reader seam | `core/dedupe/keys.rs`: `FileBytes` 282 | Partly | Already abstracts opening, but takes `&Path` |
| Matching ladder | `core/library/collections/exchange.rs`: `match_items` | Pattern | id, content key, CRC + size, path, system + path, stem, title. Good template for comparing |

What is stored today:

- `core/library/snapshot.rs` 329 always sets `title_id: None, content_key: None`. No other code fills those columns.
- `core/library/check.rs` 736 writes `files.crc32` during a check. A later scan keeps it while size and mtime do not change.
- So an unchecked library can be compared only by path, name, size and time. "Different version" needs a stored identity with a size and time stamp.

### 3.5 Translation, planning and import

| Piece | Where | Reuse | What MTP breaks |
|---|---|---|---|
| Emulator translation | `core/translate/mod.rs`: `translate` 532 | Yes | Pure. The doc of `TranslateScope::Full` already names sync |
| `MasterGame` builder | `core/organize/translate_plan.rs` 461 | Partly | The only builder starts from a path survey. One from library rows is needed |
| Plan model | `core/organize/plan.rs`: `OrganizePlan` 1325 | Path only | Absolute `source_root` and `target_root` |
| Library to disk | `core/library/moves.rs`: `plan_move` 699, `plan_leg` 785, `check_place` 945 | Path only; **best model** | `fs::metadata`, folder walks, FAT32 check |
| Apply | `core/organize/apply.rs`: `apply_organize` 316, `check_space` 872 | Path only | Uses `Writer`; anchors the target by device number |
| Device to library | `core/library/import.rs`: `preset` 219, `claim_import` 329 | Path only | It is today's import when the source is a path. For MTP, download to a local staging folder, then import |

For a path device, the plan is a copy with `on_taken: refuse`, targets from the device profile, and no library rows to move afterwards. `check_space` adds 1 % to the sizes, allows the job when free space is unknown, and does not round to clusters. That matters on a card with many small files.

### 3.6 Writing, journal, undo and resume

| Piece | Where | Reuse | What MTP breaks |
|---|---|---|---|
| `Writer` | `core/write/mod.rs` 700; `begin_with` 742, `resume` 812 | Path only | Absolute root; `ensure_within` uses `canonicalize` |
| Copy | `core/write/transfer.rs`: `copy_file` 351, `copy_dir` 394, `stream_copy` 1302 | Path only | Temp file beside the target, `fsync`, rename, full re-read to verify (over USB, a second full transfer) |
| No overwrite | `core/write/noclobber.rs` | Path only | Exclusive rename or hard link |
| Delete | `core/write/mod.rs`: `remove` 1052 | No, for games | Reads the whole file into memory and backs it up in the app data folder |
| Undo | `undo_job_with` 2354, `core/write/undo_organize.rs` | Path only | Needs a folder root, inode and mtime |
| Disk of a job | `JobDisks` 341; `core/library/job_disks.rs` | Path only; sampling rule reusable | Volume id and folder birth data |
| Resume | `earlier_copy` | Path only | Works per file, never from the middle of one |
| Trash | `core/write/trash.rs`: `TrashBackend` | Path only | Takes a path; a card may have no Trash |

**Compatibility:** an unknown `JobKind` (`core/write/mod.rs` 287) makes an older build refuse that whole journal. That is safe, but undo after a downgrade will not work.

### 3.7 Art, gamelist and archives

| Piece | Where | Reuse | Notes |
|---|---|---|---|
| Art target | `core/art/mod.rs`: `target_path` 343 | Yes | Renders a path without touching the disk |
| Art state | `resolve_art` 110 | Path only | Lists folders through `DirIndex` |
| Image conversion | `core/image/mod.rs` | Yes | In memory |
| Gamelist | `core/gamelist.rs`: `merge` 396, `remove_games` 546 | Yes | Text in, text out. `merge_into` needs a `Writer`. Only art paths are written, not names or descriptions |
| Archives | `core/archive/mod.rs`: `open_archive` 611 | Library side only | External tools need a real file |
| Extraction | `core/organize/extract.rs` | Path only | Temps go beside the target. For MTP, extract locally first, which needs a check of free space on the computer |

There is no ROM format conversion (for example CUE to CHD); only containers are extracted.

### 3.8 App, IPC, UI, CLI and database

| Piece | Where | Work for block 4 |
|---|---|---|
| Jobs | `src-tauri/src/storage.rs`: `Group`, `Leg`, `MovePlans`; `src-tauri/src/jobs/` | Model for a device job. A running job makes others fail with `job-running` |
| Jobs view | `src-tauri/src/jobs/view.rs`: `JobHistoryView` | Add the device |
| IPC | `src-tauri/src/ipc.rs`, `lib.rs` | About 190 commands, as thin wrappers. Add the new ones there |
| Contract | `src-tauri/tests/contract.rs`, `src/ipc/contract.sample.json`, `contract.requests.json`, `contract.test.ts` | Change together |
| Mock | `src/ipc/mock/mockStorage.ts`, `mockLibraryDb.ts` | Add `mockDevices.ts` and scenarios: unplugged midway, full, two alike |
| CLI | `crates/coverly-cli/src/library_storage.rs` | Pattern for `coverly device`: dry run by default, `--apply`, `--json`, `--resume` |
| Undo in CLI | `crates/coverly-cli/src/undo.rs`: `check_places` | Must also check devices |
| Library schema | `core/library/schema.rs` | v8, additive, after #83 (v6) and #84 (v7) |
| Library export | `core/library/export.rs`: `KNOWN_TABLES` 56 | New tables must be listed, or import refuses the file |

## 4. Risks found in #83 that devices must not repeat

Source: the description of PR #83 and [`docs/superpowers/specs/2026-12-22-storage-design.md`](https://github.com/MAECLY/coverly-roms/blob/fix/storage-safety/docs/superpowers/specs/2026-12-22-storage-design.md). The right column is *(design)*.

| # | What went wrong | Rule for devices |
|---|---|---|
| 1 | A journal line written before an action was taken as proof that it happened | Record intent and outcome separately. Trust only the outcome, or a check of the device |
| 2 | A twin with the same name, size and time was taken for the job's file | Name the file by what the job recorded and by its bytes |
| 3 | Undo could delete the only copy | Before deleting on either side, verify that the other copy exists now |
| 4 | Several jobs on one game, undone in any order, lost track of it | Follow the chain; a stopped undo must continue |
| 5 | Undo or resume ran on another disk | Check identity before the plan, each part, resume and undo. If in doubt, refuse |
| 6 | FAT folder numbers are the same on every card; cloned cards share a UUID | Never use a mount path or folder number as identity. Two candidates means ask |
| 7 | FAT rounds times to 2 s and may shift them by time zone | Never decide "changed" by time alone |
| 8 | A row or file already in the way | Never overwrite or merge. Skip the whole game and say so |
| 9 | One file seen twice (link, hard link, network share) | One phone or card reachable by two routes (MTP and card reader) may be one storage |
| 10 | The copies that stay were not checked | Verify the library copy before removing the one on the device |
| 11 | Some undo entry points skipped the disk check | One shared check for app, CLI, extras and art |
| 12 | Names were checked only at preview | Check again at write time and refuse if taken |
| 13 | Whole-folder copies could include licence files | Copy an explicit file list, never a folder (section 6) |
| 14 | Quarantine on the same disk frees no space | Do not count it as freed |
| 15 | Slow database work per game; re-reads may come from the system cache | Work in batches; do not present a cached re-read as proof of what is on the card |
| 16 | Journals that named no disk became impossible to undo safely | Put the device identity in the journal from the first version |
| 17 | A crash between the files and the database | Settle on open, before any scan or compare |

#83 also leaves these limits, which devices inherit: no resume if the disk returns at another path, gamelist entries do not follow a move, identical cards without identity cannot be told apart, and about 12,000 small files take around a minute.

## 5. File-access abstraction

### 5.1 Size of a full conversion

Approximate regex count over `core/` in #84, without tests:

| Measure | Count |
|---|---|
| Lines | 108,654 |
| `fs::*` calls | 536 |
| `File::open` / `OpenOptions` | 45 |
| Path probes (`exists`, `is_dir`...) | 326 |
| Inode, device or link-count uses | 49 |
| `&Path` parameters | 1,245 |

The heaviest modules are `write` (159 `fs` calls, 5,478 lines), `organize` (103; 19,406 lines) and `library` (83; 16,301 lines). These are the ones #83 has just hardened. Converting them would put that work at risk for no gain on the library side.

### 5.2 Where it should go *(design)*

A new module, `core/devices/`, with one trait used **only for the device side**:

- Relative paths with `/`, checked for `..` and invalid names.
- `list`, `stat`, `open_read` and `read_at` (feeding the existing `ReadAt`), `create`, `make_dir`, `delete`, `space`, `identity`.
- Declared capabilities: rename, move, partial read, keeps modification date, maximum file size.
- Two implementations: disk and MTP. A third, in memory, for tests with injected failures.

The closest existing model is `ListingFs` in `core/consoles/listing.rs` 39: relative paths, `list`, `meta`, `read`, `open`, with a disk and an archive implementation. `VolumeResolver` and `TrashBackend` show the trait-plus-fake style.

### 5.3 What uses it

| Step | Path device | MTP device |
|---|---|---|
| Detect profile, list, compare | Trait | Trait |
| Library to device | Existing `OrganizePlan` + `Writer` | New device writer, with its own journal entries |
| Device to library | Existing import | Download to staging, then existing import |
| Extraction, art, gamelist | Existing code | Prepare in local staging, then send |
| Undo and resume | Existing | New, using the rules in section 4 |

### 5.4 Size of the smaller route

- **No change:** `translate`, `game_folder`, collections, `gamelist::merge`, image, `hash_stream`, console readers, sizes.
- **Small change:** `detect`, `title_ids`, the `hash_rom_mode` opener, a `MasterGame` builder from rows, `JobHistoryView`, `KNOWN_TABLES`, schema v8.
- **New:** the devices module, comparison, per-device selection, MTP writer with journal and undo, USB monitor, CLI, IPC, mock and screens.

## 6. Keys and licences

- `is_key_material` in `core/consoles/mod.rs` recognises these files **by name only**; they are not read.
- `plan_leg` already refuses a game holding such files when it goes to another disk (`MoveRefusal::Licence`).
- **`list_tree` in `core/write/transfer.rs` has no such filter**, so `copy_dir` on a game folder would copy licences, saves and extras.
- *(design)* A device plan lists each file. Key and licence files are left out and shown as "stays in the library; copy it yourself". They never travel automatically, in either direction.

## 7. Suggested order *(design)*

1. Merge #83 and #84, then compile and test them together.
2. Fix the ES-DE and muOS art folders.
3. Store content identity in the library.
4. Device tables, identity, per-device selection and the trait with its disk implementation.
5. SD and folder devices, both directions, with undo.
6. MTP behind the same trait, after the owner's hardware tests.
7. Saves stay out until block 5.4. `core/dedupe/saves.rs` (`SAVE_EXTS`, `SaveIndex`) is a starting point for that.

## 8. Deleting on a device *(design)*

- Never as a side effect of a sync; always listed and confirmed.
- Check first that the library copy is present and matches.
- Do not back up large games to the computer. Undo means copying again from the library, so say that before confirming.
- On a card, a quarantine folder is possible but frees no space.

## 9. MTP facts checked for this map

These correct some usual assumptions. They come from source and documentation, **not from a device test**. Read 2026-12-22.

**Android's MTP server**, [`MtpServer.cpp`](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/mtp/MtpServer.cpp) and [`MtpUtils.cpp`](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/mtp/MtpUtils.cpp), `main` branch. Manufacturers may differ:

- An upload opens the file with `O_CREAT | O_TRUNC`, so this layer has **no exclusive create**. Whether the media database refuses an existing name earlier was not checked.
- It **does set the modification date** if the client sends one, in whole seconds. If that fails, it only logs a warning.
- It checks free space and the storage's maximum file size before accepting a file.
- If the transfer fails, it deletes the partial file.
- A move within one storage is a plain `rename()`; across storages it is copy then delete.
- There is no `fsync` in these two files: a finished upload is not proof that the data reached the storage.
- 64-bit partial read is supported.

**`mtp-rs`**, [docs, version 0.43.1](https://docs.rs/mtp-rs/latest/mtp_rs/) (the TODO cites 0.32.0):

- Offers open by serial number, hot-plug watching, ranged reads, upload, move, and rename where the device supports it.
- Uses USB directly, or WPD on Windows.
- Has a virtual device for tests without hardware, outside its version-stability promise.
- [`Storage`](https://docs.rs/mtp-rs/latest/mtp_rs/mtp/struct.Storage.html) warns that a listing can silently omit unreadable objects unless `collect_objects` is used. **A comparison must use that form**, or it may report a game as missing.
- The same page says Android answers a copy onto an existing name with OK and writes over the file without truncating it.
- [`MtpDevice`](https://docs.rs/mtp-rs/latest/mtp_rs/mtp/struct.MtpDevice.html) warns that a USB reset can leave an Android phone unusable over MTP until it is replugged. Do not reset automatically.

## 10. Not confirmed

- #83 and #84 working together.
- Behaviour of real phones, handhelds and cards.
- Whether every device gives a stable, unique serial number.
- Access to emulator data folders on Android over MTP.
- macOS, Windows and Linux permissions for MTP.
- Licence and build impact of `mtp-rs`.

## Not confirmed (research log)

- Whether #83 and #84 compile and pass tests together.
- How real phones, handhelds and cards behave: nothing was tested on hardware, and manufacturers may change Android's MTP server.
- Whether Android's media database refuses an upload onto an existing name before the file is opened with O_TRUNC.
- Whether all MTP devices give a stable, unique serial number.
- Whether emulator data folders on Android can be reached over MTP.
- MTP permissions and exclusive-access problems on macOS, Windows and Linux.
- Licence, dependency and build impact of mtp-rs; only its docs.rs pages were read.
- How to tell Knulli from Batocera, and which markers identify Android frontends other than ES-DE and RetroArch.
- Line numbers will move when #83 and #84 merge; the usage counts are regex counts and approximate.
