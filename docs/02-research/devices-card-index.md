# The file on the card, and when to read and write

> The design built on this dossier is in the [devices spec](../superpowers/specs/2026-12-22-devices-design.md). Where the two differ, the spec decides.

Research for block 4. All web pages and source code were read on 2026-12-22. Marks: **[doc]** official document, **[code]** source read, **[measured]** measured here on disk images, **[calc]** arithmetic, **[proposal]** design suggestion, **[unconfirmed]** not proven.

## 1. Summary

1. **Yes to the file.** Put a small folder, `.coverly/`, at the root of the card. It holds an identity file that hardly ever changes and an index kept in two alternating copies.
2. **The saving is in not opening files.** With 12,000 games, comparing with the index added about 3 ms to a listing of 1 to 4.5 s. Opening every file took 20 to 60 s on an SSD image. A real card will differ.
3. **It weighs little.** 12,000 single-file games take about 0.6 MB compressed. 39,440 files take about 1.9 MB.
4. **The index is a note, not a proof.** It may decide that a file need not be read again now. It never decides alone to delete, to replace or to call a copy good.
5. **On one computer, Coverly's own database already allows the same skipping.** The card file adds three things: identity, a second or reinstalled computer, and the same recognition by reader or by cable.
6. **V10, V12, V15 and V44 of the spec change** (section 11).

## 2. How others do it

| Program | What it keeps, and where | What it trusts | Lesson for Coverly |
|---|---|---|---|
| **Calibre** | `driveinfo.calibre` (JSON with a random `device_store_uuid`, name, last library id, last connection, prefix) and `metadata.calibre` (JSON list of books), both on the reader [C1] | It walks the book folders and reads metadata again only if the **size** changed. An unreadable cache is rebuilt [C1] | Same split: identity plus cache. Do not copy two things: it opens the real file with `wb` and writes over it, and it stores a name and library id on the device |
| **Syncthing** | Marker `.stfolder` in the folder. By default the marker only shows the folder is healthy | Changes by date, size or permissions; only then does it hash again [S1]. Without the marker it **stops** [S2] | No marker means stop, never "all deleted". Its FAQ says cleaning programs may remove the marker, often on Android, because the folder is often empty [S2]. Ours is never empty |
| **FreeFileSync** | `sync.ffs_db`, created after the first sync | Compares now with the last sync to find the direction [F1]. Dates may differ by 2 s because of FAT [F2] | The first time, no deletion can be deduced. Its manual warns that FAT has no stable file ids, so moves may be missed [F1] |
| **rsync** | No index | "Quick check": size and date. `--checksum` reads everything and "can slow things down significantly" [R1] | Quick check to skip, full read to prove. It suggests a 1 s window for FAT [R1] |
| **git** | `.git/index` with the `lstat` data of each file | If the data matches, it does not read | It has the "racy" problem (below) [G1] |
| **iPod / iTunes** | `iTunesDB` on the device; the iPod writes a separate `Play Counts` file, which iTunes merges at the next sync [I1] | The database is what the device plays from | Each side writes its own file. Coverly's file must never be needed by the console |

**Git's racy problem.** A file is recorded, then changed again so fast that size and date stay the same. The index then says "unchanged" and is wrong. Git treats any entry whose date is equal to or newer than the index's own as doubtful and reads its content. It also marks such entries when saving, so a later save does not hide the doubt [G1].

On FAT the window is larger. Rewriting a file with the same size 50 ms later kept the same date in **29 of 30** tries on FAT32, and in 0 of 30 on exFAT **[measured]**.

## 3. Measurements

### Method

- macOS 27.3.1, 4 GB images made for this test and mounted inside the scratch folder. Small standalone Rust program, 14 system folders, files of 132 to 144 KiB with random content.
- Six runs per case, unmounting between runs. The disk operations are the system's counters for that image.
- **An image on an SSD is not an SD card.** The times show proportions, not what Miguel will see. The operation counts carry over better, but depend on the macOS driver. Unmounting does not empty the cache of the image file itself. Other work was running on the computer.
- macOS created a `._` companion for each file, so the folders held twice the entries. A card filled on Windows would list faster.

### Results

"Compare" is listing, reading the index and comparing path, size and date. Its index was plain text (112,642 bytes and 1,351,714 bytes).

