# Windows manual tests

Checks that need a real Windows PC and cannot run on the Mac or in CI.
Written on 2026-12-18 for Miguel to run by hand. Run them on **Windows 11
x64**, and repeat section 6 (and, if there is time, everything else) on a
**Windows 11 ARM** PC if one is available.

How to use this list:

- Install the latest release (`Coverly.ROMs_<version>_windows_x64-setup.exe`,
  or `_windows_arm` on ARM) from the GitHub release page, unless a step
  says otherwise.
- Use **copies** of ROM folders, never the only copy of a card. A small
  set of homebrew or self-dumped files is enough.
- For each step, write ✅ or ❌ next to it, and for ❌ a line on what
  happened (a screenshot helps). Send the list back as it is.
- «USB drive» means any removable drive: an SD card in a reader or a USB
  stick. Two different drives are needed for section 1.

## 0. Before you start

| # | Step | Expected |
|---|---|---|
| 0.1 | Install the app with the setup `.exe`. | The installer finishes without a SmartScreen block you cannot pass («More info → Run anyway» is fine for an unsigned build). The app opens. |
| 0.2 | Open Settings › About. | The version matches the release you installed. |
| 0.3 | Open the data folder: `%APPDATA%\Maecly\CoverlyROMs\data` (or the backup location Settings › Safety shows). | The folder exists. Note its path in the report. |

## 1. Library roots: volume GUID identity and drive letter changes

