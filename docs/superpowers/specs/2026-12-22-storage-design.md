# Coverly ROMs — Storage: locations, sizes and moves (Design Spec, block 3.2 «Almacenamiento»)

- **Date:** 2026-12-22
- **Branch:** `feat/storage` (worktree `../coverly-roms-storage`), from `origin/main` at `b17859a1` (tandas A–D, 3.3 and the #81 security fixes merged).
- **Scope:** every open bullet of `TODO.md` §3.2, plus A.2 Q15 (audit of every location) and Q16 (duplicates across locations). **Not** 3.1 tanda 2, block 4 (sync), block 5 (saves) or item 10.
- **Reads:** `2026-12-18-library-a-design.md` (ids, backups, imports §9), `2026-12-19-library-a2-design.md` (§5.4 offline, §5.6, D36–D58, Q15, Q16), `2026-12-20-library-d-design.md` (check, integrity stamp, export), the game-folders spec (D17 licences), `docs/02-research/library-locations.md` (§3 P2, §5.2, §5.5).

## 1. Purpose

The library lives on several disks. Today a person sees a list of folders with a game count; they cannot tell what fills a disk, move a game to another one, or decide where new games go. This block adds one screen that answers «¿qué ocupa mis discos?» and lets them act on the answer, with the same guarantees as every other write in Coverly: checked first, copied, verified, journaled, undoable.

## 2. Fixed decisions (Miguel, not reopened)

- One library, several locations; disconnected locations stay listed, read-only.
- **One location per disk, like Steam.** Another folder of the same disk is *imported* into that disk's location. Libraries that already have two on one disk are respected: one notice, one offer, never merged automatically.
- Few, visible rules. The idea of Steam's storage manager, not its look.
- Removing a location never deletes files. Offline locations refuse writes.

## 3. What the code has today (verified at `b17859a1`)

| Area | Where | Today |
|---|---|---|
| Locations | `library/roots.rs` `RootStatus`, `add_root`, `add_location`, `remove_root`, `require_online`, `find_matching_location`, `check_folder` | No disk rule. `remove_root` refuses with `RootHasGames`. Main = lowest `position`; nothing changes it. |
| Volumes | `volumes/mod.rs` `volume_identity`, `VolumeIdentity { id, weak, mount, label }`, `VolumeResolver` | `uuid:` (macOS, Linux), `guid:` (Windows, mount points included), else weak `path:`. |
| Snapshot | `library/snapshot.rs` `from_scan`, `game_of`, `sync`, `sync_checked`; tables `games`, `files` | Files = ROM, discs, updates, DLC. Mods, cheats, extras and art are not recorded; `ScannedFile::version` is always `None`. Matching is inside one location. |
| Imports | `library/import.rs` `claim_import`, `reclaim_import`, `ImportLease`, `settle_interrupted`, `resumable_job`, `mark_undone`; app `ImportHook`, `resume_hook`, `note_undone`; CLI `library::note_undone` | Claim, OS lease, crash settling, undo note. `check_source` refuses a source that is a location. |
| Mover | `organize/apply.rs` `apply_organize`, `resume_organize`; `write::Writer::{move_file_indexed, move_dir}` | Cross-volume: streamed copy with CRC-32, fsync, no-clobber rename, read back, source deleted only after every file verified; pause and resume on disk full, denied or vanished volume. Name collisions get ` (2)`. |
| Free space | `organize/apply.rs` `check_space`, `user_available`, `cluster_size`, `gate`/`LargeConfirm` | Bytes available only; no disk total. |
| Duplicates | `dedupe/plan.rs` `plan_dedupe(scan, …)`, `dedupe/apply.rs` `apply_dedupe` | One root per plan. |
| Check | `library/check.rs` `run_check`, `CheckScope::Location` | Done (tanda D). |
| Audit | `audit::build_report`, `write_csv`; `AppState::export_audit`, `audit_location` | One root. |

## 4. Decisions

### Data and sizes

- **S1. A move is an import whose source is a location.** The `imports` row, its lease, its crash settling and its undo note already do what a move needs. A move sets `imports.from_root` and lists its games in `import_games`. No second mover, no second journal, no new `JobKind`.
- **S2. Parts.** Each game's size is split into `base`, `updates`, `dlc`, `demo`, `mods`, `cheats`, `extras`, `art`. `base` = ROM + disc members + licences by size only. Mods and cheats are stored apart and shown as «Mods y trucos». `Saves/` is not a part yet (block 5): its bytes fall in «otros archivos», and the screen says so.
- **S3. Measured on scan, metadata only.** The two real scan paths (`snapshot::scan_root` and the app's `sync_from_scan`) add `ScannedRoot::with_sizes(measure(…))`; `from_scan` keeps its signature. A sync without sizes leaves stored parts alone. Only the fixed folders that `fixed_counts` says are not empty are walked. Art comes from one `resolve_art` call per scan (one directory index for the location). No file content is read.
- **S4. Demos are games of their own** (`GameKind::Demo`); their bytes are the `demo` part of their own row, and totals show a Demos segment. A game's row does not add its demo's bytes, so no byte is counted twice.
- **S5. Files shared or hard-linked count once in totals.** A file with more than one hard link stores `link_key` (`dev:ino`). A game shows its full logical size; totals per location, system and library count each `link_key` once, and an art file used by several games once. When the two differ the screen says how much is shared. Unix only; on Windows links are not detected and the guide says so.
- **S6. Logical sizes** (`len`), as everywhere in the app; not allocated blocks.
- **S7. The bar** has three segments: your games (S5 total), other files (`total − free − games`, never below 0) and free. The disk's total and free bytes are stored on every scan or home refresh of a connected location, so an offline one shows its last known bar with its date. APFS volumes share their container's free space: other volumes show up as «otros archivos», and the tooltip says it.
- **S8. 12,000 games.** The table reads two SQL queries (games with their parts; totals) and is virtualised. Budget: storage view < 300 ms from the database for 12,000 games; parts add little to a scan. Measured by `storage_sizes_of_twelve_thousand` in `library_scale.rs`: in a release build with everything in the page cache, 90 ms on top of a 114 ms scan of 12,000 ROMs and 6,000 pictures (one more `stat` per picture). The first budget, < 20 %, was not met with a warm cache; on a cold external drive the reads of the scan dominate both.

### Moving

- **S9. What moves.** The *unit* is the game's folder when the game is a folder game or sits at a game folder's root: the whole folder, whatever is in it (updates, DLC, mods, extras, saves). Any other library game inside that folder moves with it and the preview names it. A loose game moves with its disc members and the companions the duplicates code already recognises (saves, patches, art slots).
- **S10. Same relative path at the destination,** below its ROMs folder. When the destination already has a folder for that system under another accepted name, that one is used.
- **S11. Never overwrite, never rename.** A unit whose place is taken (any case or Unicode spelling) is refused in the preview (`taken`). The plan carries `on_taken: refuse`, so a name taken after the preview is skipped by apply instead of becoming ` (2)`.
- **S12. Refused with a reason, before anything is written:** destination or source offline (`location-offline`), read-only (`location-read-only`), same location (`same-location`), not enough space for the whole batch per destination disk (`no-space`, with numbers, existing 1 % margin), and per game: `taken`, `changed` (differs from the last scan: rescan), `missing`, `halfway` (a stopped move left it split and both of its disks are connected; it may only go back to the one it was leaving), `symlink`, `too-big-fat32` (a file ≥ 4 GiB to FAT32), `licence` (S13). The other games of the batch go on.
- **S13. Licences and keys.** Coverly never reads key files, so it cannot copy and verify one. On one volume the folder is renamed and nothing is read. **Across volumes a game with a key-material file (`is_key_material`, by name) is refused**, naming the files. Safest option: a game is never split and no key is read. Question QS-1.
- **S14. The copy is verified by the existing mover** before the source goes. Moves of 10 GB or more keep the existing gate; the preview's button is the confirmation and sends the numbers it showed.
- **S15. Batches.** One job per (source, destination) pair, run one after another under one journal group. A pause stops the group; pairs not started stay where they are and are reported.
- **S16. Identity survives by repointing the row.** After a run, `settle_moved_games` looks at the disk and updates `games.root_id`, `games.rel_path` and the game's `files` rows by id, in one transaction. Tags, player state, collections, sheet, art choices, achievements and integrity key on that id and are not touched. `game_integrity.stamp` and `detail` paths are rewritten and stamped with the copied file's size and time (its bytes were verified), so a good dump stays good.
- **S17. The disk decides, not the job's report.** For each game: only at the source → the row points to the source; only at the destination → to the destination; at both → the destination when the job is not undone, every journal line of the item is finished and the unit's bytes there equal the planned size (finished lines alone are also true of a half-copied folder), else the source; at neither → unchanged. With the destination not connected (a drive pulled halfway), a game that left the source and whose journal lines are all finished points to the destination at once, so it is shown there as offline and not as missing; it is looked at again when the drive is back. The same function runs after apply, resume and undo, and on open before any scan, so a crash at any point ends in a correct library.
- **S18. Rows in the way.** A row already at the destination path that was first seen after the move began is the same game scanned early: it is deleted. An older row there is a missing game: it is parked at `.coverly-replaced/<id>` (a relative path, so an exported library still passes `stays_inside`) and keeps its data.
- **S19. Path-keyed choices.** `ArtChoices` and `Overrides` are rekeyed for folder games too (the apply does it for files only). A default revision (`set_revision_default`) is copied to the destination when it has none for that group.
- **S20. Resume.** Same path → continues in the same journal. Mounted elsewhere → refused with `location-moved`, naming the old path; files stay as they are and the row stays paused. Rebasing organise journals is the item already open in TODO §3.
- **S21. Not touched:** `gamelist.xml`. Its entry stays at the source and is not created at the destination; the result says so when the system has one.

### Locations

- **S22. One location per disk.** `add_location` refuses with `DiskHasLocation { id, label }` when a location has the same **non-weak** `volume_id`, connected or not. Checks run in this order: the folder rules (nested, home, …), `LocationMatches` (offer «Actualizar ruta»), then the disk. A weak identity (network share, unidentified volume) is never refused. `create_library` with two folders of one disk is refused the same way by the app and the CLI. `update-path` is allowed onto a disk that has one (it recovers games already in the library) and leads to the notice.
- **S23. Existing pairs** are respected. One notice per disk, dismissed for good (`meta` `disk_notice:<volume_id>`), offers «Pasar los juegos de A a B»: the normal move with every game of A selected, then «Quitar A» once it is empty. On one volume the move is a rename.
- **S24. Main location** can be changed (`set_main`). It is where new games go without a rule. If it is offline the import asks for another one, never blocks.
- **S25. Rules.** One row per system: `location_rules(system_id → root_id)`. No priorities, no conditions, no patterns, so two rules cannot clash. **They act on imports only and never move anything by themselves.** An import goes to one location; items whose rule names another one stay in the pile with reason `other-location`, and the preview offers «Importar estos N en {ubicación}» as a second import, or «Importar aquí igualmente». Games already elsewhere: the rule row says how many and offers the move.
- **S26. Removing a location with games** needs an explicit confirmation that names what Coverly forgets (tags, status, collections and achievements of those N games) and that no file is deleted. A database backup is made first and named in the result. `remove_root` keeps refusing; `remove_location(id, forget_games)` is new. For a disk that is only unplugged, the dialog says it can stay. Refused while an import, a move or a paused job uses the location. Question QS-2.
- **S27. Verify** reads the location again (scan + sync: missing and changed), then shows the list. «Comprobar también el contenido» runs tanda D's `run_check` with `CheckScope::Location`.

### Free up space, duplicates, audit

- **S28. Suggestions**, each with its games, bytes and reason; nothing preselected across systems, everything reviewed:
  - **Duplicates:** opens the duplicates screen over all connected locations.
  - **Old updates:** in one game, every update older than the newest. Only `switch`, `3ds` and `wiiu`, whose updates are cumulative, and only when **every** update of the game has a comparable version (`version_in_name` + `version_order`). Others are never suggested. Question QS-3.
  - **Demos** whose full game is in the same location, as the scan already links them (`RomEntry::demo_of`, stored as `games.demo_of`). A full game on another disk is not matched: `title_id` is not filled by a scan and a name alone is not proof.
- **S29. Suggestions are set aside with the existing organise set-aside items**, to the location's quarantine or the Trash, one journal per location, undoable. **The quarantine is on the same disk, so it frees nothing until it is emptied:** the default here is the Trash when the volume has one, and the screen says the space comes back when the Trash is emptied. Nothing is ever deleted directly.
- **S30. Duplicates across locations.** Units, hashes and serials are collected per location, grouped once, shown as one plan whose copies name their location. Apply makes one journal per location that loses copies, under one group; each location keeps its own quarantine. A copy is set aside only while its keeper is present and unchanged at that moment. Existing keeper rules are unchanged; the final tie goes to the location order (main first).
- **S31. Audit: one file with a `location` column** first, for CSV; JSON gets `locations: [{ id, label, path, report }]`. One file because the use is filtering and sorting in one sheet, one save dialog is enough, and per-location files are one filter away while merging several is not. The single-root CSV keeps its columns. Offline locations are listed as not included.

### Changed by the review

- **S15, S20.** Every resume and undo, from the screen or the command line, first checks that each disk of the group is where the journal left it. The plan is checked again before each part.
- **S16.** Rows follow their files in transactions of 200 games, each game all or nothing: one commit per game took half a minute for 2,000 games on Windows.
- **S16.** Undo never overwrites: a game whose old place is taken stays at the new one, and its row says so. An undo that fails partway records what it did.
- **S20.** A paused job keeps a strip and a notice on the screen until it is resumed or undone; «Ahora no» hides the notice only.
- **S28.** A demo with a licence file inside is never set aside; the list names the file.
- **S30.** Two paths that are the same file (a link, or a folder seen through two locations) are never a duplicate.

### Changed after the independent check

PR #82 was checked again by someone else, and some of S16–S20 and S30 did not hold.

- **S17 (undo).** The disk alone does not decide after an undo: another dump of the same name, size and time may have the old place. The undo writes what it did with each file to `jobs/<job>.returned.jsonl` beside the journal (before a rename, after a copy back), and a game's row goes back only when that says its main file went back. With no such line the row stays. The journal format is unchanged.
- **S17 (whole games).** When the old place of one file of a game is taken by another file, the whole game stays where the move left it and its files are listed as `skipped_occupied`. Pictures and texts in the old place do not count.
- **S17 (crash inside one undo).** A log without an undone journal makes the next settle look at that move again, so a game that was already back gets its row back without a second undo.
- **S17 (stopped move).** The destination is the game's only if the file there is the one the journal describes; another game that has the row there keeps it.
- **S18.** Only a row first seen after the game came (or came back) is the same game read early. Any other row or file row in the way is parked under `.coverly-replaced/<id>` with its data, never deleted or merged, with one exception: when an undo proved that the file at the old place never left (it equals the copy byte for byte), a row that is there and not missing is of that same file, and the two are merged. Parked, it would match the next game of the same size and date. No row with data of the user is merged, or loses its place, unless the file there has the checksum in the journal; else that place is another game's. The covers and names chosen for the game that took the place stay with it.
- **S19.** The default revisions are also copied for games whose rows an earlier, interrupted settle had already written.
- **S20 (which disk).** The journal header names the disks of the job (`disks`: identity of the volume, and the inode of the folder). Undo and resume check them whether or not the library still has the location, or a library at all, and refuse with `disk-unconfirmed` when they cannot be confirmed; the way forward is the original disk, or moving the games back with «Mover a…». This covers moves, imports, set-aside files, duplicates, fills, extras and the folders of a new library.
  - **Volumes without a system identity:** see the second check below.
  - **Journals that name no disk:** allowed while the library has their locations and these are connected at that path, refused after. No released version (up to 0.5.2) has a library database or moves, so only development builds made them. Journals of a plain folder are not checked.
  - **Copies:** the source of a copying import is not named, because the undo does not write there.
- **S20 (group).** Undoing a group that stopped halfway goes on with what is left, with the id of any of its jobs.
- **S30.** A system folder that is a link is the folder it leads to. One file with a name in two locations (hard link) is not a copy and frees nothing. Two paths on volumes without identity are told apart by making an empty file of one name in both folders, removed at once: if the second cannot be made, or nothing can be said, nothing is set aside or sent to the Trash (`may-be-same-file`).

### Changed after the second check

PR #82 was attacked twice more, on what an undo takes back and on which disk it does it.

- **S17 (what did not happen).** A rename is journaled before it is made, so its line alone does not say that the file moved. The line keeps the number the file system gives the source (`ino`), and a rename that failed gets a `rolled-back` line with no `temp`. Undo and settle pass over a move that failed, that was never made, or whose copy lines say what happened. A file at the destination is the job's only if the journal says so.
- **S17 (the only copy).** When the original could not be deleted after its copy and is gone by the time of the undo, the copy is moved back, never deleted. A copy an earlier try left is compared whole with its source before that source is deleted.
- **S17 (several moves).** The row of a game follows every move of it in turn, whichever are undone and in whatever order. A move whose job the library did not get to write down is found by the import its journal names. A game with a move waiting for a disk waits for it.
- **S20 (disks without identity).** The inode of the folder says nothing: FAT gives the first folder of every card the same one. The journal keeps up to 64 files of such a disk (path, size, time). It is the same disk when 80 % of those that no job has touched since are there (at least 3), or 80 % of the last scan's. What the job left there, when untouched, must also have the same bytes: a wrong one refuses. With fewer files, those bytes or the folder's number and creation date decide. A disk with no file, then and now, is accepted: there is nothing to mistake. Otherwise refused.
- **S20 (the copies that stay).** A duplicates job names the disks of the copies that stay too (`disks.keepers`). They are checked before each location starts and before a resume, not for an undo.
- **S20 (everywhere).** The undo in the extras panel and the undo of a fill ask for the disk like the others.
- **S30 (links).** A copy and the one that stays are one file when any of their files leads to the same place, in one location as well as in two, or when they have a file in common by a hard link. A save, patch or picture that the copy that stays uses through a link stays. An undo puts files back in a folder that is a link inside the location.
- **S30 (two cards).** On macOS, two FAT, exFAT or HFS+ volumes with different devices are two disks, however alike. On Linux and Windows two alike cards without identity are still reported as one file, and nothing moves.

### Changed after the third check

Attacked again before the first use on real games. Most of what was found came from guessing (by size, date, path or row) what a job or a file really was. Now the job's own record decides, or the bytes do; when neither can, nothing changes and Coverly says so.

- **S30 (the copy that stays is whole).** A plan groups by what is cheap to know: hashes kept from another day, a title id, the serial of a disc, the names and sizes of a folder. None of that says that the copy that stays is whole. So just before a copy leaves, every byte of it is looked for in the one that stays (`dedupe/proof.rs`): byte by byte, by the hash of the ROM read again from both, sector by sector for a disc, or file by file for a folder. If it is not all there, that copy stays (`not-in-keeper`). This also holds for a resume, and for a copy that «Organise loose files» sets aside (`keeper-unproven`). A Wii U `.wua` over the folder it was made from is taken as whole by its footer.
- **S30 (what cannot be compared).** Copies that only share a title id or a serial, and formats Coverly cannot read inside (a CHD against another one, an NSP against an XCI), are only reported (`not-comparable`). This changes D19 of the adjustments spec: title-id copies with different bytes no longer act on their own.
- **S30 (links).** A save, patch, track or playlist that a game that stays uses, through a link or by another name of the same file, stays (`dedupe/bystanders.rs`). Before, only the copy that stays was asked.
- **S28 (Free up space).** An update is old only when a newer one of the same game is whole by its own header. One that is empty, cut short, or of a format whose header does not say how long it is does not make another one old.
- **S17 (whose row).** A scan never gives the row of a game that is on the move to another file that looks like it: where that game is, only its move says. When both places have a file, the copy is the game only if it has the bytes the job copied (CRC in the journal). A row that was put aside comes back when the move says that its game is there. After an undo that was killed, the number of the file (`ino`) says if it went back, whatever took its place since.
- **S17 (several undos).** The library is told of each undo as it ends, so a chain that stops at an error keeps the tags of those that ended.
- **S17 (rolling back).** A copy that could not be deleted is never written down as rolled back. A game of several files that fails halfway is put back across disks too. A save or picture that could not be copied is reported (`companions_left`).
- **S17 (names).** An undo only takes back the file the job put there, never another one of that size and date. Renames work on disks that spell accents their own way (FAT32 on macOS), and on disks where two names differ only in case.
- **S20 (a disk that leaves).** Some systems keep the folder of a disk that left. A job looks at the disk of each path, not only at the folder, and pauses when it changed.
- **S20 (which disk).** A clone of a disk has its identity. So undo and resume also look for what the job did: something it made has to be there, and not everything it took. This is not asked once an undo began. «Organise loose files» also writes the disks of its job and checks them, between plan and apply and before an undo, in the app and on the command line; and so does the import of a dropped folder.

Two random tests with a judge that reads the files stay in the suite: `tests/library_move_random.rs` and `tests/dedupe_random.rs`. `SEED` and `SECS` look for more.

### Changed after the fourth check

Attacked again, on what happens while a job runs, on games made of several parts and on cards that look alike.

- **S17 (in use).** A save written while its game was being copied is copied again before the original is removed (up to three times; then the game stays and the item fails). A file that appears in a folder during its copy goes along. If the source changed between a stop and the resume, both copies stay.
- **S17 (whose row).** A row follows its game when the target folder already had another spelling, when the job stopped between its files, and when the disk it came from is unplugged. A half-copied game never takes the row.
- **S20 (which disk).** The disk of a job is the one with the files the job left there: name, size, date and, on the disks where it is stable, file number. macOS gives the second of two alike cards an identity made up for that session; Coverly does not take it for the card's own. A running job holds the folder of each disk open, so another card at the same path stops it.
- **S20 (open folder).** Duplicates of an open folder also write their disk down, with the quarantine on another disk too, in the app and on the command line.
- **S30 (halves).** Two copies are not acted on when that would leave a game in two halves: discs of one set kept in different places (`splits-set`), or updates and DLC that belong to two games or to the same game in two locations (`other-game`). A disc with its `.cue` stays over the bare track. A folder that another game links into stays. A copy left half set aside by a stop is reported as failed.
- **Names.** A save named after the whole file (`Game.gba.sav`) counts as the game's save in duplicates, moves and «Organise loose files». Disc tracks match their sheet whichever way the disk spells accents.
- **S28 (Free up space).** Nothing is suggested when the newest update found is of another title.

### Changed after the fifth check

Attacked again, on games in use while they move, on sets with other names, and on what is not a game's data.

- **S17 (verified, then named).** A copy is read again under its temporary name and gets its own name only then. A save the game writes at that place is never taken for a bad copy, and a copy that is made again only goes when it still holds the bytes it was made with.
- **S17 (set aside, then deleted).** The original of a copy first takes the name `.coverly-<job>-aside-<name>`, is looked at once more (a save, whole, 20 ms later) and only then is deleted; if it was written, it gets its name back. This holds for a move, an import and an undo. No clean-up of temporary files deletes such a file: a resume and an undo give it its name back first. A name with no room for the prefix is looked at once more and deleted where it is.
- **S17 (played, then undone).** A first save or a new state made on the new disk keeps the game there whole, and the report names it. An old save only at the destination and a new one at the source both stay after a resume.
- **S17 (whose row).** The library follows a game whose folder grew while it was copied, one stopped several times and taken back by hand, and one whose console folder is spelled in other case. Chosen names and art are saved before the move is written down as followed.
- **S20 (a folder stopped half way).** Finished lines whose originals are all in place are a folder that was still being copied, not a clone of the disk: it can be resumed and undone.
- **S20 (every disk of a job).** The disks of the emulator folders (`--emulator-data`) are written in the journal and checked like the others. `library import` looks at the disk again between the plan and the first file. Covers planned for one card are not written on another one, in an open folder or on a card without identity: most of the games of the plan have to be there.
- **S20 (a disk that leaves).** Reading a folder of a disk that leaves pauses the job; it no longer stops the program.
- **S30 (whole games).** The discs of a set are told by what is the same in their names (`CD1`, `Disk 1 of 2 Side A`, `[Disc 1]`, `game.iso` with `disc2.iso`, one folder per disc), and so are tracks without a sheet. A base game with its update or DLC loose beside it is only reported (`has-children`), like one with `Updates/` and `DLC/`.
- **S30 (what a game needs beside it).** The other parts of a split WBFS, the `.mdf` of an `.mds`, `.sbi`, PS3 keys and MSU-1 packs have to be beside the copy that stays, equal; else nothing moves. They also travel on a move. A key is told by its name and size only: it is never opened.
- **S30 (the whole disc).** A sector of music is compared whole (2,352 bytes). Two files of one format and size that differ are not one disc, wherever the difference is. A PBP stays over another format only when its table of contents lists its data and is as long as its disc.
- **S30 (a resume compares again).** What is left of a copy that an earlier run began to set aside is compared again with the one that stays. If that one went bad meanwhile, the rest does not move and the copy is reported as failed.
- **S30 (played since the plan).** A save that appeared beside a copy after the plan leaves that copy where it is (`changed-since-plan`).
- **S30 (not read is not equal).** A file that could not be read whole is never taken as held by the one that stays.
- **S30 (programs).** The comparison follows «External tools» and never runs a program that is inside a location or a quarantine. The plan says so (`tools_outside`); a saved plan that does not say runs none.
- **Saves.** They are looked for in every save folder of the location, whatever its depth, with the names and endings of more emulators, and however their accents are written.

### Changed after the sixth check

Attacked again, on what was merged: programs that keep a save open, clocks that are ahead, and saves that were at the destination already.

- **S17 (a file in use).** Before an original goes after its copy, the system is asked whether a program has it open (`libproc` on macOS, `/proc/*/fd` on Linux, an exclusive open on Windows). It is asked once for all the files of the game, before the first one goes, and once more for each file under its `aside` name. An open file keeps the whole game in place under its own names: it is in both places, the item ends as `copied-not-removed`, and `in_use` names what was open. A file that is only read for a moment (up to 200 ms) does not count. An undo leaves an open game, or an open copy, where it is and names it. A rename on the same disk is not asked about: the program goes on writing in the same file.
  - It cannot see the programs of other users and of the system, a file of a network share that another computer has open, a file mapped in memory and then closed (macOS, Linux), nor, on Linux, another process namespace. Those are told by the 20 ms look only, as before.
  - One question costs about 6 ms on a Mac with 1,700 processes. A game of N files asks N + 1 times, and an open file adds 200 ms.
- **S17 (dates in the future).** A file whose time is ahead of the clock by more than one step of its disk is not waited for: what is written now gets another time. Its bytes are compared, whatever its size. The wait stays for a file written within the last step.
- **S17 (saves that were there).** The first line of a file in the journal of a move or import says which saves of that name were beside its target, with their size and CRC-32 (`beside`). An undo does not take those for saves made since, if their bytes are the same. One that changed, one that is new, and any in a journal without `beside` keep the game where it is. What a resume finds beside a game that an earlier run began to move is not written: it may have been played since.
- **S20 (after the claim).** Claiming an import or a move may copy the database. The disks looked at before are looked at again after that, right before the first write, and those are the ones in the journal. The folders are also held open from before the first look, and the job does not begin once one of them left. On another disk nothing is written and the import ends as failed. It holds for the command line and the app.
- **S30 (a folder stopped half way).** Setting a folder game aside on another disk goes on in the folder it had begun.
- **S30 (sets).** The discs of a game, or a game with its update or DLC, leave together or not at all (`DedupePlan::together`), also when each one is a group of its own and the copies that stay are on other disks. All of a set is in one location, so in one job of the group. Copies in one folder, or in folders beside each other, whose names only may say that they are discs (`dedupe/alike.rs`) are tied in the same way while they leave, not in the plan. What had left comes back, and the next scan gives it its row and tags again. `dedupe.md` has the details.
- **S30 (played, in every location).** Before a copy leaves, its saves are looked for in the save folders of every location (`save_places`), and not in their quarantines. One in the location of the copy that stays, with its name, is of that one.
- **S28 (Free up space).** What goes with several files goes whole: when one of them can't leave (its name in the quarantine is taken, the Trash refuses it, the disk fails), or a resume finds one of them, or what stays, changed, the ones that left come back. A demo with a save written since its location was last read (`read_at`), beside it or in the save folders of any location, stays (`changed-since-plan`); so does a demo folder with a file written since. The journal has no list of saves from the time of the suggestion, so only the time of the save says it: one with an older date does not hold the demo, and stays where it is.
- **S20 (evidence counts on its own volume).** What a job left tells a disk without an identity only when it is on that same volume: a file in the data folder of an emulator on another disk is there whatever card is in. Of a card with fewer than three known files, what the job set aside on it, in its quarantine or its Trash, is enough, so that a game deleted since does not refuse the undo. A quarantine on another disk says nothing of the card: a small library without an identity whose quarantine is on the computer may be refused once games of it are deleted or changed.
- **S20 (Windows).** The journal also keeps the serial number a volume got when it was formatted (`serial`). The identity Windows gives may be the one of the slot; with two different serial numbers it is another card, and with the same one a disk with no other identity is known. While a job runs, another folder at the place of a disk is noticed by its file number, and an error that says that the disk left (`is_disk_gone`) pauses the job.
- **S17 (one file that fails).** An undo goes on past a file that cannot go back and ends with `undo-unfinished`, which names it; the job stays. In a move or an import, the other files of its game wait with it while none of them went back, so that the game is whole in one place. The other parts of the same group are undone too, except one that needs the place where a file was left. A disk that left, is full or takes no writes still stops the undo. An undo that could change nothing because it may not write there is refused as `write-denied`.
- **S17 (open during an undo).** A game with an open file that would have to be copied back stays whole where it is. The undo does the rest and ends as unfinished: it names the file to close, the command exits with 1, and the job can be undone again. It is so for moves, imports, «Free up space», Duplicates and «Organise loose files».
- **S17 (two writers).** An original that was written as it was about to go, and whose name another file has by then, gets a free name beside it, never a hidden one. When an undo by copy finds the one it was leaving written, it takes back the copy it had returned only while no program has it open and nobody wrote it; else both stay and the one left is in `skipped_occupied`. One reading (`take_back`) says both that it is the copy and what is asked again right before the delete, so that nothing written in between passes for the copy. The other places that take a new copy away again ask the same: a copy made again, a folder or a set rolled back, a file put back in the middle of a job, a file an extraction put in place, a copy whose disk left. One of an extraction that is open keeps its lines in the journal, so an undo takes it later. A playlist or a `gamelist.xml` that the job made waits for the next undo while a program has it open; one that the job changed is still checked and then replaced, in two steps.
- **S17 (a game at both places).** When the original stayed besides a finished copy, the move is looked at again at every settling (`imports.settled = 2`), for as long as both are there. Once the copy is gone and the original has its size, date and checksum, the row goes back to it; once the original is gone, the row a scan gave it goes only if nothing was said about it. With anything said, both rows stay with their data: a new game may have had that name since, a move watches all its games as one, and the file that would tell is gone. The art and the name chosen by hand are kept by path, and go with the game at the moment its move is settled, or its undo: once, as if nothing were watched. Looking again at a watched move never touches them, because what is at those paths since may be another game's; the one exception is a row that goes to the other copy, which takes them along. They are where the row is, and no second copy stays at the other place: named again later, a move or an undo could not tell which is the last. A row with data is only merged when the file at its place is read whole and has the bytes the job copied; with that disk away, it waits.
- **S20 (a game that went on).** A resume skips an item (`moved-on`) when what went of it is neither at its new place nor at the old one, and something of it is left; an undo leaves such an item where it is and names the missing file in `skipped_modified`.
- **S17 (started before its turn).** The undo of a move or an import asks of every game whether it was played or is open before anything goes back, and again of each one right before its first file does. A folder that takes long to list is listed again at most for a twentieth of the time.
- **S17 (played, then undone, in the other jobs).** Known limit: only moves and imports ask whether a game was played after the job. Undoing Duplicates, «Organise loose files» or «Free up space» sends back every file that is as the job left it, so a game that was played and closed goes back without its new save, which stays where it was played. `skipped_modified` names a save the job had moved, not a first one; `dirs_kept` names its folder when the job made it. To keep the game whole there, the undo would also have to keep its entries out of the `gamelist.xml` it restores whole, leave the job open to be undone again, and know which saves were there before the job (`beside`, which only the journals of moves and imports have).
- **S20 (duplicates in a folder of the user).** The location a duplicates job names is the one its copies leave. With the quarantine outside it, that location is asked at the source of the journal, and the folder of the quarantine is known only by the disk the journal names.
- **S20 (put back by hand).** Everything a job took being at its place tells a copy of the disk made before the job, unless every one of those files came there since the first undo began (`jobs/<job>.undoing`, for jobs of no import) or, for a job that was stopped, since the job began. The system says when a file came: its change time or its creation; two seconds are allowed for FAT, which rounds them down. A rename leaves no time on FAT, so with the quarantine on that same disk, something of the job still in it is enough. All this counts only on the same volume: by its identity, its serial number, or the number and creation date of the folder. Known limit: another card with the same identity passes when its files were copied again since, or all have future dates.
- **S20 (pulled at the last deletion).** A disk that leaves between the copy of a file and the deletion of its original pauses the job, as if it had been killed there. The resume adopts the copy the journal names, compared whole, and deletes the original: for loose files, sets and folder games, in moves, imports, duplicates, «Organise loose files» and «Liberar espacio».

## 5. Data model: schema v6 (additive)

```sql
ALTER TABLE roots ADD COLUMN disk_total INTEGER;
ALTER TABLE roots ADD COLUMN disk_free  INTEGER;
ALTER TABLE roots ADD COLUMN disk_seen_at INTEGER;
ALTER TABLE files ADD COLUMN link_key TEXT;
ALTER TABLE games ADD COLUMN demo_of TEXT;           -- id of the full game, same location
ALTER TABLE imports ADD COLUMN from_root TEXT REFERENCES roots(id) ON DELETE SET NULL;
ALTER TABLE imports ADD COLUMN settled INTEGER NOT NULL DEFAULT 1;

CREATE TABLE IF NOT EXISTS game_parts (
  game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  part    TEXT NOT NULL CHECK (part IN ('base','updates','dlc','demo','mods','cheats','extras','art')),
  bytes   INTEGER NOT NULL, files INTEGER NOT NULL,
  shared  INTEGER NOT NULL DEFAULT 0,      -- bytes another game already counts (S5)
  PRIMARY KEY (game_id, part));

CREATE TABLE IF NOT EXISTS location_rules (
  system_id TEXT PRIMARY KEY,
  root_id   TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE);

CREATE TABLE IF NOT EXISTS import_games (
  import_id TEXT NOT NULL REFERENCES imports(id) ON DELETE CASCADE,
  game_id   TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  item INTEGER NOT NULL, from_rel TEXT NOT NULL, to_rel TEXT NOT NULL,
  unit_from TEXT NOT NULL, unit_to TEXT NOT NULL, size INTEGER NOT NULL,
  PRIMARY KEY (import_id, game_id));
CREATE INDEX IF NOT EXISTS import_games_game ON import_games (game_id);
```

`roots.bytes` stays as it is. The usual backup is made before migrating; an older build refuses a v6 file. A database migrated but not rescanned has no parts: the screen shows `SUM(files.size)` as «Sin desglosar» until the next scan. `library/export.rs` `KNOWN_TABLES` gains the new names, and its path checks cover `import_games`; an imported library drops `import_games` and resets disk figures.

## 6. Core interfaces

- `library/storage.rs`: `Part`, `PartSize { part, bytes, files, shared }`, `LibraryDb::storage_view(resolver) -> StorageView { locations, games, systems, notices }`, `set_main`, `rules`, `set_rule`, `clear_rule`, `dismiss_disk_notice`, `remove_location`, `location_problems`.
- `library/sizes.rs`: `measure(scan, root, profile, systems) -> SizeIndex` (parts, link keys and demo links by game `rel_path`), `link_key(&Metadata)`. `ScannedRoot` gains one field, `sizes: SizeIndex`.
- `library/moves.rs`: `plan_move(db, resolver, MoveRequest) -> MovePreview { legs: Vec<MoveLeg { plan: OrganizePlan, from, to, games }>, refused, space }`, `claim_move`, `settle_moved_games`.
- `library/reclaim.rs`: `suggest(db, resolver, …) -> Reclaim { updates, demos }`, `reclaim_plans(…) -> Vec<OrganizePlan>`.
- `volumes::disk_space(path) -> Option<DiskSpace { total, free }>`.
- `OrganizePlan.on_taken: OnTaken { Rename, Refuse }` (absent = rename); `LeftReason::OtherLocation { root_id }`.
- `dedupe::plan_dedupe_locations`, `split_by_location`; `audit::write_csv_locations`.

A move plan is an `OrganizePlan`: `mode: Move`, `source_root` and `target_root` the two locations, `ItemKind::Folder` for a folder unit, `File`/`Set` plus `companions` for a loose one, `action: Auto`, `transfer: AsIs`, `import` tagged. `check_source` is not called for it.

## 7. UI

Operate mode; tokens and `src/components/ui` primitives only; Atkinson for text and tabular figures, Archivo for the title. One bold thing: the bar, drawn like a shelf board. Buckram solid = your games; greyboard with a fine diagonal = other files; empty with `--cr-border-strong` = free. An offline bar is outlined only. Each figure is written under the bar, so colour is never the only signal. Manila marks only offline and notices. No cards grid, no all-caps labels, no middle-dot strings.

Entry points: «Almacenamiento» in Inicio's library block, in the library toolbar menu and in the «Ubicaciones» sidebar tab. `Screen` gains `'storage'`; Back returns to where it was opened.

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ ‹ Volver   Almacenamiento                              [Añadir ubicación…]   │
│                                                                              │
│ ★ Macintosh HD   Principal                                 312 juegos    ⋯   │
│   ~/Documents/ROMs                                                           │
│   ████████░░░░░░░░░░░░░░░░░░░░░░░▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒                      │
│   Tus juegos 84 GB     Otros archivos 610 GB     Libre 300 GB de 994 GB      │
│ ──────────────────────────────────────────────────────────────────────────── │
│ ⏏ TinyExt   No conectada                                 1.204 juegos    ⋯   │
│   ┌──────────────────────────────────────────────────┐                       │
│   Tus juegos 1,1 TB    Libre 640 GB de 2 TB, visto el 19 dic                 │
│                                                                              │
│ Dónde van los juegos nuevos                                                  │
│   PS3, PS4, Switch → TinyExt        [Cambiar]     Lo demás → Macintosh HD    │
│   12 juegos de Switch están en Macintosh HD.  [Moverlos…]                    │
│                                                                              │
│ Liberar espacio                                                              │
│   Duplicados                                            [Buscar]             │
│   Actualizaciones antiguas   9 archivos, 14 GB          [Revisar]            │
│   Demos con el juego completo   3 juegos, 2 GB          [Revisar]            │
│                                                                              │
│ Juegos    [Todas las ubicaciones ▾] [Todos los sistemas ▾] [Buscar…]         │
│ ☐ Juego                     Sistema   Ubicación       Tamaño ▼   Desglose    │
│ ☑ Aurora Tales              Switch    Macintosh HD    18,2 GB    ▬▬▬▬▬▭▭     │
│ ☐ Bright Circuit            PS3       TinyExt ⏏       12,9 GB    ▬▬▬▬▬▬▭     │
│ ┌──────────────────────────────────────────────────────────────────────────┐ │
│ │ 1 seleccionado, 18,2 GB      [Mover a…]  [Quitar selección]              │ │
│ └──────────────────────────────────────────────────────────────────────────┘ │
└──────────────────────────────────────────────────────────────────────────────┘
```

A row opens in place: `Juego base 14,1 GB · 1 archivo` style lines, one per part with bytes, as a small table (part, files, size), then «Mostrar en la biblioteca». At 900 px the Desglose column goes and the breakdown stays in the opened row. Table headers sort (size descending by default). A system view (`Juegos | Sistemas` toggle) lists systems with totals.

Location menu «⋯»: Verificar, Hacer principal, Actualizar ruta… (offline), Quitar….

**Move dialog**

```
┌ Mover 14 juegos ─────────────────────────────────────────┐
│ A   (•) TinyExt         quedan 640 GB                    │
│     ( ) Tarjeta SD      No conectada                     │
│                                                          │
│ 86,4 GB desde Macintosh HD. Al terminar quedarán         │
│ 553 GB libres en TinyExt.                                │
│                                                          │
│ 2 juegos no se moverán                               ▾   │
│   Aurora Tales   Ya hay algo en Switch/Aurora Tales      │
│   Night Harbor   Tiene un archivo de licencia            │
│                                                          │
│ Coverly copia, comprueba la copia y solo entonces borra  │
│ el original. Puedes deshacerlo en Historial.             │
│                           [Cancelar]  [Mover 12 juegos]  │
└──────────────────────────────────────────────────────────┘
```

Progress, pause and result reuse `components/organize/ApplyProgress` and the History entry reads «12 juegos movidos de Macintosh HD a TinyExt» with «Deshacer».

**Add a location on a used disk**

```
┌ Ese disco ya tiene una ubicación ────────────────────────┐
│ Coverly usa una ubicación por disco. En TinyExt es       │
│ /Volumes/TinyExt/ROMs.                                   │
│ Puedes importar los juegos de «Descargas» a esa          │
│ ubicación: tú eliges si se copian o se mueven.           │
│                    [Cancelar]  [Importar a TinyExt]      │
└──────────────────────────────────────────────────────────┘
```

Copy lives in `locales/{es,en}/ui.json` under `storage.*`; new error codes: `disk-has-location`, `location-read-only`, `location-busy`, `same-location`. States to draw: no library, one empty location, all offline, not yet broken down, loading, 12,000 games, long labels, es/en.

## 8. CLI

```
coverly library storage [--by location|system|game] [--system ID] [--location ID] [--sort size|title] [--limit N] [--json]
coverly library location add DIR               # same-disk: exit 2, says why, prints the import command
coverly library location main ID
coverly library location rule list|set SYSTEM ID|remove SYSTEM
coverly library location verify ID [--json]    # scan again; missing and changed; exit 1 when any
coverly library location remove ID [--forget-games]
coverly library move (--game ID… | --from ID [--system ID…]) --to ID [--apply] [--json]
coverly library move --resume JOB
coverly library reclaim [--updates] [--demos] [--location ID] [--trash] [--apply] [--json]
coverly dedupe --library …                     # every connected location, one plan
coverly audit --library …                      # one report with a location column
```

Dry run by default. Exit codes as `library`: 2 usage, 3 not connected. `library import` without `--location` follows S25 and prints the command for what it left. `coverly undo` settles moves.

## 9. Error handling and edge cases

| Case | Behaviour |
|---|---|
| Disk full mid-copy | Pause `disk-full`; source intact; resume or undo. |
| Verification fails | That game fails and its copy, which never had its name, is removed; source intact; the batch goes on. |
| Disk ejected mid-copy | Pause `volume-gone`; settle waits until both locations are connected; no row is marked missing by it. |
| Crash after deleting sources, before the database | Settled on next open, before the scan (S17). |
| CLI scan during a move | The early row is replaced (S18). |
| Copied but source not removable | Row points to the destination; the leftover is reported and shows as a duplicate on the next scan. |
| Two games in one folder | Both move; preview says so (S9). |
| Undo with a disk away, or files changed at the destination | Existing refusals (`location-offline`, `skipped_modified`); settle keeps the row where the file is. |
| Undo or resume with another disk at that path | `disk-unconfirmed`; nothing changes (S20). |
| Undo when another game has the old place | That game keeps its row and its data; the moved one stays whole at the destination (S17). |
| Cloned card (two volumes, one uuid) | `Ambiguous`: not a destination; `pick_root` first. |
| Library with one location | No move target: «Añade otra ubicación para mover juegos». |

## 10. Risks

- **RS1.** Read-back may be served by the page cache on some systems (existing mover behaviour); the CRC then proves the write path, not the medium. Not changed here.
- **RS2.** Rows and files disagree after a crash. Mitigated by S17 and by tests that stop at each stage.
- **RS3.** The set-aside check of S30 now spans disks: a keeper on a disk that leaves mid-apply. Re-checked before every copy.
- **RS4.** `add_location`'s new rule changes tests that add two folders of one disk. Fake-volume tests give the second folder its own volume; CLI end-to-end tests use a `test-util` environment variable like `LARGE_TRANSFER_ENV`. The rule itself has its own tests without it.
- **RS5.** Cancel acts between games, as in Organizar: a 50 GB game finishes first. The dialog says «se detendrá al terminar este juego».

## 11. Questions for Miguel (implemented with the safe default)

- **QS-1.** Games with licence or key files inside (`.rap`, `.tik`, …) cannot go to another disk. Allow leaving the licence behind, or copying it byte for byte without looking at it? Default: refuse and say which file.
- **QS-2.** Removing a location forgets its games' tags and status (a backup is kept). Should Coverly remember them in case it comes back? Default: forget, with confirmation and backup.
- **QS-3.** Old updates for other systems (PS3, PS4, Vita, Xbox 360…)? Default: not suggested.
- **QS-4.** Should rules also apply to games already in the library by themselves? Default: no, only offered.
- **QS-5.** When two copies tie in every rule, prefer the main location? Default: yes, as the last tie-break only.

## 12. Left for later (to record in TODO.md §3.2)

Saves as a part (block 5); hard links on Windows; resuming a move whose disk is mounted elsewhere; `gamelist.xml` entries following a move; remembering a removed location.

## 13. Adversarial review

Findings from reading this spec against the code, all folded in above:

1. `apply_single`, `apply_folder` and companions use `Collision::Rename`: a planner check alone would leave a race that writes ` (2)`. → `on_taken` (S11).
2. `check_source` refuses a location as source, so «importar una en la otra» cannot be a plain import. → a move (S23).
3. `apply_folder` does not rekey overrides or art choices. → S19.
4. `list_tree` copies licence files inside a folder, which reads them. → S13.
5. `sync` would insert a moved game under a new id if it ran first. → settle before every scan, and S18.
6. `move_dir` keeps modification times but FAT rounds them, which would mark integrity stale. → S16 stamps from the copied file.
7. The quarantine frees no space. → S29.
8. `ScannedFile::version` is never filled; versions come from names. → S28 requires all of them to compare.
9. `remove_root` has a test for `RootHasGames`. → a new function, the old one unchanged (S26).
10. An absolute parking path would make `library export` files fail their own import check. → a relative one (S18).
11. `later_jobs` and `list_jobs` treat moves as organise jobs; the History label needs `from_root`. → joined through the import row.