| Case | FAT32, 1,000 | FAT32, 12,000 | exFAT, 1,000 | exFAT, 12,000 |
|---|---|---|---|---|
| List only | 0.23–0.30 s | 3.1–4.5 s | 0.08–0.09 s | 0.91–1.03 s |
| **List and compare** | 0.21–0.35 s | 3.2–4.1 s | 0.08–0.10 s | 0.91–1.05 s |
| List and read 4 KB of each | 0.8–7.2 s | 20.5–59.5 s | 0.34–4.2 s | 39–57 s |
| List and read 128 KiB of each | 0.9–2.4 s | 20.4–51.3 s | 0.47–0.88 s | 40–58 s |
| Second comparison without unmounting (one run) | 0.012 s | 0.107 s | 0.008 s | 0.047 s |

| Operations | 1,000 games | 12,000 games |
|---|---|---|
| Folders listed | 15 | 15 |
| File data requests (`stat`) | 1,000 | 12,000 |
| Files opened: compare / headers | 1 / 1,000 | 1 / 12,000 |
| Disk reads, list only | 109–117 (about 0.5 MB) | 1,249–1,275 (5.2–6.4 MB) |
| Disk reads, compare | 111–124 (0.6–0.7 MB) | 1,255–1,279 (6.5–7.7 MB) |
| Disk reads, 4 KB headers | 1,109–7,117 (17–142 MB) | 30,802–85,270 (0.57–1.7 GB) |
| Disk reads, 128 KiB | 1,109–2,668 (132–135 MB) | 28,411–84,618 (1.6–1.7 GB) |

What it means:

