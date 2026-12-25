# What each target expects on its storage

Research for block 4 of `TODO.md` ("Sincronizar con dispositivos"). All sources were read on **2026-12-22**. No device, card or phone was opened: everything here comes from source code, documentation and guides, and needs a hardware check where marked.

**Confidence marks**

- **[code]**: read in the project's own source or shipped configuration.
- **[docs]**: official documentation of the project.
- **[community]**: third-party guide, not confirmed by the vendor or by code.
- **[repo]**: read in coverly-roms, `main` unless a branch is named.
- **[inferred]**: a conclusion drawn here from the evidence next to it.
- **[unconfirmed]**: could not be verified.

## 1. Summary

1. **The profiles describe ROMs and art, nothing else.** There is no field for saves, states, a second card, a second storage root, a firmware version or a file system. Sync needs all of them. [repo]
2. **Three profiles write art where the frontend does not look.** muOS catalogue names never match Coverly's system ids; ES-DE keeps its media inside `ES-DE/`, not at the ROM root; RetroArch on Android reads thumbnails from its own data folder.
3. **ES-DE, Batocera and Knulli have system folders whose names differ from Coverly's ids.** Games written to `a2600`, `neocd` or `gw`, for example, are not listed.
4. **Batocera and Knulli can no longer share a profile.** Their folder names and their external-drive roots differ, and Batocera renamed folders in v42 and v43.
5. **On muOS the wrong card means no effect, or worse.** Each `MUOS/<x>` folder is taken whole from SD2 if it exists there, even if empty. Creating one on SD2 hides the one on SD1.
6. **Save files are named after the ROM file.** Renaming or converting a ROM during a sync can orphan its save.
7. **No target checked reads a neutral `Updates/`, `DLC/` or `Mods/` tree.** Updates and DLC are mostly installed inside the emulator.
8. **Android limits what a computer or an app can reach**, notably `Android/data`.

## 2. What the profiles cover today

Source: `crates/coverly-core/src/profiles/{builtin,mod,detect,fit,template,naming,custom}.rs` and `gamelist.rs`. [repo]

| Profile | ROM root | Folder names | Art | Multi-disc | Archives |
|---|---|---|---|---|---|
| `anbernic-stock` | `ROMS` | first alias, 55 known folders | cover: `<sys>/Imgs/<stem>.png`, 250x360 | flat, no m3u | zip, 7z |
| `garlicos`, `onion` | `Roms` | first alias | cover: same `Imgs/` | flat | zip, 7z |
| `muos` | `ROMS` | Coverly id | `MUOS/info/catalogue/<id>/{box,preview,splash}/` | flat, no m3u | zip, 7z |
| `minui` (MinUI, NextUI) | `Roms` | first alias, NextUI tags | cover: `<sys>/.media/<stem>.png` | game folder + m3u | zip |
| `esde` | `ROMs` | id | `<root>/downloaded_media/<id>/<type>/` | game folder + m3u | zip, 7z |
| `batocera` (also Knulli) | `roms` | id | `<sys>/images/<stem>-<type>.png` + `gamelist.xml` | flat + m3u | zip, 7z |
| `retroarch` | the root itself | id | `thumbnails/<playlist>/Named_*/` | flat + m3u | zip, 7z |
| `coverly-library` | user's choice | id | library layout | n/a | n/a |

Already in place and reusable for sync:

