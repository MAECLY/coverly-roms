# Command line

[Coverly ROMs](../../README.md) › Command line · **English** · [Español](command-line.es.md)

`coverly` is the same engine as the app, for the terminal. Like the app, it
writes nothing unless you pass `--apply`.

| Command        | What it does                                                                                          |
| -------------- | ----------------------------------------------------------------------------------------------------- |
| `audit`        | Report which ROMs of a library lack cover, screenshot or title art (read-only)                        |
| `catalog`      | Manage the optional Switch and GameTDB catalogues (`switch` or `gametdb`, then `status`, `update`, `remove`)                     |
| `fill`         | Fill missing art from the enabled sources (dry run unless --apply)                                    |
| `integrations` | List, test, save or forget the accounts and keys of online services (`list`, `test`, `set`, `forget`) |
| `library`      | The library on this computer: create it, manage its locations, scan them, import into it (copies unless --move) |
| `organize`     | Sort a pile of loose ROMs into one folder per system (dry run unless --apply)                         |
| `dedupe`       | Find the same game stored twice in a system and set the copies aside (dry run)                        |
| `profiles`     | List the built-in and custom layout profiles                                                          |
| `systems`      | List the known systems and their folder aliases                                                       |
| `undo`         | Undo the last job (fill, organise or duplicates), or the one given with --job                         |
| `update`       | Check for a newer coverly, or install it (verified with minisign)                                     |

