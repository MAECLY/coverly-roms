# Cómo se llama el grupo de «sistemas» que traen su propio motor

Comprobado el 2026-12-19 en las fuentes originales (enlazadas abajo). Pregunta de Miguel: qué nombre usar en la guía de primer uso («Empiezo de cero», `onboard.family.engine`) para el grupo de Doom (PrBoom), Quake, Cave Story, ScummVM, OpenBOR, EasyRPG, Solarus, Lutro… y PICO-8, TIC-80, WASM-4, LowRes NX y Vircon32 (`family = "engine"` en `crates/coverly-core/src/systems/systems.toml`).

## Qué hace cada programa

| Programa | Cómo nombra o agrupa estos sistemas | Fuente |
|---|---|---|
| ES-DE | Sin grupo; el nombre largo de cada sistema lleva el tipo: «ScummVM **Game Engine**», «OpenBOR Game Engine», «Solarus Game Engine», «Lutro Game Engine», «EasyRPG Game Engine»; «PICO-8 **Fantasy Console**», «WASM-4 Fantasy Console», «LowRes NX Fantasy Console»; «TIC-80 Fantasy Computer»; «Vircon32 Virtual Console»; un sistema «**Ports**» para juegos sueltos; «Doom» y «Quake» sin sufijo | [USERGUIDE.md, «Supported game systems»](https://gitlab.com/es-de/emulationstation-de/-/blob/master/USERGUIDE.md) |
| RetroArch / libretro | `systemname` de los núcleos: «DOOM **Game Engine**», «ScummVM Game Engine», «Cave Story Game Engine», «RPG Maker 2000/2003 Game Engine»; `categories`: «Game engine» (TIC-80) o «Game» (PrBoom, NXEngine) | [libretro-core-info](https://github.com/libretro/libretro-core-info) (`prboom_libretro.info`, `scummvm_libretro.info`, `tic80_libretro.info`…) |
| LaunchBox | Categorías de plataforma por defecto: Consoles, Handhelds, Computers, Arcade. Ninguna para motores; quien quiere una la crea a mano | [Platforms, Platform Categories and Scrape As](https://launchbox.featurebase.app/help/articles/4634299-platforms-platform-categories-and-scrape-as-explained), [foro](https://forums.launchbox-app.com/topic/69878-what-custom-categories-do-you-use-to-set-apart-from-others-builds) |
| Batocera | `hardware: port` y fabricante «**Ports**» para PrBoom y 55 sistemas más; PICO-8 y TIC-80 con fabricante «**Fantasy**» y `hardware: console`; ScummVM como `computer` | [`es_systems.yml`](https://github.com/batocera-linux/batocera.linux/blob/master/package/batocera/emulationstation/batocera-es-system/es_systems.yml) |
| Knulli | Igual que Batocera (fork): PrBoom «Ports» / `port`; PICO-8 y TIC-80 «Fantasy» / `console` | [`es_systems.yml`](https://github.com/knulli-cfw/distribution/blob/knulli-main/package/batocera/emulationstation/batocera-es-system/es_systems.yml) |
| RetroBat | Columna «Type / manufacturer»: Doom, ScummVM, OpenBOR, Solarus, EasyRPG y Ports son «**Port**»; PICO-8 «Home console – **Fantasy Console**», TIC-80 «Computer – Fantasy Console» | [Supported game systems](https://wiki.retrobat.org/systems-and-emulators/supported-game-systems) |
| muOS | Secciones de su documentación: PICO-8 y TIC-80 en «**Fantasy**» (`/systems/fantasy/`), Doom y OpenBOR en «Miscellaneous» (`/systems/misc/`); «External - Ports» para ports | [muos.dev PICO-8](https://muos.dev/systems/fantasy/pico8), [OpenBOR](https://muos.dev/systems/misc/openbor), [nombres de tema](https://community.muos.dev/t/theme-asset-image-naming/707) |
| Pegasus | Sin categorías propias: las colecciones las define el usuario en sus archivos de metadatos | [Meta files](https://pegasus-frontend.org/docs/user-guide/meta-files/) |
| Playnite | Lista plana de plataformas (TIC-80 es una más), sin campo de categoría | [`Platforms.yaml`](https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulation/Platforms.yaml) |

## Lectura

- Nadie usa un solo nombre para todo el grupo. Los que agrupan lo parten en dos: **motores / ports** (Doom, ScummVM, OpenBOR, Solarus…) y **consolas de fantasía** (PICO-8, TIC-80, WASM-4…).
- «Game Engine» es el término de ES-DE y libretro para la primera mitad; «Ports» el de Batocera, Knulli y RetroBat. «Port» en español es jerga (y en una guía para quien empieza de cero no dice nada).
- «Fantasy Console» es el término de ES-DE, Batocera, Knulli, RetroBat y muOS para la segunda mitad. En español se dice «consola de fantasía».
- El grupo de Coverly incluye las dos mitades, así que «Motores de juego» deja fuera a PICO-8 y compañía.

## Decisión

**«Motores y consolas de fantasía» / «Engines and fantasy consoles»**, el mismo nombre que ya usaba `systems.family.engine` en el resto de la app: un solo nombre en todas partes y los dos términos que usan los demás. La pista de la guía nombra ejemplos de las dos mitades: «Doom, ScummVM, PICO-8, TIC-80 y otros juegos que traen su propio motor o consola virtual». Miguel aceptaba «Motores de juego»; se cambia porque no cubre las consolas de fantasía del grupo.
