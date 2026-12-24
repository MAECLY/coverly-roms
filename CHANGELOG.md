# Changelog

All notable changes to Coverly ROMs are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Commits follow
[Conventional Commits](https://www.conventionalcommits.org/); a release moves
the notes below from `[Unreleased]` to a version heading (see RELEASING.md).

## [Unreleased]

### Added

- **Games recognised by the ID inside them.** When a file's hash is in no
  catalogue, Coverly now uses the serial or title ID the game itself carries
  (GameCube, Wii, Wii U, DS, 3DS, PlayStation, PSP, Vita, Xbox 360…), so a
  game with an unhelpful file name still gets its real name and its art. A
  hash still wins, a serial shared by different games names none, and a hack
  is never named after the game it changes. Scanning is as fast as before:
  the IDs are read in the background afterwards, and only once per file.
- **New sources, all off until you turn them on** in Settings → Integrations
  and Settings → Sources:
  - **GameTDB**: names, dates, covers, 3D boxes, discs, backs and spines for
    Wii, GameCube, Wii U, 3DS, DS and PS3. It is asked for one thing every 30
    seconds, so a large fill takes hours.
  - **Wikidata**: turns a Switch, PS3, PS4, PS5 or Vita ID into the exact game
    on SteamGridDB, with its title, publisher and date.
  - **x360db**: names, studios and genres of Xbox 360 games. Text only.
  - **eShop images**: icon, banner and screenshots of Switch games, with the
    Switch catalogue and its «Switch icons» option on.
- **Six more kinds of art:** arcade marquee, back cover, spine, 3D box,
  cartridge or disc, and bezel (16:9 or 4:3). ES-DE and Batocera get the ones
  they can show; Coverly's own library keeps them all. Off by default.
- **Backgrounds and icons from the games themselves** on PS4, PS5, Xbox, Xbox
  360, Xbox One and Series, without the network.
- **Where each image comes from.** The game panel says the source, author,
  language, format and size of every image Coverly wrote, links the original,
  and tells you when the file has changed since.
- **Find what is missing.** Filters, smart collections, the art gaps view and
  the audit know every kind of art you use, for example «Missing background».
- **ScreenScraper** also finds games by serial, remembers the ones it found,
  asks for images at the size your layout uses, and shows the daily limit of
  failed searches next to the quota. Near that limit, games it could not find
  for certain are left for another day, and Coverly says how many.
- The game sheet follows your region order.
- On the command line: `coverly catalog gametdb`, the new types in `--media`,
  how each game was identified in `coverly fill`, and the IDs and image
  origins in `coverly library game show`.
- **Devices.** Add the card of a console and compare it with your library,
  game by game.
  - It recognises Anbernic (Linux and Android), muOS, Knulli, Batocera, ES-DE
    and other layouts from their folders, and you can correct the name, the
    icon, the folders and the systems.
  - Each game says whether it is only in the library, only on the device, up
    to date, another version or format, or seems incomplete, and how that is
    known: every byte read, what the file declares, or only its start. «Check
    fully» reads both files whole, and you can pair or part two games.
  - A card that comes back is recognised and read by itself, opening only what
    changed. If two cards look alike, or many games are gone, Coverly asks
    instead of guessing. A card that is away still shows what it had.
  - If a folder can't be read, Coverly says which one and concludes nothing
    about what is missing.
  - **A small file on the card, if you want it.** Coverly can keep a folder
    `.coverly` on the card, 4 MB at most, so that another computer knows the
    card and does not read every game again. It holds the list of the games
    on the card, and no name, save or console. It is the only thing Coverly
    writes there: a tick when you add the card, on at the start, and «Card's
    file…» in its menu to update it, delete it or stop using it.
  - On the command line: `coverly device add`, `list`, `compare`, `pair`,
    `split`, `set`, `card-file` and `forget`.
- **Storage.** A new screen (from Home, the library toolbar and the
  «Locations» tab) shows each location with its drive, a bar of what your
  games, other files and free space take, and how many games it holds; a drive
  that is away stays listed with what was last seen. Below, every game with
  its size split into base game, updates, DLC, demos, mods and cheats, extras
  and art; sort by size, filter by system or location, see totals per system.
  - **Move games** between locations with everything that is theirs. Coverly
    checks the space first, copies, reads the copy back, and only then removes
    the original. It never overwrites, pauses if a drive is unplugged or full
    and can be resumed or undone; tags, player state, collections, art,
    achievements and checks go with the game. A paused move stays in sight
    until you resume or undo it. Undo and resume only act on the disks the
    job used: if Coverly can't confirm one, it changes nothing and says so, also
    when a job wrote in an emulator's folder on another disk. A
    memory card with no identity of its own is recognised by what is in it. If
    another game took the old place, both games keep their files and
    everything you said about them, and undoing several moves of one game
    together takes it, with its tags, back to where it was. A copy of a disk
    is told from the disk the job used by what the job left there.
    A save written while its game moves, or while the move is undone, is
    noticed and kept, and a game you played in its new place stays there with
    its save.
  - **Where new games go.** Choose the main location and, if you like, another
    one for some systems. Rules never move the games you already have; the
    screen offers to.
  - **Free up space.** Old updates (Switch, 3DS and Wii U, when their versions
    can be compared) and demos of games you have, to the Trash or set aside,
    always with a list to confirm and an undo. An update is old only when a
    newer one is whole. A demo of several files leaves whole or not at all,
    and one played since the location was last read stays.
  - **Verify a location.** Reads it again and lists what is missing or
    changed.
  - On the command line: `coverly library storage`, `move`, `reclaim`, and
    `location main|rule|verify`.
- **Duplicates and audit for the whole library.** Duplicates compares every
  connected location in one plan and says where each copy is, and never sets
  aside a file that two places both show (a linked folder, a shared save or
  cover), or one it can't tell from the copy that stays. Right before a copy
  leaves, Coverly reads both and checks that the one that stays has all of it;
  if it is cut short or damaged, even in its music, nothing moves. The
  discs of one game (`CD1`, `(Disk 1 of 2)`, `(Disc One)`, `D1`, `disc2.iso`…), its update and
  DLC, and the files it needs beside it (a split Wii game, `.sbi`,
  `.sub`, `.lsd`, `.toc`, `.mdf`, MSU-1 music) are not left apart, and the copy you played stays, also when
  your emulator keeps its saves in another folder. The discs of a game leave
  together or not at all, also when one of them turns out damaged, changed,
  played or open in a program at the last moment, or when a stopped job goes
  on: the ones that had left come back. A game played since the list was made
  stays, wherever its save is, in any location. An undo that was cut leaves no
  hidden piece of a game behind once it is run again. The audit exports every connected location to one file
  with a `location` column. On the command line, `coverly dedupe --library` and `coverly audit --library`.
- **RetroAchievements.** Connect your account in Settings → Integrations (your
  user name and web API key, kept in the OS keychain) and each game's sheet
  shows its achievements, the ones you earned (normal and hardcore), your
  points and the last unlock. Covers show a badge for «has achievements», «all
  earned» and «version not supported», and the sheet names the supported
  versions. New filters and smart collection fields, for example «with
  achievements left». An optional rule in Duplicates, off by default, keeps the
  copy RetroAchievements supports. Everything is off without an account;
  answers are cached and asked for slowly.
- **Check the library.** Compares every game with its catalogue: good, bad or
  unknown, with the reason; with an account it also looks up the achievements
  of every game. It reads each file once, writes nothing on your drives, looks
  inside a zipped game, judges a game of several discs disc by disc, skips the drives that are away, and can
  be cancelled; the next run only reads what changed. The sheet, the filters
  and smart collections show the result, and files that are missing or changed
  since the last scan. A disc whose catalogue lists only its first track is
  «unknown», with that track compared.
- **Export and import the library.** One `.coverly-library` file with the
  library's database and the art you chose, never games, console keys or
  passwords. The import shows what is in it and where each location is before
  anything changes, goes only into a new or empty library, and can be undone.
  A copy with a path that leaves its location is refused. On Windows, so is one
  from a Mac or Linux with `\` or `:` in a name, and the message says which name.
- On the command line: `coverly library check`, `library export`, `library
import FILE.coverly-library` (a preview unless `--apply`), and `library game
achievements|integrity`.

- **Collections.** Group games however you like; a collection is a label and
  never moves a file. Add games from a game's menu, from the new selection
  bar (⌘/Ctrl-click or Shift-click several) or by dragging them onto a
  collection in the sidebar, which has a «Collections» tab and a «Pinned»
  block. Every change can be undone. **Favorites** (a star on covers and in
  the sheet) and **Hidden** come with every library; hidden games leave
  every view, search and count unless «Show hidden» is on. **Smart
  collections** are saved filters with “any of” within a field and “is not”,
  and a live count while you edit them; «Save this filter as a collection»
  makes one from the filters you have on. Each collection keeps its own sort,
  and manual ones can be put in your own order. Group by collection is in
  Covers, Details and Shelves. Export as Coverly JSON, an ES-DE custom
  collection or a RetroArch playlist; import with a preview that shows how
  each game was matched, and import RetroArch or ES-DE favorites into
  Favorites. When a file with the export's name is already there, the app
  asks whether to replace it or save the new one with a number; it never
  replaces one without asking. An export keeps hidden games; one «Undo» takes back a whole
  import. Removing a location whose games are in collections asks first.
  On the command line: `coverly library collection list`, `show`, `create`,
  `add`, `remove`, `rename`, `delete` (asks first, or `--yes`), `undo` (by
  the undo id a change prints), `export` (`--force` to replace files) and
  `import`.
- **The Showcase.** A library view in shelves: «Recently added» (the last
  30 days, leaving out the games of the library's first scan), «Favorites»,
  «Missing cover» and one per pinned collection, each with its own sort, added,
  removed and reordered as you like (⌘7). The newest game with a background
  opens the page with its logo.

- **Tags, variants and what you played.** Give games free tags from the
  sheet, from «Tag…» on the selection bar or the game's menu, or with
  `coverly library game tag`; rename or delete a tag for every game at once
  in «Manage tags…», each with «Undo». Tags survive a rescan. Games carry
  variant labels (beta, demo, prototype, translation, hack, unlicensed, not a
  game) from their file name, the DATs and ScreenScraper's flags; correct
  them in the sheet and your labels stay. Smart collections that use tags
  keep the tag names when exported, so an import finds (or makes) the same
  tags. Removing a location now always asks first, and says that the tags,
  player state and sheet edits of its games go with it. The sheet has a «Player» section: status (not played,
  played, completed), your rating, notes, play time, last played and times
  played, each with where it came from; your value wins and can go back to
  the source. «Import play time…» reads RetroArch's logs, its history or
  ES-DE's `gamelist.xml` without changing them, shows a preview (games found
  only by name are left unticked) and can be undone. Filters, smart
  collections, sort and group now cover tags, variants and player state, and
  the Showcase opens with «Continue playing». On the command line:
  `coverly library game tag|state|variants`, `coverly library tag
list|rename|delete|undo` and `coverly library play import|undo` (a dry run
  unless `--apply`).
- **A sheet for every game.** Each game in the library has a sheet:
  developer, publisher, release date, genres, players, score, age ratings,
  series, languages and a description, each showing where it came from
  (GameTDB, libretro, titledb, ScreenScraper with your account, or IGDB if you
  turn it on with your own keys; IGDB is shown live and never saved). Edit any
  field in place; your value wins, survives a rescan or a rename, and can be
  reverted to the source. External ids can be corrected and open the game's
  page. «Open full sheet» shows the game's background across the view with
  its logo on it. The art you choose is kept by the library and marked
  «Chosen» in the gallery, so a game on a disconnected drive still shows its
  sheet and art, read-only. On the command line: `coverly library game show`,
  `edit`, `ids` and `refresh`.
- **One view of the whole library.** Opening the library now shows the games
  of every location together, with no folder switcher. The header says how
  many locations there are and how many are not connected. Games on a
  disconnected drive stay in view from their last read, greyed. A banner names
  the drives that are away.
- **Drives are followed live.** Unplugging a drive greys its games within
  seconds. Plugging it back in reads that location again, and the selection
  stays on the same game. A write never starts on a drive that has gone; it
  stops with a message that names the drive.
- Filling art and undoing work per location. Every job records its location
  in the journal, so an undo goes back to the right drive. An undo is refused,
  with a clear message, while a drive it needs is away or mounted at another
  path.
- Organise reports twins inside the pile you are sorting as «already in the
  source», not «already in the library».
- **Locations.** Inicio calls the library's folders «Locations», with the
  main one starred. Every view shows a game on a disconnected drive greyed,
  with a chip that names the drive. Its panel says which drive to connect
  and keeps its actions off until then. The panel also shows each game's
  location and path.
- **Filter and group by location.** The library has a «Locations» tab, a
  location filter and a «Location» grouping; each group names the location,
  its path and how many games it holds, and an offline one names its drive.
- **One fill across every location.** Filling art runs on every connected
  location in one job, one location after another, and one undo reverts it
  all. The plan names the games left out because their drive is away. The
  jobs panel shows how far each location got, and the history shows one row
  per job with its locations.
- **A job pauses the moment its drive leaves.** Unplug a drive while a job
  writes to it and the job pauses before its next file, naming the drive.
  Resume once the drive is back, or carry on without it; it never resumes on
  its own. A job across several locations shows one progress bar from start
  to end. If the drive comes back at another path, the jobs panel says the
  job can't continue there and offers to carry on without it.
- **Update path…** for a location that moved: Coverly checks a sample of the
  files in the new folder, and whether it is the same drive, before it
  changes anything. Below 80 % of the sample it will not save and says why.
- **First-run guide.** With no library yet, Inicio offers «I already have
  games» (read a folder and see what it holds) or «I'm starting from scratch»
  (create the folders for the systems you pick, with a picture of how a game's
  folder is laid out, and undo them from the last step). «Not now» is
  remembered; «See the first-run guide» brings it back as a tour. The summary
  says what Coverly will and won't write in the folder, and the per-game
  picture uses the picked system's file type.
- An empty library or system offers «Import…» and takes files dropped on the
  window as an import. With every drive away it says which one to connect
  instead.
- «Organise loose files» lists the locations that have loose files when there
  is more than one. The audit export names the location it read in the file
  name.
- `coverly library location list|add|remove|update-path`, and `--location`
  on `create`, `scan` and `import`. `add-root` and `--root` still work.
  `coverly organize --resume` of a paused import records it in the library.

- **Your library.** Inicio is now the home of one library on this computer:
  its folders (on this disk or on external drives), a shelf of its systems
  with how many games each holds, and the state of every folder (connected,
  not connected, not found, or on two identical drives). Create it from
  Inicio, with a suggested folder; nothing is written into its folders.
- **Folders on unplugged drives stay visible.** A folder whose drive is not
  connected opens from its last read, with a banner that names the drive;
  actions that need the files wait until it is back.
- **Import into the library.** Pick a folder, or a card or drive from the new
  «Devices» list, and Organise opens as an import: it copies by default
  (the source is left as it is), skips games already in the library, and can
  move instead. Undo it like any organise job.
- **`coverly library`** for the terminal: `create`, `list`, `status`,
  `add-root`, `scan` and `import` (copies unless `--move`; dry run unless
  `--apply`).
- The library lives in its own database in the app data folder, with a daily
  copy (the newest 7 are kept); «Clear cache» never touches it. A damaged
  database is never rebuilt on its own: Inicio offers to restore the last
  copy.
- Five new art slots: wide cover, square cover, background, logo and icon.
  They are off by default; turn them on in Settings › Art. ES-DE gets
  `marquees/` and `fanart/`, Batocera and Knulli get `-marquee` and
  `-fanart` images (also in `gamelist.xml`), and RetroArch gets
  `Named_Logos/`. On a layout without the folder, Coverly keeps the image
  you choose so it is not lost.
- An art gallery in the game panel, with one tab per shape. It groups the
  candidates by source, filters by SteamGridDB style and loads more on
  request. You can tell it which SteamGridDB game the ROM is, by search, ID
  or Steam store link. Your choice survives rescans and Organise.
- SteamGridDB now gives wide and square covers, backgrounds (heroes), logos
  and icons, with your preferred styles first. Logos also come from
  libretro's `Named_Logos`, and ScreenScraper gives wheels, fanart and
  wide covers.
- The game panel shows the game's background in its header with the logo
  on top of it.
- Details can show wide covers as thumbnails (View options › Thumbnail).
- Settings › Sources › SteamGridDB has style order per type, animated art
  and the NSFW, humour and epilepsy filters. Animated art you pick is kept
  as is for the app, and only its first frame goes into a frontend's
  folders. It never plays with reduced motion.
- **Backgrounds: whole or cropped to 16:9.** Settings › Art › Backgrounds
  keeps them whole (the default) or crops their centre to 16:9. It applies
  to the game panel's header, the gallery preview, fills, and backgrounds
  you pick in the gallery. «Whole» now shows the entire image in the panel
  (it was cut to a 3:1 band). The downloaded original is never changed.
- **muOS backgrounds.** The muOS layout now has a background slot, its
  catalogue's `splash/` folder.

### Fixed

- Duplicates and «Organise loose files» no longer set aside a good copy when
  the one that would stay is cut short, empty, damaged or gone. Copies that
  can't be compared (two CHD files, an NSP and an XCI, or two dumps that only
  share a title ID) are now only reported.
- Duplicates keeps the saves, patches and disc tracks that another game still
  uses through a link.
- «Organise loose files» remembers which disks it used. Applying or undoing on
  another disk at the same path changes nothing and says so.
- A job pauses when its disk leaves, even if the system keeps its folder.
- «Organise loose files» says which saves and pictures could not go with their
  game.
- Renaming works on FAT32 cards on macOS when a name has accents, and on disks
  that tell capitals apart.
- Moving a game while an emulator writes its save keeps the new save.
- A game whose save is open in an emulator is no longer deleted after its copy
  to another drive: it stays in both places, and Coverly names the open file
  and says that what you save from then on is only in the original. Undo leaves
  an open game whole where it is, with the other discs of its game, says which
  file to close, and the job can be undone again to bring it back.
- Files dated in the future, from a console whose clock is ahead, no longer
  take several seconds each to move on FAT32.
- Undo takes a game back when a save of its name, or of another game of the
  same name, was already in the folder it went to.
- An import or a move no longer writes on another card swapped in while
  Coverly copies its database, right before it starts.
- A folder game that a stopped Duplicates job was setting aside on another
  drive goes on in the same folder, with no second copy.
- A moved game keeps its tags and state when its folder there is spelled
  another way, when the move was stopped halfway, or when the drive it came
  from is unplugged.
- Undo and resume tell apart two memory cards that look alike by the files the
  job left on them, also for the duplicates of an open folder. A card swapped
  in the middle of a job stops it. A network share, or a card without a serial
  number, is known by the games on it: with the quarantine on the computer, a
  small library with games deleted or changed since may be refused too, and
  then nothing changes.
- Duplicates no longer splits a game in two: discs of one game in different
  places, or an update away from its game, are only reported. The discs of a
  game leave together or not at all, also when their names are not known as
  discs but differ in one short part (`FF7 pt1` and `FF7 pt2`), so a sequel in
  the same folder may stay with a game that is refused. Such games also stay in
  one folder: when only the dates chose the copy of one disc, the one beside the
  disc you played stays instead, and when each disc was played in a different
  folder or disk both copies are left alone. If the disk is pulled
  or Coverly is closed by force between two discs, the copy that was leaving is
  in two places until you resume or undo the job; the one that stays is whole.
- Duplicates shows the copy that will really stay: when what you pick in one game
  changes the copy of another one, both show it, and a pick or a «Leave this game
  alone» that could not be done is no longer shown as done. If the list on the
  screen is not the one Coverly would apply, nothing is moved and the list is
  brought up to date. When setting copies aside cannot start, the screen goes to
  the message that says why.
- If Coverly is closed by force right before it deletes an original, and another
  file takes its name, the original gets a name that can be seen beside it, and
  undoing or resuming the job says which. The same happens when a game saves
  twice in the moment its original goes, and the job says it then. Known: in the
  app, only the window of a move shows the new name; the command line always does.
- Undoing a move keeps both copies of a save, and names the one left behind, when
  one program has the returned one open and another writes the other. A copy that
  a job takes away again, because its original was written meanwhile or another
  file of its game failed, stays when it was written too or a program has it open.
  The same goes for what a stopped extraction had put in place, for a playlist or
  a list of games the job made, and for a copy whose disk has just left.
- When a game was open while it moved, and so is on both disks, its tags, notes,
  collections and art follow the copy you keep, whichever you delete. After undoing
  two such moves, they no longer pass to another game of the same size and date. Nor
  does an undo give them to such a game that took the place a move had left. Tags of
  two games are only joined when the bytes of the file prove that they are one. If
  you delete the original, what you had said about it since the move stays in its own
  entry, marked as missing: a new game may have had that name meanwhile, and its
  tags, art and name no longer pass to the one that moved.
- Undoing a job again works when the first undo left a file that was open, or was
  stopped, and you had put that file back by hand. Coverly said that it was not the
  disk the job used. The same for a job that was stopped. A copy of the disk made
  before the job is still refused. Known: another card with the same identity (a
  clone) can be taken for it after a stopped job, if its files were copied again
  since or all have dates in the future.
- A game that a stopped move left half on each disk is not moved on to a third
  one: resume or undo that move first, or take the game back. If you moved it by
  hand, the old job leaves the rest where it is and says so.
- A game you start while the undo of a large move is still taking others back
  stays whole where you play it. Its ROM went back without its save. Known: this
  is so for moves and imports. With Duplicates, «Organise loose files» and «Free up
  space», a game you played after the job and closed goes back without its new save,
  which stays where you played it: no save is lost, but you have to put it beside
  the game by hand. The undo names it only if the job had moved that save.
- Duplicates that went to a folder you picked, outside the library, can be undone
  and resumed. Coverly refused, saying that the drive was somewhere else.
- A save named `Game.gba.sav` goes with its game.
- «Free up space» suggests nothing when the newest update found belongs to
  another game.
- Undoing a job no longer stops with «No such file or directory» when a game
  with an accent in its name is on an exFAT card on a Mac, which happened after
  the card was taken out and put back. Nothing was lost, but the rest of the job
  could not be undone.
- One file that cannot be undone no longer stops the undo of all the others.
  What can go back goes back, the message names what is left, and the job can be
  undone again to finish it. This holds for every kind of job.
- A duplicates, «Organise loose files», import, move or «Free up space» job
  whose disk is pulled right when an original is deleted after its copy pauses,
  instead of ending with failed files. Resuming the job deletes that original,
  and no longer makes a second copy of it or leaves it behind.
- **A short outage of libretro-thumbnails no longer hides its covers for two
  days.** When its server answered with an empty list, Coverly remembered it as
  «this system is not there». An empty list, a server error or a page that is
  not the list, also in the middle of a fill, now counts as the server being
  down: it is never kept, the last good list is used instead, and lists
  emptied by an earlier version are asked for again. A game for which an
  earlier version found nothing during the outage may take up to two days to
  be looked for again; `coverly fill --refresh` does it at once. The fill, the gallery, the
  title search and `coverly fill` say that the source is not responding, and
  repeating the fill later finds the art.
- A libretro catalogue already downloaded is kept when its server answers once
  that it does not exist.
- A disc that lost one of its tracks kept every missing file of its folder from
  being noticed by the scan. They are now marked as missing.
- The filter panel no longer makes the window scroll, and the toolbar fits a
  narrow window while filters are on.
- A drive that came back while a job ran no longer stays read-only until the
  library is reopened.
- Applying or resuming a fill checks that its drive is still there and is the
  same drive. Another drive at the same letter or mount path is refused.
- An undo after a drive came back at another mount path says so, and no
  longer marks the connected drive as away.
- Dropping a game into an import no longer brings games whose names start
  the same way (`Zelda` brought `Zelda II`). Only split archive parts and
  disc tracks come with it.
- «Organise loose files» and «Duplicates» open on a connected location.
- **A paused fill resumes on a drive that came back at another mount point**
  (`/Volumes/TinyExt` back as `/Volumes/TinyExt 1`), once Coverly has checked
  it is the same drive with the same games and the same files it wrote. The
  job's undo then works at the new path. If any check fails nothing changes
  and the job can still go on without that drive (#74).
- «Start from scratch» proposes `Documents/ROMs` on Linux too, not `~/ROMs`
  (#74).
- The first-run guide calls the group of Doom, ScummVM, PICO-8, TIC-80 and
  friends «Engines and fantasy consoles», like the rest of the app (#74).
- The library sidebar tabs fit on one row. In a narrow window the ones that do
  not fit go under «More»; the open tab always stays in the row (#74).

### Changed

- **The library file moves to schema v5** (collections, tags, player state,
  achievements and integrity) and the cache to v5. An older build refuses to
  open the library; the backup taken before each migration keeps its version.
- The group of Doom, ScummVM, PICO-8 and friends is now called «Game
  engines» everywhere.
- Filling missing art, in the app and with `coverly fill`, keeps art you
  uploaded or picked without a link in the library: it counts as chosen and
  is not replaced.

- «Recent libraries» is now «Recent folders», under «Other folders».
- SteamGridDB images keep SteamGridDB's own order: its API currently sends
  no votes, so tiles no longer show «0 votes», and animated images no
  longer try to load a video as their thumbnail.

### Fixed

- With «Keep the aspect ratio» off, logos and icons were stretched when a
  fill wrote them; they now always keep their shape.

## [0.5.3] - 2026-12-24

Fixes for Duplicates, for undoing and resuming jobs, and for covers that went
missing after an outage of libretro-thumbnails.

### Fixed

#### Duplicates: which copy leaves

- **Duplicates no longer sets aside a good copy when the one that would stay is
  cut short, empty, damaged or gone.** Right before a copy leaves, everything
  in it is looked for in the copy that stays. If something is missing or can't
  be read, both stay and the result says why. This includes damage in the music
  of a disc and in the table of contents of a PBP.
- Copies that can't be compared (two different CHD files, an NSP and an XCI, or
  two dumps that only share a title ID) are now only reported, also when
  «Organise loose files» finds them.
- The files a game needs beside it count: the other parts of a split `.wbfs`,
  `.mdf`, `.sbi`, `.sub`, `.lsd`, `.toc`, PS3 keys and MSU-1 music. A copy that
  has them does not leave when the one that stays lacks them.
- The copy you played stays also when your emulator keeps its saves in another
  folder (`NDS/saves/`, `RetroArch/saves/`, `Saves/CurrentProfile/`…), gives
  them another extension (`.ss1`, `.1.mcr`, `.bkr`…) or writes accents in
  another form. A save named `Game.gba.sav` goes with its game.
- A game you played after the list was made is left in place, also when a
  stopped job goes on.
- Saves, patches and disc tracks that another game still uses through a link
  stay, and one file seen in two places is not taken for a copy.
- Comparing copies follows the «External tools» setting and
  `--no-external-tools`, and never runs a program that is inside the library.

#### Duplicates: games with several discs, updates or DLC

- Duplicates no longer splits a game in two. Its discs leave together or not at
  all: if one turns out damaged, changed or played at the last moment, the ones
  that had left come back, also when a stopped job goes on. Discs in different
  places, tracks without their CUE, a game whose update or DLC would stay
  without it, and an update in another game's folder are only reported.
- Discs are known by more names: `CD1`, `(Disk 1 of 2)`, `[Disc 1]`,
  `(Disc One)`, `D1`, `(1)`, `disc2.iso`, and names that start with a serial.
  Names that only differ in one short part, such as `FF7 pt1` and `FF7 pt2`,
  are kept together too.
- The discs that stay are in one folder. When only the dates chose the copy of
  one disc, the one beside the disc you played stays instead. When you played
  each disc in a different folder, both copies are left alone.

#### Duplicates: the screen

- Duplicates shows the copy that will really stay. When your pick in one game
  changes the copy of another, both show it, and a pick or a «Leave this game
  alone» that could not be done is no longer shown as done.
- If the list on the screen is not the one Coverly would apply, nothing is moved
  and the list is brought up to date. When setting copies aside can't start, the
  screen goes to the message that says why.
- A stopped job that goes on says when it could not delete an original, instead
  of counting it as set aside.

#### Games and saves in use

- A game that a program has open is no longer deleted after its copy to another
  disk, which lost what it saved next. Duplicates leaves it in place with the
  other discs of its game and says so. «Organise loose files» keeps the original
  besides the copy and names the open file.
- A save or a game written while Duplicates copies it to another disk, or while
  that job is undone, is kept, also a memory card over 4 MB on a FAT32 card. A
  copy that Duplicates or an undo takes away again stays if a program wrote it
  or has it open. A game that saves twice in the moment its original goes keeps
  both saves, the older one under a new name beside it.
- Files dated in the future, from a console whose clock is ahead, no longer
  take several seconds each to go to another disk on FAT32.

#### Undoing and resuming a job

- Undoing a duplicates job never deletes the only copy left of a game, nor a
  file that is not the one it set aside.
- One file that can't be undone no longer stops the undo of all the others, in
  every kind of job. What can go back goes back, the message names what is left,
  and you can undo the job again to finish it.
- An undo leaves a game that is open where it is, whole, with its other discs,
  and says which file to close before you undo again.
- Undoing a job no longer stops with «No such file or directory» when a game
  with an accent in its name is on an exFAT card on a Mac, after the card was
  taken out and put back.
- A duplicates job pauses when its disk leaves, and so does an «Organise loose
  files» job whose disk is pulled right when an original is deleted after its
  copy. Resuming finishes that original, without a second copy of it and without
  leaving a disc apart from its tracks.
- Undoing or resuming a job with another card at the same path changes nothing
  and says so.
- An undo that was cut leaves no hidden piece of a game behind once it is run
  again. An original that lost its name to another file gets a new one that you
  can see beside it.

#### Covers

- **A short outage of libretro-thumbnails no longer hides its covers for two
  days.** An empty list or a server error now counts as the server being down:
  the last good list is used, and the fill, the gallery, the title search and
  `coverly fill` say that the source is not responding. Repeat the fill later to
  find the art. A game that an earlier version did not find during the outage
  may take up to two days to be looked for again; `coverly fill --refresh` does
  it at once.
- A libretro catalogue already downloaded is kept when its server answers once
  that it does not exist.

### Known limits

- **Close your games before you undo a job.** If you played a game after the
  job, its ROM goes back but its new save stays where you played it. No save is
  lost, but you have to put it beside the game by hand. The undo only names, or
  counts, a save that the job had moved, so the first save of a game is not
  mentioned.
- Coverly can't see that a file is open in a program of another user, or on
  another computer that uses the same network share.
- Discs whose names Coverly does not know are kept together by how alike they
  are. A sequel in the same folder may stay in place with a game that is left
  alone, and discs with very different names are not recognised as one game.
- With «Organise loose files», if a program writes to a disc file that was just
  copied and a later file of the same set then fails, what it wrote to that copy
  is lost. The original always stays, and saves are copied after the set, so
  they are not at risk. This was already so in 0.5.2.
- If the disk is pulled or Coverly is closed by force between two discs, one
  copy is in two places until you resume or undo the job. The one that stays is
  whole.
- On some FAT and exFAT cards the system can't refuse to replace a file while
  another is renamed. Coverly checks right before, but a file that another
  program creates with that very name in that instant could be replaced.
- Two cards cloned from one image have the same identity, and Coverly can't tell
  them apart. Undo or resume a job with the card it was done on. Jobs done with
  an earlier version don't check the card at all.
- A network share or a card without a serial number is known by the games on it.
  If the folder of set-aside copies is on the computer and you have deleted or
  changed games since, a small library may be refused; then nothing changes.
- When a resumed job gives an original a new name, only the command line says
  so, not the app.

## [0.5.2] - 2026-11-15

### Fixed

- Settings scrolls like a preferences window: the header and the section list
  stay in place and only the section on the right scrolls, with its scrollbar
  inside it. On a short window the section list scrolls on its own and keeps
  the search at its top. Long sections such as Credits no longer stretch the
  whole window.

## [0.5.1] - 2026-11-14

### Changed

- The bundled `LICENSES/` folder now carries the MIT licence of shadcn/ui,
  which the interface primitives start from, and `THIRD-PARTY-NOTICES.md`
  names the source and licence of every image the app ships.

## [0.5.0] - 2026-11-14

### Added

- Two arcade systems: Cave CV1000 (`cave3rd`), whose sets stay in Batocera's
  `cave3rd/` folder, and Taito Type X (`typex`), where each folder inside
  `type-x/` is one game. Coverly never opens anything inside a Type X game; its
  shelf says it runs only on PC.
- One folder per game for modern consoles: Organise moves a game, its
  updates and its DLC together into `<System>/<Game>/`, with the updates in
  `Updates/` and the DLC in `DLC/`. Only the folders that get content are
  created. The new «Coverly» library layout has it on; every other layout
  has a switch for it in Settings → Library. The plan shows each game with
  its updates and DLC beneath it and a preview of the folder it will make,
  and the whole run can be undone.
- Demos become games of their own, in a `<Game> (Demo)` folder, and are
  linked to their game by name.
- Versions and regions in names: updates are named with the version read
  from the file (3DS, Wii U, Switch when in clear, PS3, PS4, Vita, PSP,
  Xbox 360), and the region read from the title or product code is added to
  the game's name. Two regions of one game get two folders.
- Updates, DLC, demos and system titles are now recognised on more
  consoles: 3DS, Switch, Wii U, Wii and WiiWare, PS3, Vita, PSP, PS4, PS5,
  Xbox 360, Xbox One and Series. Anything unclear stays unknown and is left
  where it is.
- Retro revisions such as `(Rev 1)` or `(v1.1)` are grouped as versions of
  one game in the library and in Duplicates, where the newest is the
  suggested keeper. On disk they stay as they are.
- The library scan, Organise and Duplicates respect a game's `Updates/`,
  `DLC/`, `Mods/`, `Cheats/`, `Extras/` and `Saves/` folders: their files
  are never moved out as loose games nor reported as copies of the game.
- `coverly organize --game-folders` and `--no-game-folders` override the
  layout's setting for one run.
- Mods, translation patches and cheats are recognised and linked to their
  game without opening any key: patches (`.ips`, `.bps`, `.ups`,
  `.xdelta`, `.ppf`) by the CRC32 of the ROM they were made for, their
  name or their readme, minding copier headers; cheats by the game's name,
  serial or title ID (`.cht`, `.pnach`, Dolphin and PPSSPP `.ini`, Azahar,
  Switch, RPCS3, shadPS4 and Xenia files); texture packs, LayeredFS and
  Atmosphère mods, Cemu graphic packs, rePatch folders, Mesen HD packs and
  MSU-1 sets by their folder. With the «Coverly» layout Organise puts them
  in the game's `Mods/` or `Cheats/` folder, created only when something
  goes in, and the run can be undone. One that fits no game, or several,
  stays where it is and the plan says why; nothing is ever deleted.
- Emulator layouts: Organise can lay a system out for its emulator
  (shadPS4, RPCS3, Azahar, Cemu, Vita3K, Ryujinx and yuzu, RetroArch,
  DuckStation, PCSX2, Dolphin, PPSSPP, Xenia, Flycast, Mesen) and for
  frontends such as ES-DE. Each system group has an «Emulator» choice and a
  preview of how the game will look for it. Updates and DLC that an
  emulator installs stay in the library with a note to install them there;
  nothing is ever extracted, decrypted or installed. A patch the emulator
  cannot use as it is, or one made for a ROM with a different header, says
  why in the preview.
- `coverly organize --emulator SYSTEM=EMULATOR` lays one system out for an
  emulator (`none` keeps the library's own layout), and
  `--emulator-data EMULATOR=DIR` names the emulator's own folder, where its
  mods, cheats and patches go; without it they stay where they are and the
  plan says where they belong.
- Updates, DLC, demos and revisions are shown inside their game in all six
  views: a summary such as «+3 DLC · v1.05» under each cover (a dot with
  the same text for screen readers at the smallest sizes), a tray of DLC
  art under the big cover in Gallery, a tree in Details with «Versión» and
  «Contenido» columns that opens with the arrow keys, typed groups (base,
  Updates, DLC, Revisions, Demo) in Columns, a row for each update and DLC
  with its own art in Art slots, and DLC edges behind the game's box in
  Shelves, with an «Al lado» option. When the newest update is missing it
  says so in text, not only by colour.
- Game panel: the version installed against the newest one the library
  holds, the DLC with their art, the related demo, the revisions (for retro
  games the highest Rev is the default; you can choose another and it is
  kept) and how many mods, cheats, extras and saves the game's folders hold.
- Content filters: «Tiene actualizaciones», «Le falta la última
  actualización», «Tiene DLC» and «Solo demos», and a «Complementos sin
  juego base» list with the updates and DLC whose game is not in the
  library, each with a way to see the game it belongs to when there is one.
- The art an update, DLC or demo carries in the clear (3DS CIA icons, Vita,
  PS4 and PS5 icons, Wii U icons and TV banners, PS3 and Xbox 360 icons) is
  read into an art slot of its own beside that file, with its origin, and
  shown in the game panel and in Organise; Organise keeps it with its file.
  Key, ticket and licence files are never opened, an art file already there
  is kept, and the read can be undone.
- 3DS region and country by product code (`CTR-P-AXXE`, `KTR-…`), from a
  table checked against 3dbrew and GameTDB: the region, or the country when
  the letter names one, is added to the name only when the name has no
  region yet. A letter the table does not know is flagged in the plan and
  in `coverly organize`, and nothing is guessed.
- Extras in the game panel: a game's `Extras/` folder is listed by
  category («Banda sonora», «Manuales», «Arte», «Vídeos», «Temas y
  avatares», «Guías» and your own), each file with its kind, whether it is
  official and its tags. Add files with «Añadir archivos» or by dropping
  them on a category; they are copied with a check, the originals stay where
  they are, key files and hidden files are left out, and a large copy runs in
  the background with progress and a way to cancel. Rename, move between
  categories, tag («tema del jefe final»), create, rename and remove your own
  categories, filter by text or tag and select several files at once. Every
  change can be undone; a removed file goes to the Trash, or on a drive
  without one is set aside inside the library, and is never deleted.
  Categories live inside `Extras/` (on disk in English: `Soundtrack/`,
  `Manuals/`, `Artwork/`, `Videos/`, `Themes/`, `Guides/`); no folder is
  ever made next to the game's own.
- `extras.json` inside `Extras/` keeps each file's kind (audio, video,
  image, document), whether it is official or yours, where it came from and
  its tags. Files moved or renamed outside the app are matched back on the
  next scan and keep their tags; one that has gone is shown with «Olvidar»
  instead of being dropped. A file Coverly cannot read is left untouched, a
  copy is saved beside it and the panel says so; one written by a newer
  Coverly is shown read-only.
- Official extras are recognised and, with the «Coverly» layout, placed by
  Organise in the game's `Extras/`, in the plan, applied and undone like any
  other move: PS3 `.p3t` themes and theme and avatar packages, Vita theme
  packages, PSP `.ptf` themes, Xbox 360 themes, gamer pictures, avatar items
  and videos (by their content type, without any key) and 3DS soundtrack
  `.cia` files. Manuals that live inside the game on 3DS, Wii U, Switch and
  Vita stay there, and the panel says so. Retro systems have no official
  extras; a music rip (SPC, NSF and NSFe, GBS, VGM and VGZ, PSF) whose tags
  name a game in the library is suggested for its «Banda sonora».
  `coverly organize` lists the extras under their game and says what it
  wrote to `extras.json`.
- An in-app player and viewer for extras: audio plays in a mini player that
  keeps going while you browse other games, and video, images (with zoom and
  pan), PDF manuals and text files such as `.nfo` open in a viewer. All of it
  works from the keyboard and follows the reduced-motion setting. PDFs are
  shown without running any script they contain.

### Changed

- The status bar and the sidebar count games: a game counts once, its
  updates, DLC and revisions never count («dentro de ellos: N
  actualizaciones y M DLC (no cuentan como juegos)»), and demos do count.
  The sidebar's first entry is «Todos los juegos».
- 3DS region letters follow the verified table: `C` and `U` no longer add
  China or Australia to a name, `R` now adds Russia and `V` and `X` add
  Europe, and `T` and `U`, which no 3DS game uses, are flagged as unknown.
- A licence file beside a game (`.rap`, `.rif`, `.tik`, `.edat` and
  similar) may move with it, by a rename on the same drive only, when its
  name matches that one game. It is never opened, read or copied; when it
  is unclear which game it belongs to, it stays where it is.
- `keys.txt`, `otp.bin`, `ticket.db`, `eeprom.bin` and `.edat` files are now
  treated as key material and never opened. Files with a fixed key name
  (`prod.keys`, `seeddb.bin`, `work.bin`, `keys.txt` and the like) belong to
  no single game and always stay where they are.
- Firmware packages, shader caches and emulator settings files are shown as
  «not a game» and left where they are.
- Duplicates never removes a game whose folder holds updates or DLC; it only
  reports it.
- The app's content security policy now lets it play and show files only
  through grants it hands out for one extras file at a time, inside the
  library; key and licence files and hidden files are never served, and
  plugins, frames and other sources stay blocked.
- `Extras/` is not copied to devices; each category keeps a setting for it,
  off by default, for when device sync arrives.

### Fixed

- `organize --apply` into a folder that does not exist yet creates it when
  its drive is there, instead of stopping with «volume gone»; a drive that
  really is missing still stops the run before anything is written, and
  undo removes the folders it created when they are empty.
- A demo with no region in its name links to the game whose region
  matches, else the World or USA one, not the first by name.
- A name that already ends in a region word (`New Super Mario Bros 2 USA`)
  is no longer given the region twice.
- `coverly organize` no longer lists a licence that moves with its game
  under «Staying where they are».
- Organise's «Choose a system…» selects have an id and a name, so the
  browser no longer reports them as unlabelled form fields.
- A translation patch named after its ROM plus translation tags
  (`Game (USA) [T-Es].ips`, `[T-En by …]`, `[T+Spa]`, `(Traducido)`) is
  linked to `Game (USA)` when the rest of the name matches exactly and only
  one game has that name; otherwise it stays where it is, as before.

## [0.4.0] - 2026-11-03

### Added

- Settings → Integrations: one card per service Coverly talks to on your
  behalf (SteamGridDB, ScreenScraper, the Switch name catalogue and a link to
  Updates). Each card says what the service is for and what it unlocks, shows
  its status (not set up, saved, connected, error with the reason and what to
  do, daily quota used up, off), and has «Test connection» (works, wrong
  credentials, offline, service down), «How to get the key» on the service's
  own account page, turn off without deleting, «Forget credentials» with a
  confirmation in the page, a note of what is sent, and links to its credit
  and its place in the Sources order. Key fields are masked, can be shown
  while you type and are never filled with the saved value. Services planned
  for later are listed under «Coming later». The settings search finds every
  service and field.
- ScreenScraper quota on its card: requests used today of the daily maximum
  and the threads allowed, when the service reports them.
- Keychain messages per system: a keychain that is locked, unavailable or
  refuses access (permission denied) says what to do on macOS, Windows or
  Linux. A connection test on a keychain that cannot be read reports the
  keychain error instead of «not set up».
- Fill, Organise and their summaries point to the right card when an
  account is missing, a key is refused, a quota is used up or the Switch
  catalogue is off.
- `coverly integrations list|test|set|forget`. `set` reads the secret from
  stdin (without echo on a terminal) or from the variable `--from-env`
  names, never from an argument; no output prints a value. `fill` and
  `organize` read the keys the app saved in the keychain when the matching
  `COVERLY_*` variable is not set, only towards the service's own address;
  `COVERLY_NO_KEYCHAIN=1` turns that off. `fill` names
  `coverly integrations set steamgriddb` when the key is missing, and
  `catalog switch` names the Integrations tab when the catalogue is off.
- One list of integrations, shared by the app and the CLI, feeds the tab,
  the settings search, the notices and `coverly integrations`. Tests fail
  when a service has no credit, asks for a key the list does not know, or
  links its help anywhere but its own site.

### Changed

- Settings → Sources keeps only the order of the sources, with «Set up in
  Integrations» on the ones that need an account.
- The Switch name catalogue (on/off, icons and the fallback address) moved
  from Sources to Integrations. Your setting is kept.
- Keys and accounts saved before keep working: they are read from the same
  keychain entries.
- Settings, their export and their import never carry a key or a password,
  only whether one is saved; a test fills every key and checks.
- «See the plan» under «Coming later» opens the public roadmap page
  (coverly-roms.maecly.com/roadmap/) instead of the repository's TODO.md.
- The README, in English and Spanish, documents Integrations, the
  `coverly integrations` command and how the keychain is used, names the
  Switch catalogue in the data FAQ, and links the English features and
  roadmap pages under /en/.

### Fixed

- Typing a secret at the CLI's hidden prompt always gives the terminal its
  echo back, even when a signal ends the prompt; a value typed after the
  id is refused without being echoed.
- A link from another screen to a settings tab moves the focus to that tab,
  and Back from Settings or from a card returns to where you left (the
  fill wizard reopens on its step).

## [0.3.0] - 2026-11-02

### Added

- Windows on ARM64 builds of the app and the command line.
- 64 retro systems (118 in all), each with its folder names, extensions,
  libretro thumbnails folder, libretro-database DATs and ScreenScraper id
  where one exists, and the folder each built-in profile really uses:
  - Disc consoles and computers: PlayStation 2, 3DO, PC-FX, CD-i, Amiga
    CD32, CDTV, Jaguar CD, FM Towns.
  - Early consoles: ColecoVision, Intellivision, Vectrex, Odyssey² /
    Videopac, Channel F, Arcadia 2001, Super Cassette Vision, Jaguar.
  - Add-ons: SG-1000 / SC-3000, Sega Pico, SuperGrafx, 64DD, Satellaview,
    Sufami Turbo.
  - Handhelds: Supervision, Game.com, Mega Duck / Cougar Boy.
  - Computers: ZX Spectrum, ZX81, Amstrad CPC, BBC Micro, Thomson MO/TO,
    Dragon 32/64, TRS-80 Color Computer, TI-99/4A, X68000, X1, PC-98,
    PC-88, Plus/4, PET, C128, Atari XE / XEGS, MSX2, MSX turbo R,
    Apple II.
  - Fantasy consoles: TIC-80, WASM-4, Arduboy, Uzebox, LowRes NX,
    Vircon32.
  - Ports and engines: Doom, Quake, Cave Story, Wolfenstein 3D, Mr. Boom,
    Dinothawr, Lutro, Solarus, Flashback, Rick Dangerous. A game that is
    a folder (`Freedoom Phase 1/`) moves as one item.
  - Arcade: Sega Model 2, Model 3, NAOMI 2, Triforce. A MAME set's CHD
    folder moves with its `.zip`.
- Headers and DAT hashes identify the new systems where they can. Shared
  extensions such as `.bin`, `.rom`, `.dsk`, `.tap` or `.hex` never pick a
  system on their own: only a system folder, a header or a hash does,
  otherwise the file goes to review.
- Organise: the «left in place» system picker groups systems by family
  (consoles, handhelds, computers, arcade, engines). A profile with no
  folder for a system says so and names the folder it creates.
- System icons for the new systems: RetroArch silhouettes where a neutral
  one exists, the short label mount otherwise.
- Nine more systems (127 in all): GameCube, Wii and WiiWare, Wii U, 3DS,
  Switch, PS Vita, PS3, Xbox and Xbox 360. Each one is identified from the
  plain header of its own format (disc header, NCSD/NCCH, XCI and PFS0
  tables, PARAM.SFO, XBE, XEX, STFS), reading a few kilobytes and never the
  whole game. Encrypted parts are never read: a Switch title id comes from
  the file table or the file name.
- Nintendo DS knows DSi-enhanced games and DSiWare from their header,
  without a separate system.
- A game that is a folder (PS3 game folders, PS Vita apps, Wii U game
  folders, Xbox and Xbox 360 game folders, split Switch files) moves as one
  item, shows its size in the plan, appears as one game in the library and
  is never split. Moves across drives copy and check every file before the
  original is removed, and can be undone.
- Updates and downloadable content are listed right under their game, and
  duplicates of the same game by title id are reported with the newer
  version suggested as the one to keep.
- Covers: the icon some games carry inside their files (PS3, PS Vita,
  Wii U, 3DS, Xbox 360) is used when no other source has a cover.
- Four current-generation systems (131 in all): PS4, PS5, Xbox One and
  Xbox Series. PS4 and PS5 game folders are identified from `sce_sys/`
  (`param.sfo`, `param.json`) and PS4 packages from their plain header;
  Xbox One and Xbox Series folders from `MicrosoftGame.config` or
  `AppxManifest.xml`. Nothing encrypted, no key and no licence is ever
  read. Xbox Series is catalogued only and marked «no emulator»; a game
  counts as Xbox Series only when its configuration says it targets that
  console. Updates, DLC and patch folders are listed under their game.
- Covers for PS4, PS5, Xbox One and Xbox Series try the icon the game
  carries first, then the other sources.
- Organise asks for confirmation, with the exact size, before writing
  10 GB or more.
- Optional Switch name catalogue from blawar/titledb (MIT), off until you
  turn it on in Settings → Sources. It downloads one region and language
  (by the app language, with a US English fallback), keeps only the title
  id, name, publisher, release date and region, refreshes at most once a
  week and is never shipped with the app. A file without `[0100…]` in its
  name is named from its NCA ids. Switch icons from the catalogue are
  opt-in and kept in a local cache; a second online source can be set as a
  fallback; with no network the file name is used.
- A Switch or 3DS game whose name cannot be read without console keys is
  labelled «Encrypted» instead of guessed. Coverly never reads, asks for,
  downloads or ships console keys.
- Loose executables and title metadata are classified from their plain
  headers (Switch `.nro`/`.nso`/`main.npdm`/`.nca`, GameCube and Wii
  `.dol`, Xbox `.xbe`, Xbox 360 `.xex`, Wii U `.rpx`/`.rpl`/`.tmd`,
  PS Vita, PS3 and PSP executables and backups, 3DS `.3dsx`): homebrew,
  game, update, DLC, or «part of a game» that is never moved on its own.
- Each item that writes 10 GB or more asks «Yes / Yes to all / No», with
  its size and the free space left on the target, in the app and in
  `coverly organize`; `--skip-large` leaves those items where they are
  without asking.
- Folder games inside zip and 7z archives (PS Vita, PS3, PS4, Wii U and
  others) are recognised from the archive listing, without extracting.
  PS Vita archives stay compressed; the others are extracted after you
  confirm, and PS4 is told apart from PS Vita.
- Loose multi-disc games are grouped into one set with an `.m3u` when the
  disc headers or the DAT hashes agree, with a note when a disc is missing.
- «Credits» settings tab: every cover and metadata source, database,
  technical reference, library and font Coverly uses, with its licence,
  link and the credit it asks for, searchable, and the full third-party
  licence texts viewable in the app.
- `coverly catalog switch status|update|remove`.
- Organise shows extraction as it happens: the archive opens and each
  track goes into its system folder, the current game's tracks are listed
  as each one is written and its CRC checked, and a bar by size shows the
  speed and the time left, with separate «Game 2 of 4» and «Track 5 of 16»
  counters instead of «0 of 1 files». Scanning, cover fill and duplicates
  show the same readout where it fits; nothing moves with reduced motion.
  `coverly organize` prints a line per extracted file, at most once a
  second.
- Duplicates screen: every copy, conflicting save and the `_Duplicados/`
  folder can be shown in Finder, Explorer or the file manager; each copy
  shows its region, revision, languages and dump tags, its cover, size,
  format, date, whether it has a save and the rule that kept it. Keys: ↑/↓
  and 1–9 pick the copy, J/K and Tab move between games, X skips a game,
  ⌘↩ / Ctrl+Enter applies.

### Changed

- Duplicates of the same game by title id and version, or by the same
  folder, proven by their content, are set aside or sent to the Trash (as
  the duplicates setting says) and can be undone, instead of only being
  reported.
- Extracting a folder game from an archive always asks first.
- Extractions to the same drive check the free space before writing.
- The app bundle ships the `LICENSES/` texts and the font licences.
- Release files are named by system and processor
  (`Coverly-ROMs_<version>_mac_arm.dmg`, `coverly_<version>_linux_x64`, …);
  macOS ships one download per chip instead of a universal one. Installed
  copies keep updating.
- Settings: Organise and Duplicates have their own tabs; advanced options are
  folded; search with ⌘F / Ctrl+F; the Duplicates and Organise screens link
  to their settings and offer to look again after a change.
- PlayStation 2, 3DO and Sega Pico games are organised; before they were
  recognised and left in place.
- Loose `.hdf`, `.fdi` and `.dim` files without an Amiga, Atari ST or
  other known header go to review instead of being filed automatically.
- `MSX2/` folders belong to MSX2, not MSX: covers come from the MSX2
  thumbnails, so art paths for those games move once and the next fill
  downloads them again. Old files are not deleted.
- `.sgx` files go to SuperGrafx and `.bs` files to Satellaview. Anbernic
  stock keeps them in `PCE` and `SFC`, and MinUI keeps `.bs` in `SFC`;
  MSX2 and Atari XE games stay in `MSX` and `A800` where the device has
  no folder of their own.
- Custom profiles made before this version keep rule-based folder names
  for the new systems; clone the built-in profile again to get the
  frontend's real names.
- Console key and licence files (`prod.keys`, `title.keys`, `.rap`,
  `.rif`, loose tickets and similar) are left untouched: Coverly never opens,
  moves or asks for them. Emulator data folders (for example `ux0`) are left
  in place too.
- macOS `.pkg` installers and 3D Studio `.3ds` models are reported as not
  ROMs instead of an unknown system.
- Settings move to version 3: the new embedded-icon cover source is turned
  on once for existing users, after the other sources.
- `.zar` files without a readable Xbox 360 executable go to review instead
  of being filed as Xbox 360.
- `coverly organize --apply` needs `--yes-large` to write 10 GB or more;
  without it nothing is written.
- Empty files no longer hold back PS4, PS5, Xbox One and Xbox Series
  folder games.
- `.cik` files are treated as key material and left untouched.
- A Wii U `.wua` stays over a Wii U game folder with the same title id: a
  `.wua` can bundle the update and DLC the folder may lack. Your own pick,
  a save, «played» and «in the library» still decide first.
- The third-party notices name every source and component whose licence
  asks for a credit, drop an art source Coverly never used, and point to
  the full licence list generated from the lock files. The README's
  acknowledgements are generated from the same credits list as the app.

### Fixed

- RetroArch now shows covers, screenshots and title screens of games whose
  name has `&`, `*`, `:`, `` ` ``, `"`, `<`, `>`, `?`, `\` or `|`
  (for example «Mario & Luigi»): Coverly names the thumbnail with those
  characters replaced by `_`, as RetroArch looks for it. Thumbnails written
  before under the full name are left where they are and are not reported
  as orphans (when a duplicate is set aside, its old thumbnail goes with
  it); the next fill writes the right file next to them. Other profiles are
  unchanged.
- ScreenScraper media listed without a region, or under a region Coverly
  has no name for (such as ScreenScraper's own `ss`), are no longer dropped:
  they are offered after every region of your order.

## [0.2.0] - 2026-10-25

### Added

- System icons beside every system name: sidebar, filters, the Details system
  column and group rows, covers, the inspector, Reports, the fill wizard and
  the organise screen. Neutral hardware silhouettes from RetroArch Assets'
  Monochrome theme (CC BY 4.0, attributed in THIRD-PARTY-NOTICES.md), or a
  short label in a Slot-shaped mount for systems with no neutral drawing and
  for your own systems; a folder for one Coverly did not recognise.
  `pnpm system-icons` regenerates them from a pinned commit.
- Six library views, on ⌘/Ctrl+1–6: Covers, Details, Columns (system →
  folder → game → preview), Gallery (large art with a filmstrip), Art slots
  (cover, title and screenshot side by side) and Shelves (one row per
  system). A View options popover holds what applies to the current view:
  cover size in five stops (also ⌘/Ctrl +/−/0 and ⌘/Ctrl + wheel), art
  shown, group by (system, folder, region, art status, first letter), sort,
  Details columns (pick, reorder, resize, thumbnail column) and row density,
  and a docked inspector (⌘/Ctrl+I).
- One keyboard model in every view: arrows, Home/End, Page Up/Down, Enter to
  open, type-ahead by name, ⌥↑/⌥↓ between groups, and Space for a Quick look
  that steps through games with ←/→.
- Each library remembers its view and options (the 20 most recent); a new
  library opens with the last ones used.
- Organise opens archives of every common kind, recognised by their contents:
  zip and zip64 (deflate, deflate64, bzip2, LZMA, XZ, zstd, PPMd), 7z (LZMA,
  LZMA2, BCJ, PPMd and more), tar, gzip, bzip2, xz, zstd, lz4, and single
  compressed ROMs such as `game.gba.gz`. A file whose extension names another
  format gets the note "It is a 7z archive named .zip" and is organised
  anyway.
- RAR archives open through a program already on the computer (`unrar`,
  7-Zip or `bsdtar`, which macOS includes); without one, the RAR stays with
  "To open RAR archives, install unrar" and the rest of the plan carries on.
  Settings → Organise → External programs for RAR lists what was found and
  can turn them off; `coverly organize --no-external-tools` does the same.
- Disc games inside archives are identified from the disc: PlayStation (serial
  from `SYSTEM.CNF`, e.g. `SLUS-00862`), Sega Saturn, Dreamcast, Sega CD,
  PC Engine CD and Neo Geo CD; PlayStation 2 and 3DO are named as not
  supported yet. On apply their `.cue`/`.gdi` and tracks are extracted into the
  system folder (flat, or one folder per game with an `.m3u` where the layout
  needs it), each file written to a temporary file, verified by size and CRC,
  re-read from the disk and only then renamed without overwriting. The dry
  run shows "Extract · 12 files · 405.7 MB" and "Extracting: N games".
- Cartridge ROMs in a container the layout cannot load (MinUI and 7z, RAR,
  tar, gz…) are extracted; zip and 7z stay as they are where the layout loads
  them.
- In move mode the archive goes to the Trash only after everything was
  verified, and only when nothing else is in it (a save file inside keeps
  it); copy mode never touches it. Free space (by cluster size), FAT32 4 GiB
  files and FAT32 folder capacity are checked before writing; a full disk
  rolls the game back and pauses the job. Resume after an interruption never
  rewrites finished files, and undo removes what was extracted and brings the
  archive back from the Trash, or keeps the extracted files when the Trash was
  emptied.
- Archives are read defensively: decoders run in a panic guard, with memory
  caps checked from each header before decoding, bounded headers, listings
  and trailers, safe entry paths (no zip-slip, absolute paths or device
  names), and strict parsing of external tools' output.
- New "left in place" reasons: encrypted, needs too much memory, too big to
  open safely, in several parts, unsafe entry, archive inside an archive,
  arcade set to repack, folder full on FAT32, unsafe target folder.
- Duplicates: the same game stored more than once in a system, found by its
  content and never by its name. Exact copies whatever the name, container,
  copier header (SNES, Master System, Game Gear) or N64 byte order; the same
  disc in another format (cue/bin, iso, chd, pbp, cso) by its serial and a
  fingerprint of the disc; other versions (revision, region, beta) from the
  catalogue, listed and set aside only with "One ROM per game". Identical
  arcade sets under two valid driver names, BIOS files, hacks, translations
  and soft-patched copies are never grouped.
- For each game one copy stays, picked by rules you can reorder or turn off
  (a save, played, verified dump, retail, region, revision, container, cover,
  catalogue name) and shown with its reason. You can keep another copy, leave
  a game or a system alone, and the pick is remembered. Copies with different
  saves are never touched.
- The other copies are set aside in `_Duplicados/` inside the library,
  keeping their folders, with their saves, states, art and `gamelist.xml`
  entries, plus a list of what was moved; or sent to the Trash if you choose.
  Space, FAT32 limits and names are checked before anything moves, a disc set
  moves whole or not at all, a full disk pauses the job, and resume finishes
  it. Undo puts everything back, from the Trash too; nothing is deleted.
- A Duplicates screen ("shelf and tray": the copy that stays above the
  copies that go, with where each one goes), opened from the library
  toolbar, plus duplicates jobs in the job history and a Duplicates block in
  Settings → Library.
- `coverly dedupe` finds and sets aside duplicates from the terminal (dry run
  unless `--apply`; `--trash`, `--quarantine`, `--resume`, `--keep`,
  `--one-game-one-rom`, JSON report), and `coverly undo` undoes its jobs.

### Changed

- Organise no longer keeps the shortest name of two equal files and leaves
  the other: a pile file the library already has (under any name or
  container) is set aside in the pile's `_Duplicados/` with the same keeper
  rules, and two equal pile files keep the better copy. Settings → Library
  and `coverly organize --duplicates set-aside|report|off` choose the step.

- Grid and List became Covers and Details. The saved choice carries over:
  List opens Details, Grid opens Covers.
- The narrow-window toolbar folds the views into one View menu that lists
  their shortcuts.
- The minimum supported Rust version is 1.93 (needed by `sevenz-rust2`).

### Fixed

- 7z files named `.zip` were reported as damaged archives. Containers are now
  detected by their magic bytes, the extension is only a fallback, and an
  archive is "damaged" only when its own listing fails.

## [0.1.0] - 2026-10-17

### Added

- Organise a folder of loose ROMs by system: picking a folder with no known
  layout offers "Organise this folder…" instead of an error. Each file is
  identified by catalogue CRC (zip entries included), header magic,
  extension and name — plus ScreenScraper by CRC when configured — with a
  confidence and a reason; doubtful files are grouped for review and
  unfinished downloads, BIOS files, web pages, damaged or multi-game
  archives and duplicates stay where they are. The proposal follows any
  layout profile (Anbernic stock by default, `ROMS/<SYS>/`), into the same
  folder or another one, moving or copying. Applying never overwrites
  (no-clobber renames, verified copies across drives), journals every step,
  pauses and resumes on a full, read-only or removed drive, and is undone
  like a fill job; "Open library" opens the result with that layout.
  Libraries with stray ROMs outside their system folders offer "Organise
  loose files…". `coverly organize` does the same from the terminal (dry run
  unless `--apply`; `--copy`, `--target`, `--assign`, `--resume`).
- `coverly undo --job ID --include-later` also undoes the newer jobs that
  wrote under the same folder, newest first.
- Organise settings in Settings → Library (default layout, ROMs folder,
  mode, names, catalogue downloads).

- Landing page at coverly-roms.maecly.com, in Spanish and English: what it
  does, the safe round trip (dry run, backups, undo), supported layouts,
  comparison, downloads per system and FAQ, with motion that stops for
  reduced motion and no third-party requests. Pages fills it with the
  latest release when one is published, and the page also reads the latest
  release in the browser, so the download links follow a new version at
  once.
- First-open help for the unsigned builds, in the landing, the README and the
  release notes: why macOS says the app is damaged and how to clear the
  quarantine flag (`xattr -rd com.apple.quarantine "/Applications/Coverly
ROMs.app"`) or use Open Anyway, SmartScreen's More info → Run anyway, and
  the Linux `.deb` dependencies.
- Brand identity: the Lean-To icon, design tokens shared by the app and the
  landing (light and dark, checked for contrast), Archivo and Atkinson
  Hyperlegible type, and UI primitives built on them across the app.

- Release pipeline (M7): signed builds for macOS (universal `.dmg`), Windows
  (`.msi` and NSIS) and Linux (`.AppImage`, `.deb`), a `latest.json` update
  manifest with stable and beta channels, and `SHA256SUMS`.
- In-app updates (M7): check on start (optional) and from Settings → About,
  download with progress, signature check before installing, restart when no
  fill job is running. `coverly update check|install` for the CLI.
- Secondary sources (M6): SteamGridDB covers with community votes behind your
  own API key, the Popularity strategy (votes, then cross-source consensus),
  "why this image" for every choice; ScreenScraper prepared for a later version.
- Settings (M5): every group of the spec (General, Library, Art, Matching,
  Sources, Network, Safety, Advanced), custom layout profiles with a live
  preview, source keys in the OS keychain, search by title with manual
  matches, and Batocera/Knulli `gamelist.xml` merging with undo.
- Fill in the app (M4): fill wizard with a dry-run preview, review queue
  driven by keyboard, jobs with pause, resume, cancel and undo, per-ROM
  actions (change, from file, remove) and CSV/JSON reports.
- Library browser (M3): folder, system, date and flat views, virtualised grid
  and table, filters and search, and a detail panel per ROM.
- Identification and fill (M2): CRC32/MD5/SHA1 identification against
  libretro-database, name matching, arcade short-name translation, the
  libretro-thumbnails source, strategies (Priority, ROM region, Popularity),
  `coverly fill` with dry run, backups, journal and `coverly undo`.
- Audit (M1): scan any layout (Anbernic stock, GarlicOS, Onion, muOS,
  MinUI/NextUI, ES-DE, Batocera/Knulli, RetroArch, custom) and `coverly audit`
  with CSV/JSON reports.
- Foundation (M0): Tauri 2 + React app, Rust workspace (core, CLI, app),
  English and Spanish UI, light and dark themes, licence and contribution
  documents.

### Changed

- Job journals record their kind (fill or organise); fill and organise
  journals are kept separately, and organise journals at least 90 days, so
  later fills never delete the way back. Undoing a job that newer jobs built
  on is refused unless they are undone too. Journals from older versions
  still undo.
- A folder already organised by system but without layout markers opens
  with a suggested layout instead of failing detection.

- Detail drawer: the cover, screenshot and title screen are now slots that
  open one workspace in place. Candidates load on their own (the first missing
  art when the drawer opens), a title search replaces them in the same spot, an
  empty slot fills with one click and moves on to the next empty one, and
  replacing existing art asks right on the chosen image. Candidates are listed
  one per row with their full name. "Show in Finder" moved next to the close button; identity and
  file facts follow the art.

### Fixed

- A `settings.json` saved with a UTF-8 byte-order mark is read normally
  instead of being set aside as corrupt.
- A broken legacy `library.json` is set aside once instead of warning on every
  start.
- The CLI warns on stderr when `settings.json` cannot be read as settings.