```bash
coverly audit /Volumes/SD --missing-only --format csv --output report.csv
coverly fill /Volumes/SD                      # dry run: the plan, nothing written
coverly fill /Volumes/SD --apply --auto-only --system gba,snes --media cover
coverly fill /Volumes/SD --sources libretro,steamgriddb --strategy popularity
coverly organize ~/Downloads/roms             # dry run: a proposal by system
coverly organize ~/Downloads/roms --target /Volumes/SD --copy --apply
coverly dedupe /Volumes/SD                    # dry run: which copy stays, where the rest go
coverly dedupe /Volumes/SD --apply            # set them aside in /Volumes/SD/_Duplicados
coverly dedupe /Volumes/SD --apply --trash    # or send them to the Trash
coverly catalog switch update                 # download the optional Switch name catalogue
coverly catalog gametdb update                # GameTDB's lists, one every 30 seconds; GameTDB must be on in Settings
coverly fill /Volumes/SD --profile esde --media background,box-3d,physical   # any of the art types the layout stores
coverly integrations list                     # which services are on and which keys are set
coverly integrations set steamgriddb          # save a key, typed at a hidden prompt
coverly integrations test steamgriddb         # one request with the saved key
coverly library create --name "My library" --location ~/ROMs
coverly library status                        # the library, its folders and the last imports
coverly library scan                          # read the connected folders again (read-only)
coverly library import /Volumes/SD            # dry run: what would be copied in
coverly library import /Volumes/SD --apply    # copy it in; the source is left as it is
coverly library game show --location ID --path "gba/Game (USA).gba"   # the game's sheet, each fact with its source
coverly library game edit --game GAME_ID --field developer --value "Studio"   # your value wins
coverly library game edit --game GAME_ID --field developer --revert          # back to the source
coverly library game ids --game GAME_ID --set wikidata=Q42                   # correct an external id
coverly library game refresh --game GAME_ID --offline                        # gather again from local data
coverly library collection create "Handheld"                  # a manual collection
coverly library collection add "Handheld" --location ID --path "gb/Tetris (World).gb"
coverly library collection add @favorites --game GAME_ID      # @favorites and @hidden are built in
coverly library collection create "SNES" --rule '{"v":1,"all":[{"field":"system","in":["snes"]}]}'
coverly library collection show "Handheld"                    # its games, in its order
coverly library collection export "Handheld" --format esde --out ~/Desktop --rom-path /userdata/roms   # an existing file is kept; --force replaces it
coverly library collection delete "Handheld" --yes            # asks first without --yes; prints an undo id
coverly library collection undo 42                            # take back the change with that undo id
coverly library collection import --format retroarch ~/Desktop/Handheld.lpl           # preview: nothing is written
coverly library collection import --format retroarch ~/Desktop/Handheld.lpl --apply   # import it
coverly library game tag --game GAME_ID --add "With Ana" --remove "Hard"   # free tags; a new name makes a new tag
coverly library game state --game GAME_ID --status completed --rating 5 --play-time 12:30 --last-played 2026-12-01
coverly library game state --game GAME_ID --revert play-time              # back to what RetroArch or ES-DE said
coverly library game variants --game GAME_ID --set hack,translation      # correct the labels; --none or --revert
coverly library tag list                                      # every tag and how many games carry it
coverly library tag rename "With Ana" "With Ana and Leo"     # prints an undo id
coverly library tag delete "Hard" --yes                       # asks first without --yes
coverly library tag undo 7
coverly library play import ~/RetroArch/playlists/logs --from retroarch-logs   # dry run: nothing is written
coverly library play import ~/ES-DE/gamelists --from esde --apply              # import it; the files are only read
coverly library play undo 3
coverly library check                                         # compare every game with the DATs (the games are only read)
coverly library check --location ID --offline                 # one location, with the catalogues already on this computer
coverly library check --ra                                    # also find each game on RetroAchievements (needs your account)
coverly library game integrity --game GAME_ID                 # the last check of one game: good, bad or unknown, and why
coverly library game achievements --game GAME_ID --refresh    # its achievements and yours, asked again
coverly library export ~/Desktop/my-library                   # writes my-library.coverly-library; --no-art for a small file
coverly library import ~/Desktop/my-library.coverly-library   # preview: what is in it and where its locations are
coverly library import ~/Desktop/my-library.coverly-library --apply   # into a new or empty library
coverly library storage                                       # what each location takes; --by system or --by game for more
coverly library storage --by game --system switch --limit 20  # the 20 biggest Switch games, with their ids
coverly library move --game GAME_ID --to LOCATION_ID          # dry run: what would move and whether it fits
coverly library move --from LOCATION_ID --system ps3 --to LOCATION_ID --apply   # copy, verify, then remove the original
coverly library reclaim                                       # dry run: old updates and demos of games that are here
coverly library reclaim --updates --trash --apply             # send the old updates to the Trash
coverly library location main ID                              # new games go here
coverly library location rule set ps3 ID                      # but new PS3 games go there
coverly library location verify ID                            # what is missing or changed (exit code 1 when anything is)
coverly dedupe --library                                      # duplicates in every connected location, in one plan
coverly audit --library --format csv --output audit.csv       # every connected location in one file, with a `location` column
coverly device add /Volumes/CARD --name "My Anbernic"          # a card or folder of a console; nothing is ever written on it
coverly device list                                           # your devices, connected or not
coverly device compare DEVICE_ID                              # read it and show its games beside the library's
coverly device compare DEVICE_ID --status only-library        # what it does not have
coverly device compare DEVICE_ID --check --system gba         # read whole, on both sides, the games that are in both, and the ones your library may have
coverly device pair DEVICE_ID GAME_ID LIBRARY_GAME_ID        # these two are the same game
coverly device pick DEVICE_ID --system gba                   # choose what goes on it, and see if it fits; nothing is copied
coverly device pick DEVICE_ID --collection "For the train"    # follow a collection: its games go, also the ones added later
coverly device pick DEVICE_ID --search zelda --keep-theirs     # where it has another version, leave that one; --both has the two
coverly device sync DEVICE_ID                                 # read it and list what a copy would write; nothing is copied
coverly device sync DEVICE_ID --apply --yes-this-card          # copy it, with its covers: only new files, nothing there is changed or deleted
coverly device remove DEVICE_ID --game roms/gba/Game.gba       # list what taking a game off it would delete and keep; --apply does it
coverly device change DEVICE_ID --game roms/gba/Game.zip       # the same, to have your library's version instead of the one there
coverly device import DEVICE_ID                               # list the games that only the device has; --all --apply brings them to the library
coverly device sync DEVICE_ID --both-ways                     # both directions: what would go, what would come, and what needs an answer
coverly device kept                                          # what this computer keeps of the games that left a card
coverly device missing DEVICE_ID --take updates,dlc          # choose the updates and DLC that its games lack
coverly device rules DEVICE_ID --skip dlc                    # what goes with every game; with --system or --game, with those
coverly device rules DEVICE_ID --system ps2 --games no        # the PS2 games do not go, but for the ones chosen one by one
coverly device template apply DEVICE_ID small-card            # start from a template; also minimal, full or yours
coverly undo --list
coverly undo                                  # undo the last job
```

