# Devices (a card beside the library)

> **TL;DR.** A console's card, or its folder, is added as a **device** and compared with the library game by game. Coverly reads only the folders of its games, recognises the card when it returns, and says of each game where it is and **how that is known**. On the device it writes Coverly's own small file, if the user keeps one there, and the games of a copy: only new files, never over or in the place of another. It deletes a game only when the user asks for that game, and keeps on the computer first what has no other copy. Design: [spec](../superpowers/specs/2026-12-22-devices-design.md); this page covers tranches A1 (add, read, compare), A2 (the card's own file), B2 (choose what goes), C1a (the exact list of a copy, and the copy) and C2 (removing games and changing their version).

## Pipeline

```text
probe        devices/detect.rs     which frontend, from its marks (root, one level)
check_place  devices/places.rs     not the library, not home, not Coverly's data
   │
resolve_storage  identity.rs       which stored card is it?  Sure | Ask | Offline
list_places      listing.rs        every file of the games folders, or «incomplete»
read_storage     read.rs           the scan's games, checked against the listing
store_read       kept.rs           all of it or nothing; many missing → a question
   │
gather_evidence  gather.rs         a few KB of what is new, changed or doubtful
pair_games       pairs.rs          compare() + the pairs made by hand → device_games
device_rows      view.rs           the table: states, counts, search, pages
```

The app runs the reads in the background ([`src-tauri/src/devices.rs`](../../src-tauri/src/devices.rs)), one per device and none while a job writes. The command line is `coverly device`. The tables are in schemas v8 to v11 of the library database; they are not part of an exported library.

## Which card is it

No clue decides alone. `resolve_storage` weighs the volume's id, its serial number, its size and file system, and a sample of up to 64 game files with path, size and date. It answers with a path only when one card fits and no other comes close. If two cards have the same games, an id contradicts the content, or the content changed a lot, **it asks**. An answer lasts while the card is mounted and allows reading only, until the user confirms it; what the read replaced is kept until the answer is confirmed, so «It was not this card» goes back.

## A read is complete or concludes nothing

- `list_places` counts every file of the places. A folder that cannot be opened, or a game the scan reports with files the listing does not have, makes the read incomplete: the folders are named and the last table stays.
- **No link on a device is followed**, wherever it leads; on Windows a junction is one. What is below the folder the user chose is reached only through `real_dir`, `list_dir` and `real_file` (`devices/mod.rs`), which check every step just before opening. A place that is a link, or a link where the last read had games, makes the read incomplete and is named; any other link is passed over, since some systems come with a few, and named in a note (`skipped_links`) when games may be behind it: the table would call them «Only in the library». One that is another name of something that was read is not; that is told by the text of the link, which is never followed. A folder with a link inside is not given to the probes of folder games. A link put there between the check and the opening is an accepted limit: nothing is written.
- If the card leaves or changes in the middle, the read is thrown away.
- When 20 % of the games, and at least 10, are gone, or a whole system with at least 10, Coverly asks before believing it.

## How a state is known

| Evidence | Reads | The table says |
|---|---|---|
| The whole file, on both sides | All of it, only on request | «Up to date, checked» if it is known to be whole, else «identical copy» |
| Checksums listed in a zip or 7z, the SHA-1 of a CHD | A few KB | «according to the file itself» |
| Title id and version | A few KB | «same game and version, not checked» |
| Same system, size and first 128 KiB | 128 KiB | «not fully checked» |

- Facts are kept with the file's path, size and date, and hold while those are the same. A card that returns opens only what is new or changed, plus 32 files at random: if one of them says something else, the whole card is read again.
- **A verdict holds for the facts it was made from** (`facts.rs`). `pair_games` stores with each row a number of both games, and with the storage one of all of them. `device_rows` reads them again in the same pass: a row that does not match says «Not checked», and `outdated` asks the caller to run `pair_games` first. Never read `device_games.relation`, `proof` or `whole` without that check. A game without a pair is «Only in…» only if no unread file of the other side may be it (`doubt.rs`); otherwise it is «Not checked», and the row names the file. After `pair_games`, call `read_twins` (`twins.rs`) and pair again: it reads whole the loose files that an archive of the other side may hold.
- **A read goes past what it cannot read.** `gather_evidence` keeps in `Passed` what it went past, across the rounds of one read, and the files that failed are named in the device (`unread_files`, `unread_library`) and by the command line.
- **Equal is not whole.** A file that ends before what it declares, on either side, is «Seems incomplete», whatever else matches (`whole.rs`).
- None of the cheap steps will ever authorise replacing or deleting a file.

## The card's own file

A folder `.coverly` at the root of the card, 4 MB at most, so that another computer knows the card and does not read every game again. In the interface it is «la ficha».

| File | Holds |
|---|---|
| `card.coverly` | A random id, the size of the card and the system that measured it |
| `index-a.coverly`, `index-b.coverly` | Each game file with its size, date and what was read of it. Written in turns, so one is always whole |

It has the list of the games on the card. It has no name of the user, the library, the console or a computer, no save, and nothing from outside the places.

```text
card_format.rs   bytes ↔ entries; limits on size, lines and paths; SHA-1
card_store.rs    the three files on a disk: put, read back, delete, take turns
watch.rs         the disk at that path is still the same one, asked before each write
card_file.rs     the gate, update_card_file, delete_card_file, look_at_card_file
```

- **`update_card_file` is the only function that writes on a card**, and `delete_card_file` the only one that deletes. Both go through one gate: the card is recognised by itself or confirmed by the user, it is not the library nor a boot partition, it can be written on, and what is there is Coverly's and not of a later version. Nothing else on the card changes, and with the wish off nothing at all.
- **It is written after a complete read that the user asked for**: when adding the card with its tick, with «Comparar ahora», or from «Ficha de la tarjeta…». Connecting a card only reads it. If it says the same already, nothing is written.
- **It is a note, not a proof.** The id is one more clue for `resolve_storage`: two cards with one id, an older copy, or one that went on elsewhere are asked about. A fact it tells holds while the file has the same size and date, and 32 games at random are read each time to check it. A whole-file checksum that another computer read is shown as «Al día, según la ficha de la tarjeta», never as checked.
- A copy that is damaged, or that the disk does not read any more, is ignored and written again beside a whole one. Anything with that name that Coverly did not make is never touched. No text of the file is shown, logged or put in an error.

## What goes on it

Choosing changes Coverly's database only.

```text
choice.rs   which games go, and which of their parts: the rules and who said each one
parts.rs    the updates and DLC of each game: fits there, is there, is missing
space.rs    which version goes, and the blocks everything takes
follow.rs   the collections a device follows, and the games they hold now
draft.rs    the panel: the games being chosen, what is said of them, and their space before storing it
answers.rs  «Qué se lleva»: what the device answers, and the games with an answer of their own
view.rs     `goes`, `will`, `missing` and `stays` of each row; `pick_filter` for a whole filter; `outcome` of a pick
```

- **Does the game go?** `Rules::goes`: the user's yes or no on the game, else «the whole library» (`devices.take_all`), which leaves out demos and updates without their game. Of the parts, the first that says something wins: the game, its system, the device, and what is normal. `resolve` returns the answer **and where it comes from**.
- **What was there stays as it is.** After a complete read, a game that is on both sides gets a pick with `as_is`. It counts only while the game is on the card. No read removes a pick, since «you removed it» needs it; a cut read stores nothing.
- **An update or DLC** goes only if the emulator of the device takes it from a folder, which `translate` answers. With no known emulator it is «not known»: neither counted nor missing. `device set --emulator` settles it.
- **What stays in the library is said with its reason** (`Fit::key`), in the foot of the table and by `device pick` and `device missing`. An update without its game only goes by hand: no filter takes it.
- **Two versions written in different ways** (`v1.2.0`, `v65536`) are not compared: it is not known if the update is there.
- **One version of each game goes.** Releases of a region in other languages, `(En,Fr)` and `(Es,It)`, are two games here, though duplicates and versions treat them as one elsewhere. In order: the one on the card, the one chosen in the settings, the best dump (`dump_rank`, the order of duplicates), the highest revision, one in a connected location, the path.
- **`device_space_needed` is the only sum of space**, for the screen and for the copy to come: whole blocks, folders, covers and the reserve. The cluster and the place of the covers are stored at each read, so it answers with the card away. A game that was not compared yet counts, and the figure is not `sure`. One that is there in another version or format, or that may be the same, is `Will::Decide`: `waiting`, out of the figure and always said.
- **A filter is taken by its games, not by its count.** `pick_filter` receives the `stamp` of what was on screen, a hash of the ids, and refuses with `ChoiceChanged` if they are others. When one game is decided while a whole filter is ticked, the request names the filter in `seen`, and the answer gives its new stamp only if nothing else had changed it.
- **A followed collection is not stored as picks.** `device_collections` has only its id, and `evaluate` says which games it holds now. The app does it in the background ([`device_follow.rs`](../../src-tauri/src/device_follow.rs)), because a rule about art looks at the disks, and passes the result in `RowsQuery::followed`. A «no» of a game wins over its collection. If a disk that is away leaves a game undecided, the collection says so. Hidden cannot be followed; an `as_is` pick stays `as_is`; demos and updates without their game do not enter. What it knows is good while nothing that it came from changes: the collections, the disks, and, for a rule about tags, states or sheets, `facts_mark`. While a collection cannot say, the sheet of a game says that it is not known yet (`GameOn.unsure`), not that it does not go.
- **The panel stores nothing until it is accepted.** `choice` gives the games with their updates and DLC, `draft_space` the figure of what is said so far, and `take_draft` stores it in one transaction. An answer equal to the inherited one is not stored, so a later change of the device reaches that game. What is stored is what was shown: a game with its own answer, on whatever part, does not follow what is said for all, also when the device says it from now on, and an answer about something that the panel did not show stays. `DraftSpace.others` counts the games that go already and would change with the device.
- **The last word counts.** A «no» for a part of a game takes away what was said of its single items, and an item that says the same as its part is not stored.
- **An answer and its origin go together** in every screen: the game, the device or what is normal. Going back to the inherited one deletes the row.
- **«Llevar a…» in the library** and the block in the sheet of a game (`on_device`) use the same commands. They only write in the database, so no disk has to be connected.

## What was removed there

`held.rs`. A game that was on the card at the last complete read and is gone at the next one, of a card recognised without a question, goes to `device_held`. Its row is `Will::Held`: neither copied nor counted, whatever would take it (a pick, a collection or the whole library), and no other version is offered in its place. It is let go when it is on the card again, or when the user says yes or no to it. A read after an answer, a cut one, or one with the question of many missing games open holds nothing.

## What a copy would write

```text
shows.rs   does the frontend list this format, and which folder has the system
plan.rs    plan_sync: the exact files of each game, or the reason it stays out
view.rs    `both` of a row to decide, and `decide_games`: keep what is there, or have both
leave.rs   who may be written on: ask_to_write → accept → one job, on one held disk
```

- **`plan_sync` writes nothing** and has no step that removes, replaces or renames a file on the card. It reads both sides now: the library's files, the names on the card, the free space. The preview of the app and `coverly device sync` call it.
- **A game goes whole or stays out with one reason** (`LeftOut`). Licences, BIOS files and saves are told by name and never opened. An archive with a licence or a BIOS inside, or whose list cannot be read, stays. An archive goes whole: a save inside goes with it.
- **An archive that the console does not open is taken out of it** (`packed.rs`), if there is one game in it and nothing else but what an operating system leaves: the rule of Organizar. `PlannedFile.entry` says which file of the archive goes, and `size` is the one it has out of it. An archive is not trusted: one with a password, a link, a path that leaves, a licence, or a size that its bytes cannot give, stays. Arcade sets and RAR stay too.
- **A disc game goes only with all it needs.** The sheets (`.cue`, `.gdi`, `.m3u`, `.ccd`) are read again when planning, with the name matching of the library scan. A `.sub` beside its `.ccd` goes too, and on PlayStation an `.sbi` with the name of a file of the game.
- **Two versions with the same update** write it once. Another file with the same name leaves the second game out, and the reason says that the name is taken by this copy.
- **The stamp** changes with the card, the library or the choice. The app compares it before it begins, and shows the new list if it changed.
- **Another version that is there** waits (`Will::Decide`). «Have both» is stored as `device_picks.beside` and only offered when no name of the game is on the card.
- **Who may be written on** (`leave.rs`). Two cards of one factory can have the same id and the same games, so only the card's own file proves a card, and only after a first copy that was asked about. Everything else is asked before each job, and the yes is good for that disk while it stays.

## The pictures that go

`pictures.rs`, called by `plan_sync` with an `ArtQuery`.

- **None is asked for on the network.** The original chosen in Coverly if it is kept, else the picture that `resolve_art` finds beside the library's game.
- **Where:** `fit_art(profile, card)`, at each plan. No place of the device is stored. ES-DE and RetroArch without their folder on the card keep them in the console's memory (`NoPictures::Memory`), «Anbernic con Android» does not say where (`Unknown`), and Batocera and Knulli show only what their list of games names (`List`). In the three, no picture goes and the preview says why.
- **A place that is taken stays taken**, in any image format, whatever is there. `PictureTally` counts them.
- **Which games:** the ones that the user chose, also when the game is on the card already. Those that were there from the first day, and those whose cover was removed on the console, are only `offered`: `ArtQuery.of_all` (the tick of the preview, `--missing-covers`) takes them.
- **Every picture the console shows goes**, not only the cover (`EVERY_KIND`).
- **A picture is an item of its own** (`ItemOf::Picture`), right after its game, made for the console (format and box of the slot) before its first byte is written. The same runner writes it, so it is whole or is not there.
- **It never decides about its game.** One that cannot be read is told and the game stays copied. Its game did not get there: it is not copied. Counts, progress, `is_its_card` and `device_held` look at games only, unless the job has only pictures.
- **Undoing** takes the game first and its pictures after, and only if the game went. A picture is proved against the sum in the journal, not against the library, which never had those bytes. One that changed on the console stays.

## How it is copied

```text
journal.rs  one journal for each job, with what knows the card without its row (DeviceTag)
lease.rs    one job on a storage at a time, also between the app and the command line
copy.rs     copy_games: temporary file → flush → read back → «ready» line → final name → «done» line
resume.rs   resume_copy, and whether this is the card of that job
undo.rs     undo_copy, and close_job («Darlo por terminado»)
finish.rs   read again what the job touched, look at some pieces, update the card's file
```

- **It only adds.** Files get their final name with a rename that fails if the name is taken, also when the plan said it was free. The only files it deletes are its own temporary ones and, when undoing, files that a job left and that are still the same, byte for byte.
- **A game that is taken out of its archive** is written by the same steps. The archive is looked at again with the same rule before its first byte, and its entry has to be the one of the plan; the size and the CRC that it lists are checked while it is decoded. The end of the job (`finish.rs`) adds the checksum that was read back to what is known of that game, with the date of the job, so it is «other format» and not a question. That checksum is said once: a later read, «Read everything again», a failed probe or a bad second look drops it. `read_twins` then reads the file whole, except after a bad look: that game waits for the user. A file that was copied as it is gets none.
- **A game is whole or is not there.** All its files are written with temporary names, flushed and read back from the card before any gets its name, and the sheet of a disc is the last. A folder game gets the name of its folder at once.
- **A name is not proof of whose a file is.** The journal notes that a game is about to get its names (`GameNaming`), and that they were taken back (`GameUnnamed`). Only between the two is a file with a final name taken for one of the job. Without them, it belongs to somebody else, whatever its bytes are: two versions of a disc often have the same sheet.
- **A new name is saved with its file.** After the rename the folder is flushed, and on Linux the file too: on its FAT a renamed entry says neither where the file begins nor its size until the file itself is flushed. Undoing flushes the folders it deleted from.
- **The held disk is asked before each file** (`WriteLeave::watch`). A card that left, or another one at the same path, ends the job without writing there.
- **A pause is not a failure.** `Paused` says why: the card left, it gives errors, it is full or locked, the computer is full, a disk of the library left, or the user stopped it. A game with a problem of its own is told and the others go on (`CopyWhy`).
- **Continuing** checks first that the card has what the job left: with five files or more, 80 % of them; with fewer, the user is asked. What is not there any more is told and not copied again. The last game done before the stop is read whole.
- **The path of the card is not part of who it is.** Every path of a device journal is relative to the card, so a copy goes on, or is undone, where the system connects it now (`Writer::resume_device`).
- **What is being undone is not copied again:** `resume_copy` refuses with `DeviceError::WasUndoing`, and the undo is finished or closed.
- **Undoing** looks for each game in the library by its id, wherever it is now (renamed, moved, extracted). A game stays whole if one of its files changed on the card, if a program has one open, or if the library has no file with those bytes. All of that is looked at before its first file is deleted. A disk of the library that is away makes its games wait. If the card refuses to delete a file after others went, the game is told as left in part. In any case the job is over, unless it was stopped, and it can be undone again from the history.
- **A later job keeps what is its own.** An undo leaves alone the places that a job after it wrote or was about to name, also when the device was forgotten and added again in between.
- **A game that is left out leaves nothing.** Whatever the card refused, its files with final names are proved and deleted, and the temporary ones too, before the job forgets it. If that fails the job stops there.
- **There is always a way out.** `close_job` needs only the journal and deletes nothing. If the list of the copy (`<job>.plan.json`) is lost, the job can be undone or closed, and not go on (`DeviceError::ListLost`).
- **Ejecting** takes out the whole disk, so it is refused if any volume of that physical disk has a location of the library, the system, the user's folder or Coverly's data, or if the disk of one of them cannot be known (`volumes/physical.rs`).
- **An undo always asks**, also of a card that proves which one it is (`CopyQuestion.undo` and `.sure`): the yes is to the deleting, and is not taken as an answer about the card. One that stopped is told as an undo (`DeviceJob::is_undoing`), counted over the games that the copy left whole, and is only finished or closed. One that ended does not wait, also with games that stay.
- **What a bad card did not keep** is told of the games that it still has: after an undo they are read from the journal again (`CopyEnd.not_kept_games`).
- **The mock answers as Rust does**: the tests of `mockDeviceCopy.test.ts` have the names of the ones in `src-tauri/tests/device_copy.rs`. Change both.
- **`undo_last` and the undo of other jobs refuse a device job** (`WriteError::DeviceJob`); the app and `coverly undo --job` send it to its own. It does not count as a later job of the library.
- **Tried on real file systems** by `devices_images.rs`, on each format of [the table below](#the-formats-of-a-disk).

## How a game leaves the card

```text
removal.rs      plan_removal: what goes, what stays and why, and what is known of the library's copy
remove.rs       remove_games_from: prove or keep → set aside → look again → delete
keep.rs         devices-kept/<device>/<job>/ in the data folder, with a manifest beside the files
put_back.rs     resume_removal, undo_removal, and put_back_kept without the journal
change.rs       plan_change, change_games and resume_change
change_back.rs  the undo of a change
```

- **Nothing is deleted before another copy was read in the same run.** Either the file of the library was read whole, is the same and is on another volume, or the file of the card was copied to `devices-kept`, flushed, read back and named in the manifest. A location in the network, or a disk that cannot be told from the card, does not count as another copy (`KeepWhy::NotApart`).
- **A file is set aside with a rename before it is deleted**, and looked at again under that name. If it is not the one that was proved, it gets its name back and the game stays (`OutWhy::Changed`).
- **Each name that is given on a card is saved with its file** (`save_named`). On a FAT of Linux the new name has neither size nor start until the file itself is synced, and a card pulled out before that has it empty.
- **What never goes:** licences and keys, BIOS files, saves, states, files of another game, and files that nobody knows. A folder game with such a file stays whole, unless `only_known`. In a folder game, a file that is not as Coverly left it, by its size and date, is read and compared with the one of the library: a console saves there, often without changing a size.
- **A change has two orders.** With room for both, the new one is written and read back first, and only then the old one goes. If not, or if both are a folder with the same name (`Order::OldFirst`), the old one is kept and set aside first; if the copy fails it gets its name back, or is written again from what is kept.
- **After a cut** each file is on the card, with its name or set aside, in `devices-kept` or in the library. The tests cut and fail every step of a removal, of a change in both orders and of their undo, and look for each file after it; `devices_images.rs` pulls out real disks of [each format](#the-formats-of-a-disk).
- **An undo** deletes only the new version that the job wrote, if it is still the same and the library has it, and never writes over a name that is taken. What it cannot put back is told with its reason, and stays kept.
- **What is kept is not emptied by itself.** `empty_kept` leaves the only copies unless it is told, and refuses while their job did not end.
- **`resume_copy` and `undo_copy` refuse these jobs**, and the other way round.
- **In the app** ([`device_out.rs`](../../src-tauri/src/device_out.rs), [`device_kept.rs`](../../src-tauri/src/device_kept.rs)) a removal and a change use the slot, the question about the card and the panel of a copy; `task` says which one it is. A list is applied by its token, and one that is no longer true comes back instead (`expired`). The games to remove are chosen in the same table with `RowsQuery::there`, and ticked by their ids on the device, so that one that the library does not have can go too.

## How a game comes back to the library

```text
bring.rs       plan_bring: what comes, where it goes, and why the rest stays
bring_job.rs   bring_games and resume_bring: a journal (JobKind::Bring) for each location
bring_undo.rs  undo_bring: takes back what has another copy
both.rs        plan_both, keep_answers, then_bring: the two directions at once, and the answers
```

- **Nothing is written on the card,** not even Coverly's own file. Its games are copied, never moved.
- **Nothing of the library is replaced.** A name that is taken leaves the game out (`NotBrought::NameTaken`), unless the user asks for another name. Only a game of one file, or with a folder of its own, can have one: the tracks of a disc are named in its sheet.
- **Saves, licences, keys and BIOS files stay,** known by their names, and are counted in the plan. In a folder game the files with names of saves stay too, and the plan warns about it.
- **Half a game does not come.** The scan lists what opens a game (`.EXE`, `.scummvm`), not its data. If the folder of a game, at any depth below the one of its system, has files of no game that Coverly does not know, it stays and says how many (`NotBrought::OtherFiles`). Saves, licences, pictures and texts do not count.
- **What the library has is looked for in all of it,** file by file, by the size of the content (`Shelf`): the disc of a playlist and the same game in an archive are found too. `InLibrary` is only said of files read whole; the rest is `MayBeThere`, and `compare --check` reads them (`twins_to_read`).
- **What is shown is what comes.** `BringOrder.stamp` is the one of the plan; if the card or the library changed since, nothing is written (`ChoiceChanged`).
- **The library does not list a game until it is whole.** `not_yet` gives the scan the files of an import that did not end, and it leaves them out. If an import ended and had to keep half a game, because its bytes are nowhere else, that half stays out too, until the missing files are there or what came is another thing. It needs the journal: once that one is pruned, the half is listed.
- **One job for each location,** one after another, with the same `group`. If one stops, the next ones do not begin and going on does not bring them: the saved job says how many games they have (`rest`), so the screen tells it too after the app was closed (`not_begun`). An undo is of the whole group, and its result is one.
- **It needs its card, held.** The generic ways of going on and undoing refuse a `Bring` job (`WriteError::NeedsDevice`).
- **The undo never deletes the only copy.** Before a file goes, its bytes are found on the card or elsewhere in the library. If they are nowhere else, or the file changed, the game stays and is told. If the disk that should have them is away, it waits and can be undone again. What a cut left set aside gets its name back before anything is looked at.
- **An undo that ended does not stop the older ones,** also with games that stay: the journal says so (`Op::BringSettled`).
- **The path of the library's disk is not part of who it is** either. If that disk comes back elsewhere, the import goes on or is undone there (`find_location`), and the journal keeps the paths of its header.
- **Both ways** is a copy first and an import after it, each with its own journal. The import is planned again after the copy and does not run if the copy stopped or the plan is another one. Every conflict has an answer, and without one each side stays as it is. An answer for a kind is for the games that offer it, and an error only if none does; one said of a game that does not offer it is always an error. The preview writes the answers in temporary tables and never in the library (`shadow_answers`). `change` and `remove` are not done there: they have their own preview.
- **On the screen,** `deviceCopyStore` has the list that is open, and `deviceAnswers` what was said of each device. When the list runs, what has its own confirmation (change, remove, pair) stays, as the answer of each game, until that is begun, changed or no longer offered. An answer for a kind carries the games that were on screen then, so one that appears later has none. Each answer asks for the list again after 150 ms, and the button stays off while the list is not the one of the answers of now. If the second part does not start, all the answers are kept. An answer of one game is never replaced by the one of its kind: if it is not offered any more, that game is left. The yes to «Is it this card?» lasts from one list to the next while the question and `connected_since` are the same.
- **A device that was forgotten** has no screen: its import is undone from the history (`organize_undo`, which tells it in `brought`).

## The formats of a disk

`devices_images.rs` runs by itself on each format in CI (the `disks` jobs), on image files: [`device-copy-loop.sh`](../../scripts/dev/device-copy-loop.sh) on Linux, [`device-copy-vhd.ps1`](../../scripts/dev/device-copy-vhd.ps1) on Windows and [`card-file-dmg.sh`](../../scripts/dev/card-file-dmg.sh) on macOS. `COVERLY_IMAGES_KINDS` says which ones. A system that lacks a format fails and says what it lacks.

| Format | System | Tried in CI | Not tried |
| --- | --- | --- | --- |
| FAT32, exFAT | Linux | All, and a disk that gives errors | |
| FAT32, exFAT | Windows | All | A disk that gives errors |
| FAT32, exFAT | macOS | All | A disk that gives errors |
| ext4, btrfs, XFS, F2FS | Linux | All, a disk that gives errors, and files of another user | btrfs of several disks or with subvolumes |
| ext4, btrfs, XFS, F2FS | Windows, macOS | | They do not open them without other programs |
| NTFS (`ntfs3` and `ntfs-3g`) | Linux | All, and a disk that gives errors | `ntfs3` without `force`: it refuses to write on a disk that was pulled out until Windows or `ntfsfix` checks it. A card file that `ntfs3` loses in a pull (below) |
| NTFS | Windows | All | A disk that gives errors, files of another account |
| NTFS | macOS | | macOS only reads it: Coverly says that it cannot write on it. Nothing there makes one for a test |
| HFS+, APFS, APFS that tells capitals apart | macOS | All, and files that may not be written | A disk that gives errors |
| FAT16, FAT12, UDF, network folders | Any | | Nothing |

«All» is: copy, take off, change for another version, put back; killed at each step; pulled out at each step and gone on; another disk in its place; full; locked; a file of more than 4 GB; names with accents written in both ways, in other capitals, or that Windows refuses; dates; and the room that is left. A pull in Windows is `Dismount-DiskImage` with its files open, which may flush more than a card that is taken out by hand.

- **No test repairs a disk before it is mounted again.** By hand, on Linux, a pulled FAT32 needed `fsck.vfat -a` and a pulled `ntfs3` needed `ntfsfix`. Without it the system may close the disk for writing: Coverly stops, loses nothing, and says to repair it first if it is damaged.
- **`ntfs3` may leave a card file that cannot be read** (`ESTALE`), and `ntfsfix` does not cure it. Coverly tries to write it again, but tried on that disk (2027-01-01) the system did not let it. Games are copied, gone on with and undone as always, and each job says that the card's file was not updated. Windows' `chkdsk` was not tried.
- **Names are compared without capitals and however their accents are written** (`name_key`), also where the disk would take two: a plan writes nothing beside a name that looks the same. To take a game off, two names are one file unless the card has both with those very letters. The same goes for its line in `gamelist.xml`: one in other letters is its own unless the card has a file with them.
- **What the library calls with `: * ? " < > |` gets `_`** on every format, so that the card can be read anywhere. A disc whose sheet names its tracks so stays in the library (`BadName`).
- **Only FAT32 has a limit for a file**, 4 GB less one byte. The plan leaves it out (`TooBig`).
- **A date is the same within two seconds**, which is what FAT keeps.
- **Who a file is of, and its permissions, are not kept**: what comes back after an undo is of whoever uses Coverly.

## All the devices in one table

`overview.rs` puts the library and every device in one table, from what was last read. It opens no card. The library's games and facts are read once (`view.rs::Library`) and each device is compared with them.

- **«Not there» needs a whole read.** A device that was never read says «Not read». A game that may be there says «May be the same game». One whose files the library has not read yet, or that waits for a comparison, says «Needs comparing». «On no device» speaks only of the devices that were read: it leaves out a game that is, or may be, on one of them, and it names the devices that were never read and says how many games each of the others may have.
- **A cut file says nothing about the pair.** `DeviceRow::told` is the status without looking at cuts, and the cells come from it: a cut copy counts as there only when it is known to be that game. What the library has cut is not told in the column of a device.
- **A pair made by the user counts as there**, with its own state (`by-user`). It proves nothing about the bytes, so it is never «Different» from another copy.
- **A game without a pair is on its device for certain.** What may not be known is whether the library has it: «Only on devices» takes the ones that are certain and says how many it left out.
- **An update or DLC without its game in the library** says «Needs comparing» on a device with games of that system, as it may be there beside its game. The library's filter is not offered for that list.
- **Links that were not followed, and folders that no system claims, are told** in the table, in the library's filter and on the command line: what is in them was not read and may show as «Not there». The folders are kept with the read (`folders_json`, schema 14). A read from before that has none: what it lacks says «Needs comparing» until the device is read again.
- **A game is never joined by its name.** One that is only on a device has its own line, and the other cells of that line are empty: nobody knows.
- **The app keeps one table** (`src-tauri/src/devices_overview.rs`) with a number, its `token`. It is built again when the database file or its journal has changed, and the devices that are out of date are compared first. If one cannot be compared, the table is kept for its own pages only, and the next question builds another. Pages of two tokens do not go together: the screen then asks again from the top.
- **The library's filter asks by game**, and not by entry: any revision on the device counts. It is not part of a smart collection.
- **The sheet goes by revision**: «It is on …» is of the one shown, and a device that only has another one is told in a line of its own.
- `coverly device all` prints the same table, and `coverly library game show` says where a game is. Both compare first the devices that are out of date.

## In a copy of the library

`library export` takes the devices only when the user ticks it, and the tick is off each time. `travel.rs` holds what goes and what is believed of a file.

- **What goes:** the name, the icon, the frontend, the folders and the systems of each device; its games as they were last read, with their files and what proves them; the sample that recognises the card and the id of Coverly's own file; what the user chose, and the templates.
- **What never goes:** the volume's id, its serial number and its label, where it was, the sizes of its disk, when it was seen, what was said of it, what Coverly left on it, the journals and the kept copies. The database of the file is compacted, so a device that was forgotten is not in its free pages either.
- **Where the device is in its disk goes only if it is inside a card.** For a folder on a disk of this computer that would be a path of it, so it does not go, and such a device has to be added again.
- **The links that were not followed and the folders that no system claims do not go.** They are names that a person wrote, and not games. So what the device lacks says «Needs comparing» there, and never «Not there», until it is read again.
- **A read that waits for a yes goes as what there was before it.**
- **An import believes nothing of the file.** The manifest says how many devices come (`devices`): if it does not, every row of them is deleted. Ids, references, types, names and paths are checked before the preview, and one that is wrong refuses the file. What never goes is emptied again before the database takes its place.
- **A card that came in a copy has no volume**, and two without a volume are not on the same one. `resolve_storage` is never certain of it: it asks (`AskWhy::Imported`), whatever the games or Coverly's file say. When the user confirms it, the volume of the card that is there is stored, and it is a card as any other.
- **The devices that were here** are set aside with the library, and its undo brings them back. If there are others since the preview, the import does nothing.

## The folders a frontend reads

`profiles/frontends.rs` holds the folder names each frontend lists, with their source, and `profiles/` uses them for art and for organising. The «Dispositivos» screens move no art: the offer to move covers belongs to a folder opened as a library ([guide](../guide/layouts-and-systems.md#the-folder-each-frontend-reads)). A device keeps the profile it was added with, so one added as `batocera` does not become `knulli` by itself.

## What is never listed

- Outside the places, only the names at the root are looked at, to recognise the frontend. A card with an `Android` folder is not even listed there.
- Names found outside the places, saves, and console keys or licences never reach the database, a log, an error or `--json`. Licences are recognised by name and never opened.
- Boot partitions, and disks that hold a location of the library, cannot be added.

## Limits

- Tried on folders, synthetic files and disk images only: no console has been tried yet. [`scripts/dev/check-device.sh`](../../scripts/dev/check-device.sh) is the first check on a spare card; with `--ficha` it tries its own file too, and [`check-device-copy.sh`](../../scripts/dev/check-device-copy.sh) a copy. [`card-file-dmg.sh`](../../scripts/dev/card-file-dmg.sh) writes it on FAT32 and exFAT images (macOS).
- A game that came from a card has no record of what both sides had then. If it changes on the console later, it is told as another version, and not as «changed».
- The files of an import that stopped are on the disk of the library. Coverly does not list them, and another program sees them.
- Covers do not come, and a cover that is not the library's is only counted. An older Coverly can prune the journal of an import, and then it cannot be undone.
- If Coverly is closed between the end of an undo and its last note in the database, the library's game does not get back its place in the choice of the device. No file is lost.
- A device that was never read travels without a sample: no card can be recognised as its own, and it has to be added again.
- What the comparison cannot tell yet is listed in [TODO](../../TODO.md), block 4.
- Scale: 12,000 games on each side, `src-tauri/tests/devices_scale.rs`, and `crates/coverly-core/tests/devices_copy_scale.rs` for the copy; figures in the [tracker](../TRACKER.md).