- **File system safety**: the 4 GiB FAT32 limit, FAT directory slots, safe names, DOS device names, case-insensitive collisions and tolerant date comparison (`organize/target.rs`, `write/mod.rs`, `write/undo_organize.rs`).
- **Emulator translators** (`translate/`): a pure module that says where updates, DLC, mods and cheats go. Its `Destination` already separates `System`, `EmulatorData` and `Library`.
- **`gamelist.rs`**: merges art tags and preserves everything else byte for byte.
- **`fix/storage-safety` (PR #83)**: `library/job_disks.rs` recognises a volume with no identity of its own by sampling its files. Useful for FAT cards.
- **`feat/sources-2` (PR #84)**: adds back cover, spine, 3D box, physical media, marquee and bezel, with ES-DE and Batocera slots.

Not covered: saves, states, second card, separate roots, firmware version, per-target format lists, metadata other than art, videos, manuals and `.lpl` playlists.

## 3. Folder names that do not match

Method: a script compared the folder each profile writes for the 133 systems in the repo with each frontend's own system list. ES-DE has the same 195 systems on Linux and Android; Batocera master has 275; Knulli 242; the muOS core manifest 113. Batocera and Knulli lists include group entries.

### 3.1 ROM folders the frontend does not know

| Coverly id | ES-DE | Batocera (master) | Knulli |
|---|---|---|---|
| `a2600`, `a5200`, `a7800`, `a800` | `atari2600`, `atari5200`, `atari7800`, `atari800` | same `atari*` | same `atari*` |
| `gw` | `gameandwatch` | `gameandwatch` | `gameandwatch` |
| `neocd` | `neogeocd` | `neogeocd` | `neogeocd` |
| `lynx` | `atarilynx` | ok | ok |
| `cps1`, `cps2`, `cps3` | ok | none; `fbneo` or `mame` | none; `fbneo` or `mame` |
| `amiga` | ok | `amiga500` / `amiga1200` | group entry only; `amiga500` exists |
| `msx` | ok | `msx1` | group entry only; `msx1` exists |
| `segacd` | ok | `megacd` since v42 | ok |
| `vic20` | ok | `c20` | `c20` |
| `wonderswan`, `wonderswancolor` | ok | `wswan`, `wswanc` | `wswan`, `wswanc` |
| `odyssey2`, `bbcmicro` | ok | ok since v43 | `o2em`, `bbc` |
| `dragon` | see 3.2 | ok | no match found |
| `switch` | ok | no such system | ok |
| `hbmame`, `ons`, `pgm2`, `varcade` | no match found | no match found | no match found |

Sources: [ES-DE Android systems](https://gitlab.com/es-de/emulationstation-de/-/blob/master/resources/systems/android/es_systems.xml), [Batocera systems](https://github.com/batocera-linux/batocera.linux/blob/master/package/batocera/emulationstation/batocera-es-system/es_systems.yml), [Knulli systems](https://github.com/knulli-cfw/knulli-linux/blob/knulli-main/package/emulationstation/knulli-es-system/es_systems.yml). [code]

**Batocera depends on its version.** Its changelog records these renames ([changelog](https://github.com/batocera-linux/batocera.linux/blob/master/batocera-Changelog.md)) [code]:

- **v42 (2025-10-12)**: Sega CD folder to `megacd`; `tyrquake` to `quake`; `vitaquake2` to `quake2`.
- **v43 (2026-05-08)**: `o2em` to `odyssey2`, `bbc` to `bbcmicro`, `msu-md` to `megadrive-msu`, `astrocde` to `astrocade`, `plugnplay` to `tvgames`, and others.
- v44 is dated 2026-11-17 and v45 is in progress.

Reading the folders already on the card is safer than assuming a version. [inferred]

### 3.2 ES-DE art folders

ES-DE stores media under **its** system name, so covers written under Coverly's id are not found even where the ROM folder is fine. Besides the rows above: `cdi` -> `cdimono1`, `jaguar` -> `atarijaguar`, `jaguarcd` -> `atarijaguarcd`, `sg1000` -> `sg-1000`, `thomson` -> `moto`, `dragon` -> `dragon32`, `typex` -> `type-x`, `gamecube` -> `gc`, `3ds` -> `n3ds`. `TODO.md` section 6 already tracks this bug and proposes a `{system_folder}` token.

**ES-DE has two systems for some of ours** (read again on 2026-12-24 at `0b2897d7`, the same on Android, Linux, Windows and macOS) [code]: `megadrive` and `genesis`, `snes` and `sfc`, `nes` and `famicom`, `mame` and `arcade`, `pcengine` and `tg16`, `segacd` and `megacd`, `msx` and `msx1`, `odyssey2` and `videopac`, `moto` and `to8` (our `thomson`), `fbneo` and `fba`. Both are listed, and each looks for art under its own name. So the art folder follows the name of the folder the game is in, not one name per system.

### 3.3 muOS catalogue names

ROM folder names are free on muOS, and all but `ons` and `pgm2` are recognised by a friendly alias. The **art** folder must use the catalogue name, and **none** equals a Coverly id ([core.json](https://github.com/MustardOS/mustardos.github.io/blob/main/_data/core_manifest/core.json)) [code]:

| Catalogue folder | Coverly systems |
|---|---|
| `Arcade` | cps1, cps2, cps3, fbneo, hbmame, mame, varcade |
| `Atari 2600`, `Atari 5200`, `Atari 7800`, `Atari 800` | a2600, a5200, a7800, a800 |
| `Atari Jaguar`, `Atari Lynx`, `Atari ST-STE-TT-Falcon` | jaguar, lynx, atarist |
| `Bandai WonderSwan Color` | wonderswan, wonderswancolor |
| `Commodore Amiga`, `Commodore C64`, `Commodore C128`, `Commodore VIC-20`, `Commodore Plus-4`, `Commodore PET` | amiga, c64, c128, vic20, plus4, pet |
| `Amstrad`, `Sinclair ZX Spectrum`, `Sinclair ZX 81`, `Microsoft MSX` | amstradcpc, zxspectrum, zx81, msx + msx2 |
| `Dragon and Tandy`, `Thomson MO-TO`, `Sharp X1`, `Sharp X68000` | dragon + coco, thomson, x1, x68000 |
| `NEC PC Engine`, `NEC PC Engine CD`, `NEC PC Engine SuperGrafx`, `NEC PC-FX` | pcengine, pcenginecd, supergrafx, pcfx |
| `NEC PC-8000 - PC-8800 Series`, `NEC PC98` | pc88, pc98 |
| `Nintendo NES - Famicom`, `Nintendo Famicom Disk System` | nes, fds |
| `Nintendo SNES - SFC` | snes, satellaview, sufami |
| `Nintendo N64` | n64, n64dd |
| `Nintendo Game Boy`, `Nintendo Game Boy Color`, `Nintendo Game Boy Advance` | gb, gbc, gba |
| `Nintendo DS`, `Nintendo 3DS`, `Nintendo Virtual Boy`, `Nintendo Pokemon Mini` | nds, 3ds, virtualboy, pokemini |
| `Sega Mega Drive - Genesis`, `Sega Mega CD - Sega CD`, `Sega 32X`, `Sega Pico` | megadrive, segacd, sega32x, pico |
| `Sega Master System`, `Sega Game Gear`, `Sega SG-1000` | mastersystem, gamegear, sg1000 |
| `Sega Saturn`, `Sega Dreamcast`, `Sega Atomiswave Naomi` | saturn, dreamcast, atomiswave + naomi |
| `SNK Neo Geo`, `SNK Neo Geo CD`, `SNK Neo Geo Pocket - Color` | neogeo, neocd, ngp + ngpc |
| `Sony PlayStation`, `Sony PlayStation Portable` | psx, psp |
| `The 3DO Company - 3DO`, `Philips CDi`, `ColecoVision`, `Mattel Intellivision`, `GCE Vectrex` | 3do, cdi, colecovision, intellivision, vectrex |
| `Magnavox Odyssey - VideoPac`, `Fairchild Channel F`, `Epoch Super Cassette Vision`, `Watara Supervision`, `Mega Duck - Cougar Boy` | odyssey2, channelf, scv, supervision, megaduck |
| `Handheld Electronic - Game and Watch` | gw |
| `PC DOS`, `ScummVM`, `RPG Maker 2000 - 2003`, `OpenBOR`, `PICO-8`, `TIC-80` | dos, scummvm, easyrpg, openbor, pico8, tic80 |
| `Doom`, `Quake`, `Wolfenstein 3D`, `Cave Story` | doom, quake, wolf3d, cavestory |
| `Arduboy`, `LowRes NX`, `Uzebox`, `Vircon32`, `WASM-4` | arduboy, lowresnx, uzebox, vircon32, wasm4 |

Several systems share one catalogue, so two games with the same file name in, say, `ngp` and `ngpc` share one image. Names have changed between releases (an older table used `Nintendo SNES-SFC`), so prefer a matching folder already on the card. [inferred]

## 4. Accepted formats

Extensions listed in `systems.toml` that a target's own list does **not** include, and `m3u` where a disc system does not list it. A game with no other file is not shown there. Read again on 2026-12-25 and compared by a script. [code]

| Frontend | System: extensions not listed |
|---|---|
| ES-DE, on none of its four platforms | a800: bas · amiga: lzh · neocd: iso m3u · vic20: 20 40 60 · wonderswan: wsc · ps2: cue · 3do: m3u · pcfx: bin · cdi: bin m3u · amigacd32: bin · cdtv: bin · jaguarcd: chd m3u · fmtowns: bin d88 m3u · scv: rom · sg1000: sc · gamecom: bin · zx81: 81 · bbcmicro: uef · coco: zip 7z · ti99: ctg bin · pc88: zip 7z · apple2: woz 2mg · uzebox: hex · naomi2: chd · 3ds: cia zcia · switch: nsz xcz · psvita: vpk psvimg pkg · ps3: psn m3u pkg · xbox: m3u · xbox360: xbox360 m3u · ps4: zar pkg · xboxone: xvc xvd msixvc |
| Batocera and Knulli | a800: com bas · amiga: fdi hdz lzh 7z · c64: p00 · dos: exe com bat conf · dreamcast: iso · gbc: gb · megadrive: 68k sgd · msx: mx2 · neocd: m3u · ngp: ngc · ngpc: ngpc · pcengine: chd cue sgx · pcenginecd: m3u · psx: bin · scummvm: svm · snes: bs · virtualboy: vboy · wonderswan: wsc · ps2: cue · 3do: bin m3u · pcfx: bin · cdi: bin m3u · amigacd32: m3u · jaguarcd: bin chd m3u · channelf: 7z · scv: 7z · jaguar: bin · sg1000: sc · supervision: bin · zxspectrum: szx sna · zx81: 81 · amstradcpc: cpr kcr · bbcmicro: uef · thomson: 7z · ti99: ctg bin · x1: tap · pc98: 7z · pc88: t88 zip 7z · plus4: t64 crt · c128: d71 t64 tap crt · atarixe: xex · arduboy: arduboy · uzebox: 7z hex · quake: pak · lutro: lua · naomi2: chd · gamecube, wii: wia (gamecube also tgc) · wiiu: tmd · psvita: vpk psvimg pkg · ps3: m3u pkg · xbox: m3u xbe · xbox360: m3u · ps4: pkg |
| Batocera only | 3ds: 3dsx z3dsx |
| Knulli only | nds: dsi · scv: rom · ps2: zso · uzebox: zip · model2, model3: 7z · 3ds: cia zcci zcxi zcia z3dsx · switch: nsz xcz nro nso nca · ps3: iso · xbox: xiso · ps4: zar |

Sources: ES-DE's `es_systems.xml` for its four platforms at `0b2897d7`; Knulli's `es_systems.yml` at `57afa662`; Batocera at `c07a4f18`, where the lists are in the `*.emulator.yml` and `*.core.yml` of each emulator, joined by `python-src/batocera-es-system/batocera_es_system/registry.py`. A build for one machine may list less than all of them together.

Only some platforms of ES-DE list `zso` for PS2 and `solarus` (not Android), `pak` for OpenBOR (only macOS) and the PC formats of Type X.

Consequences:

- **An `.m3u` that is not listed hides nothing.** This dossier said that it could make a game disappear, marked as inferred; the code says no. ES-DE goes by the extension of each file (`SystemData.cpp`). Batocera (`1554c079`) and Knulli (`f7c5ae10`) hide the discs named by games already in the list (`removeMultiDiskContent`). The file is only useless.
- **PS2 in `cue` and `bin` is shown,** because the three list `bin`.
- **PSP archives**: ES-DE lists `zip` and `7z`, Knulli does not. The repo never sends one, which is the safe choice.
- **DS on Knulli**: `7z` is listed, but the docs say DraStic cannot open it.
- **3DS on Batocera v43+**: the changelog says Azahar needs decrypted ROMs. Coverly can only warn.
- Not listed is not the same as not opened. Anbernic publishes no list.

## 5. Targets

### 5.1 Anbernic stock

No official layout document was found; everything here is [community] or [repo].

- **Tree**: the games partition is labelled `NO NAME` or `ROMS` depending on the guide. It holds `Roms/<SYS>/`, `bios/` and `anbernic/`. A separate small partition carries `bootlogo.bmp`, and there are several system partitions.
- **Case**: guides write `Roms`, the repo writes `ROMS`. FAT ignores case, and Coverly compares without case.
- **Art**: `Roms/<SYS>/Imgs/<ROM name>.png`. One guide advises at most 300 px wide and says the menu expects 4:3, so portrait covers look stretched. The repo writes 250x360.
- **Saves**: standalone emulators in `save/Roms/<SYS>/`, RetroArch in `saves_RA/Roms/<SYS>/`, states in `states_RA/Roms/<SYS>/`. DraStic saves live in `/mnt/vendor/deep/drastic/`, on an internal partition a card reader does not show as FAT.
- **Two cards**: a second FAT32 card is populated with folders when inserted, and the save folders are then on that card. The 16 GB firmware image needs a second card for games.
- **Variants**: 32-bit, 64-bit (2024-06-25) and modified stock images all exist.

Sources: [save locations](https://joeysretrohandhelds.com/guides/where-to-find-save-files-for-every-emulator-and-custom-firmware/), [RG35XX H setup](https://joeysretrohandhelds.com/guides/anbernic-rg35xx-h-setup-guide), [RG35XX family guide](https://retrogamecorps.com/2024/06/07/anbernic-rg35xx-family-starter-guide/), [RG35XX Pro setup](https://retrohandhelds.gg/anbernic-rg35xx-pro-setup-guide/).

### 5.2 muOS (MustardOS)

Read at internal `0cab6b2` and frontend `4968ac8` (both 2026-12-22). Stable is 2606.0; 2612 is in progress.

- **ROMs**: any folder names and depth below `ROMS`, on SD1, SD2 or USB, shown merged. The code scans USB, then SD2, then SD1 and compares names without case; that this order also decides which duplicate wins is [inferred].
- **Folders created on every card**: `ROMS` and `ARCHIVE`, plus `ports` with PortMaster.
- **Art**: `MUOS/info/catalogue/<Catalogue>/{box,grid,preview,text,manual,overlay}/`. The file is named like the content without its extension and sits directly in the folder. Resolution subfolders such as `640x480/` are allowed. PNG, JPG, WebP, SVG and others work ([catalogue](https://muos.dev/installation/catalogue)) [docs].
- **`splash/` is no longer in the documented list**, and our Background slot writes there. 2612 still mentions splash files, so recheck before keeping it. [unconfirmed]
- **Metadata**: no `gamelist.xml`. Descriptions are `text/<stem>.txt`; display names are JSON files in `MUOS/info/name/` ([names](https://muos.dev/installation/names)) [docs].
- **Multi-disc**: files listed by an `.m3u`, `.cue` or `.gdi` beside them are hidden. A folder with a file of the same name opens as one game ([launch files](https://muos.dev/installation/launch-files)) [docs]. Our profile has m3u off, so all discs show.
- **Saves, RetroArch**: `MUOS/save/file/<core name>/` and `MUOS/save/state/<core name>/` ([config](https://github.com/MustardOS/internal/blob/main/share/emulator/retroarch/retroarch.default.cfg)) [code].
- **Saves, Pickles**, muOS's own player and first choice since 2606: `MUOS/pickles/sram/<core>/<ROM subfolders>/` and `MUOS/pickles/state/<core>/<ROM subfolders>/<stem>/slot_N.state` with a `states.ini`. The paths come from muOS's own import task, which copies RetroArch saves, never replaces existing ones and converts states ([explanation](https://muos.dev/installation/retroarch-to-pickles)) [code].
- **Saves, others**: `MUOS/save/file/PPSSPP-Ext`, `save/game/PPSSPP-Ext`, `save/state/PPSSPP-Ext`, `save/drastic-legacy/{backup,savestates}`, `save/file/OpenBOR-Ext`, `save/pico8` [code].
- **Patches**: `.ips`, `.bps` or `.ups` beside the ROM with the same name.
- **Cheats for Pickles**: `MUOS/pickles/cheats/<core>/<ROM subfolders>/`. The original file is converted and removed, so a later sync must not read that as a user deletion.
- **File systems**: exFAT recommended; FAT32 and ext4 accepted.

### 5.3 Knulli

Read at `knulli-linux` `57afa662` and docs `314b26f1`. The only tagged release seen is `20260511`.

- **Tree**: `roms bios saves cheats screenshots decorations music themes system ...` in `/userdata`, which is the `SHARE` partition. Docs require lowercase and treat names as case-sensitive.
- **Partitions on card 1**: `BATOCERA` (FAT32 boot) and `SHARE` (exFAT by default since Gladiator, ext4 before) ([partitioning](https://knulli.org/guides/partitioning/)) [docs].
- **Second card**: the **root of the card is userdata**, so games go in `<card>/roms`. Only one card is used at a time. The card must be exFAT or ext4 ([second card](https://knulli.org/play/add-games/second-sd-card/), [S11share](https://github.com/knulli-cfw/knulli-linux/blob/main/board/fsoverlay/etc/init.d/S11share)) [code].
- **Saves**: RetroArch saves and states together in `saves/<system>/`. Standalone emulators have their own folders, including `saves/dolphin-emu`, `saves/dreamcast/flycast`, `saves/nds`, `saves/3ds`, `saves/psvita`, `saves/wiiu` and `saves/switch` [code].
- **Multi-disc**: an `.m3u` hides its discs by default ([multi-disc](https://knulli.org/configure/multi-disc-games/)) [docs].
- **USB (MTP)**: the docs report file system corruption for many users and plan to remove it. **Coverly should not write over MTP to Knulli**; card reader or network is safer ([USB](https://knulli.org/play/add-games/accessing-via-usb/)) [docs].
- After copying, the user has to run "Update gamelists".

### 5.4 Batocera

Read at `66b10209`.

- **External drive as storage**: `<drive>/batocera/roms`, unlike Knulli ([S11share](https://github.com/batocera-linux/batocera.linux/blob/master/board/batocera/fsoverlay/etc/init.d/S11share)) [code].
- **Extra game drives (v43+)**: `<drive>/roms` is merged into `/userdata/roms` [code].
- **File systems**: ext4 by default; btrfs, exFAT and NTFS also work. The wiki advises against NTFS and exFAT for userdata because of their limits ([wiki](https://wiki.batocera.org/add_games_bios)) [docs]. On a Mac or Windows PC an ext4 disk needs extra software or a network copy.
- **Art and metadata**: `gamelist.xml` in each system folder. Tags include `image`, `thumbnail`, `marquee`, `fanart`, `titleshot`, `video`, `manual`, `map`, `bezel`, `cartridge`, `boxback` and `wheel`, and also **user state**: `favorite`, `hidden`, `playcount`, `lastplayed`, `gametime` ([MetaData.cpp](https://github.com/batocera-linux/batocera-emulationstation/blob/master/es-app/src/MetaData.cpp)) [code]. A sync must merge this file, never replace it.
- **Saves**: `/userdata/saves/<system>/` [community]; Batocera's own code was not located.
- **PS3 and PS4**: folders ending in `.ps3`; `.psn` text files with a game id; PS4 DLC in `roms/ps4/DLC/<TITLE_ID>/`, already in the profile.

### 5.5 ES-DE, desktop and Android

Read at `0b2897d7`; stable is 3.5.0. Sources: [user guide](https://gitlab.com/es-de/emulationstation-de/-/blob/master/USERGUIDE.md), [Android guide](https://gitlab.com/es-de/emulationstation-de/-/blob/master/ANDROID.md). [docs]

- **Two roots**: the ROM folder (default `ROMs`) and the application folder `ES-DE`. On Android, `ES-DE` is on internal storage by default while ROMs may be on the SD card.
- **Art**: `ES-DE/downloaded_media/<system>/<type>/<subfolders>/<stem>.{png,jpg,webp}`. Types: `covers backcovers 3dboxes physicalmedia screenshots titlescreens marquees fanart miximages manuals videos custom`. Our profile writes and detects `downloaded_media` at the ROM root.
- **Metadata**: `ES-DE/gamelists/<system>/gamelist.xml`. A `gamelist.xml` in the ROM folder is ignored by default.
- **Folder as game**: `Game.m3u/Game.m3u` shows as one entry, and its media keeps the extension in its name. It works only if the system lists that extension (section 4).
- **Hiding folders**: a file called `noload.txt` makes ES-DE skip a folder, which suits `Mods/` or `Extras/`.
- **Saves**: not managed; they belong to each emulator.
- **Android**: ES-DE passes single files to emulators, so cue/bin and m3u games need the emulator to have its own access to the folder.
- **exFAT and macOS**: `._` files left by a Mac show up as duplicate entries.

### 5.6 RetroArch on Android

Read at `fba1ff69` ([platform_unix.c](https://github.com/libretro/RetroArch/blob/master/frontend/drivers/platform_unix.c), `config.def.h`). [code]

- **Data folder**: `<internal>/RetroArch/` when internal storage is writable, with `saves states system screenshots thumbnails playlists cheats config`. Otherwise it is inside `Android/data/<package>/files`, or private app storage.
- **Saves and states**: in subfolders named after the **core**, by default. The [docs page](https://docs.libretro.com/guides/change-directories/) says the default is beside the ROM, which contradicts the code. The value in the user's `retroarch.cfg` decides.
- **Art**: `RetroArch/thumbnails/<playlist>/Named_*/`, not beside ROMs on the SD card. It shows only for games in a playlist, and Coverly generates no `.lpl`.
- **ROM folders**: no fixed names.
- **Patches**: `.ips`, `.bps`, `.ups` or xdelta beside the ROM with the same stem; `.ips1`, `.ips2` chain ([soft patching](https://docs.libretro.com/guides/softpatching/)) [docs].

### 5.7 Onion, GarlicOS, MinUI and NextUI

| | Onion | GarlicOS | MinUI / NextUI |
|---|---|---|---|
| Card | **FAT32 only, not exFAT** [docs] | FAT32 `ROMS` partition with `Roms`, `BIOS`, `CFW` [community] | FAT32, MBR [docs] |
| Saves | `Saves/CurrentProfile/saves/<core>/` [code] | same path [community] | `Saves/<TAG>/` [code] |
| States | `Saves/CurrentProfile/states/<core>/` [code] | same path [community] | core folder under `.userdata/shared` (exact path not confirmed) |
| Save name | RetroArch | RetroArch | MinUI: `<ROM name with extension>.sav`; NextUI also has `<stem>.srm` and similar |
| Notes | Player profiles change the folder | Closed source | BIOS in `Bios/<TAG>`; `map.txt` for arcade names |

Sources: [Onion install](https://github.com/OnionUI/Onion/blob/main/website/docs/02-installation/01-fresh-install.mdx), [Onion RetroArch config](https://github.com/OnionUI/Onion/blob/main/static/configs/RetroArch/.retroarch/retroarch.cfg), [MinUI readme](https://github.com/shauninman/MinUI/blob/main/skeleton/BASE/README.txt), [NextUI readme](https://github.com/LoveRetro/NextUI/blob/main/skeleton/BASE/README.txt), [NextUI ma_saves.c](https://github.com/LoveRetro/NextUI/blob/main/workspace/all/minarch/ma_saves.c).

**Moving a ROM from `.gba` to `.zip` breaks a MinUI save**, because the save name includes the extension. [inferred]

### 5.8 Firmware without a profile

- **ROCKNIX**: games in `<card>/roms`. Merging internal and external storage works only with ext4; exFAT and FAT32 cards replace the internal folder ([docs](https://rocknix.org/play/add-games/)) [docs].
- **ArkOS**: saves beside the ROM. **spruceOS**: `Saves/saves/<core>/`. **TrimUI stock**: `RetroArch/.retroarch/{saves,states}`. All [community].

## 6. Saves and states

| Target | Grouped by | Location |
|---|---|---|
| Anbernic stock | system, separate trees per player | `save/`, `saves_RA/`, `states_RA/` |
| muOS, RetroArch | core | `MUOS/save/{file,state}/<core>/` |
| muOS, Pickles | core + ROM subfolder | `MUOS/pickles/{sram,state}/` |
| Knulli, Batocera | system | `saves/<system>/` |
| Onion, GarlicOS | core | `Saves/CurrentProfile/{saves,states}/<core>/` |
| MinUI, NextUI | system tag | `Saves/<TAG>/` |
| RetroArch Android | core | `RetroArch/{saves,states}/<core>/` |
| Standalone Android emulators | emulator | table below |

Android standalone emulators, all [community] ([source](https://joeysretrohandhelds.com/guides/where-to-find-save-files-for-every-emulator-and-custom-firmware/)):

| Emulator | Saves | Reachable by another app |
|---|---|---|
| PPSSPP | `<chosen folder>/PSP/{SAVEDATA,PPSSPP_STATE}` | yes |
| Azahar | `<chosen folder>/sdmc/Nintendo 3DS/.../title/` | yes |
| Vita3K | `<chosen folder>/ux0` | yes |
| melonDS | beside the ROM | yes |
| DraStic | `<its folder>/backup` | yes |
| Cemu | `<chosen folder>/mlc01/usr/save` or `Android/data` | depends |
| Dolphin, DuckStation, Flycast, PS2 | `Android/data/<package>/files/...` | no, see section 9 |

What this means for sync:

- **Save files do not say which game they belong to.** The link is the ROM file name, so Coverly has to keep that mapping when it renames.
- **A core name is not a system name.** Moving saves between a core-sorted and a system-sorted target needs to know which core was used.
- **States are not portable.** They depend on the core and its version; muOS copies them only when the content and assigned core match. Treat them as a per-device backup. [inferred]
- **Memory cards are shared** by many games on some emulators, so "saves of this game" is not always a separable file. [inferred]
- **Two players on one device can hold two different saves** of the same game (muOS Pickles and RetroArch, Anbernic standalone and RetroArch).

## 7. Updates, DLC, mods, cheats

The per-emulator detail is in `docs/02-research/updates-dlc-per-system.md` and `mods-cheats-extras-per-system.md`. For the storage of each target:

| Item | What happens on the target |
|---|---|
| Updates and DLC (3DS, Switch, Wii U, Vita, PS3) | Installed inside the emulator's data. A file next to the game does nothing by itself, and may appear as another game. |
| PS4 DLC on Batocera | `roms/ps4/DLC/<TITLE_ID>/`, in the profile. |
| ROM patches | Beside the ROM with the same stem: RetroArch and muOS. |
| Texture packs, LayeredFS mods | Emulator data folder; the translators already compute the path. |
| Cheats | RetroArch: `cheats/` in its data folder. muOS Pickles: its own folder. Knulli: `cheats/` in userdata. |
| Extras (manuals, soundtracks) | No common place. ES-DE has `manuals`, muOS `manual/*.txt`, Batocera a `manual` tag. |

No built-in profile shows child art. A folder-per-game layout with `Updates/`, `DLC/` and `Mods/` inside should therefore stay in the library, with the translator deciding what travels.

## 8. Two cards

| Target | ROMs | Art and saves | Rule for Coverly |
|---|---|---|---|
| muOS | merged from all | each folder that `bind.sh` lists comes whole from SD2 if it exists there, otherwise SD1 ([bind.sh](https://github.com/MustardOS/internal/blob/main/script/device/bind.sh)). For art that is `MUOS/info/catalogue`, not all of `MUOS/info` | Never create a `MUOS/<x>` folder on SD2 without asking. With only one card in the computer, say that the other may take precedence. |
| Knulli | one card at a time | same card as the games | Treat each card as a complete device. |
| Batocera | v43+ merges game drives | on userdata | A game drive holds ROMs; saves are elsewhere. |
| Anbernic stock | not confirmed whether both are listed | on the second card if present | Hardware test needed. |
| MinUI, NextUI | the primary card (TF2 on two-slot devices) | same card | TF1 holds only the launcher. |
| ES-DE Android | one ROM folder; splitting needs custom systems and is discouraged | `ES-DE/`, usually internal | One device, two roots. |
| RetroArch Android | anywhere | `RetroArch/`, usually internal | One device, two roots. |

A device can therefore be several volumes, and one volume can be only part of a device.

## 9. File systems and Android

| | FAT32 | exFAT | ext4 |
|---|---|---|---|
| Largest file | 4 GiB minus 1 byte | no practical limit | no practical limit |
| Case | insensitive, preserved | insensitive, preserved | sensitive |
| Modified time | 2 s, **local time without zone** | 10 ms steps, with UTC offset field | sub-second, UTC |
| Forbidden | control characters and `" * / : < > ? \ \|` | same | `/` and NUL |
| Symlinks, hard links | no | no | yes |
| Mac / Windows | yes | yes | not without extra software |

Sources: [exFAT specification](https://learn.microsoft.com/windows/win32/fileio/exfat-specification), [file system comparison](https://learn.microsoft.com/windows/win32/fileio/filesystem-functionality-comparison), [file times](https://learn.microsoft.com/windows/win32/sysinfo/file-times), [naming files](https://learn.microsoft.com/windows/win32/fileio/naming-a-file), [Linux vfat](https://docs.kernel.org/filesystems/vfat.html). [docs] The ext4 column is general knowledge, not checked against a source here.

Consequences for the design:

- **Dates alone cannot decide which copy is newer on FAT32.** A handheld without a set clock, a time zone change or daylight saving can shift them by whole hours. Compare size and content hash against the last sync; use dates only as a hint. [inferred]
- `same_mtime` already tolerates 2 s, but not whole-hour shifts. [repo]
- A rename that changes only case needs an intermediate name on FAT and exFAT.
- Names that differ only in case can coexist on ext4 and collide on a card.
- Windows also reserves `CON`, `NUL`, `COM1` and similar names, and trailing dots and spaces. `safe_file_name` handles them. [repo]
- Files over 4 GiB must be reported before the copy starts, never split silently.

**Android**

- Since Android 11 an app cannot be granted the root of internal storage, the root of an SD card, `Android/data` or `Android/obb` through the folder picker ([Android 11 storage](https://developer.android.com/about/versions/11/privacy/storage)) [docs].
- The media provider rejects the FAT-forbidden characters and limits names to 255 **bytes** ([FileUtils.java](https://android.googlesource.com/platform/packages/providers/MediaProvider/+/refs/heads/main/src/com/android/providers/media/util/FileUtils.java)) [code]. Japanese names reach that sooner than on exFAT, which counts 255 characters. `safe_file_name` already cuts at 255 bytes. [repo]
- Whether `/sdcard` ignores case on every device is [unconfirmed]; assume it does when checking collisions.

## 10. Recognising the firmware

Read-only checks on names at the root of the volume, strongest first.

| Target | Markers | Watch out for |
|---|---|---|
| Knulli | `system/knulli.conf`; `roms/` + `saves/` + `bios/` | An upgraded card may keep `system/batocera.conf.old`. An old one may have only `batocera.conf`. |
| Batocera | `system/batocera.conf` (at the root, or under `batocera/` on an external drive) | A v43+ game drive may have only `roms/`. |
| Boot partition | label `BATOCERA`; `boot/knulli.board` or `knulli-boot.conf` means Knulli | Not a place for games: point to `SHARE`. |
| muOS | `MUOS/`; `ROMS/` + `ARCHIVE/` | A second card may have only `ROMS/` and `ARCHIVE/`. |
| ES-DE | `ES-DE/` with `settings/es_settings.xml`; in the ROM folder, `systems.txt` and `<system>/systeminfo.txt` | The two roots can be on different volumes. |
| RetroArch Android | `RetroArch/` with `playlists`, `saves`, `thumbnails` | ES-DE is often on the same device. Report both. |
| Onion | `.tmp_update/`, `Saves/CurrentProfile/` | none found |
| MinUI, NextUI | `.system/` + `.userdata/`, `Roms/` with tags in brackets | No reliable marker found to tell them apart. |
| GarlicOS | `CFW/` + `Roms/` + `BIOS/` | Community source only. |
| Anbernic stock | `anbernic/`; `saves_RA/`, `states_RA/`; `Roms/<SYS>/Imgs` | `anbernic/` + `dmenu.bin` is a TF1 card that starts MinUI from TF2. |

Today's `detect.rs` looks for `anbernic/`, `Imgs`, `.tmp_update/`, `MUOS/info/catalogue/`, `.system/`, `.media`, root `downloaded_media/`, `gamelist.xml` + `images`, and `thumbnails/`. So it misses a muOS card with no art yet, cannot separate Knulli from Batocera, and does not recognise the usual ES-DE and RetroArch Android folders. [repo]

Detection should propose and the user confirm, as it does today. The firmware can change on the same card, so it should be checked again on every connection.

## 11. Keys, licences and BIOS

- Files such as `prod.keys`, `title.keys`, `.rap`, `.rif`, zRIF text and `.tik` are recognised **by name only**. Coverly does not open, hash, log or copy them to a device.
- When a selected game has one beside it, the sync preview should list it under "stays in the library", saying that the emulator may need it and the user has to place it.
- The same exclusion must apply on the way back: a backup of a device's `system/` or `bios/` folder could contain keys. Copy named save folders only, never whole data folders.
- BIOS locations are known (`bios/`, `MUOS/bios`, `Bios/<TAG>`, `RetroArch/system`), but copying them is a separate decision (section 13).

## 12. What is missing in the profiles

Ordered by effect on sync.

1. **Folder names per target**: a table for ES-DE, Batocera and Knulli, plus separate tokens for the ROM folder and the art folder. Names already on the card win.
2. **muOS catalogue table** with shared catalogues.
3. **Separate Knulli profile**, and Batocera aliases for pre-v42 and pre-v43 names.
4. **Named roots**: ROMs, art/app data and saves can be on different volumes.
5. **Save and state locations as data**: path, grouping (core, system, emulator), file naming rule and whether it can be reached.
6. **Card rules**: merged, one at a time, or folder-by-folder precedence.
7. **Format list per target**, including where `.m3u` is not accepted.
8. **File system facts**: accepted ones per firmware (Onion and MinUI FAT32; Knulli exFAT or ext4) and detection of exFAT and ext4.
9. **New detection markers** (section 10).
10. **muOS**: turn m3u on after a hardware check; recheck `splash/`.
11. **Metadata**: names and descriptions for `gamelist.xml` and muOS, always merging and preserving user state.
12. **Later**: videos, manuals, `.lpl` playlists, ROCKNIX profile.

Corrections needed in `docs/02-research/layouts.md`: the muOS assignment path `MUOS/info/assign/<system>/global.ini` is the old layout, and Batocera and Knulli are treated as one.

## 13. Decisions for the spec

1. Split Knulli from Batocera now, or keep one profile with two name tables? **Recommended: split**; the external-drive root differs too.
2. Art already written to wrong ES-DE and muOS folders: move it with undo, or only write correctly from now on? **Recommended: offer the move**, since `TODO.md` section 6 plans it.
3. muOS with one card present: refuse art and saves, or warn? **Recommended: warn, and never create a missing `MUOS/<x>` folder on SD2 without confirmation.**
4. muOS saves: Pickles, RetroArch, or both? **Recommended: back up both separately and never convert.**
5. States: include them in sync? **Recommended: backup only, same device.**
6. BIOS: copy on request, or never? **Recommended: never automatically**; a request-only option is the owner's call.
7. ext4 cards on a Mac: **recommended: explain and suggest the network route**, no driver.
8. First version: which targets? **Recommended: mounted cards for Anbernic stock, muOS and Knulli**, then ES-DE and RetroArch Android.

## 14. Hardware checks for the owner

- Anbernic stock: are games from TF1 and TF2 listed together, and is an exFAT TF2 accepted?
- Anbernic stock: do `saves_RA` and `states_RA` exist on the games card?
- muOS: does a cover in `MUOS/info/catalogue/Nintendo SNES - SFC/box/` show, and is `splash/` still used?
- muOS: do PS1 discs collapse when an `.m3u` sits beside them?
- Knulli: does a second card with `roms` at its root work on the installed release?
- ES-DE Android: which folder was chosen for `ES-DE`?

## Not confirmed (research log)

- Anbernic stock: whether TF1 and TF2 games are listed together, whether an exFAT TF2 works, and the accepted extensions. No official document was found.
- muOS: whether catalogue/<name>/splash/ is still used for backgrounds; it is no longer in the documented folder list.
- muOS: which copy wins when the same game exists on two cards; the scan order USB, SD2, SD1 suggests it but was not tested.
- MinUI and NextUI: exact save state folder, and a reliable marker to tell one from the other.
- Batocera: saves/<system>/ comes from a community page, not its code; its per-system extension lists were not in the file read.
- Knulli: whether release 20260511 already uses the card root as userdata, as the current code does.
- Whether /sdcard ignores case on every Android device.
- GarlicOS: closed source; layout and saves come only from community pages.
- Target folders for ons, pgm2, hbmame and varcade in ES-DE, Batocera and Knulli; no match was found and possible equivalents such as ES-DE's onscripter were not checked.
- Android standalone emulator save paths come from one community guide and may change with versions.
