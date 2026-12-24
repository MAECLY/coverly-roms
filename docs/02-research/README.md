# 02 — Research

Verified dossiers that inform the design. See also the tool landscape in [tool-landscape.md](tool-landscape.md).

| Dossier | Topic | Claims |
|---|---|---|
| [skraper](skraper.md) | Skraper (skraper.net): how the leading Windows ROM scraper works end to end (verified dossier) | 30 |
| [skyscraper-architecture](skyscraper-architecture.md) | Skyscraper (Gemba fork, v3.21.1, commit ccd49ae): verified source-level architecture, ROM identification, matching, plat | 34 |
| [skyscraper-output-config](skyscraper-output-config.md) | Skyscraper (Gemba fork): output and config model, checked again against a fresh shallow clone at commit ccd49ae (2026-10 | 33 |
| [libretro-thumbnails](libretro-thumbnails.md) | Verification of the libretro-thumbnails and mini-scraper dossier: repo layout, HTTP server, naming and sanitisation, Ret | 30 |
| [screenscraper-api](screenscraper-api.md) | ScreenScraper.fr API v2 as a secondary cover source, compared with TheGamesDB and SteamGridDB (verified) | 35 |
| [layouts](layouts.md) | Verification of handheld/frontend cover-art layouts (Anbernic stock, GarlicOS, Onion, SpruceOS, TrimUI stock, MinUI, Nex | 30 |
| [desktop-stack-updater](desktop-stack-updater.md) | Verification of the cross-platform desktop stack and GitHub Releases auto-update dossier (Tauri 2, Electron/electron-bui | 31 |
| [system-icons-and-views](system-icons-and-views.md) | System icons (RetroArch Monochrome, CC BY 4.0, plus Slot fallback) and library view modes from Finder, Explorer and ROM managers, with a repo audit | n/a |
| [right-panel-layouts](right-panel-layouts.md) | Panel derecho (ficha del juego): inventario del panel actual, cómo lo resuelven otras apps y ocho diseños con maquetas (bloque 9 de TODO.md) | n/a |
| [library-locations](library-locations.md) | «Mi biblioteca» en varias carpetas y discos: cómo lo resuelven 32 programas (gestores de ROMs, frontends, Steam, Plex, Lightroom…) y la recomendación para Coverly (bloques 3 y 3.2 de TODO.md) | n/a |
| [engine-group-names](engine-group-names.md) | Cómo llaman ES-DE, libretro, LaunchBox, Batocera, Knulli, RetroBat, muOS, Pegasus y Playnite al grupo de Doom, ScummVM, PICO-8, TIC-80…, y el nombre elegido para Coverly | n/a |
| [devices-sync-ux](devices-sync-ux.md) | Cómo comparan y sincronizan otros programas una biblioteca con un dispositivo (FreeFileSync, Syncthing, Beyond Compare, Finder, Calibre, Steam, RomM…) y qué tomar y evitar (bloque 4 de TODO.md) | n/a |
| [devices-storage-layouts](devices-storage-layouts.md) | What each frontend or firmware expects on its storage: system folders, art, saves, second card, formats and file systems; what the profiles lack (block 4). Newer than [layouts](layouts.md) for muOS, ES-DE, Batocera and Knulli | n/a |
| [devices-android-access](devices-android-access.md) | Reaching an Android handheld from macOS, Windows and Linux: card reader, MTP (`mtp-rs`, libmtp), ADB, SMB, WebDAV; identity, privacy and hardware checks (block 4) | n/a |
| [devices-code-map](devices-code-map.md) | What the code of PR #83 and #84 gives block 4, what it cannot do over MTP, and the mistakes not to repeat | n/a |
| [devices-adb](devices-adb.md) | The cable with the console in debug mode: speaking ADB without Google's program, `libadb` against `adb_client` (with a probe), keys, limits, safe copies, macOS, Windows and Linux (block 4). Replaces the ADB verdict of [devices-android-access](devices-android-access.md) | n/a |
| [devices-card-index](devices-card-index.md) | Coverly's own small file on the card: what others keep, measurements with and without it, format, safe writing, dates, and what it may never decide (block 4) | n/a |
| [devices-consoles](devices-consoles.md) | Anbernic RG Rotate, Anbernic RG SP and Ayaneo Pocket DS: system, slots, card layouts, and how to analyse a card without writing on it (block 4) | n/a |
