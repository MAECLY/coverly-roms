# Changelog

All notable changes to Coverly ROMs are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Commits follow
[Conventional Commits](https://www.conventionalcommits.org/); a release moves
the notes below from `[Unreleased]` to a version heading (see RELEASING.md).

## [Unreleased]

### Added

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
  - **Choose what goes on it.** Tick games in the table, or a whole filter,
    and see what will happen to each one and whether it all fits, with their
    updates, DLC and covers. The choice is kept, also with the card away. The
    games that were already there stay as they are, and Coverly says which
    ones lack an update or a DLC.
  - **Say what goes with each game.** For all the games you chose at once, or
    one by one: which updates, which DLC. «What goes» keeps the answers of a
    device: only what you choose or the whole library, which collections it
    follows, and what is normal for the next games. A game that enters a
    followed collection goes too; one that leaves it is no longer chosen, and
    nothing is removed from the device. Each system can say another thing: its
    games do not go, or go without their DLC. A table shows the device and its
    systems, and where each value comes from. `coverly device rules --system`
    does the same.
  - **Start from a template.** «Minimal», «Small card», «Full», or one you save
    from a device. You see what changes before you apply it. The games you
    chose are the same; demos go, or stop going, with their game if the
    template says so. What systems and games say apart stays unless you ask to
    remove it too. `coverly device template` does the same.
  - **Mods beside the game, one by one.** In the sheet of a game, tick a
    translation patch or a set of MSU-1 music from its `Mods` folder, also for
    a game that is on the card already. It is copied beside the game with the
    name that the emulator looks for. None goes by itself, and only one patch
    of a game does: with it there, the original no longer starts. Remove it on
    the console and it does not come back. Cheats and extras are not copied.
  - **From the library too.** «Take to…» in the menu of a game and with
    several selected, also with the disks away, and a block in the sheet of
    each game that says whether it goes on each device, and why.
  - **Another version on the card.** When the card has another version or
    format of a game you chose, keep the one that is there or have both, one
    by one or all at once. If both cannot be there, Coverly says why.
  - **What you removed on the console is not offered again.** It is listed
    apart, as «You removed it», until you ask for it or say no.
  - **Copy them.** «See and copy» shows every file that will be written and
    every game that stays out, with the reason. Coverly only adds: it never
    replaces or deletes a file that was on the card. Each game goes whole or
    not at all, and is read back from the card. Licences, keys, BIOS files and
    saves are never copied.
  - **Out of its archive, if the console does not open it.** A `.7z` for MinUI,
    or a `.zip` of PC-88 for ES-DE, is extracted while it is copied when the
    game is alone in it. The archive of the library does not change. With
    anything else inside it stays, and Coverly says why.
  - **With their covers.** Each game arrives with its cover, and the other
    pictures that the console shows, where the console looks for them. A cover
    that is on the card already stays. «Copy missing covers» does it for the
    games that were there before.
  - **Batocera and Knulli too.** They only show the covers that their list of
    games names (`gamelist.xml`), so Coverly adds the games to it. Your
    favourites, your play time and everything else in it stay as they are. A
    copy of the list is kept on this computer first, and undoing takes out only
    what Coverly added. A list that cannot be read is left alone, and so is one
    that the console did not save because it was turned off without shutting
    down. Coverly says so, and what to do.
  - **It asks which card it is before writing on it,** the first time always,
    and in each copy unless the card carries Coverly's own file.
  - **It can stop at any point.** Pull the card out, fill it, or close Coverly:
    the copy goes on from there, or is undone, also when the computer gives
    the card another name. Undoing always asks first, and
    leaves the games that you changed on the console, the ones that a program
    has open, and the ones that your library no longer has.
    The history of jobs has a line for each copy.
  - **Eject** from Coverly when it ends, or from the menu of the device, unless the same disk also has part of
    your library or your system.
  - **Remove games, or change their version.** «Remove games…» in the menu of
    the device, or from one game, and «Replace with the library's…». You see
    first what goes, what is kept and what stays. Settings › Safety shows what
    this computer keeps, puts it back or deletes it, with the only copies
    apart. On the command line, `coverly device remove` and `coverly device
change` only list without `--apply`. What your library does not have for sure is
    copied to this computer first, and nothing is deleted from the card before
    that copy was read back. Saves, licences, keys, BIOS files and files that
    Coverly does not know stay. If both versions fit, the old one stays until
    the new one is whole. `coverly undo --job` puts them back, and `coverly
device kept` shows what this computer keeps.
  - **Bring games back to the library.** One from its row, some with «Bring
    games…» in the menu of the device, or all that only the card has. The list
    says where each one goes, what stays and why, and a game that seems
    incomplete, or whose name is taken, comes only if you tick it. On the
    command line, `coverly device import` lists them and `--apply` copies
    them. Nothing on the card changes and nothing of the
    library is replaced. Saves, licences, keys and BIOS files stay, and so does
    a game whose folder has files that Coverly does not know. It can stop
    and go on, and undoing it, also without the card, takes back only what has
    another copy.
  - **Copy and bring in one list.** «Copy and bring…» shows both directions
    and everything that the two sides do not agree on. Each thing starts at
    «Nothing. Decide later», and one answer can be used for all of its kind.
    Each direction is undone on its own. On the command line,
    `coverly device sync --both-ways`.
  - **What changed on the console is told** as «Changed on the device», for the
    games that Coverly copied there.
  - **All your devices at once.** «See all», beside your devices, shows each
    game of the library and what every device has of it, also with the cards
    away. Filter by one device, by the games that are on none, by the ones that
    only a device has, or by the ones that differ. The library has the same
    filter, and the sheet of a game says where it is. What Coverly has not read
    or compared is told as such, and never as missing. On the command line,
    `coverly device all`.
  - **Take them to another computer.** «Include my devices», when you export the
    library, adds their names, their games and what you chose for them. It is
    off each time. No serial number nor path of this computer goes with them.
    There, Coverly asks which card is which when you connect it. On the command
    line, `coverly library export --devices`.
  - **Prefer the version compatible with RetroAchievements,** if you say so:
    a tick in «What goes», or `coverly device rules --prefer-ra yes`. It uses only what your library
    knows already, and a version that you chose by hand wins.
  - On the command line: `coverly device add`, `list`, `compare`, `pair`,
    `split`, `set`, `card-file`, `forget`, `pick`, `missing`, `rules`,
    `remove`, `change`, `kept` and `sync`, which lists what a copy would write and what would stay out,
    and why, and copies it with `--apply`. `coverly undo --job` takes a copy
    back, with `--same-as` when Coverly cannot tell which card is there.
- **Formats a frontend does not show.** When you organize for ES-DE, Batocera
  or Knulli, Coverly says which games will not appear in its list because of
  their format, like a `.cia` in ES-DE. They still go.
- **Compressed disc games.** The library now lists the `.zip` and `.7z` of PS1,
  PSP, PS2, Dreamcast, Saturn and Sega CD that hold one game: a disc, a disc
  with its tracks, or all the discs of one title. Coverly looks at the list of
  files inside and extracts nothing. Those with several games, with a password,
  damaged or with no game of that system are not listed, and `coverly audit`
  says why.

### Changed

- A game in a `.zip` or `.7z` that ES-DE, Batocera or Knulli does not show, like
  one of PC-88, is extracted when it is the only thing inside, and takes the name of
  the archive. With anything else inside, like a second disk, the archive goes as
  it is, and Coverly says that it will not appear. Arcade games are never
  extracted for this.

### Fixed

- Checking the library no longer compares a compressed disc, like a `.cso`, in a
  `.zip` with the catalogue, which never has its sum: it is known by its name.
- Organizing for ES-DE, Batocera or Knulli no longer writes an `.m3u` playlist
  for the systems where they do not list it, like Neo Geo CD.
- Several PS2, Xbox or Xbox 360 discs in one archive no longer get an `.m3u`, as
  already happened with loose discs.
- On Windows, drives and folders are shown with their usual name (`E:`) and not
  with the one the system uses inside (`\\?\E:`), and a card that you already
  added is no longer listed again as another drive. The folder of the games of
  a card can be chosen too.

## [0.6.6] - 2027-01-01

All your images in one screen, a viewer with zoom and full screen, and a fill
you can watch.

### Added

- **Watch a fill as it happens.** While it searches, each game passes under a
  line: a cover rises when an image is found, the slot stays empty when nobody
  has it, and a «?» marks what could not be searched. While it writes, a cover
  drops into its slot only once its image is on the card; one that failed
  leaves the slot empty, with a mark.
  - Beside it, how many games have an image, were not searched or failed, and
    which source is not responding or asks to wait.
  - It stays still when the fill is paused or the window is hidden. With
    reduced motion, the picture changes without moving.
- **See all your images.** «Images», in the sidebar, shows the ones you added,
  or every one in your library.
  - «Wall» puts them all together, each with its real shape, by day, game or
    type, and you choose the size. «By game» has a row per game and a column per
    type; press a gap to look for that image.
  - Filter by type, system and source, or find a game.
  - Click one to see it large, with where it came from, when you added it and
    its size. From there you can change it, see the game or remove it, and
    bring it back.
  - Coverly says «Not known» when it does not know where an image came from.
  - Removing many images keeps a way back to all of them in «Jobs», and does not
    use up the jobs kept for undo.

### Changed

- **The viewer zooms where you point and fills the screen.** The wheel, a
  trackpad pinch and a double click zoom an image at the pointer, and you drag
  it to move it. «Full screen» (F) works for the images, PDFs, videos and texts
  of Extras. Escape leaves full screen first, then closes the viewer.

### Fixed

- On macOS the keyboard works again as soon as you leave full screen, also with
  the green button. Before, no key answered until you clicked in the window.

## [0.6.5] - 2026-12-27

Coverly says when a service is down, keeps filling with the others, and tells
you what it found and what it could not.

### Added

- **See how your services are doing.** «Integrations», in the status bar, on the
  start screen and in Organize, shows an icon and how many need your attention.
  - It says which one does not answer, since when, what you miss meanwhile and
    where that art comes from instead. A missing key shows there too.
  - Opening it asks nobody: it shows what Coverly saw while it worked, with the
    time. An old answer is said as old, never as if it were from now.
  - «Check now» makes one small request to each service that can be checked. The
    same service is not asked again for a minute.
- **libretro has its card in Integrations.** You can test it there and with
  `coverly integrations test libretro`.

### Changed

- The status bar stays on one line. In a narrow window it leaves out the scan
  time and shortens what your games have inside.

### Fixed

- **Filling art says why it found nothing.** With libretro down and no
  SteamGridDB key, the wizard ended in «Run (0)» and the job in «Finished»,
  without a word about either.
  - The last step says which sources could not answer, why and since when, and
    leads to what helps: search again, set up a key or choose sources. A plan
    that writes nothing can't be run.
  - The step before the search lists where it will look, so a missing key is
    seen first.
  - Jobs says «Could not search» when nobody could answer.
  - «Search again» really asks again. A libretro folder that is missing while
    its server recovers is no longer remembered for two days as having no art.
  - Jobs says how many games got their cover, and splits «Skipped» into what
    was not searched and why, what no source has, the types no source offers
    and what you skipped. The numbers add up to what you asked for.
  - From a finished job you can review what it left and write it, and then
    search only what is pending. It asks the source first: if it is still
    down, or has reached its daily limit, no job starts and Coverly says why.
  - A job of another library, or of an earlier reading of this one, can no
    longer be reviewed or written: the images would be compared with those of
    other games.
  - `coverly fill` prints the same counts, and ends with code 5 when no source
    could be asked. It ended with 0.
- **One source that fails no longer stops a fill.** When libretro or
  SteamGridDB asked to slow down, timed out or refused the connection, the
  whole search paused, also with another source working.
  - The search goes on with the others and says which one was left out and why.
    It pauses only when no online source is left.
  - A source that asked for a short wait is asked once more at the end.
  - Without the name catalogues the search goes on. A game that needs them to
    be recognised, such as an arcade set, and gets no image, is counted as not
    identified and can be searched again, instead of reading as «no art».
  - ScreenScraper says when it is closed for now or does not accept this
    version of Coverly, instead of blaming your account. «Test connection»
    does say when the user or the password is wrong.
- A game's sheet says where an image came from also when it was picked from a
  title search. Images picked that way before stay without it.

## [0.6.4] - 2026-12-26

Integrations that could not be turned on, now can: ScreenScraper and IGDB.

### Added

- **ScreenScraper works.** The published versions now carry the credential that
  ScreenScraper asks each app for. Add your own free account in Integrations,
  test it and turn it on. Its searches can take a while when it is busy, and
  Coverly waits for them.

### Changed

- Wikidata and x360db are on by default. Whoever turned them off keeps them
  off. Wikidata gets the game IDs of Switch and PlayStation games, and GitHub the
  title ID of Xbox 360 games; never file names or paths.

### Fixed

- IGDB can be turned on from its own card in Integrations, right after its keys.
  Its switch was only in Sources.
- The RetroAchievements card says that it asks for the Web API Key, not for the
  password.

## [0.6.3] - 2026-12-26

Two small fixes: a way back when a newer Coverly opened your library, and a
readable list of what's new.

**When you update from 0.6.2 or earlier** you may still see signs such as `**`
in these notes one last time: the version you have draws them. From 0.6.3 on
they show as they should.

### Fixed

- If a newer Coverly opened your library, this version offers to go back to the
  last copy that it can read, instead of only asking you to update. Your games
  are not touched, and the newer library is kept aside.
- What's new in a version, in Settings, shows its titles, lists and bold text
  instead of the signs they are written with.

## [0.6.2] - 2026-12-25

One fix, for games that Organize extracts from a `.zip` or `.7z`.

**If you organized archives with an earlier version:** look in the folder they
came from. A save or a cover with the name of the archive may still be there.
Coverly deleted none of them; move them beside the game, with its name.

### Fixed

- A save or a cover beside an archive that Coverly extracts now goes with the
  game, with its name. It stayed behind, although the preview said it went.

## [0.6.1] - 2026-12-25

The covers Coverly writes for ES-DE, muOS, RetroArch, Batocera and Knulli now
go where each of them looks, and the ones already on your cards can be moved.

**If you filled an ES-DE, muOS or RetroArch card with an earlier version:**
open it again. Its covers still count and are not downloaded twice, and Coverly
offers to move the ones the frontend does not see. Nothing moves until you say
so, and the move can be undone.

This was checked on a computer, with ES-DE 3.5.0, RetroArch 1.18.0 and muOS's
own interface. It has not been tried on a handheld: check on yours that the
covers show.

### Fixed

- **Covers go to the folder each frontend reads.** ES-DE, muOS, Batocera and
  Knulli list some systems under other names than Coverly used (`atari2600`, not
  `a2600`), so covers were written and never shown. ES-DE's own media folder and
  `RetroArch/thumbnails` are also followed when they are on the card.
- **Covers on muOS fit beside the list.** muOS shows them at their own size, so
  new ones are 250 x 360 at most unless Settings says another size.

### Added

- **Move covers a frontend does not see**, with an undo: a note in the opened
  folder and «Pictures … doesn't see…» in the toolbar, and
  `coverly covers FOLDER [--apply]` on the command line. On muOS the larger ones
  are also reduced; undo brings back the originals.
- **Knulli** is a layout of its own, with the folders Knulli lists.
- Filling a muOS card without a catalogue says that, if it is the second card,
  muOS will use its artwork instead of the first card's.

### Changed

- A card opens again as the layout you chose for it, while the folder of that
  frontend is there and Settings has no default layout.
- Custom profiles can use `{system_folder}` in their paths: the name the frontend
  gives the system. Version 0.6.0 and earlier skip a profile that uses it, and
  new copies of ES-DE, muOS and other layouts do.
- The settings file has a new version. If you go back to 0.6.0, it says once
  that a newer version wrote it.

### Known limits

- A game folder ES-DE does not list, such as `ROMs/a2600`, keeps its name.
  Coverly says so, but those games do not show in ES-DE until you rename it.
- Moving many covers takes time, about 3 and a half minutes for 36,000, because
  each one is noted before it moves so that it can be undone. It shows the
  progress and can be stopped.

## [0.6.0] - 2026-12-24

Coverly now keeps a library: all your games in one place, whichever drive they
are on, with their sheets, collections and play state. Opening a folder or a
card as before still works.

### Upgrading from 0.5

- Nothing on your cards or folders changes when you update. Your settings are
  kept, and the folders you had opened are under «Other folders» on the start
  screen, now called «Recent folders».
- The library is new and starts empty. Create it from the start screen, or
  choose «Not now» and go on opening folders. Creating it writes nothing into
  your folders; its database lives in the app's data folder.
- New kinds of art and new online sources are off until you turn them on, so a
  fill does not start writing new folders on a card you already use.

### Added

#### One library, on all your drives

- **Locations.** A library can have a folder on this computer, on an external
  drive and on a card, one per drive, and shows their games together. Filter or
  group by location.
- **Unplugged drives stay visible.** Their games are greyed, with the name of
  the drive to connect, and their sheet and chosen art still open. Plugging the
  drive in reads it again.
- **One fill for every connected location**, with one undo. If a drive leaves,
  the job pauses and names it; resume it, or carry on without that drive.
- **Import** from a folder, card or drive. It copies unless you ask to move,
  skips the games you already have and can be undone.
- **Update path…** for a location that moved: Coverly checks a sample of its
  files before it changes anything.
- A first-run guide, for people with games and for people starting from scratch.
  Choose the folder of your games or the one around it: Coverly finds the
  `ROMS` folder that «Organise loose files» made.
- The library is backed up once a day on the days it changes, and the last seven
  copies are kept. A damaged one is never rebuilt by itself: Coverly offers to
  restore a copy.

#### Collections and the Showcase

- **Collections** are labels: no file moves. Add games from their menu, by
  selecting several or by dragging them. **Favorites** and **Hidden** come with
  the library, and **smart collections** are saved filters that keep up to date.
- Export a collection as Coverly JSON, an ES-DE custom collection or a RetroArch
  playlist, and import them back with a preview. RetroArch and ES-DE favorites
  can be imported too.
- **The Showcase** (⌘7 or Ctrl+7) shows the library in shelves: continue
  playing, recently added, favorites, missing cover and your pinned collections.

#### Game sheets, tags and what you played

- **A sheet for every game**: developer, publisher, date, genres, players,
  description and more, each with its source. Edit any field; your value wins
  and can go back to the source.
- **Tags**, and labels for betas, demos, translations and hacks that you can
  correct.
- **Status, rating, notes, play time and last played.** Import play time from
  RetroArch or ES-DE, with a preview and an undo.

#### RetroAchievements

- Connect your account in Settings → Integrations to see each game's
  achievements, the ones you earned and whether your version is supported, in
  the sheet, on the covers and in the filters. Without an account nothing is
  asked. An optional rule in Duplicates keeps the supported copy.

#### Check the library against the catalogues

- **Check the library…** says which games are good, bad or unknown, and why. It
  only reads, can be cancelled, and the next run only reads what changed.

#### Take your library with you

- Export it to one `.coverly-library` file with the sheets, chosen art,
  collections, tags and play state; never games, console keys or passwords. The
  import shows what is inside first, only goes into a new or empty library, and
  can be undone.

#### Storage

- **See what takes the space**: each location with its free space, and each game
  split into base game, updates, DLC, demos, mods and cheats, extras and art.
- **Move games to another location** with their saves and everything you said
  about them. Coverly checks the space, copies, reads the copy back and only then
  removes the original. A move pauses if a drive is unplugged or full, and can be
  resumed or undone.
- **Choose where new games go**, for all systems or for some.
- **Free up space** from old updates (Switch, 3DS and Wii U) and demos of games
  you have. You confirm the list, and it can be undone.
- **Verify a location** to see which files are missing or changed.
- Duplicates and the audit can cover every connected location at once.

#### Art and sources

- **Games are recognised by the ID inside them** when no catalogue knows the
  file (GameCube, Wii, Wii U, DS, 3DS, PlayStation, PSP, Vita, Xbox 360…), so a
  badly named file still gets its name and art.
- **Eleven more kinds of art**: wide and square covers, backgrounds, logos,
  icons, marquees, back covers, spines, 3D boxes, cartridges or discs, and
  bezels. Turn them on in Settings → Art. Each layout gets the ones it can show;
  muOS and ES-DE get backgrounds too.
- **An art gallery in the game panel**, by kind of image, where you can say which
  SteamGridDB game yours is. Every image says where it came from.
- **SteamGridDB** gives all its kinds of image, with your order of styles,
  animated art, and filters for adult, humour and epilepsy content.
- **New sources, off until you turn them on**: GameTDB, Wikidata, x360db and the
  eShop images of Switch games. IGDB fills sheets with your own Twitch keys; what
  it says is shown and never saved.
- Backgrounds from inside PS4, PS5, Xbox One and Xbox Series games, and icons
  from the Xbox family, without the network.
- Filters and the audit can look for any kind of art, such as «Missing
  background».

#### Command line

- `coverly library` creates and manages the library, with `scan`, `import`,
  `export`, `move`, `storage`, `reclaim`, `check`, `game`, `collection`, `tag`,
  `play` and `location`. `coverly dedupe --library` and `coverly audit --library`
  cover every connected location, and `coverly catalog gametdb` manages the
  GameTDB lists.

### Changed

- The images of SteamGridDB follow its own order and no longer say «0 votes»,
  because its service sends no votes now.
- Game engines such as Doom, ScummVM and PICO-8 are called «Game engines»
  everywhere.

### Fixed

- Duplicates and «Organise loose files» scroll again with the wheel, Page Down,
  End and Space. What did not fit in the window could not be reached.
- When «Organise loose files» can't start, the reason comes into view instead of
  staying at the top of the page.
- «Organise loose files» checks the disks again before it starts, and changes
  nothing if another card is in the same place. When it finishes, it says which
  saves and pictures could not go with their game.
- When a disc set fails halfway in «Organise loose files», a copy that a program
  wrote or has open meanwhile is kept. This was a known limit of 0.5.3.
- An undo or a resume tells the disk of the job from most copies of it, by what
  the job left there.
- Undoing a job again works after you put back by hand a file that the first undo
  had left. Coverly said that it was not the disk the job used.
- Applying or resuming a fill makes sure that its drive is still the same one. A
  paused fill can go on when the drive comes back with another path, once Coverly
  has checked that it is the same.

### Known limits

- **Not tested on real handhelds yet**, and the builds are not signed with an
  Apple or Microsoft certificate.
- **ScreenScraper is not available in the published builds yet.** You can save
  your account for when it is.
- **Close your games before you move them or undo a job.** A game that is open
  while it moves to another drive stays whole on both, and you choose which one
  to keep. After you undo Duplicates, «Organise loose files» or «Free up space»,
  a save made since the job stays where you played it, and you have to put it
  beside the game by hand.
- Coverly can't see that a file is open in a program of another user or on
  another computer of the network. If you move such a game to another drive, what
  that program saves afterwards can be lost.
- Two cards cloned from one image can be taken for each other. Use the card the
  job was done on.
- The library does not show covers kept in a console's own layout, such as the
  `Imgs` folders of an Anbernic card. It says how many there are and opens the
  folder with its covers; nothing is deleted.
- A card or network share with no identity of its own is known by its files. If
  you deleted or changed many since, Coverly may refuse to undo or resume. Then
  nothing changes.
- A move waits for its drive to come back at the same path, does not update
  `gamelist.xml`, and leaves games with a licence file on their drive. Large
  numbers of small games take a while: about a minute for 12,000.
- If you delete a game and put another there with the same system, size and date
  before Coverly reads the folder again, the new one gets the tags of the old one.
  After a move that was cut short, tags or chosen art can stay with the wrong
  copy. No game or save is changed.
- Removing a location forgets the tags, play state and sheet edits of its games.
  Coverly asks first; the files stay.
- The library check can't judge arcade sets, games that are a folder, files over
  4 GB and formats with no comparable catalogue: they are «unknown».
- Two CHD files, or an NSP and an XCI, are only reported as duplicates, never set
  aside.
- GameTDB is asked for one thing every 30 seconds, so a large fill takes hours.
  Its images have not been tried yet against the real service.
- When Duplicates or «Organise loose files» gives an original a new name because
  another file took its place, only the command line says so.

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
