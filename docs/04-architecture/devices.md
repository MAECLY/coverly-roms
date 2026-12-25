# Devices (a card beside the library)

> **TL;DR.** A console's card, or its folder, is added as a **device** and compared with the library game by game. Coverly reads only the folders of its games, recognises the card when it returns, and says of each game where it is and **how that is known**. The only thing written on the device is Coverly's own small file, if the user keeps one there. Design: [spec](../superpowers/specs/2026-12-22-devices-design.md); this page covers tranches A1 (add, read, compare) and A2 (the card's own file).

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

The app runs the reads in the background ([`src-tauri/src/devices.rs`](../../src-tauri/src/devices.rs)), one per device and none while a job writes. The command line is `coverly device`. The tables are in schemas v8 and v9 of the library database; they are not part of an exported library.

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
- A copy that is damaged is ignored and written again. Anything with that name that Coverly did not make is never touched. No text of the file is shown, logged or put in an error.

## The folders a frontend reads

`profiles/frontends.rs` holds the folder names each frontend lists, with their source, and `profiles/` uses them for art and for organising. The «Dispositivos» screens write no art: the offer to move covers belongs to a folder opened as a library ([guide](../guide/layouts-and-systems.md#the-folder-each-frontend-reads)). A device keeps the profile it was added with, so one added as `batocera` does not become `knulli` by itself.

## What is never listed

- Outside the places, only the names at the root are looked at, to recognise the frontend. A card with an `Android` folder is not even listed there.
- Names found outside the places, saves, and console keys or licences never reach the database, a log, an error or `--json`. Licences are recognised by name and never opened.
- Boot partitions, and disks that hold a location of the library, cannot be added.

## Limits

- Tried on folders, synthetic files and disk images only: no console has been tried yet. [`scripts/dev/check-device.sh`](../../scripts/dev/check-device.sh) is the first check on a spare card; with `--ficha` it tries its own file too. [`card-file-dmg.sh`](../../scripts/dev/card-file-dmg.sh) writes it on FAT32 and exFAT images (macOS).
- What the comparison cannot tell yet is listed in [TODO](../../TODO.md), block 4.
- Scale: 12,000 games on each side, `src-tauri/tests/devices_scale.rs`; figures in the [tracker](../TRACKER.md).