The library remembers each root folder by the volume's Windows GUID
(`\\?\Volume{…}\`), not by its drive letter, so a card that comes back as
another letter is still the same root.

| # | Step | Expected |
|---|---|---|
| 1.1 | Plug in USB drive A. Note its letter (say `E:`). Create the library with a root on it: home › My library › create, pick `E:\ROMs` (a copy). | The root shows as connected, with the drive's name. |
| 1.2 | In a terminal: `coverly library status --json`. | The root's volume id starts with `guid:\\?\Volume{` and is **not** marked weak. |
| 1.3 | Close the app. Eject drive A. Open Disk Management (`diskmgmt.msc`), plug drive A back in and change its letter (say to `G:`). Open the app. | The same root shows as connected at `G:\ROMs`. No duplicate root, no «not found». |
| 1.4 | Eject drive A with the app open. | Within a few seconds the root shows as «Not connected». Nothing is deleted from the library. |
| 1.5 | Plug in drive B (a different drive) and give it the letter A used to have (`G:`). | The root stays «Not connected»: a different drive on the same letter is never taken for the root. |
| 1.6 | Plug drive A back in (any letter). | The root is connected again at its new letter. |
| 1.7 | Add a second root on the internal disk (`C:\Users\<you>\ROMs-copy`). Run `coverly library status --json`. | Its volume id is also `guid:`; both roots are listed. |
| 1.8 | (Optional) A network share mapped to a letter (`Z:`) as a root. | Accepted, shown as weak identity (`path:`), or refused with a clear message. Note which. |

## 2. Import lease: one import at a time, kill and resume

| # | Step | Expected |
|---|---|---|
| 2.1 | Start a large import into the library (home › Devices › «Import to library», a folder with a few GB of ROM copies). | Progress shows. |
| 2.2 | While it runs, in a terminal: `coverly library import <another folder> --apply`. | Refused: «An import into this library is already running» (exit code 2). The running import goes on. |
| 2.3 | While it runs, open a second app window if possible, or start the same import from the CLI first and then from the app. | The second one is refused with the same message. |
| 2.4 | Kill the app mid-import: Task Manager › Coverly ROMs › End task. | The app closes. Files already copied stay; nothing half-written is left under the final names. |
| 2.5 | Open the app again. | The import shows as paused, with «Continue import». No lock error. |
| 2.6 | Click «Continue import». | It continues from where it stopped and finishes; no game is copied twice. |
| 2.7 | Repeat 2.1 and 2.4 with the CLI (`coverly library import … --apply`, then close the terminal window). Then `coverly library status`. | The import is listed as paused, and the app can continue it. |
| 2.8 | Check the library folder (`%APPDATA%\Maecly\CoverlyROMs\data\library`). | No leftover lease or lock file once nothing is importing. |

## 3. Offline root view

| # | Step | Expected |
|---|---|---|
| 3.1 | With a root scanned (section 1), eject its drive and open the library. | A banner says the drive isn't connected and shows what was there at the last read, with its date. |
| 3.2 | Browse systems and games of that root; open a game's panel. | Names, systems and cached art show. Actions that need the drive (import, organise, write art) are disabled or explain that the drive must be connected. |
| 3.3 | Plug the drive back in. | The banner goes away without restarting; the view refreshes. |

## 4. Art gallery and SteamGridDB

| # | Step | Expected |
|---|---|---|
| 4.1 | Settings › Integrations › SteamGridDB: paste your key, «Test connection». | «Connected» (or the app's OK message). The key is stored in Windows Credential Manager (Generic Credentials, an entry for `com.maecly.coverlyroms` / `steamgriddb-api-key`), never in a file. |
| 4.2 | Settings › Sources: turn SteamGridDB on. Open a game's panel › Art › Gallery. | Tabs per type; covers load with thumbnails. |
| 4.3 | Open the Background, Logo and Icon tabs. | Each loads its own images (one request per tab, not all at once). |
| 4.4 | Settings › Sources › SteamGridDB: turn on animated images. Hover an animated tile. | It plays; with Windows «Animation effects» off (Settings › Accessibility › Visual effects) it stays still. |
| 4.5 | «Use this one» on a background, with the ES-DE layout. | The file appears in `downloaded_media\<system>\fanart\`. Undo removes it. |
| 4.6 | Settings › Art › Backgrounds: «Crop to 16:9», then use a background again. | The written file is 16:9 (check Properties › Details); the panel header shows the 16:9 crop. Back to «Whole (fit)»: the next write is the whole image. |
| 4.7 | Pull the network cable or turn Wi-Fi off, open the gallery again. | Cached images show; new pages say the server can't be reached. No crash. |

## 5. Paths and names

| # | Step | Expected |
|---|---|---|
| 5.1 | A root path with spaces and accents (`C:\Juegos Retro\ROMs Ñ`). | Scans, imports and writes art. |
| 5.2 | A game whose name has characters Windows forbids in file names (`:` `?` `"`). | Written with a safe name; no error. |
| 5.3 | A very deep path (over 260 characters). | Works, or fails with a clear message (not a crash). Note which. |

## 6. Installer and WebView2 on Windows ARM (block 0 TODO)

Needs a real Windows 11 ARM PC (for example a Snapdragon laptop or a
Windows 11 ARM VM on Apple silicon).

| # | Step | Expected |
|---|---|---|
| 6.1 | Download `Coverly.ROMs_<version>_windows_arm-setup.exe` (NSIS) and install it. | Installs without asking for x64 emulation. Task Manager › Details shows the process as `ARM64`. |
| 6.2 | Uninstall, then install the `_windows_arm.msi`. | Same result. |
| 6.3 | Open the app on a PC without WebView2 preinstalled (a fresh VM), or check `edge://version`-style info in Settings › About. | The installer fetches or bundles WebView2; the window renders (no blank window). |
| 6.4 | Run sections 1.1, 2.1 to 2.6 and 4.2. | Same results as on x64. |
| 6.5 | `coverly --version` from the ARM CLI zip. | Prints the version; runs natively. |
| 6.6 | Updater: with an older ARM build installed, check for updates. | Offers the new version from the `windows-aarch64` entry of `latest.json` and installs it. |

## 7. Live drive detection (after A.2)

Placeholders: block 3 tanda A.2 adds live detection of drives. Fill in
exact steps when A.2 is merged.

| # | Step | Expected |
|---|---|---|
| 7.1 | *After A.2:* plug in an SD card with a known layout while the app is open. | It appears under Devices without a restart. |
| 7.2 | *After A.2:* eject it from the tray icon while the app shows it. | It leaves Devices; any open view of it goes offline cleanly. |
| 7.3 | *After A.2:* plug in two identical cards (same label). | The app asks which is which before using either. |
| 7.4 | *After A.2:* onboarding on a fresh install with a card already plugged in. | The card is offered as a first destination. |
