<p align="center">
  <a href="https://coverly-roms.maecly.com/en/">
    <picture>
      <source media="(max-width: 600px)" srcset="docs/assets/readme/hero-en-phone.svg">
      <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/hero-en-dark.svg">
      <img src="docs/assets/readme/hero-en-light.svg" width="100%" alt="Every ROM gets its cover. Drawing: a handheld with six invented games. Only one has a cover at first; Coverly ROMs adds four, one at a time, and the sixth, Bruma, stays empty.">
    </picture>
  </a>
</p>

<h1 align="center">Coverly ROMs</h1>

<p align="center">
  Adds covers to the games on your handheld’s SD card.
  It shows you the plan first, and you can undo all of it.
</p>

<p align="center">
  <a href="https://coverly-roms.maecly.com/en/download/"><img src="docs/assets/readme/download-en.svg" height="48" alt="Download for free"></a>
</p>

<p align="center">
  Windows, macOS and Linux. Free, open source, no account, no telemetry.
</p>

<p align="center">
  <a href="https://github.com/MAECLY/coverly-roms/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/MAECLY/coverly-roms?style=flat-square&label=release&color=0E5E6F&labelColor=1B1E1B"></a>
  <a href="https://github.com/MAECLY/coverly-roms/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/MAECLY/coverly-roms/total?style=flat-square&color=0E5E6F&labelColor=1B1E1B"></a>
  <a href="https://github.com/MAECLY/coverly-roms/stargazers"><img alt="GitHub stars" src="https://img.shields.io/github/stars/MAECLY/coverly-roms?style=flat-square&color=0E5E6F&labelColor=1B1E1B"></a>
  <a href="https://github.com/MAECLY/coverly-roms/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/MAECLY/coverly-roms/ci.yml?branch=main&style=flat-square&label=CI&labelColor=1B1E1B"></a>
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-0E5E6F?style=flat-square&labelColor=1B1E1B"></a>
  <a href="docs/guide/layouts-and-systems.md#supported-systems"><img alt="133 systems" src="https://img.shields.io/badge/systems-133-0E5E6F?style=flat-square&labelColor=1B1E1B"></a>
  <a href="#privacy-and-safety"><img alt="No telemetry" src="https://img.shields.io/badge/telemetry-none-0E5E6F?style=flat-square&labelColor=1B1E1B"></a>
</p>

<p align="center">
  <a href="https://coverly-roms.maecly.com/en/">Website</a> ·
  <a href="https://coverly-roms.maecly.com/en/features/">Features</a> ·
  <a href="https://coverly-roms.maecly.com/en/roadmap/">Roadmap</a> ·
  <a href="docs/guide/faq.md">Questions</a> ·
  <b>English</b> · <a href="README.es.md">Español</a>
</p>