- **Asking for 4 KB did not cost 4 KB.** In the cleanest runs the system read about 16 KB per file. In others, something read the files almost whole after they were opened. The cause was not found: asking Spotlight not to index the image, or turning read-ahead off, did not reliably stop it. So a small header read is not always cheap.
- **Listing is unavoidable, and it is the main cost of a normal connection.** Coverly should list once. V11 plans two listings (its own and the scanner's); the scanner should use the first one.

### What a slow card could look like [calc]

The A1 class guarantees at least 1,500 random reads per second and 10 MB/s sustained, under its own test conditions [SD1]. A card without that class may be slower. For 12,000 games, taking one read per file:

| Case | Limit by operations | Limit by 10 MB/s |
|---|---|---|
| List and compare | 0.9 s | 0.8 s |
| Headers, about 16 KB each | 9 s | 20 s |
| First 128 KiB of each | 9 s | 158 s |
| Reading 128 GB whole | — | about 3.5 hours |

These are not predictions. The last row is why checksums that already cost a full read should be kept.

## 4. What goes in the file [proposal]

```
<card root>/.coverly/
  card.coverly      identity; written once, about 300 bytes
  index-a.coverly   index, one copy
  index-b.coverly   index, the other copy
```

**`card.coverly`**, readable JSON:

- format version and a random card id;
- file system and total size when written, to notice a copy on another card;
- one sentence: "Made by Coverly to recognise this card. You can delete it; no game is lost."

**`index-*.coverly`**: one header line, then a compressed body with one line per file.

- Header: format, card id, generation number, random writer id for this card, whole-card size, body length before and after compression, and SHA-1 of the body. The SHA-1 detects damage; it is not a signature.
- Per file: path from the root, size, date, evidence (`Evidence` of V12), the date of the last full read, whether Coverly left it there, and a "doubtful date" mark.

**Not included:** nickname, computer or user name, library name or paths, collections, what the user chose to take, saves, licences, BIOS files, unrecognised files, or play dates. Choices stay in the computer's database.

### Format and size

Synthetic names, two 32-bit checksums and one 64-bit value per file **[measured]**:

| | 1,000 files | 12,000 files | 12,000 games, 39,440 files |
|---|---|---|---|
| Indented JSON | 251 KB | 3.0 MB | 10.2 MB |
| One JSON line per file | 175 KB | 2.1 MB | 7.2 MB |
| **The same, compressed** | **52 KB** | **0.61 MB** | **1.9 MB** |
| SQLite | 127 KB | 1.4 MB | 5.3 MB |

**Recommended: compressed JSON lines.** `serde_json`, `flate2`, `sha1` and `crc32fast` are already in the repo, so there is no new dependency. Two copies double the space: about 1.2 MB for 12,000 files.

**Not SQLite on the card.** During a write its state is spread over the database and a journal, and separating them can corrupt it. Its authors also describe USB sticks that say "saved" before it is true [Q1].

**One index, not one per system.** Rewriting 0.6 MB is cheap, and a single file has a single generation.

## 5. Where to put it

At the root of the volume. If the user added only a folder, at the root of that folder. **Never inside a system folder.**

| Target | Would it be shown? | Would it be deleted? |
|---|---|---|
| **muOS** | Its default skip list contains `.*` [M1]. The root is outside `ROMS` | Its clean-up deletes exact names such as `.Trashes`, `.fseventsd`, `._*` and `.DS_Store`. `.coverly` is not on the list [M2] |
| **Knulli** | Hidden files off by default [K1]. Games are read from `roms/` | No deletion of unknown folders in the start script read [K2] |
| **Batocera** | Hidden files off by default [B1] | Not checked beyond the interface |
| **ES-DE** | **Shows hidden files by default** (`ShowHiddenFiles` is `true`) [E1], so the dot alone does not protect. It reads one folder per system, so the root is safe | Nothing found |
| **Android** | Folders starting with a dot count as hidden for the media library [A1] | Clean-up apps might; Syncthing reports it [S2] |
| **Android over MTP** | AOSP's server lists the folder directly, with no dot filter in that function [A2] | Manufacturers may differ [unconfirmed] |
| **Anbernic stock** | **Unknown**; closed source | **Unknown**. Check on a spare card |

- The `.coverly` ending avoids known game extensions. ES-DE accepts `.json` as a game in several systems [E2].
- `.nomedia` and `noload.txt` are not needed.
- macOS made `._.coverly` at the root and `._index` inside **[measured]**. Coverly must clean the companions of its own files.
- macOS marked the dot folder as hidden **[measured]**. Windows does not hide by the dot, so Coverly can set the attribute there.
- On Android, internal memory and the card are two storages: one `.coverly` each.

## 6. When to read and when to write [proposal]

### On connecting: reading only

1. Read `card.coverly` and both index copies.
2. List the card once: path, size and date.
3. Compare in memory, with the index and with the computer's database.
4. Open only what is new, changed or doubtful, plus a small random sample (32 files suggested) to catch a wrong index. If one of them does not match, ignore all the evidence in that index and read again.
5. Show: «Igual que en la última lectura».

This replaces the rule in V12 that reruns steps 3 and 4 for everything after each absence. That is the heavy repetition Miguel wants to avoid.

### Writing

| Moment | Writes |
|---|---|
| Connecting the card | **None** |
| Adding the device (the user confirmed) | Identity and first index |
| End of a comparison the user started, if something changed | One index |
| Before replacing files (C2) | One index **without** those entries |
| End of copying, changing or removing | One index, after the games are safely written |
| Nothing changed | None |

Writing before a replacement matters. If the cable is pulled halfway, no computer can find an old note that says "unchanged" for a file that did change.

**Wear is negligible.** One index write took 19 to 27 disk writes and up to 1.6 MB for 12,000 games uncompressed **[measured]**. With the compressed file, two writes a day are about 0.45 GB a year **[calc]**, less than one large game. Never write once per game.

A failure to write the index never makes a copy fail. The next connection only reads more.

## 7. Writing it safely

**Use two copies in turn.** Always write over the older one:

1. Read both headers again. If the generation changed since it was read, merge with the newest first.
2. Write the older copy whole, with generation + 1.
3. Ask the system to save it (`sync_all`), then read it back and check its SHA-1. That reading may come from memory, so it is not absolute proof.
4. On opening, use the valid copy with the highest generation.

**Why not only "temporary file, then rename".** In a Linux developers' discussion, one kernel developer's understanding was that renaming on FAT is not atomic at all [L1]. That is an opinion on a list, not a specification. With two copies the question does not arise.

**Cut test [measured].** The image was copied 40 times per case while a program rewrote a 1.5 MB index non-stop, and each copy was then opened:

| | FAT32 | exFAT |
|---|---|---|
| Temporary and rename: valid index present | 40 of 40 | 40 of 40 |
| Left-over temporary file | 14 (2 damaged) | 13 (1 damaged) |
| Two copies: at least one valid | 40 of 40 | 40 of 40 |

Neither method failed, so the test does **not** show that one is better. It also never caught a half-written copy in the two-copy case. It does not reproduce a real card's controller, and SQLite warns that some damage other files if power is lost while writing [Q1]. The reason to prefer two copies is that they do not depend on renaming and leave no temporary files.

## 8. Dates

| | FAT32 | exFAT |
|---|---|---|
| Precision | 2 s [W1] | 10 ms [X1] |
| Time zone | Local time, with no zone [W1] | Local time plus its offset, if marked valid [X1] |
| Seen here | 1.12 s became 0 s; 3.99 s became 2 s; the disk held the local time | Kept to 10 ms; offset marked valid |

macOS wrote the exFAT offset with the opposite sign from this computer's zone (+5 instead of −5), with a matching local time. The resulting moment is correct **[measured]**. A console that ignores the offset would see another time.

Rules [proposal]:

- **Equal or not equal, never "newer".** A console without a set clock can write any date.
- **One shift for the whole card.** V15 accepts any quarter-hour shift for each file. It is safer to find the shift most files share and accept only that one, plus one hour more or less for daylight saving. A file with another shift is read again.
- **Doubtful date.** If a file's date is within 4 s of when it was read, or later, mark it and read it next time. This is git's rule with room for FAT.
- **A same-size change that keeps the date cannot be seen** by any index. The random sample may find it; only a full read is sure to.

## 9. When something is wrong

| Case | What Coverly does |
|---|---|
| **Missing** | Not "empty card" or "new card". It uses the database and content, as in V7, and offers to create the file again |
| **One copy damaged** | Uses the other |
| **Both damaged** | Ignores them, reads what is needed, writes a new one at the next allowed moment |
| **Older than expected** | Valid for entries that still match. If the generation is lower than the one this computer remembers, it may be a restored or cloned card: ask |
| **Newer format** | Does not use it or write over it: «Esta tarjeta la preparó una versión más nueva de Coverly» |
| **Copied to another card** | If size or file system differ, ask, and give the new card its own id once confirmed |
| **Exact clone** | Same id on both. If both are connected, or two different contents share a generation, ask. A clone never seen before cannot be told apart |
| **Hostile** | See below |
| **Two computers** | Each reads before writing and merges with the newest. If one entry is lost, that file is read again |
| **Changed on the console** | The listing rules. A listed file missing from the index is new. An index entry missing from the listing is only a missing file, subject to V29 and the 20 % rule |
| **Unplugged while reading** | The read is discarded (V11) |
| **Unplugged while writing** | The other copy remains |
| **Read-only card** | Everything works from the database and nothing is written. The system refused the write as expected **[measured]** |
| **Full card** | The index is not updated; no game is removed to make room |

**A card's file is not trusted input:**

- Limits: 8 MB compressed, 64 MB expanded, 200,000 entries, 4 KB per line.
- Its paths are only keys to look up in the real listing. They never open, create or delete anything. Paths with `..`, absolute paths and repeats are refused.
- `.coverly` and its files must be normal ones, not links.
- Texts from the file are never shown as instructions or as a device name.
- The computer remembers the generation and SHA-1 of the last index it wrote. If they match, it is its own. If not, its evidence only skips reads and shows «Según la ficha de la tarjeta».

**Lending the card.** The file repeats names already visible on the card. It adds that Coverly was used, which games it left, and when some were checked. The id is random and per card. «Olvidar este dispositivo» should offer «Borrar también la ficha de la tarjeta», deleting only Coverly's own files.

## 10. What the index may decide, and what it never may

**It may decide alone:**

- not to open now a file whose path, size and date match and are not doubtful;
- which files to read first;
- to show «Igual que en la última lectura», or «Comprobado el 14 de diciembre»;
- to suggest which device this card is.

**It never decides alone:**

- to delete a file, on the card or in the library;
- to replace a file;
- that a copy is good, or «Al día, comprobado»;
- that the library already has a game, or that a copy is not the only one;
- that the user deleted a game;
- which card this is, if the content disagrees;
- to undo a job.

Each of those needs the full read of V12 step 5, during that same connection, or the user's answer.

## 11. Changes to the spec

| Decision | Change |
|---|---|
| **V7** | The card id becomes one more clue, stronger than the volume id across computers. Content must still agree. Two cards with one id: ask |
| **V10** | From "nothing of Coverly's is left" to "only `.coverly/`, created when the user adds the device" |
| **V11** | One listing shared with the scanner; `.coverly` is excluded from games and from unknown files |
| **V12** | After an absence, evidence is reused if the index matches. Only new, changed, doubtful and sampled files are read |
| **V15** | One shift for the whole card; doubtful dates |
| **V44** | Forgetting offers to delete the card's file |
| **§16.1** | Tests: damaged, old, newer, copied, hostile, missing, full and read-only; cut at each step; same size within 2 s; time zone change |
| **§16.2** | Miguel's check: does the Anbernic show or delete `.coverly`? Time to list and compare on his real cards |

Schema: `device_storages` needs the card id, the last generation and its SHA-1.

## 12. Sources

All read 2026-12-22.

- [C1] Calibre, [driver.py](https://raw.githubusercontent.com/kovidgoyal/calibre/master/src/calibre/devices/usbms/driver.py)
- [S1] Syncthing, [Understanding synchronization](https://docs.syncthing.net/users/syncing.html)
- [S2] Syncthing, [FAQ](https://docs.syncthing.net/users/faq.html)
- [F1] FreeFileSync, [Synchronization settings](https://freefilesync.org/manual.php?topic=synchronization-settings)
- [F2] FreeFileSync, [Expert settings](https://freefilesync.org/manual.php?topic=expert-settings)
- [R1] rsync, [manual](https://download.samba.org/pub/rsync/rsync.1)
- [G1] git, [Racy Git](https://raw.githubusercontent.com/git/git/master/Documentation/technical/racy-git.adoc)
- [I1] [iTunesDB](http://www.ipodlinux.org/ITunesDB/), community document
- [SD1] SD Association, [Application Performance Class white paper](https://www.sdcard.org/downloads/pls/latest_whitepapers/Application_Peformance_Class_White_Paper.pdf), November 2016
- [Q1] SQLite, [How to corrupt a database](https://www.sqlite.org/howtocorrupt.html)
- [L1] Linux, [Is rename(2) atomic on FAT?](https://lore.kernel.org/all/20191022105413.pj6i3ydetnfgnkzh@pali/T/), 2019
- [W1] Microsoft, [File times](https://learn.microsoft.com/en-us/windows/win32/sysinfo/file-times)
- [X1] Microsoft, [exFAT specification](https://learn.microsoft.com/en-us/windows/win32/fileio/exfat-specification), sections 7.4.9 and 7.4.10
- [M1] muOS `0cab6b2`, [skip.ini](https://github.com/MustardOS/internal/blob/main/share/info/skip.ini)
- [M2] muOS `0cab6b2`, [boot.sh](https://github.com/MustardOS/internal/blob/main/script/var/boot.sh), `DELETE_CRUFT`, called from [storage.sh](https://github.com/MustardOS/internal/blob/main/script/device/storage.sh)
- [K1] Knulli `f7c5ae1`, [EmulationStation repository](https://github.com/knulli-cfw/batocera-emulationstation), `es-core/src/Settings.cpp`
- [K2] Knulli `57afa66`, [S11share](https://github.com/knulli-cfw/knulli-linux/blob/main/board/fsoverlay/etc/init.d/S11share)
- [B1] Batocera `524720a`, [Settings.cpp](https://github.com/batocera-linux/batocera-emulationstation/blob/master/es-core/src/Settings.cpp)
- [E1] ES-DE `0b2897d`, [Settings.cpp](https://gitlab.com/es-de/emulationstation-de/-/blob/master/es-core/src/Settings.cpp)
- [E2] ES-DE `0b2897d`, [Android system list](https://gitlab.com/es-de/emulationstation-de/-/blob/master/resources/systems/android/es_systems.xml)
- [A1] Android, [FileUtils.java](https://android.googlesource.com/platform/packages/providers/MediaProvider/+/refs/heads/main/src/com/android/providers/media/util/FileUtils.java), `isDirectoryHidden`
- [A2] Android, [MtpStorageManager.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/media/java/android/mtp/MtpStorageManager.java)

## Open points

- Real times on Miguel's SD cards and card reader; only SSD-backed images were measured.
- Whether Anbernic stock shows or deletes a .coverly folder at the card root; it is closed source.
- What read files almost whole after they were opened in some runs; asking Spotlight not to index and turning read-ahead off did not reliably stop it.
- How a real card's controller behaves when it is unplugged during a write; the image-copy test does not reproduce it.
- Whether renaming over an existing file is safe on FAT and exFAT on each system; the only source found is a 2019 mailing list opinion.
- Whether manufacturer versions of Android list dot folders over MTP and allow creating them; only AOSP code was read.
- Whether Android clean-up apps on the Ayaneo would delete .coverly.
- How each console's system reads exFAT dates with a UTC offset, and FAT dates after a time zone or daylight saving change.
- Whether Batocera removes unknown folders at the root; only its interface code was checked.
- Behaviour and times on Windows and Linux; everything was measured on macOS 27.3.1.
- The suggested sample of 32 files, the 4 s margin and the parser limits are proposals, not measured values.