### Useful flags

**`fill`:** `--media cover,cover-wide,cover-square,background,logo,icon,screenshot,title,marquee,box-back,box-spine,box-3d,physical,bezel`,
`--profile ID|auto`, `--regions rom,world,usa,europe,japan`,
`--match hash-then-name|hash-only|name-only`, `--scope missing|all` (`all`
needs `--overwrite backup`), `--concurrency 1-6`, `--refresh` (ignore cached
candidates and indexes), `--report table|json`, `--output FILE`. What was not
searched, because a source was down or lacks its key, is counted apart from what
has no art. Exit code 5: no source could be asked and nothing was filled.

**`organize`:** `--layout PROFILE_ID`, `--target DIR`, `--flat`,
`--copy`/`--move`, `--names keep|catalogue`, `--assign FILE=SYSTEM_ID`
(repeatable), `--resume JOB_ID`, `--include-review`, `--offline`,
`--no-external-tools` (do not use unrar, 7-Zip or bsdtar),
`--duplicates set-aside|report|off` (copies already in the library),
`--yes-large` (confirm an apply that writes 10 GB or more), `--skip-large`
(leave those items where they are), `--game-folders`/`--no-game-folders`
(for this run, give each modern game its own folder with `Updates/` and
`DLC/`, or keep everything loose; default: the layout's setting),
`--emulator SYSTEM=EMULATOR|none` (repeatable; lay a system out the way that
emulator expects it, e.g. `ps4=shadps4`), `--emulator-data EMULATOR=DIR`
(repeatable, absolute; where that emulator keeps its cheats, patches and
mods).

**`catalog switch`:** `status`, `update`, `remove`, `--data-dir DIR`.

**`catalog gametdb`:** `status`, `update`, `remove`, `--cache-dir DIR`. `update`
is refused (exit code 2) while GameTDB is off in the settings.

**`library game show`:** also prints the IDs read from the game and the origin of
each image Coverly wrote, and says when the image has changed since or is gone;
with `--json`, `ids` and `art_origins` (its `state` is `current`, `changed`,
`missing` or `unknown`). «On» and «Maybe on» say which devices have it;
`--cache-dir DIR` is for the name catalogues that they are compared with.

**`device all`:** the library and every device in one table, as they were last
read, without the cards. `--in DEVICE`, `--nowhere`, `--only-on-devices` or
`--different`, with `--system`, `--search`, `--limit` and `--json`. What was not
read whole is never told as `not-there`, and every filter says what it cannot
know. `--nowhere` speaks only of the devices that were read. In `--json`,
`not_known` has the devices whose list may be incomplete: `never_read`, `maybe`
(games of the library that may be there) and `unsettled` (games of the device
that the library may have, which `--only-on-devices` leaves out). Each device
also has its `skipped_links` and `unknown_folders`, which were not read: what is
in them may show as `not-there`.

**`device add`:** `--profile ID` when its frontend cannot be told,
`--folder SYSTEM=NAME` (repeatable), `--not-same`/`--is-copy` for a card that
looks like one you added, `--other-folder` when it only looks like the
library. **`device compare`:** `--stored` (the last read, without the card),
`--fresh` (read every file again), `--same-as ID`/`--not-same` (which card it
is, for this command), `--accept-missing` (many games are gone, and that is
right), `--json`. **`device set`**, **`split`** and **`forget`** correct a
device, part two games and forget a device; none of its files is touched. One
with a job halfway is not forgotten: finish the job, or undo it, first.
`set --emulator SYSTEM=ID` says which emulator opens a system there: without
it, Coverly may not know if its updates and DLC can go.

**`device pick`:** `--game ID` (repeatable), or `--system` and `--search`
(together, the games that fit both); `--no` to stop taking them,
`--updates latest|all|none`, `--dlc all|none`, `--art yes|no`,
`--item PATH=yes|no` for one update, DLC or mod of one game, `--json`. It says how
many games will be copied, how many wait for a decision because the device has
another version or format, and which updates and DLC stay in the library, and
why. An update without its game is only chosen with `--game`.
`--collection NAME` makes the device follow a collection of the library: its
games go, and the ones that enter it later too. A game that leaves it is no
longer chosen, and nothing is removed from the device. With `--no` it stops
following it. It does not take `--updates`, `--dlc`, `--art` or `--item`: what
goes with its games is said with `device rules`.
`--keep-theirs` and `--both` answer the games that wait for a decision: leave
the version the device has, or copy yours next to it. Both only fit if their
names differ and it is known that they are not the same game (`device compare
--check`).
**`device sync`:** reads the device and lists each file that a copy would write
and each chosen game that would stay out, with the reason: a format the console
does not show, no folder for its system, a file too big for the card, a name
that is taken, a disc that lacks a track, a game you removed there… `--same-as ID`/`--not-same`,
`--accept-missing` and `--json`.
`--apply` copies them, reads back what it wrote, and never replaces or deletes
a file on the card. A card that does not prove which one it is gets nothing:
the command shows it and ends, and `--yes-this-card` says that it is that one,
for that command only. `--large` allows a very large copy. A copy that stopped
goes on with `--apply --resume JOB_ID`, also if the system connects the card
under another name, and is undone with `coverly undo --job
JOB_ID --yes-this-card`: a game that changed on the card since, or that the
library no longer has, stays. When Coverly cannot tell which card is there, as
with one of fewer than three known files, both take `--same-as DEVICE_ID` too.
If the card does not seem to be the one of that
copy, `--only-what-matches` undoes only what is there of it. `coverly undo`
alone never picks a copy to a device. It ends with 1 if something was not
copied, and with 3 if the device is not there.
The covers go with the games, where the console looks for them, and so do the
other pictures that it shows and your library has. One that is on the card
stays, and none is downloaded. `--missing-covers` also copies those of the games
that were there before, or whose cover you removed on the console. Batocera and
Knulli only show the ones that their list of games (`gamelist.xml`) names, so
Coverly adds the games to it: it keeps a copy of the list on this computer first
and changes nothing that it says. If the console was turned off without shutting
down, that list stays as it is and those games go without covers: start it and
shut it down from its menu before you copy. If the console keeps them in its own memory,
Coverly says so.
**`device remove`** and **`device change`:** `--game` is the path of the game on
the card, or its id (repeatable). Without `--apply` they only list what would be
deleted, what stays and what this computer would keep. A game that the library
does not have for sure, or whose disk is not connected, is copied to this
computer first, and nothing is deleted from the card before that copy was read
back. Saves, licences, keys, BIOS files and files that Coverly does not know
stay. A game that is a folder with such files stays whole; `device remove
--only-known` takes only the files that Coverly knows. `change` needs to know
that they are two versions, or two formats, of one game: if it does not, try
`device compare --check`. If both fit, the old one stays until the new one is
whole; if not, the old one goes first, and it comes back if the copy fails.
Both need `--yes-this-card` as `sync` does, go on with `device sync DEVICE_ID
--apply --resume JOB_ID`, and are undone with `coverly undo --job JOB_ID
--yes-this-card`. They end with 1 if a game stayed as it was, and with 3 if the
device is not there.
**`device import`:** copies games from the device to your library. Nothing on the
device changes, and nothing of the library is replaced. Without `--apply` it only
lists. `--game` is the path of a game on the card, or its id (repeatable), and
`--all` is every game that only the device has. `--also-incomplete` brings the
ones that seem incomplete, and `--other-name GAME` adds the name of the device to
a game whose name is taken. Saves, licences, keys and BIOS files stay on the
device, and covers do not come. A game whose folder has files that Coverly does
not know stays too, with how many they are: it may not run without them. For one
that the library may have, `device compare --check` reads both and says it. An
import that stopped goes on with `--apply --resume JOB_ID`, and is undone with
`coverly undo --job JOB_ID`, also if the system connects the card or the disk of
the library under another name: the card has to be connected, and a game with no
other copy stays. It lists the games that did not come, and ends with 1 if there
are any. The ones that the library has already, also in another format, are
listed too, but do not count. It ends with 0 if there was nothing to bring, and
with 3 if the device is not there.
**`device sync --both-ways`:** copies what you chose, and then brings what your
answers say. Without answers it lists what the two sides do not agree on, and
each one stays as it is. `--answer only-device=bring` is for all of one kind, and
`--answer-game GAME=leave` for one game. The ones of a kind that cannot come are
listed with the reason, and the others come. If the copy stops, nothing is brought.
Replacing and removing games are not done here: it prints the command that does.
**`device kept`:** the copies that undoing needs. `--empty --apply` deletes them
for good, but for the ones that have no other copy: those also need
`--also-only-copies`. `--job JOB_ID` for some.
**`device missing`:** without `--take` it only lists, also what is
already chosen; `--game ID` for some.
**`device rules`:** without options it shows what goes and who said it;
`--prefer-ra yes|no` (of several versions, the one that your library knows to be
compatible with RetroAchievements; off until you say so);
`--games all|chosen` (the whole library, or what you choose), `--take`,
`--skip` and `--inherit` (go back to what the device says) with `updates`,
`updates=all`, `dlc`, `demo`, `cheats`, `art` or `extras:manuals`.
`--game ID` also lists the mods of a game that go beside it (translation patches
and MSU-1 music). None goes until you say it with `device pick ID --game GAME
--item "Mods/FILE=yes"`, and only one patch of a game does: the emulator applies
it by itself, so the original no longer starts there.
`--system ID` says it for the games of one system: with `--games no` they do not
go, not even by a collection, unless you choose them one by one; `--games
inherit` takes that back. The game wins over its system, and the system over the
device.
**`device template`:** `list` shows Coverly's three and yours. `apply ID NAME`
copies at once what it says of updates, DLC, pictures and demos to the device,
and tells what changed; nothing ties them after. What systems, games and single
files say apart stays, unless you add `--drop-exceptions`. `small-card` leaves
out the DLC and the demos, and takes every picture the console shows, not only
the cover. `save ID NAME` keeps what a device says now, and `delete NAME`
forgets one of yours. The games you chose are the same; if the answer on demos
changes, they go, or stop going, with their game.
`pick`, `missing`, `rules` and `template` only change Coverly's list. What you say of
cheats and extras is kept, but they are not copied yet.

**`dedupe`:** `--system gb,psx`, `--level exact,format,version`,
`--one-game-one-rom`, `--keep PATH` (this copy stays; repeatable),
`--keep-rules has_save,verified,…`, `--reset-choices`, `--quarantine DIR`,
`--trash`, `--resume JOB_ID`, `--offline`, `--no-external-tools`,
`--report table|json`, `--output FILE`.

**`library`:** `--library-dir DIR` (the database folder; default: the app's
`<data folder>/library`), then `create --name NAME --location DIR [--location
DIR…] [--layout PROFILE_ID]` (the first location is the main one; nothing is
written into them), `list`, `status [--json]`, `location list|add DIR|remove
ID|update-path ID DIR`, `scan [--location ID]` and `import SOURCE [--location
ID] [--move] [--apply] [--duplicates set-aside|report|off] [--offline]
[--data-dir DIR] [--cache-dir DIR]`. `update-path` moves a whole location whose
drive can't be found by its identity (refused while it is connected). An import
copies by default; games already in the library are only reported. Undo it with
`coverly undo --job JOB_ID`; `coverly organize --resume JOB_ID [--library-dir
DIR]` continues a paused import and records it in the library. The tanda A
spellings `--root` and `add-root` still work. Exit codes: 0 ok, 1 failed, 2 bad
usage, 3 the location is not connected or is on two identical drives.
`location add` refuses a second folder of a drive that has a location (import
it there instead). `location remove` never touches files; when the location has
games it needs `--forget-games`, which forgets their tags, player state,
collections and achievements after saving a backup of the database.

**`library storage`:** `--by location|system|game`, `--system ID` (repeatable),
`--location ID`, `--sort size|title`, `--limit N`, `--json`. Several names of
one file (hard links) count once on macOS and Linux; on Windows each one counts.

**`library move`:** `--game ID` (repeatable) or `--from ID` with `--system ID`,
`--to ID`, `--apply`, `--yes-large`, `--skip-large`, `--resume JOB_ID`,
`--json`. A game stays where it is, with the reason, when something is already
at its place in the other location or when it has a licence file inside.

**`library reclaim`:** `--updates`, `--demos`, `--location ID`, `--trash`,
`--apply`, `--json`. An update is old only on Switch, 3DS and Wii U, when a
newer one of the same game is beside it and the versions in all their names can
be compared. Without `--trash` the files are set aside on the same drive, so
the space comes back when you delete that folder.

**`library check`:** `--game ID` (repeatable), `--location ID`,
`--no-integrity` (only with `--ra`), `--ra`, `--offline` (no request at all),
`--json`, `--cache-dir DIR`. It reads each file once and writes nothing in your
locations. A zipped game is judged by the file inside. **Good**: every file
matches one game of the catalogue. **Bad**: the name says one game and the
content is another, the name marks a bad dump, or a file is missing.
**Unknown**: everything else, with the reason; for a disc whose catalogue lists
only the first track, that track is compared and the rest is not proved. A
second run only reads what changed. Downloading a catalogue happens once per
system.

**`library export FILE`:** `--no-art`, `--devices`, `--force` (replace the file),
`--json`.
The file holds the library's database (games, sheets, collections, tags, player
state, checks, achievements) and the art you chose. It never holds games,
console keys or licences, or the accounts and keys of your services. With
`--devices` it also holds your devices: their names, their games and what you
chose for them, and no serial number or path of this computer for any of them.
**`library import FILE.coverly-library`:** a preview unless `--apply`; `--json`.
Only into a new or empty library: export first if yours has games. A location
is found again by its drive, or by its name and a sample of its files; the
others stay as not connected until you update their path. The library that was
there is kept beside the new one as `library.sqlite3.replaced-…`; to go back,
close Coverly and rename that file to `library.sqlite3`. The devices of that
library go aside with it. Of the ones that come, Coverly asks which card is
which when you connect it: answer with `--same-as`, as it says.

**`undo`:** `--list`, `--job ID`, `--include-later` (with `--job`: also undo
the newer jobs that touched the same folder, newest first).

**`integrations`:** `list [--json]`, `test ID [--json]`, `set ID [--field
user|password|api-key] [--from-env VAR]`, `forget ID [--yes]`. `set` never
takes the secret as an argument: it reads it from stdin (without echo when you
type it) or from the variable `--from-env` names. No output ever prints a
value, only `set` or `not set`. Exit codes: 0 ok, 1 the test failed (wrong
key, missing, service down) or the keychain refused, 2 bad usage, 5 offline or
rate limited.

**Environment:** `COVERLY_SGDB_KEY` (SteamGridDB key), `COVERLY_SS_USER` and
`COVERLY_SS_PASSWORD` (ScreenScraper account, used by `organize`),
`COVERLY_RA_USER` and `COVERLY_RA_KEY` (RetroAchievements). A variable
that is set wins; otherwise the CLI uses the key the app saved in the OS
keychain, and only towards the service's own address (never with
`--steamgriddb-url` or another custom endpoint). `COVERLY_NO_KEYCHAIN=1`
turns the keychain off.

`coverly <command> --help` lists every option.