> [!NOTE]
> **It has not been tested on real handhelds yet.** Start with the dry run,
> which writes nothing, and
> [tell us how it went on yours](https://github.com/MAECLY/coverly-roms/issues).

## How it works

1. **Open the card.** Coverly recognises your firmware and sees what is missing.
2. **Do a dry run.** It identifies each ROM and shows you the whole plan.
3. **Settle the doubtful ones.** The sure ones go ahead; the rest wait for you.
4. **Apply, or undo.** Undo puts the card back as it was.

<details>
<summary>See it in the app</summary>
<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/shots/en/library-dark.webp">
  <img src="docs/assets/shots/en/library-light.webp" width="100%" alt="The Coverly ROMs library on an ES-DE card of 12,000 ROMs. The sidebar lists each system with its game count, from Dreamcast to WonderSwan. The grid shows one tile per game: those with art show their cover, those without show a dashed “No cover” slot. Each tile has three small marks for cover, screenshot and title, and a region label. The status bar reads “4,553 without cover”.">
</picture>

</details>

## What it does

Open the drawer you want; the
[features page](https://coverly-roms.maecly.com/en/features/) has them all.

<details name="drawers" open>
<summary><b>Covers</b>: finds the games with none and adds them</summary>

- Identifies each ROM by its fingerprint or its name, on
  [133 systems](docs/guide/layouts-and-systems.md#supported-systems).
- Saves each image where your handheld looks: Anbernic, GarlicOS, Onion OS,
  MinUI and NextUI, muOS, ES-DE, Batocera, Knulli, RetroArch, or your own layout.
- Leaves the art you have alone. If you ask to replace it, it keeps a copy first.

</details>

<details name="drawers">
<summary><b>Your library</b>: the games on all your drives, together</summary>

- Unplug a drive and its games are still there, greyed.
- Collections, a sheet for every game, what you have played and, if you connect
  your account, your RetroAchievements.
- Shows what takes the space and moves games between drives.

</details>

<details name="drawers">
<summary><b>Sorting</b>: takes loose files to their system’s folder</summary>

- Looks inside zip, 7z and other archives. Anything doubtful stays where it was.
- Can give each game its own folder, with its updates, DLC, mods and extras.

</details>

<details name="drawers">
<summary><b>Checking</b>: repeated games and bad files</summary>

- Finds repeats by their contents, never by name, and sets them aside instead of
  deleting them.
- Compares your files with public catalogues, without touching them.

</details>

<details name="drawers">
<summary><b>Terminal</b>: the same engine, as a command</summary>

```bash
coverly fill /Volumes/SD            # dry run: the plan, nothing written
coverly fill /Volumes/SD --apply    # writes the covers
coverly undo                        # undoes the last job
```

Every command is in the [command-line guide](docs/guide/command-line.md).

</details>

Coverly ROMs does not include ROMs, BIOS files or game art. In progress, and not
in any release yet: taking games from your library to your handheld.

## Download

The [download page](https://coverly-roms.maecly.com/en/download/) picks the file
for your computer. They are all in the
[latest release](https://github.com/MAECLY/coverly-roms/releases/latest) too:

| Your computer          | File                                                                  |
| ---------------------- | --------------------------------------------------------------------- |
| Mac, macOS 11 or later | `mac_arm.dmg` (M1 or newer), `mac_intel.dmg`                          |
| Windows 10 and 11      | `windows_x64-setup.exe`; on ARM, `windows_arm-setup.exe` (Windows 11) |
| Linux, x64 and ARM64   | `.AppImage` or `.deb`                                                 |

**Your computer will warn you the first time**, because the app is not signed
with an Apple or Microsoft certificate yet. [How to check the file and open
it](docs/guide/install.md), step by step.

## Why it exists

We plugged in an SD card and all we saw was file names. We wanted the covers of
our games back, found nothing that worked for us on a Mac, and started making it
that same night. The rest came later. It is open source, and made so that game
collections last: read it, use it and [improve it](CONTRIBUTING.md).

<a href="https://www.youtube.com/watch?v=jytEjhSp_Sc">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/film-en-dark.svg">
    <img src="docs/assets/readme/film-en-light.svg" width="100%" alt="Watch the video on YouTube, 1 minute 21 seconds. A frame of the film: a shelf of empty slots, with one cover just put in its place.">
  </picture>
</a>

## Privacy and safety

- **No telemetry, no account.** The app only connects to the art and data sources
  that are on, the services you set up and, unless you turn it off, the update
  check. [What each one receives](docs/guide/integrations.md).
- **No console keys.** Coverly never reads, asks for or ships them.
- **Nothing is written until you apply**, and every job can be undone.

## Guides and credits

[Features](docs/guide/features.md) ·
[Layouts and systems](docs/guide/layouts-and-systems.md) ·
[Integrations](docs/guide/integrations.md) ·
[Command line](docs/guide/command-line.md) ·
[Building it](docs/guide/development.md) ·
[Security](SECURITY.md)

Thank you to ScreenScraper, libretro-thumbnails, SteamGridDB and everyone else
whose work Coverly stands on: [they are all here](docs/guide/credits.md).

## Licence

[AGPL-3.0-only](LICENSE), © 2026 Miguel Angel Esparza Calero (MAECLY).
Contributions need the [CLA](CLA.md). The name Coverly ROMs and its mark are
trademarks of MAECLY and are [not covered by the licence](TRADEMARKS.md). Game art
belongs to its owners ([notices](THIRD-PARTY-NOTICES.md)), and other product
names, to theirs.
