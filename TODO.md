# TODO — Coverly ROMs

## Landing

La landing (https://coverly-roms.maecly.com) vive en su propio repositorio, MAECLY/coverly-roms-landing (privado), y sus tareas pendientes están en su TODO.md.

## Release y pruebas que dependen de Miguel

El detalle está en `RELEASING.md` y `docs/TRACKER.md`:

- [x] Generar el par de claves minisign, cargar los 2 secretos y sustituir `updater.pub` (M7-01/M7-05).
- [x] Elegir el icono definitivo (Lean-To, v05 de la ronda 2).
- [x] Etiquetar y publicar `v0.1.0` (https://github.com/MAECLY/coverly-roms/releases/tag/v0.1.0).
- [ ] Copia de seguridad fuera del Mac de `~/.coverly-release/updater.key` y su contraseña (responsable: Miguel).
- [ ] Credenciales de SteamGridDB y ScreenScraper para las pruebas reales (responsable: Miguel). SteamGridDB hecho el 2026-12-18: la clave de Miguel pasó las pruebas reales de `tests/real_m6.rs` (resultados en el §4.1 de la spec de huecos de arte); falta ScreenScraper.
- [ ] Pruebas manuales de la app Tauri en macOS, Windows y Linux, y en la consola real (M2-12) (responsable: Miguel).
- [ ] Pruebas manuales en un Windows real (x64 y, si hay, ARM): identidad del volumen por GUID y cambio de letra, el bloqueo de importación, la vista sin conexión, la galería con SteamGridDB, el instalador y WebView2 en ARM (y si el de ARM64 sustituye al de x64), y la detección en vivo de A.2 cuando llegue. Lista con pasos y resultados esperados: [`docs/07-build-and-release/windows-manual-tests.md`](docs/07-build-and-release/windows-manual-tests.md) (responsable: Miguel).
- [ ] Enviar a SteamGridDB la consulta sobre el uso de la API, la clave propia de Coverly y el id de `eshop`: [`docs/09-legal/steamgriddb-request.md`](docs/09-legal/steamgriddb-request.md) (responsable: Miguel).

## Roadmap

Orden de prioridad. Cada bloque se empieza solo cuando Miguel lo diga; la lista de tareas de cada uno es el punto de partida para su spec y su plan.

0. [Nombres de los archivos de cada release y Windows ARM](#0-nombres-de-los-archivos-de-cada-release-y-windows-arm)
1. [Mejora de la interfaz de «Organizar por sistema»](#1-mejora-de-la-interfaz-de-organizar-por-sistema)
   1.5. [Mejora de la interfaz de Duplicados](#15-mejora-de-la-interfaz-de-duplicados)
   1.6. [Reordenar los ajustes de Biblioteca](#16-reordenar-los-ajustes-de-biblioteca)
2. [Sistemas que faltan](#2-sistemas-que-faltan)
   2.1. [Actualizaciones, DLC, demos y revisiones dentro de su juego](#21-actualizaciones-dlc-demos-y-revisiones-dentro-de-su-juego)
   2.2. [Arcade de PC: Taito Type X y Cave](#22-arcade-de-pc-taito-type-x-y-cave)
3. [Biblioteca](#3-biblioteca)
   - 3.1. [Fuentes de nombres y arte por title ID](#31-fuentes-de-nombres-y-arte-por-title-id)
   - 3.2. [Almacenamiento: ubicaciones y lo que ocupa cada juego](#32-almacenamiento-ubicaciones-y-lo-que-ocupa-cada-juego)
   - 3.3. [Colecciones y vista general de la biblioteca](#33-colecciones-y-vista-general-de-la-biblioteca)
4. [Sincronizar con dispositivos](#4-sincronizar-con-dispositivos)
5. [Partidas guardadas (saves)](#5-partidas-guardadas-saves)
6. [Organización y exportación para frontends](#6-organización-y-exportación-para-frontends)
7. [Agradecimientos y créditos](#7-agradecimientos-y-créditos)
8. [Integraciones (cuentas, claves y servicios)](#8-integraciones-cuentas-claves-y-servicios)
9. [Rediseño del panel derecho (ficha del juego) con varios diseños](#9-rediseño-del-panel-derecho-ficha-del-juego-con-varios-diseños)
10. [Refactor de todas las pantallas](#10-refactor-de-todas-las-pantallas)
11. [Una biblioteca en varios equipos de la red](#11-una-biblioteca-en-varios-equipos-de-la-red)
12. [Un MCP de Coverly con todas sus herramientas](#12-un-mcp-de-coverly-con-todas-sus-herramientas)

## Fallos conocidos

- [x] **`organize --apply` se para con «paused: volume-gone» si la carpeta de destino todavía no existe.** Lo encontró la verificación de la tanda de ajustes (PR #36), y en `origin/main` pasa lo mismo, así que viene de antes. Debería crear la carpeta de destino (o pedir confirmación) y distinguirla de un volumen desconectado de verdad. Hecho en el PR #46: crea la carpeta cuando su volumen y su carpeta padre existen, deshacer la quita, y solo da `volume-gone` si el volumen ya no está.

- [ ] **Test inestable en CI:** `keys::tests::a_store_that_does_not_answer_times_out_as_unavailable` (`crates/coverly-cli/src/keys.rs`) exige que la espera termine en menos de 150 ms, y en un runner de macOS lento se pasa. Pasó al relanzarlo en el PR #44. Hay que medir el tiempo de espera de forma que no dependa de lo rápido que sea el runner (un reloj falso o un margen relativo).
- [x] **Test inestable en CI de Windows:** `devices_state::an_answer_is_forgotten_with_the_card` (`src-tauri/tests/devices_state.rs`) falló en el PR #94 y en `main` (`4beb8b97`). Era el test: una pasada del monitor que miraba qué había montado antes de sacar la tarjeta podía decir después que no estaba, y el test la volvía a meter sin que el monitor la hubiera visto salir. Reproducido forzando ese orden; ahora espera a que el monitor termine su propia pasada. Lo mismo hacía que `the_newest_pair_made_by_hand_stays` agotara su tiempo, como en el PR #96; también reproducido.
- [x] **Una respuesta podía servir para otra tarjeta.** Hecho en C1a: antes de escribir se pregunta otra vez, y ese sí vale para una copia en un disco que no se ha soltado. Lo que era: Si se cambia una tarjeta por otra tan deprisa (o con el equipo dormido) que Coverly no ve salir la primera, lo que el usuario dijo de ella sigue valiendo, y esa respuesta permite escribir. Hace falta que las dos tengan la misma ruta, el mismo identificador o ninguno, y casi los mismos juegos. En Windows ya no pasa si las tarjetas tienen distinto número de serie. En macOS y Linux falta. Propuesta en el [plan de C1a](docs/superpowers/plans/2026-12-25-devices-c1a.md), apartado 3: una respuesta solo deja leer; la primera copia a cada tarjeta se pregunta siempre, y las siguientes también, salvo que tenga la ficha de Coverly con su identificador. Quedará abierto solo el caso de una tarjeta clonada después de escribir la ficha: hasta que una de las dos cambie, Coverly no las distingue.
- [ ] **La guía de formatos se queda corta con RetroArch** (`docs/guide/layouts-and-systems.md` y su versión en español): dice que guarda portada, captura y título, pero desde la 0.6.0 también se escriben los logos en `Named_Logos`.
- [ ] **Volver de 0.6.0 a 0.5.3 deja las reglas de Duplicados como de fábrica.** Lo vio la comprobación de 0.6.0 como usuario de 0.5.3 (2026-12-24).
- [ ] **El diario de un trabajo que está dañado desaparece del historial sin avisar.** Debería salir en la lista, dicho como dañado. Misma comprobación.
- [ ] **La biblioteca mide 4 px de más a 900x600 en español**: el botón de idioma de la barra se corta y la página se desplaza en horizontal.
- [ ] **Al cerrar los diálogos «Comprobar la biblioteca» y «Rellenar arte que falta» se pierde el foco**: debería volver al botón que los abrió.
- [ ] **Leer las portadas de una ubicación con el formato de su consola** (`Imgs/` de Anbernic y los demás). Hoy la biblioteca lee todas sus ubicaciones con una sola disposición (`library_layout`), que también usan importar, mover, duplicados, relleno y colecciones: necesita diseño (dónde se escriben las portadas nuevas y qué pasa al mover un juego entre dos ubicaciones con formatos distintos). La 0.6.0 solo lo dice (`other_covers`) y ofrece abrir la carpeta.
- [ ] **macOS pide la contraseña del llavero varias veces en cada versión nueva** (Miguel, 2027-01-01). Las versiones van firmadas ad hoc (ADR-0008), así que macOS reconoce la app por su huella exacta, que cambia en cada versión, y pregunta una vez por cada entrada del llavero. Gratis: guardar todas las claves en una sola entrada, para que pregunte una vez por versión, y pasar las que ya hay sin perder ninguna. Definitivo: un certificado Developer ID de Apple, de pago (lo decide Miguel).

## 0. Nombres de los archivos de cada release y Windows ARM

Hoy los archivos se llaman como los genera Tauri (`Coverly.ROMs_0.2.0_universal.dmg`, `_x64-setup.exe`, `_amd64.AppImage`, `_aarch64.AppImage`, `_arm64.deb`…) y la CLI `coverly-0.2.0-darwin-aarch64`. Mezclan `amd64`/`x64` y `aarch64`/`arm64` y no dicen el sistema con palabras normales. Nombres propuestos, iguales para la app y la CLI:

| Plataforma            | Sufijo                                     |
| --------------------- | ------------------------------------------ |
| macOS Apple silicon   | `_mac_arm` (o `_mac_silicon`; decidir uno) |
| macOS Intel           | `_mac_intel`                               |
| Linux x64             | `_linux_x64`                               |
| Linux ARM64           | `_linux_arm`                               |
| Windows x64           | `_windows_x64`                             |
| Windows ARM64 (nuevo) | `_windows_arm`                             |

Ejemplos: `Coverly-ROMs_0.3.0_mac_arm.dmg`, `Coverly-ROMs_0.3.0_windows_x64-setup.exe`, `Coverly-ROMs_0.3.0_linux_arm.AppImage`, `coverly_0.3.0_linux_x64`.

- [x] Decidir `_mac_arm` o `_mac_silicon`, y si se mantiene además el `.dmg` universal (un solo archivo para los dos Mac) o se cambia por dos builds separados, más pequeños. Si se separan, el job `app` de macOS pasa a dos (`aarch64-apple-darwin` y `x86_64-apple-darwin`). Hecho en PR #29: `_mac_arm` y dos builds separados, sin `.dmg` universal.
- [x] Renombrar en el paso de staging de `release.yml` (`release_tools.py stage-builds`), no en Tauri, para no tocar los nombres que espera el updater por dentro.
- [x] Actualizar `latest.json` (las URLs de cada plataforma), `SHA256SUMS`, `.github/release-notes.md` (tabla de descargas en/es), `RELEASING.md` §5 (lista de archivos a revisar), README en/es y la landing (`site/assets/release.js` elige el archivo según el sistema del visitante).
- [ ] Compatibilidad: las versiones ya instaladas leen `latest.json` por clave de plataforma (`darwin-aarch64`, `windows-x86_64`…), no por nombre de archivo, así que el cambio de nombres no rompe las actualizaciones. Comprobarlo con una actualización real de 0.2.0 a la siguiente. PR #29 lo prueba con tests del manifiesto (las claves no cambian); falta la actualización real tras la próxima release.
- [ ] **Windows ARM64**: añadir el build `aarch64-pc-windows-msvc` de la app (NSIS y MSI) y de la CLI en el runner `windows-11-arm` (gratis en repositorios públicos), su entrada `windows-aarch64` en `latest.json` y en las notas, y probar que WebView2 y el instalador funcionan en ARM. Build, entrada y notas hechos en PR #29; falta probar el instalador y WebView2 en un Windows 11 ARM real tras la próxima release.

## 1. Mejora de la interfaz de «Organizar por sistema»

- [x] Animación de progreso al extraer en «Organizar por sistema». Ahora solo muestra la carpeta y una línea de texto («Extrayendo Next Tetris, The.zip: 0 de 1 archivos…»), y se queda corta para extracciones que duran minutos. Propuesta:
  - Un movimiento propio, en la línea de la landing «The Lean-To»: por ejemplo, el comprimido que se abre y las pistas que salen hacia la carpeta del sistema, con su `SystemIcon`.
  - Barra por bytes (`OrganizePhase::Extract { bytes_done, bytes_total }` ya llega del núcleo), velocidad y tiempo restante.
  - Lista de las pistas del juego en curso, con su CRC verificado (✓) a medida que terminan.
  - Respetar `prefers-reduced-motion` y usar los tokens de `design/tokens.json`.
- [x] El contador «0 de 1 archivos» cuenta elementos del plan, no archivos dentro del comprimido, y se lee mal. Separar «juego 1 de 3» de «pista 4 de 12».
- [x] Revisar otras pantallas de progreso que también están demasiado simples (relleno de portadas, duplicados, escaneo) para darles el mismo tratamiento.

## 1.5. Mejora de la interfaz de Duplicados

La pantalla «estante y bandeja» da la información, pero se queda simple. Mejoras:

- [x] **Mostrar en Finder / Explorador / gestor de archivos** para cada copia (la que se queda y las que se apartan) y para la carpeta `_Duplicados/` tras aplicar. En Tauri, `tauri-plugin-opener` (`revealItemInDir`) cubre macOS, Windows y Linux; texto según el sistema: «Mostrar en Finder», «Mostrar en el Explorador», «Mostrar en la carpeta».
- [x] **Etiqueta de región** en cada copia (USA, Europe, Japan, World…, con su bandera o código), sacada del nombre del catálogo o de las etiquetas del nombre del archivo (`NameTags`). Cuando las copias son el mismo juego, la región es lo que más ayuda a decidir; también revisión (`Rev 1`), idioma (`En,Fr,De`) y marcas de volcado (`[!]`, `[b]`, hack, traducción) como etiquetas.
- [x] **Portadas**: hoy la pantalla no muestra ninguna. Enseñar la portada de cada grupo (y de cada copia si tiene la suya), reutilizando las de la biblioteca y las de libretro-thumbnails; con hueco de portada claro cuando falte.
- [x] Más detalle por copia: tamaño, formato (zip, 7z, CHD, CUE/BIN), fecha de modificación, si tiene partida guardada y de cuándo, y por qué regla se eligió la que se queda.
- [x] Repaso visual con el skill de diseño: jerarquía entre el juego, la copia que se queda y las apartadas; estados (conflicto, solo informado, otra versión) más visibles; atajos de teclado para elegir copia y aplicar; animación al apartar en la línea de la landing.

## 1.6. Reordenar los ajustes de Biblioteca

Configuración › Biblioteca (`src/components/settings/LibrarySection.tsx` + `DedupeSettings.tsx`, unas 770 líneas) mezcla tres cosas distintas en una sola pestaña y se hace larga:

- **Escaneo**: perfil por defecto, seguir enlaces simbólicos, archivos ocultos, carpetas y extensiones ignoradas, bibliotecas recientes.
- **Organizar**: modo (mover / copiar / automático), disposición por defecto, nombres (catálogo / conservar), anidar en `ROMS/`, programas externos para RAR, descargar catálogos.
- **Duplicados**: acción (cuarentena / Papelera), carpeta de cuarentena, niveles, una ROM por juego, reglas para elegir la copia que se queda y su orden, orden de regiones, orden de contenedores por sistema, sistemas excluidos, paso dentro de Organizar.

Tareas:

- [x] Separar en pestañas propias: **Biblioteca** (solo escaneo y bibliotecas recientes), **Organizar** y **Duplicados**. Valorar si «Coincidencias» (regiones) absorbe el orden de regiones de duplicados para no tenerlo dos veces.
- [x] Dentro de cada pestaña, lo habitual arriba y lo avanzado plegado («Opciones avanzadas»): por ejemplo, en Duplicados dejar a la vista la acción y la carpeta, y plegar niveles, reglas, contenedores y exclusiones.
- [x] Revisar textos de ayuda: uno corto por opción y el detalle en un «Más información», en vez de párrafos largos.
- [x] Buscador de ajustes (⌘/Ctrl+F dentro de Configuración) y enlaces directos desde cada pantalla («Ajustes de Duplicados» desde la pantalla de duplicados, «Ajustes de Organizar» desde Organizar).
- [x] Preparar el sitio para lo que viene del roadmap (Biblioteca con colecciones, Dispositivos, Partidas, RetroAchievements): cada uno con su pestaña, no apilado en Biblioteca.
- [x] Mantener los tests de `Sections.test.tsx` y la paridad i18n; E2E de la navegación por pestañas con teclado.

## 2. Sistemas que faltan

Hoy `crates/coverly-core/src/systems/systems.toml` define 54 sistemas. Faltan los de esta lista. Por cada sistema hay que añadir:

1. Su entrada en `systems.toml`: `id`, nombre, alias de carpeta, extensiones, carpeta de libretro-thumbnails si existe, DAT de libretro-database si existe e id de ScreenScraper.
2. Su carpeta en cada perfil de consola (`crates/coverly-core/src/profiles/builtin.rs`) donde el frontend lo soporte, y `disc_layout` si es de disco.
3. Identificación: por cabecera cuando la haya (`identify/`, `disc/`) y por hash con su DAT.
4. Su icono en `SystemIcon` (silueta de RetroArch Assets si existe; si no, una propia).
5. Tests: detección por cabecera, carpeta de destino en Organizar, búsqueda de portada y snapshot del plan.

### Tanda 1: retro sin formatos nuevos

Cartuchos, cintas y discos que ya entran en los lectores actuales.

- [x] PlayStation 2 (`ps2`). El disco ya se detecta (`BOOT2` en `SYSTEM.CNF`, volumen `PLAYSTATION` mayor que un CD) y hoy sale como `Unsupported("PlayStation 2")`. Formatos: ISO, CHD, CSO, ZSO. Redump.
- [x] 3DO (`3do`). El disco ya se detecta y hoy sale como `Unsupported("3DO")`. Formatos: ISO, CUE/BIN, CHD.
- [x] Atari Jaguar y Jaguar CD (`jaguar`, `jaguarcd`). Formatos: `.j64`, `.jag`, `.rom`, `.abs`, `.cof`, CUE/BIN y CDI para el CD.
- [x] ColecoVision (`colecovision`). Formatos: `.col`, `.rom`.
- [x] Intellivision (`intellivision`). Formatos: `.int`, `.bin`, `.rom`.
- [x] Vectrex (`vectrex`). Formatos: `.vec`, `.gam`, `.bin`.
- [x] Magnavox Odyssey² / Videopac (`odyssey2`). Formato: `.bin`.
- [x] Fairchild Channel F (`channelf`). Formatos: `.bin`, `.chf`.
- [x] Emerson Arcadia 2001 (`arcadia`). Formato: `.bin`.
- [x] Watara Supervision (`supervision`). Formatos: `.sv`, `.bin`.
- [x] Sega SG-1000 / SC-3000 (`sg1000`). Formatos: `.sg`, `.sc`.
- [x] Sega Pico (`pico`). Formato: `.md`.
- [x] PC Engine SuperGrafx (`supergrafx`). Formatos: `.sgx`, `.pce`.
- [x] NEC PC-FX (`pcfx`). Formatos: CUE/BIN, CHD.
- [x] Philips CD-i (`cdi`). Formatos: CHD, CUE/BIN.
- [x] Amiga CD32 y CDTV (`amigacd32`, `cdtv`). Formatos: CUE/BIN, ISO, CHD.
- [x] Nintendo 64DD (`n64dd`). Formato: `.ndd`.
- [x] Satellaview y Sufami Turbo (`satellaview`, `sufami`). Formatos: `.bs`, `.st`.
- [x] Nintendo Famicom/NES en variantes de catálogo: comprobar si hacen falta entradas aparte para Famicom (BS-X, Disk Writer) o basta con alias.
- [x] Tiger Game.com (`gamecom`). Formatos: `.tgc`, `.bin`.
- [x] Mega Duck / Cougar Boy (`megaduck`). Formato: `.bin`.
- [x] Epoch Super Cassette Vision (`scv`). Formatos: `.bin`, `.0`.
- [x] Ordenadores:
  - [x] ZX Spectrum (`zxspectrum`). Formatos: `.tzx`, `.tap`, `.z80`, `.sna`, `.dsk`, `.scl`, `.trd`.
  - [x] ZX81 (`zx81`). Formatos: `.p`, `.81`.
  - [x] Amstrad CPC (`amstradcpc`). Formatos: `.dsk`, `.cdt`, `.sna`.
  - [x] Sharp X68000 (`x68000`). Formatos: `.dim`, `.xdf`, `.hdm`, `.hdf`, `.2hd`, `.m3u`.
  - [x] Sharp X1 (`x1`). Formatos: `.2d`, `.2hd`, `.dx1`, `.tap`.
  - [x] NEC PC-98 (`pc98`). Formatos: `.d88`, `.fdi`, `.hdi`, `.nhd`.
  - [x] NEC PC-88 (`pc88`). Formatos: `.d88`, `.t88`.
  - [x] FM Towns (`fmtowns`). Formatos: CUE/BIN, CHD, `.d88`.
  - [x] MSX2 y MSX turboR, si los perfiles los separan de `msx`.
  - [x] Apple II (`apple2`). Formatos: `.dsk`, `.do`, `.po`, `.nib`, `.woz`, `.2mg`.
  - [x] BBC Micro (`bbcmicro`). Formatos: `.ssd`, `.dsd`, `.uef`.
  - [x] Commodore Plus/4, PET y C128 (`plus4`, `pet`, `c128`). Formatos: `.prg`, `.d64`, `.t64`, `.tap`, `.crt`.
  - [x] Atari XE / XEGS, si los perfiles los separan de `a800`.
  - [x] TI-99/4A (`ti99`). Formatos: `.rpk`, `.ctg`, `.bin`.
  - [x] Thomson MO/TO (`thomson`). Formatos: `.fd`, `.k7`, `.m7`, `.rom`.
  - [x] Dragon 32/64 y TRS-80 CoCo (`dragon`, `coco`). Formatos: `.cas`, `.dsk`, `.ccc`.
- [x] Consolas de fantasía y homebrew:
  - [x] TIC-80 (`tic80`). Formato: `.tic`.
  - [x] WASM-4 (`wasm4`). Formato: `.wasm`.
  - [x] Arduboy (`arduboy`). Formatos: `.hex`, `.arduboy`.
  - [x] Uzebox (`uzebox`). Formatos: `.uze`, `.hex`.
  - [x] LowRes NX (`lowresnx`). Formato: `.nx`.
  - [x] Vircon32 (`vircon32`). Formato: `.v32`.
- [x] Ports y motores: PrBoom/Doom (`.wad`), Quake (`.pak`), Cave Story (NXEngine), Wolfenstein 3D (ECWolf), Mr. Boom, Dinothawr, Lutro, Solarus, Flashback (REminiscence), Rick Dangerous (XRick). Necesitan reglas de «juego = carpeta» como ScummVM.
- [x] Arcade adicional: Model 2, Model 3, Naomi 2, Triforce, Sega System 16/18/24/32, Taito Type X, Konami, Cave, CHD de MAME por juego. Hecho en el PR #32: Model 2, Model 3, Naomi 2, Triforce y CHD de MAME por juego; System 16/18/24/32 y Konami siguen en `mame`/`fbneo`. Taito Type X y Cave (`cave3rd`) pasan a su propio punto, [2.2](#22-arcade-de-pc-taito-type-x-y-cave) (Miguel, 2026-11-09). Cerrado el 2026-11-14: Type X y Cave se hicieron en el 2.2 (PR #53 y #54).

### Tanda 2: discos grandes y portátiles con formato propio

Hace falta un lector de su formato y una identificación propia.

- [x] Nintendo GameCube (`gamecube`). Formatos: ISO, GCM, CISO, GCZ, RVZ, WIA. Id de juego en la cabecera del disco (6 caracteres en el offset 0).
- [x] Nintendo Wii (`wii`). Formatos: ISO, WBFS, CISO, GCZ, RVZ, WIA, y WAD de WiiWare. Misma cabecera que GameCube con la magia Wii en 0x18.
- [x] Nintendo Wii U (`wiiu`). Formatos: WUD, WUX, WUA, RPX y las carpetas descifradas (`code/`, `content/`, `meta/`). Id en `meta/meta.xml`.
- [x] Nintendo 3DS (`3ds`). Formatos: 3DS, CCI, CIA, CXI, 3DSX, ZCCI, ZCIA. Product code en la cabecera NCSD/NCCH.
- [x] Nintendo Switch (`switch`). Formatos: XCI, NSP, NSZ, XCZ. Title ID en la cabecera; los NSP/XCI van cifrados y solo se puede leer lo que no lo está.
- [x] Sony PS Vita (`psvita`). Formatos: VPK, carpetas `app/` descifradas, `.psvimg`. Title ID en `sce_sys/param.sfo`.
- [x] Sony PS3 (`ps3`). Formatos: ISO, carpetas JB (`PS3_GAME/`), PKG. Title ID en `PS3_GAME/PARAM.SFO`.
- [x] Microsoft Xbox (`xbox`). Formatos: ISO XISO, carpetas con `default.xbe`. Title ID en la cabecera XBE.
- [x] Microsoft Xbox 360 (`xbox360`). Formatos: ISO, GOD, XEX, carpetas XBLA. Title ID en la cabecera XEX.
- [x] Nintendo DSi y DSiWare, si los perfiles los separan de `nds`.

### Tanda 3: generación actual (PS4, PS5, Xbox One, Xbox Series)

Revisado el 2026-10-31, comprobando cada fuente (repos oficiales, código, listas de compatibilidad). PS4 y PS5 ya tienen emuladores reales y activos, así que se tratan **como el resto de formatos**: identificación, carpeta en los perfiles que los usen, portadas, duplicados, Organizar y, más adelante, sincronizar. Xbox One está en una fase temprana y Xbox Series no tiene ningún emulador público.

**Estado de la emulación (2026-10-31):**

| Sistema         | Proyectos reales                                                                                                                                                                                                                                                                                                                                                                                                     | Madurez                                                                                                                                                               | Qué cargan                                                                                                                                                                                      |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| PS4             | [shadPS4](https://github.com/shadps4-emu/shadPS4) (GPL-2.0, Windows/Linux/macOS 26+, v0.21.0 del 2026-10-30); [fpPS4](https://github.com/red-prig/fpPS4) (reescribiendo el núcleo); Kyty (parado desde 2024); Obliteration (aún no ejecuta juegos)                                                                                                                                                                   | shadPS4: 415 jugables, 616 en juego, 339 en menús, 354 arrancan, 595 nada ([lista](https://github.com/shadps4-compatibility/shadps4-game-compatibility))              | Carpetas descifradas `CUSAxxxxx` (con `-patch`/`-UPDATE` para actualizaciones). Ya **no** carga PKG/fPKG (quitado en v0.8.0)                                                                    |
| PS5             | [KytyPS5](https://github.com/KytyPS5/KytyPS5) (GPL-2.0, Windows/Linux, macOS experimental); [SharpEmu](https://github.com/sharpemu/sharpemu) (GPL-2.0, C#, Windows/Linux; [puerto a Mac](https://github.com/sharpemu/sharpemu-mac)); [Prosperity](https://github.com/Force67/prosperity) (GPL-2.0, LLE PS4+PS5, Linux y Android); [AnyPS5](https://github.com/boykopovar/AnyPS5) (GPL-2.0, reenlazador, no emulador) | KytyPS5: 368 títulos probados, 199 en juego ([lista](https://kytyps5.github.io/)). SharpEmu: 103 probados, 45 jugables ([lista](https://sharpemu.app/compatibility/)) | Carpetas descifradas `PPSAxxxxx` con `eboot.bin` y `sce_sys/param.json`; además `.zar` (SharpEmu), `.ffpkg` y ZIP/RAR de la app (Prosperity). Nadie carga el `.pkg` de tienda ni imágenes exFAT |
| Xbox One        | [WinDurango](https://github.com/WinDurango/WinDurango) (LGPL-3.0, capa de compatibilidad para Windows); XWine1 (anunciado, sin binario ni código del núcleo)                                                                                                                                                                                                                                                         | WinDurango: 3 jugables, 4 arrancan                                                                                                                                    | Carpeta ERA montada con `AppxManifest.xml`; no carga XVC cifrados                                                                                                                               |
| Xbox Series X/S | Ninguno público                                                                                                                                                                                                                                                                                                                                                                                                      | —                                                                                                                                                                     | —                                                                                                                                                                                               |

**Estafas y malware (importante para la seguridad de la app y de la landing):** el 2026-10-28 NordVPN informó de repos de GitHub falsos que imitan a KytyPS5 y AnyPS5 y reparten un ladrón de contraseñas ([Engadget](https://www.engadget.com/2299912/fake-ps5-emulators-on-github-are-spreading-password-stealing-malware/)). PCSX4/PCSX5, «PS5 emulator APK», «Rexbox» y las webs de «Xbox One/Series emulator» con encuestas o pagos son estafas conocidas o no verificables. Coverly nunca enlaza, recomienda ni descarga emuladores; si alguna vez se nombran, solo con los repos oficiales de la tabla.

Tareas:

- [x] **Sony PS4 (`ps4`).** Dos formatos:
  - Carpeta `CUSAxxxxx` descifrada: leer `sce_sys/param.sfo` (PSF, texto plano, sin claves: cabecera `\0PSF`, campo `fmt` en big-endian y el resto en little-endian; claves `TITLE_ID`, `TITLE`, `CONTENT_ID`, `CATEGORY`, `APP_VER`). Portada incrustada: `sce_sys/icon0.png`; fondo: `pic1.png`. El nombre de la carpeta suele ser el title ID (respaldo).
  - `.pkg`/fPKG: magia `0x7F434E54`; content ID en `0x40` (title ID en `0x47`); en la tabla de entradas (offset en `0x18`, número en `0x10`) la entrada `0x1000` es el `param.sfo` en claro y la `0x1200` el `icon0.png`. Se puede catalogar sin descifrar, pero shadPS4 no lo arranca: avisar «hay que extraerlo» en Organizar.
  - Región por el prefijo del content ID (`UP` América, `EP` Europa, `JP` Japón, `HP` Asia); el código `CUSA` no basta porque se comparte entre regiones. Confirmar la tabla de prefijos con una fuente primaria antes de usarla.
  - Actualizaciones `CUSAxxxxx-patch`/`-UPDATE` y DLC: agruparlas con su juego, no como juegos aparte (y no contarlas como duplicados).
- [x] **Sony PS5 (`ps5`).** Primer nivel, igual que PS4:
  - Carpeta `PPSAxxxxx` con `eboot.bin` y `sce_sys/param.json` (JSON, no `param.sfo`): leer `titleId`, `contentId`, `contentVersion` (o `appVersion`) y `localizedParameters.<idioma>.titleName`. Portada incrustada `sce_sys/icon0.png`, fondo `pic0.png`.
  - Contenedores aceptados: `.zar` (SharpEmu), `.ffpkg` y ZIP/RAR de la app (Prosperity), leídos con el lector de comprimidos actual cuando se pueda.
  - `.pkg` de tienda e imágenes exFAT: reconocerlos y dejarlos con la nota «ningún emulador lo carga así», nunca como jugables.
  - Detectar PS5 Pro por `ATTRIBUTE3` como etiqueta informativa.
- [x] **Microsoft Xbox One (`xboxone`).** Temprano pero real:
  - Carpeta ERA con `AppxManifest.xml` (formato de WinDurango): `Identity Name/Publisher/Version` y `Properties/DisplayName` (puede ser `ms-resource:` resuelto con `resources.pri`). No confiar en que lleve el TitleId.
  - Carpeta GDK con `MicrosoftGame.config` y `Executable/@TargetDeviceFamily="XboxOne"`: `TitleId` (8 hex; `FFFFFFFF` es un marcador), `MSAAppId`, `StoreId`, `ShellVisuals/DefaultDisplayName`.
  - Contenedor XVC/MSIXVC: magia `msft-xvd` en `0x200`, ContentId en `0x220`, ContentType en `0x284`, ProductId en `0x39C`, PackageVersion en `0x3BC` (referencia: [xvdtool](https://github.com/emoose/xvdtool)). Solo da GUIDs, sin nombre ni TitleId, y el contenido va cifrado: catalogar por GUID y pedir el nombre a una fuente externa.
- [x] **Microsoft Xbox Series X/S (`xboxseries`).** Detectar y catalogar, marcado como «sin emulador»:
  - Solo cuando `Executable/@TargetDeviceFamily="Scarlett"` (o `TargetDeviceFamilyForDLC="Scarlett"` para DLC). **No** usar `XboxCompatibility="Scarlett"`: eso es un juego de Xbox One con mejoras en Series, y sigue siendo Xbox One.
  - `TargetDeviceFamily="PC"` es una build de PC (GDK/MSIXVC), no de consola: no meterla en ningún sistema de consola.
- [x] **Perfiles:** investigar qué frontends tienen carpeta para estos sistemas (ES-DE, Batocera, RetroBat, LaunchBox, Pegasus, los lanzadores de shadPS4/KytyPS5/SharpEmu) y dónde esperan las carpetas `CUSA*`/`PPSA*`. Los juegos aquí son **carpetas**, no archivos: usar las reglas de «juego = carpeta» como ScummVM.
- [x] **Portadas:** libretro-thumbnails no tiene estos sistemas. Usar la portada incrustada (`icon0.png`/`pic0.png`/`pic1.png`) como primera opción y como respaldo SteamGridDB, ScreenScraper (si los cubre) o una base pública de title IDs.
- [x] **Duplicados:** clave de contenido por title ID + versión (`APP_VER`/`contentVersion`), y las actualizaciones nunca como copias del juego base.
- [x] **Tamaño:** estas carpetas pesan decenas o cientos de GB. Escanear sin leer el contenido entero (solo `sce_sys/` y cabeceras), avisar del espacio en Organizar y no proponer extraer ni copiar sin confirmar el tamaño.

### Decisiones abiertas

- [x] Nombres de las carpetas por perfil (Anbernic stock, muOS, Knulli, Batocera, ES-DE, RetroArch) para cada sistema nuevo. Investigarlo antes de cada tanda. Hecho: se investigó antes de cada tanda y del 2.2, y está en `systems.toml` y en los perfiles (cerrado el 2026-11-14).
- [ ] Qué sistemas aparecen por defecto y cuáles solo si el perfil los usa.
- [x] Licencias de los iconos que no estén en RetroArch Assets. Tarea abierta el 2026-11-14: revisar de dónde sale cada icono de sistema, anotar su licencia en `THIRD-PARTY-NOTICES.md` y sustituir el que no se pueda redistribuir. Hecho el 2026-11-14: los 89 iconos de sistema son de RetroArch Assets (CC BY 4.0, comprobado en el commit fijado) y los otros 44 sistemas usan su sigla; el resto de imágenes son propias o de Lucide. No hubo que sustituir ninguno; se añadió el texto MIT de shadcn/ui a `LICENSES/` y la sección «Own artwork» a los avisos.

### Claves aportadas por el usuario (aparcado)

Decidido con Miguel el 2026-11-01: por ahora Coverly identifica los juegos **solo sin claves**. Lee lo que está en claro (3DS descifrado y sección Meta de los CIA; en Switch, el title ID sacado del ticket, del nombre del archivo o del id del NCA) y busca el nombre en `blawar/titledb` (MIT) por title ID. Lo que no se resuelve queda marcado como «cifrado».

El modo «usa tus propias claves» (`prod.keys`, `keys.txt`) queda como posible extra para más adelante, con estas condiciones:

- Desactivado por defecto; el usuario elige el archivo.
- Las claves solo se usan en memoria para leer el nombre y el icono.
- Nunca se incluyen, descargan, enlazan, copian ni registran.
- Nunca se ofrece descifrar ni exportar un juego.
- Antes de hacerlo, una revisión legal.

Contexto: el caso Nintendo contra Yuzu (2024), el bloqueo de Dolphin en Steam (2023) y que Azahar ya no carga juegos cifrados desde la versión 2120.

## 2.1. Actualizaciones, DLC, demos y revisiones dentro de su juego

> **Dependencias:** depende de 2 (la detección de base, actualización, DLC y demo que traen las tandas). **Lo usan 3, 4 y 5**, así que se hace antes que ellos o como primer paso del 3: la biblioteca guarda los juegos con esta estructura (3), la sincronización la compara y la traduce a cada emulador (4) y las partidas viven en la misma carpeta y se asocian por el mismo title ID (5, incluido 5.3.1).

No entra en el loop de las tandas: se hace después, cuando Miguel lo diga.

### Qué hay hoy (Tanda 2, `feat/systems-batch-2`)

- Se distingue base / actualización / DLC / demo por el title ID en claro (3DS por la parte alta, `0004000E` actualización; Switch por los bits bajos, `…800` actualización y DLC = base + `0x1000`; Wii U igual que 3DS; PS3/Vita por `CATEGORY`; Xbox 360 por el title ID). Tipo `TitleKind { Base, Update, Dlc, Demo, Unknown }` en `crates/coverly-core/src/consoles/mod.rs`.
- Se enlaza cada actualización o DLC con su juego base cuando los dos están en la pila, y Organizar los lista debajo del base con la nota «Actualización de…» / «Contenido descargable de…» y un recuento en el resumen.
- Duplicados: una actualización nunca es copia de su base; de dos versiones del mismo juego se queda la mayor.
- **Falta:** se mueven a la carpeta del sistema junto al juego (`3DS/Pokemon.cia`, `3DS/Pokemon update 1.cia`), no dentro de una carpeta del juego; las revisiones retro (`(Rev 1)`, `(v1.1)`) no se agrupan como versiones de un juego; las Tandas 1 y 3 no lo aplican aún (la 3 sí para PS4/PS5).

### Estructura maestra de la biblioteca (decidida con Miguel, 2026-11-01)

```
ROMS/PS4/Hatsune Miku Project DIVA Future Tone/
    Hatsune Miku Project DIVA Future Tone.pkg          ← juego base
    DLC/
        Hatsune Miku Project DIVA Future Tone - Song Pack 1.pkg
    Updates/
        Hatsune Miku Project DIVA Future Tone (v1.05).pkg
    Mods/          ← mods, packs de texturas, parches de traducción
    Cheats/        ← trucos y parches del emulador
    Extras/        ← banda sonora, manuales, arte, vídeos, temas… (semiautomática, ver abajo)
    Saves/         ← partidas (bloque 5)
ROMS/PS4/Hatsune Miku Project DIVA Future Tone (Demo)/  ← la demo es un juego aparte
```

Reglas:

- **Una carpeta por juego** con el juego base en su raíz, y dentro `DLC/` y `Updates/` (nombres fijos en inglés para que emuladores y herramientas los reconozcan; la interfaz los muestra traducidos).
- **Demos aparte**, como juego independiente, con el sufijo `(Demo)` de No-Intro/Redump (no `DEMO`) para que se ordenen junto al juego; relacionadas con el base en la ficha, pero no dentro de su carpeta.
- **Versión en el nombre** de cada actualización (`… (v1.05)`), sacada de la cabecera, para saber cuál es la más nueva.
- **Regiones:** si hay el mismo juego en varias regiones, una carpeta por región con la región en el nombre (`… (USA)`, `… (Japan)`); cada actualización y DLC va con la región de su title ID.
- **Revisiones retro** (`(Rev 1)`, `(v1.1)`) como versiones del mismo juego en la ficha (no como juegos distintos); en disco siguen siendo archivos sueltos salvo que el perfil pida carpetas.
- La misma carpeta del juego es la que usará `Saves/` del bloque 5.

### Carpetas fijas y `Extras/` libre (decidido con Miguel, 2026-11-01)

- **Carpetas fijas del juego:** `Updates/`, `DLC/`, `Mods/`, `Cheats/`, `Extras/` y `Saves/`. Siempre con ese nombre y en ese sitio, porque de ellas dependen la organización automática, la traducción a cada emulador (4) y las partidas (5). El usuario no crea carpetas nuevas a ese nivel; la interfaz las muestra traducidas.
- **`Mods/`:** mods y packs de texturas (p. ej. carpeta `-mods` de shadPS4, `atmosphere/contents/<id>/romfs` de Switch, LayeredFS de Azahar, Riivolution de Dolphin, texturas HD de Dolphin/PCSX2) y parches de traducción o hacks (`.ips`, `.bps`, `.ups`, `.xdelta`, `.ppf`), hoy detectados como «no es una ROM (parche)» pero sin asociar a su juego.
- **`Cheats/`:** trucos (`.cht`, Action Replay, Game Genie, `pnach`) y parches del emulador (`patches.yml` de RPCS3, parches de PCSX2 y Dolphin).
- **Licencias** (`.rap`, zRIF, `work.bin`, DLC de solo licencia `AL`): se reconocen y se dejan junto al archivo al que pertenecen, sin leerlas nunca.
- **No son juegos:** actualizaciones de sistema y firmware (particiones de actualización de cartuchos 3DS/Wii, `PS3UPDAT.PUP`, `0004001B…`), cachés de shaders y configuraciones por juego del emulador: se reconocen y se dejan donde están.
- **Variantes relacionadas** (como las demos): `(Proto)`, `(Beta)`, `(Kiosk)`, `(Sample)`, ediciones (GOTY, Complete, remasterizaciones), recopilatorios con varios juegos e inyecciones de Virtual Console: juegos aparte enlazados al original en la ficha.

**`Extras/`, semiautomática:**

```
Juego/Extras/
    Soundtrack/   ← oficial detectado (p. ej. el .cia de banda sonora en 3DS) + canciones del usuario
    Manuals/      ← manual electrónico oficial + escaneos
    Artwork/      ← arte oficial, escaneos de caja y cartucho, fan art
    Videos/       ← tráileres, partidas grabadas
    Themes/       ← temas y avatares oficiales (PS3/Vita/PS4/3DS)
    Guides/       ← guías, mapas, PDF
    (del usuario) ← categorías que el usuario crea desde la app
```

- **Lo oficial se detecta y se coloca solo** (banda sonora, manual, temas y avatares distribuidos como paquete del sistema).
- **Lo del usuario se gestiona desde la app (CRUD):** añadir, renombrar, mover y borrar con deshacer, arrastrar y soltar en la ficha del juego, crear categorías propias dentro de `Extras/` y etiquetar cada archivo («tema del jefe final», «versión orquestal»).
- **`extras.json` junto a las carpetas:** tipo (audio, vídeo, imagen, documento), oficial o del usuario, origen y etiquetas, para buscar y filtrar aunque se muevan archivos; la app reproduce audio y vídeo y muestra imágenes y PDF.
- **Sincronizar:** `Extras/` no se copia al dispositivo por defecto (casi ningún frontend la usa y ocupa espacio); se puede activar por categoría (p. ej. solo `Manuals/`).

Tareas:

- [x] Crear y respetar las carpetas fijas en Organizar y en la biblioteca, con deshacer. Hecho en la parte A (PR #45).
- [x] Detectar y colocar mods, parches de traducción, trucos, licencias y extras oficiales por sistema (según la investigación de abajo). Mods, parches y trucos hechos en la parte B (PR #46), licencias en la parte A (PR #45); extras oficiales en la parte D (PR #48).
- [x] CRUD de `Extras/` en la ficha del juego: categorías sugeridas y propias, etiquetas, arrastrar y soltar, deshacer. Hecho en la parte D (PR #48).
- [x] `extras.json` con tipo, origen y etiquetas; reproductor de audio y vídeo y visor de imágenes y PDF en la app. Hecho en la parte D (PR #48).
- [x] Traducir `Mods/` y `Cheats/` a la ruta de cada emulador al organizar o sincronizar. Hecho para Organizar en la parte B (PR #46); la sincronización (bloque 4) usará los mismos traductores.

### Investigación de mods, trucos, licencias y extras por sistema

Hecha el 2026-11-01 (4 investigadores y un verificador crítico por grupo, 30 sistemas). Detalle completo con rutas, formatos, claves de enlace y fuentes: [`docs/02-research/mods-cheats-extras-per-system.md`](docs/02-research/mods-cheats-extras-per-system.md). Lo más útil para `Mods/`, `Cheats/` y `Extras/`:

- **Parches de traducción y hacks** (retro): el mejor para enlazar automáticamente es **BPS** (los últimos 12 bytes guardan el CRC32 de la ROM de origen, que se compara con el DAT de No-Intro); UPS también lleva CRC32. IPS no lleva nada: se enlaza por nombre de archivo y por el `readme`. RetroArch aplica solo el parche que se llama como la ROM (`rom.bps`, `rom.ips`, `rom.ips1`…). Ojo con las cabeceras: NES (iNES) y SNES (copier) cambian si el parche espera la ROM con o sin cabecera.
- **Clave de enlace por emulador** (lo que hay que leer para saber de qué juego es un mod o un truco):
  - **por serial del disco:** DuckStation (PS1) y PCSX2 (PS2) para texturas (`textures/<SERIAL>/replacements/`) y trucos (`.cht`, `SERIAL_CRC.pnach`);
  - **por id de juego:** Dolphin (GameCube/Wii; `Load/Textures/<GAMEID>/`, `GameSettings/<GAMEID>.ini`, Riivolution por `<id game>`), Flycast (Dreamcast), PPSSPP (`PSP/TEXTURES/<GAMEID>/`, `PSP/Cheats/<GAMEID>.ini`);
  - **por title ID:** Azahar (3DS; `load/mods/<TitleID>/`, trucos `<TitleID>.txt`), Cemu (Wii U; graphic packs con `titleIds` en `rules.txt`), Switch (`atmosphere/contents/<id>/romfs|exefs`; trucos `cheats/<build_id>.txt`), RPCS3 (`patches.yml`), Vita (rePatch `ux0:rePatch/<TITLEID>/`), shadPS4 (trucos `SERIAL_VERSION.json`), Xenia (`<TITLEID> - <Juego>.patch.toml`, plugins);
  - **por nombre de archivo:** RetroArch (`.cht` con el nombre de No-Intro), Mesen HD Packs (`HdPacks/<nombre de la ROM>/hires.txt`), MSU-1 de SNES (`.msu` + `-N.pcm` con el nombre de la ROM).
- **Extras oficiales:** solo existen en algunos sistemas: temas `.p3t` y PKG de tema/avatar en PS3, PKG de tema (`0x1F`) en Vita, temas `.PTF` en PSP, paquetes STFS de Xbox 360 (temas, imágenes de jugador, avatares; clasificables por su tipo de contenido sin claves). Los manuales electrónicos van **dentro** del juego en 3DS, Wii U, Switch y Vita (se muestran como parte del juego, no se separan). Cartucho y disco retro no tienen extras oficiales: ahí `Extras/` es del usuario, con sugerencias por las etiquetas de los rips de música (SPC ID666, NSF, GBS, VGM GD3, PSF).
- **Licencias y claves, solo por nombre y nunca abiertas:** `.rap`/`.rif`/`.edat`/`act.dat` (PS3/PSP), zRIF/`work.bin`/`.rif` (Vita), `.tik`/`ticket.db`/`seeddb.bin` (3DS), `title.tik`/`keys.txt`/`otp.bin` (Wii U), `prod.keys`/`title.keys`/`*.tik` (Switch), BIOS y NAND de DS/DSi, `eeprom.bin` de Xbox.
- **No son juegos:** BIOS y firmware de cada sistema, partidas y estados, opciones por juego de RetroArch (`.opt`, `.cfg`, `.rmp`, presets de shaders), cachés de texturas y shaders, VMU de Dreamcast (partidas o DLC, no juegos).
- **Sin sistema de mods** (se modifican los archivos del juego o vienen como imagen ya parcheada): Saturn, Sega CD, PC Engine CD, Xbox, PS3, PS4 (salvo carpetas tipo `dvdroot_ps4/MODS`), PS5 y Xbox One; ahí `Mods/` guarda copias del usuario enlazadas por serial.

### Traducción por dispositivo (al organizar para un frontend o al sincronizar)

La estructura maestra es la de la biblioteca. Cada perfil la traduce a lo que espera su emulador:

- **shadPS4 (PS4):** no carga `.pkg`, solo carpetas extraídas `CUSAxxxxx`, y la actualización va **al lado**: `CUSAxxxxx-UPDATE` (o `-patch`), no dentro.
- **RPCS3 (PS3), Azahar (3DS), Cemu (Wii U), Vita3K (Vita):** actualizaciones y DLC se **instalan** en el emulador (NAND / su carpeta de datos). Coverly los guarda en la biblioteca y muestra «Instálalo en el emulador» (nota `InstallFirst`, ya existe).
- **Emuladores de Switch:** cargan el base y aceptan actualizaciones/DLC desde una carpeta aparte; la estructura maestra sirve casi tal cual.
- **ES-DE y otros frontends:** una carpeta con subcarpetas puede verse como carpeta y no como juego; usar su modo «directorio como juego» (o la carpeta con el nombre del archivo, p. ej. `Juego.pkg/`) según el perfil.

### Portadas y arte de actualizaciones, DLC y demos

Muchas actualizaciones, DLC y demos traen su propia portada o arte, distinto del juego base (el icono de un pack de canciones, la portada de una demo, el banner de una expansión).

- **Demos:** son juegos aparte, con su propia portada y arte. Se buscan como cualquier juego (libretro-thumbnails y ScreenScraper tienen entradas `(Demo)`), y si no hay, se usa el icono incluido o, como último recurso, la del juego completo marcada como «del juego completo».
- **DLC:** usar el arte incluido en el propio paquete cuando está en claro (por ejemplo `icon0.png` de un `addcont` de PS4/PS5/Vita, `ICON0.PNG` de un PKG de PS3, el SMDH de un CIA de 3DS si lo trae; en Switch el icono va dentro de un NCA cifrado y no se lee). Si no trae, buscar por nombre en ScreenScraper o SteamGridDB, y si tampoco, mostrar la del base con la marca DLC.
- **Actualizaciones:** casi siempre comparten la portada del base; si traen un icono propio (algunas cambian el icono o el banner), guardarlo como arte de esa versión sin pisar el del juego base.
- **Dónde se guarda:** en la carpeta del juego, junto a cada archivo (`DLC/…`, `Updates/…`), con el mismo esquema de slots que el resto (portada, título, captura, banner) y su origen anotado («incluido en el paquete», «ScreenScraper»…).
- **Frontends:** al organizar para un dispositivo, solo se copia el arte que su frontend sabe mostrar (la mayoría solo muestra el del juego base); el resto queda en la biblioteca.
- **Interfaz:** en la ficha del juego, cada actualización y DLC con su miniatura; la demo con su propia portada y un enlace al juego completo.

- [x] Leer el arte incluido en actualizaciones, DLC y demos (sin claves, solo lo que va en claro) y buscar el que falte en las fuentes existentes. Parte C (PR #47): se lee solo en claro; el arte de DLC por red queda a mano, desde la ficha (decisión por defecto Q3).
- [x] Slots de arte por archivo hijo (actualización, DLC) además del del juego, con el origen anotado.
- [ ] Mostrarlo en la ficha y en Organizar, y copiarlo al dispositivo solo cuando su frontend lo use. Hecho en la parte C (PR #47) en la ficha y en Organizar, con `Profile.child_art` (apagado por defecto); falta copiarlo al dispositivo con la sincronización del bloque 4.

### Cómo se ve en las seis vistas (diseño aprobado, 2026-11-09)

Maqueta aprobada por Miguel: https://claude.ai/artifact/UPUWX45c9Mj5B1o5hgFrTg (las seis vistas, ficha, filtros, claro/oscuro, 390 px, y la sección «Decisiones» con las referencias de la industria). Respuestas a sus preguntas abiertas:

1. **Versión instalada** = la más nueva que hay en la biblioteca. La del dispositivo llega con el bloque 4.
2. **La más nueva disponible** sale de la lista offline de títulos de 3.1 donde exista; si no, solo se compara dentro de la biblioteca.
3. **Las demos cuentan** en el total de juegos, y la barra de estado lo dice.
4. La barra de estado dice **«juegos»**, no «ROMs»: «9 juegos · dentro de ellos: 5 actualizaciones y 5 DLC (no cuentan como juegos)».
5. **Estantes:** los cantos de los DLC asoman detrás de la caja; «Al lado» como opción.
6. **Portadas pequeñas:** el recuento se reduce a un punto en la esquina.
7. **Revisiones retro:** por defecto la Rev más alta; se puede cambiar en la ficha.
8. Entrada **«Complementos sin juego base»** para actualizaciones y DLC cuyo juego no está en la biblioteca.

> **Nota:** todavía no está decidido cómo mostrar en cada vista que un juego tiene varias actualizaciones, DLC, una demo o varias revisiones. Antes de implementarlo:
>
> 1. **Investigar cómo lo resuelve la industria hoy**, con capturas y notas de cada una: Steam (DLC y «Gestionar» en la biblioteca), PlayStation 5 (centro del juego, complementos y versión), Xbox (Gestionar juego y complementos), Nintendo Switch (Gestionar software, versión y contenido adicional), GOG Galaxy, Epic, Playnite, LaunchBox / Big Box, ES-DE, RomM, Ryujinx/Citra/RPCS3 (cómo listan actualizaciones y DLC instalados) y gestores de música o fotos que agrupan versiones (Apple Music, Lightroom).
> 2. **Diseñarlo con el skill `frontend-design:frontend-design` con mucho peso en UX y UI**: plan de jerarquía, densidad y movimiento revisado contra los diseños genéricos, y validado con capturas en las seis vistas, en claro y oscuro, a 1440 y 390 px.
>
> Debe resolver, como mínimo:
>
> - **Portadas y Galería:** un indicador discreto en la portada (p. ej. un recuento «+3 DLC · v1.05») que no tape el arte, y el detalle al abrir el juego.
> - **Detalles (tabla):** columnas de versión y de complementos; la fila del juego que se despliega para listar actualizaciones y DLC (como un árbol), sin que cuenten como juegos en los totales.
> - **Columnas:** sistema → juego → (base / Updates / DLC / Demo) → vista previa, aprovechando la carpeta maestra de 2.1.
> - **Huecos de arte:** mostrar también los huecos de arte de cada DLC y actualización cuando tienen arte propio.
> - **Estantes:** una caja por juego, con los DLC como «complementos» al lado o detrás, sin llenar la estantería de cajas sueltas.
> - **Ficha del juego (panel lateral):** la versión instalada frente a la más nueva que hay en la biblioteca, la lista de DLC con su miniatura, la demo relacionada, las revisiones y las partidas (5).
> - **Filtros:** «tiene actualizaciones», «le falta la última actualización», «tiene DLC», «solo demos».
> - **Accesibilidad:** el recuento y el estado también en texto para lectores de pantalla, nunca solo con color o icono; navegación con teclado dentro del árbol.

### Investigación por sistema

Hecha el 2026-11-01 (4 investigadores y un verificador crítico por grupo, que abrió cada fuente). Detalle completo, con offsets, máscaras de id, capas de cada emulador, convenciones de nombre y fuentes: [`docs/02-research/updates-dlc-per-system.md`](docs/02-research/updates-dlc-per-system.md). Resumen:

| Sistema                  | Cómo se distingue (sin claves)                                                                                                                                                  | Cómo se llega al base                                                                                          | Qué espera el emulador                                                                                                                |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| 3DS                      | Parte alta del title ID: `00040000` base, `00040002` demo, `0004000E` actualización, `0004008C` DLC (cabecera del CIA y TMD en claro)                                           | Mismos 32 bits bajos: `0x0004000000000000 \| (id & 0xFFFFFFFF)`; la demo tiene id propio, se enlaza por nombre | Azahar: el base se carga o instala; actualización y DLC se **instalan** (Install CIA)                                                 |
| DS / DSi                 | No hay actualizaciones ni DLC; DSiWare es independiente                                                                                                                         | —                                                                                                              | —                                                                                                                                     |
| Switch                   | Bits bajos del title ID: `…000` base, `…800` actualización, DLC = base + `0x1000` + n (nombre del ticket y del `cnmt`, en claro)                                                | `id & ~0x1FFF`                                                                                                 | El base se carga; actualizaciones y DLC se añaden desde una carpeta                                                                   |
| Wii U                    | Parte alta: `00050000` base, `0005000E` actualización, `0005000C` DLC, `00050002` demo (`meta.xml`/`app.xml`)                                                                   | Mismos 32 bits bajos                                                                                           | Cemu: actualización y DLC se **instalan** en su `mlc`                                                                                 |
| Wii / GameCube           | Disco: id de juego y revisión en la cabecera; WAD: id del canal; DLC de WiiWare aparte                                                                                          | Id de juego del disco                                                                                          | Dolphin: discos tal cual; WAD se instalan en su NAND                                                                                  |
| PS3                      | `CATEGORY` del `PARAM.SFO` y tipo del PKG: `DG`/`HG` base, `GD` actualización, `AC` DLC (cabecera PKG en claro)                                                                 | Mismo title ID (`BLUS30001`)                                                                                   | RPCS3: PKG se **instalan**; licencias `.rap` fuera de alcance                                                                         |
| PS Vita                  | `CATEGORY`: `gd` base, `gp` actualización, `ac` DLC (carpetas `app/`, `patch/`, `addcont/`)                                                                                     | Mismo title ID                                                                                                 | Vita3K: se **instalan**                                                                                                               |
| PSP                      | `CATEGORY` `UG` disco, `PG` actualización (`PBOOT.PBP`)                                                                                                                         | `DISC_ID`                                                                                                      | PPSSPP: la actualización va en `PSP/GAME/<id>/`                                                                                       |
| PS4                      | Tipo de contenido del PKG y `CATEGORY`: base, `gp` parche, `ac` DLC; carpetas `CUSAxxxxx`, `-patch`/`-UPDATE`, `addcont`                                                        | Mismo `CUSAxxxxx`                                                                                              | shadPS4: carpetas extraídas; actualización **al lado** (`CUSAxxxxx-UPDATE`, o `-patch` si no hay `-UPDATE`); DLC en `addcont/<CUSA>/` |
| PS5                      | `param.json` en claro en las carpetas: un parche lleva `originContentVersion`/`targetContentVersion`; el DLC se reconoce por estar en `addcont/<PPSA>/<label>/` sin `eboot.bin` | Mismo `PPSAxxxxx`                                                                                              | KytyPS5/SharpEmu: carpeta descifrada; el `param.json` de los paquetes va cifrado, solo el de las carpetas está en claro               |
| Xbox 360                 | Tipo de contenido STFS: `0x000B0000` actualización, `0x00000002` DLC; title ID y media ID en claro                                                                              | Mismo title ID                                                                                                 | Consola y Xenia: `Content/0000000000000000/<TitleID>/000B0000/` (actualización) y `…/00000002/` (DLC)                                 |
| Xbox One / Series        | Tipo de contenido XVD y `MicrosoftGame.config`                                                                                                                                  | Identidad del paquete                                                                                          | Sin emulador jugable (WinDurango temprano)                                                                                            |
| Retro (cartucho y disco) | Revisiones `(Rev 1)`, `(v1.1)` en No-Intro/Redump y el byte de versión de la cabecera                                                                                           | Mismo juego, otra versión                                                                                      | Se juegan sueltas; agruparlas solo en la ficha                                                                                        |

### Tareas

- [x] Opción de perfil «carpeta por juego con `DLC/` y `Updates/`» para la biblioteca y los perfiles que la acepten.
- [x] Organizar: mover base, actualizaciones y DLC a la carpeta del juego con deshacer; demos a su carpeta `(Demo)`.
- [x] Nombres con versión y región sacadas de las cabeceras.
- [x] Traductores por emulador (shadPS4, RPCS3, Azahar, Cemu, Vita3K, Switch, ES-DE) usados por Organizar con perfil y por la sincronización del bloque 4. Hecho en la parte B (PR #46): módulo puro `coverly_core::translate`, usado por Organizar; el bloque 4 lo reutilizará.
- [x] Extender la detección a todos los sistemas con actualizaciones o DLC (Tandas 1–3 y PSP, Wii/WiiWare…).
- [x] Revisiones retro agrupadas como versiones de un juego en la biblioteca y en duplicados.
- [x] Interfaz: el juego con sus actualizaciones y DLC plegados debajo, versión instalada y la más nueva disponible. Hecho a medias en la parte A (PR #45): Organizar pliega actualizaciones y DLC bajo su juego con la versión; la ficha, las seis vistas y la comparación dentro de la biblioteca llegaron en la parte C (PR #47); «la más nueva publicada» usará la lista offline de 3.1.
- [x] Región de 3DS por el código de producto (Miguel, 2026-11-09: «entre más info y más precisa, mejor»). La última letra del código (`CTR-P-AXXE`, `KTR-…`) da la región y, cuando existe, el país: `E` EE. UU., `P` Europa, `J` Japón, `K` Corea, `C` China, `T` Taiwán, `A` todas las regiones, y las de un solo país (`S` España, `D` Alemania, `F` Francia, `I` Italia, `H` Países Bajos, `R` Rusia, `U` Australia, `V`/`X`/`Y`/`Z` variantes europeas). Usarla para poner la región en el nombre y en la ficha, con el país cuando la letra lo indique, solo si el nombre no la trae ya; la tabla, verificada contra fuentes (GameTDB, 3dbrew) antes de implementarla, y la letra desconocida se marca en vez de adivinarse.

## 2.2. Arcade de PC: Taito Type X y Cave

Pedido por Miguel el 2026-11-09 (salió como «pendiente de decisión» de la Tanda 1). No son ROMs de MAME: son juegos arcade que corren sobre hardware de PC, con ejecutables y datos sueltos.

- [x] Investigar cómo se distribuyen y se reconocen sin claves: Taito Type X / X² / X³ (carpetas de juego con su ejecutable y datos; se juegan con cargadores como TeknoParrot o JConfig) y Cave CV1000 (`cave3rd`, que en MAME sí son ROMs) frente a sus versiones de PC. Qué carpeta o archivo identifica el juego y su título sin abrir nada protegido. Hecho el 2026-11-14: [`pc-arcade-taito-type-x-cave.md`](docs/02-research/pc-arcade-taito-type-x-cave.md). CV1000 ya funciona en `mame`/`fbneo` (DAT y arte de libretro); Type X se reconoce solo por el nombre de su carpeta, sin abrir nada; recomendación: opción A (`typex` como «juego = carpeta» y `cave3rd` como `model2`).
- [x] Decidir con Miguel si entran como sistema propio, como «juego = carpeta» (igual que ScummVM y los ports) o se quedan en `mame`/`fbneo`. Decidido por Miguel el 2026-11-14: opción A (`typex` como «juego = carpeta», reconocido solo por su carpeta, y `cave3rd` como `model2`).
- [x] Implementarlo: sistema, detección, nombres, portadas y perfiles de dispositivo que los acepten, con datos de prueba sintéticos. Hecho en el PR #53 (merge `9ae7d91`) y los ajustes del PR #54 (merge `a2dbe97`): 131 → 133 sistemas.

## 3. Biblioteca

> **Dependencias:** depende de 2.1 (el juego como entidad con sus actualizaciones, DLC, demo, versiones y revisiones, y la estructura de carpetas maestra). **Lo usan 4 y 5.** Se coordina con 3.1: allí están las fuentes y los tipos de arte (portada, portada ancha y cuadrada, fondo, logo, icono), y aquí se guardan por juego y se muestran en su ficha. También con 6, que escribe ese arte en la carpeta de cada frontend.

Hoy la app abre carpetas: en Inicio aparecen como «Unidades conectadas» y «Bibliotecas recientes», pero solo son rutas, y la «biblioteca» es lo que haya en esa ruta en ese momento. La idea es que exista **una biblioteca propia, la definitiva**, que vive en el ordenador y tiene identidad y funciones propias. Los dispositivos (la SD de la Anbernic, la Ayaneo…) pasan a ser destinos que se comparan y sincronizan con ella (bloque 4).

### Modelo decidido: una biblioteca con ubicaciones, como Steam (Miguel, 2026-12-18)

Investigación de 32 programas (gestores de ROMs, frontends, lanzadores, Steam, Plex, Lightroom, digiKam…) con fuentes: [`docs/02-research/library-locations.md`](docs/02-research/library-locations.md).

- **Una sola biblioteca.** Las carpetas y los discos son **ubicaciones** donde se guardan los juegos (las «carpetas de biblioteca» de Steam), nunca bibliotecas distintas.
- **Vista unida por defecto**, con filtro y agrupación por ubicación. Sin selector de carpeta.
- **Una ubicación principal** al crearla, donde van los juegos nuevos. «Añadir ubicación» es opcional, para quien necesite un disco externo.
- **Disco desconectado** (al abrir la app o con ella abierta): sus juegos siguen en la lista, en gris y en solo lectura, con el nombre del disco que hay que conectar. **Nunca se borran solos**: las limpiezas son manuales, enumeran lo que quitan y se niegan a correr sobre una ubicación desconectada. Al reconectar, la ubicación se reconoce por el UUID del volumen y sus juegos vuelven solos; si no aparece, «Actualizar ruta» la corrige entera de una vez.
- **Importar copia por defecto**; mover es una opción, y las dos se pueden deshacer. Una carpeta que el usuario ya tiene se añade como ubicación y se lee donde está.
- **Primer uso**: una guía para quien ya tiene juegos y otra para quien empieza sin ninguna ROM, que explica cómo se organizan las carpetas y crea la estructura de la ubicación principal.

Tanda A.2 (justo después de la A, antes de cualquier release):

- [x] Ubicaciones en lugar de raíces en la interfaz: una principal por defecto y «Añadir ubicación» opcional. (PR #70: «Ubicaciones» en Inicio con la principal marcada con estrella, «Añadir ubicación…», la ubicación y su ruta en la ficha del juego; el CLI dice `location` y mantiene `add-root` y `--root` como alias)
- [x] Vista unida de todas las ubicaciones, con filtro y agrupación por ubicación; quitar el selector de raíz (una sesión y unos trabajos que abarcan la biblioteca, no una sola raíz). (PR #70: vista unida sin selector, juegos de un disco desconectado en gris con su nombre y ficha de solo lectura. PR #72: pestaña, filtro y agrupación «Ubicación»; un relleno recorre todas las ubicaciones conectadas en un solo trabajo, con una parte por ubicación, un solo deshacer y las desconectadas nombradas en el plan; pausa al momento si un disco se va, con «Continuar sin {disco}»; historial con una fila por trabajo; «Organizar sueltos» con menú si hay sueltos en varias ubicaciones; la auditoría lleva en el nombre la ubicación que lee.) Pasan a §3.2: duplicados entre ubicaciones en un mismo plan y una auditoría de todas las ubicaciones en un archivo.
- [x] Detectar en vivo que un disco se conecta o se desconecta: pasar sus juegos a gris y solo lectura, pausar o cancelar sin perder nada los trabajos que lo usaban, y reactivarlos al reconectar. (PR #70: monitor de montajes en macOS, Windows y Linux; los juegos pasan a gris al momento y vuelven al reconectar por UUID sin duplicarse; un relleno en curso se pausa solo al fallar la escritura en el disco que se fue, y continuar o aplicar un trabajo comprueba antes que la ubicación sigue ahí y es el mismo disco; si la vista no coincide con los discos, el monitor lo vuelve a avisar; las sincronizaciones que marcarían juegos como perdidos se niegan con la ubicación desconectada. PR #72: la pausa es inmediata al irse el disco, antes del siguiente archivo, con «Continuar sin {disco}» y «Reanudar» solo cuando vuelve; nunca se reanuda solo)
- [x] «Actualizar ruta» para una ubicación que no aparece por UUID. (Backend en #70; interfaz en PR #72: desde «Ubicaciones» en Inicio y desde el aviso del disco desconectado, comprueba una muestra de archivos y si es el mismo disco antes de cambiar nada; por debajo del 80 % no deja guardar y dice por qué.)
- [x] Guía de primer uso con los dos caminos («Ya tengo juegos» / «Empiezo de cero»). (Comandos en #70; pantallas en PR #72: tres pasos, sistemas por familia con búsqueda, el árbol de la carpeta de un juego, «Deshacer las carpetas creadas», «Ahora no» recordado y «Ver la guía de primer uso» para volver a verla, en modo visita si ya hay biblioteca; un sistema vacío ofrece importar o arrastrar archivos. Nunca dice dónde conseguir juegos.)

Seguimiento de A.2 (respuestas de Miguel del 2026-12-19, PR #74):

- [x] «Reanudar» con un disco que vuelve en otro punto de montaje (`/Volumes/X` → `/Volumes/X 1`): comprueba sin escribir que es el mismo disco (UUID), una muestra de juegos en las mismas rutas relativas y una muestra de lo que el trabajo escribió con el mismo SHA-1; entonces reescribe el diario a la ruta nueva y sigue, y deshacer funciona allí. Si algo falla, nada cambia y sigue `location-moved`. (PR #74; probado con dos DMG y `hdiutil attach -mountpoint`. Solo rellenos: organizar y duplicados siguen igual.)
- [x] Un relleno de una sola ubicación se niega si falta su carpeta; uno de varias se pausa en esa parte: sin cambios, documentado. (PR #74)
- [x] Nombre del grupo de motores: investigados ES-DE, libretro, LaunchBox, Batocera, Knulli, RetroBat, muOS, Pegasus y Playnite ([`docs/02-research/engine-group-names.md`](docs/02-research/engine-group-names.md)); queda «Motores y consolas de fantasía», el que ya usaba el resto de la app. (PR #74)
- [x] «Empiezo de cero» propone `Documentos/ROMs` (`Documents/ROMs`, con R mayúscula y s minúscula) en todos los sistemas; en Linux sin `$XDG_DOCUMENTS_DIR` era `~/ROMs`. (PR #74)
- [x] Pestañas de la barra lateral en una fila a 1440 px (barra de 18rem desde 1280 px); más estrecho, las que no caben van a «Más» y la abierta siempre se queda en la fila. (PR #74)
- [ ] Organizar y duplicados también se reenganchan a un disco que vuelve en otro punto de montaje, como ya hace el relleno desde PR #74; y deshacer un trabajo terminado después de que el disco se moviera.

### Qué suele tener una biblioteca para considerarse como tal

Referencias revisadas: [Playnite](https://api.playnite.link/docs/manual/gettingStarted/comparisonWithOtherSoftware.html), [LaunchBox](https://mundobytes.com/en/Organize-your-game-library-with-Launchbox-or-Playnite/), [RomM](https://github.com/rommapp/romm/) ([docs](https://docs.romm.app/4.9.2/)), ES-DE y Batocera. En común:

- **Identidad propia.** Un nombre, una ubicación fija (una o varias carpetas raíz) y una base de datos que persiste entre sesiones. No depende de que la unidad esté conectada para ver qué hay.
- **El juego como entidad, no el archivo.** Un juego identificado (hash / serial / catálogo) con sus archivos: ROM o set de disco, partidas, portadas, manual, parches. Varias versiones o regiones del mismo juego agrupadas.
- **Metadatos ricos y editables.** Título, sistema, región, idioma, año, desarrollador, editor, género, jugadores, descripción, valoración. Fuentes: catálogos (No-Intro, Redump), ScreenScraper, IGDB, MobyGames, SteamGridDB. Corrección manual que no se pierde al volver a escanear.
- **Arte completo.** Portada (vertical, ancha y cuadrada), título, captura, logo, fondo (hero), icono, caja 3D y vídeo de muestra. Es lo que ya hace el relleno, pero guardado en la biblioteca y no solo en la carpeta de cada frontend. Los tipos y sus fuentes están en 3.1 (SteamGridDB completo y arte de fondo).
- **Colecciones y etiquetas.** Favoritos, listas manuales («para la Anbernic», «RPG pendientes»), colecciones inteligentes por filtro (sistema, género, región, «sin portada») y etiquetas libres.
- **Estado del jugador.** Jugado / sin jugar, completado, valoración propia, notas, tiempo de juego y última partida cuando se puedan leer (`gamelist.xml`, historial de RetroArch, Playnite).
- **Integridad.** Verificación contra DAT (bien / mala / desconocida), duplicados (ya existe), huecos de arte (ya existe), archivos que faltan o cambiaron desde el último escaneo.
- **Historial y deshacer.** Registro de cada cambio que hace la app, como los trabajos actuales.
- **Copia de seguridad y exportación.** Exportar / importar la base de datos, informes (ya hay CSV/JSON), y backup de partidas (bloque 5).
- **Varias raíces y volúmenes.** Una biblioteca puede repartirse entre discos (p. ej. arcade en un externo); se reconocen por UUID de volumen aunque cambie la letra o el punto de montaje.

### Tareas

- [x] Investigar a fondo y escribir la spec: modelo de datos (biblioteca → juegos → archivos → arte / partidas), dónde vive la base de datos (la caché SQLite actual u otra), migración desde «bibliotecas recientes». (PR #67)
- [x] Crear biblioteca: nombre, carpetas raíz, perfil de organización interno (el formato «maestro» de la biblioteca, independiente del de cada dispositivo). (PR #67)
- [x] Importar a la biblioteca desde una carpeta o un dispositivo (copiar o mover, con deshacer), reutilizando Organizar y duplicados. (PR #67)
- [x] Ficha de juego con metadatos editables y fuentes nuevas (IGDB, MobyGames) además de las de arte. (PR #75; IGDB sí, MobyGames no: ver [nota legal](docs/09-legal/igdb-mobygames.md))
- [x] Arte por juego en la biblioteca: guardar todos los tipos disponibles (huecos nuevos de 3.1). Elegir cuál usar en cada uno desde una galería, como el plugin de SteamGridDB en Decky, y que la elección no se pierda al volver a escanear. En la ficha, fondo a pantalla completa con el logo encima, como en el dashboard de PS5 o Xbox. (PR #75)
- [x] Etiquetas libres por juego. Las colecciones manuales, inteligentes y los favoritos pasan a [§3.3](#33-colecciones-y-vista-general-de-la-biblioteca) (Miguel, 2026-12-19). ([#79](https://github.com/MAECLY/coverly-roms/pull/79))
- [x] Estado del jugador y lectura de tiempo de juego donde exista. ([#79](https://github.com/MAECLY/coverly-roms/pull/79))
- [x] Rediseñar Inicio: «Mi biblioteca» como centro, y debajo «Dispositivos» (bloque 4) en lugar de rutas sueltas. (PR #67)
- [x] Exportar / importar la biblioteca y su base de datos. Un archivo `.coverly-library` con la base de datos y el arte elegido; nunca juegos, claves de consola ni credenciales. Solo se importa en una biblioteca nueva o vacía. (PR #80)

### Lo que las fuentes ya ofrecen para la biblioteca (auditoría del 2026-11-01)

Auditoría de todas las fuentes, comparando lo que ofrecen con lo que usa Coverly, con archivo y línea: [`docs/02-research/source-capabilities.md`](docs/02-research/source-capabilities.md). El §4.2 propone el **modelo de metadatos unificado**: cada campo con sus fuentes por orden de prioridad, su origen y su fecha, y la edición manual siempre por encima. Tareas, por valor:

- [x] Modelo de metadatos por juego (§4.2), con el origen de cada campo y la edición manual con prioridad. (PR #75)
- [x] Leer los metadatos de los DAT de GameTDB **que ya se descargan**: desarrolladora, editora, fecha, jugadores y ESRB. Hoy se descartan en `identify/dat.rs`. (PR #75)
- [x] Ficha desde ScreenScraper: sinopsis por idioma, editora, desarrolladora, fechas por región, jugadores, nota y clasificaciones. (PR #75)
- [x] Ficha desde `metadat/` de libretro, bajo demanda y por CRC o serial: género, desarrolladora, editora, franquicia, año, jugadores y clasificaciones. (PR #75)
- [x] Ficha de Switch desde titledb y de Wii, Wii U, 3DS y DS desde el XML de GameTDB. (PR #75)
- [x] Guardar los ids externos de cada juego: gameid de ScreenScraper, SteamGridDB, IGDB, Wikidata, Steam, StoreId y RetroAchievements. Que se puedan corregir a mano. (PR #75)
- [ ] Agrupar versiones y regiones:
  - con `cloneof`, que hoy se guarda pero nadie lee;
  - con las de ScreenScraper, `XboxCrossGenSetId` y las releases de xdb.
- [x] Etiquetar variantes (beta, demo, traducción, hack, sin licencia, «no es un juego») a partir de las marcas de ScreenScraper, los DAT y `IsDemo`. Hecho con el nombre del archivo, los DAT, las marcas `rom` de ScreenScraper (una respuesta sin marcas no borra las del nombre) y el tipo demo del escaneo. ([#79](https://github.com/MAECLY/coverly-roms/pull/79))
- [ ] Colecciones inteligentes:
  - por género, modo y tema;
  - por saga ordenada (familias de ScreenScraper, franquicias, colecciones de IGDB);
  - por hardware (analógico, vibración);
  - [x] «con logros» (y «con logros pendientes»). (PR #80)
- [x] Estado del jugador: importar el tiempo jugado y la última partida (`.lrtl`, `content_history.lpl`) y los favoritos (`content_favorites.lpl`) de RetroArch. Los favoritos van a Favoritos desde [#76](https://github.com/MAECLY/coverly-roms/pull/76). ([#79](https://github.com/MAECLY/coverly-roms/pull/79))
- [ ] Integridad:
  - [x] estado del volcado frente al DAT, y archivos que faltan o cambiaron desde el último escaneo. (PR #80)
  - [ ] pistas 2 en adelante de los discos: los DAT de libretro solo llevan la primera, así que esos juegos quedan «desconocidos» aunque la primera coincida. Haría falta el DAT completo de Redump.
  - [ ] sets de arcade (split, non-merged, miembros). Aparte: hay que verificar miembro a miembro con su propio DAT;
  - [ ] hashes de Wii, Wii U y 3DS desde GameTDB. Aparte: esos formatos (rvz, wbfs, cia…) hoy se reconocen por nombre;
  - [ ] regiones, idiomas y serial de ScreenScraper para contrastar con lo que se lee del archivo.
- [ ] Cabeceras de Xbox en la ficha: región, clasificación e ids del XBE; media ID del XEX; descripción y editora del STFS.
- [x] Galería en la ficha con miniaturas y autor de cada imagen. El logo va sobre el fondo. (PR #75)
- [ ] Bajo demanda desde la ficha:
  - manual, flyer y mapas de ScreenScraper;
  - vídeo como enlace (TheGamesDB, IGDB, Store), y su MP4 solo como opción apagada y con límite.
- [ ] Edición física o digital, según IGDB.
- [ ] Logo de la editora y la desarrolladora, e icono de cada colección (ScreenScraper).
- [ ] Prioridad baja: controles (tips y acciones de ScreenScraper).
- Aparcado: enviar correcciones a ScreenScraper, solo con confirmación expresa cada vez.

### RetroAchievements

Revisado: se puede integrar, y encaja con la biblioteca porque los logros son por juego y por usuario.

- **API web pública**: cada usuario saca su clave en RetroAchievements → Settings → Keys y la usa junto a su usuario ([docs de la API](https://api-docs.retroachievements.org/v1/get-game-info-and-user-progress.html)). Hay endpoints para la ficha del juego con el progreso del usuario (`API_GetGameInfoAndUserProgress`), el progreso por juegos (`API_GetUserProgress`) y el rango y puntuación por juego. Clientes oficiales en JS y Python (MIT); para Rust habría que escribir el cliente (HTTP + JSON, sencillo).
- **Identificar el juego**: RetroAchievements no usa el hash del archivo entero sino su propio hash por sistema (sin cabecera iNES en NES, sin la cabecera de 512 bytes en SNES, el ejecutable de `SYSTEM.CNF` en PlayStation, orden de bytes en N64, sectores concretos en discos, nombre del archivo en arcade). Lo implementa la librería C `rcheevos` (`rc_hash_generate`), que ya usan RetroArch y DuckStation ([rcheevos en DuckStation](https://git.morozoff.pro/aiden/duckstation/src/branch/master/dep/rcheevos), [node-rcheevos](https://github.com/JZimz/node-rcheevos)). Opciones: enlazar `rcheevos` o portar a Rust el hash de los sistemas que soportamos. Licencia MIT, confirmada en el repositorio oficial; el hash está portado a Rust ([nota legal](docs/09-legal/retroachievements.md)).
- **Usuarios**: desde 2025 el nombre de usuario puede cambiar; guardar su ULID, no el nombre.

Tareas:

- [x] Ajuste «Cuenta de RetroAchievements»: usuario y clave de la API web en el llavero del sistema, como las credenciales de SteamGridDB y ScreenScraper (nunca en el disco ni en los registros). «Probar clave» igual que en Fuentes. (PR #80)
- [x] Calcular el hash de RetroAchievements de cada juego al escanear (guardado en la caché, como las claves de contenido) y averiguar su id de juego en RA. (PR #80)
- [x] En la ficha de cada juego: si tiene logros, cuántos, cuántos has conseguido (normal y hardcore), puntos y el último desbloqueo, con los iconos de los logros. (PR #80)
- [x] En la biblioteca: insignia «tiene logros» / «sin logros» / «versión no compatible» (cuando el hash no coincide con ninguna versión soportada, avisar y proponer la versión buena), filtro por logros y colección inteligente «con logros pendientes». (PR #80)
- [x] Al elegir qué copia se conserva en duplicados, preferir la versión compatible con RetroAchievements como regla opcional (apagada por defecto). (PR #80)
- [ ] La misma regla al sincronizar: llega con el bloque 4.
- [ ] Olvidar o cambiar la cuenta desde la CLI mientras la app (u otra terminal) está pidiendo logros: el otro proceso no se entera y puede volver a guardar datos de la cuenta anterior. Dentro de un mismo proceso ya está resuelto; entre procesos hace falta una marca compartida en la base de datos. Mientras tanto, cerrar la app antes de usar `coverly integrations forget retroachievements`.
- [x] Respetar los límites de uso de la API: caché local, sin peticiones masivas, y todo opcional y desactivado sin clave. (PR #80)

## 3.1. Fuentes de nombres y arte por title ID

> **Dependencias:** no depende de 3 para empezar: los huecos y las fuentes nuevas mejoran ya el relleno actual, y la biblioteca (3) los guardará por juego cuando exista. Cada fuente nueva añade su crédito en 7. Usa la identificación por cabecera de las Tandas 2 y 3 y de la tanda de ajustes, que es de donde salen el title ID, el serial o el content ID. La tanda de ajustes solo integra `blawar/titledb` para Switch; el resto va aquí. Investigación completa, con licencias y cifras: [`docs/02-research/metadata-sources-by-title-id.md`](docs/02-research/metadata-sources-by-title-id.md).

Reglas para todas las fuentes:

- Todo se descarga bajo demanda en el equipo del usuario y se guarda en caché (30 días para los volcados).
- No se meten datos, derivados ni imágenes en el repo ni en el instalador.
- Cada fuente lleva crédito visible con enlace.
- Las peticiones van con user-agent propio y respetando los límites de cada fuente.
- Las imágenes oficiales no las licencia nadie: se muestran solo en local para identificar el juego.

Tareas:

- [x] **GameTDB** para 3DS, Wii U, Wii, GameCube, DS/DSiWare y PS3, con búsqueda por ID de producto o serial. (PR #84) Apagado por defecto. Falta la primera prueba con el servidor real: su robots.txt excluye esas rutas y no se pidieron al desarrollar.
  - Decidido con Miguel el 2026-11-01: basta con el permiso de su FAQ (_«anyone to use in any game-related project»_). Descarga del XML bajo demanda, caché de 30 días, `Crawl-Delay` para `art.gametdb.com` y crédito visible.
  - En Wii U, los discos se buscan por el prefijo de `WUP-P-XXXX`.
- [x] **Wikidata (CC0)** como puente: (PR #84) Apagado por defecto.
  - del title ID de Switch y del content ID de PS3, PS4, PS5 y Vita al nombre, la editora y la fecha;
  - de ahí, a los ids de SteamGridDB e IGDB, para que las carátulas salgan del proveedor de SteamGridDB que ya existe;
  - es la única fuente libre para PS4 y PS5;
  - en PS3 hay que filtrar los DLC por el sufijo del content ID.
- [ ] **Xbox:** hecho lo que permiten las condiciones (PR #84):
  - [x] leer en local las cabeceras XBE y STFS/LIVE/CON/GoD (title ID, nombre, icono o miniatura);
  - [x] `x360db` para Xbox 360: solo texto y apagado por defecto. Sin fecha (la suya es la de la tienda digital) ni carátulas (sin licencia);
  - [ ] la base de datos `xdb` para la Xbox original: no hecha. No publica licencia y su repositorio es de un proyecto que los agradecimientos no pueden enlazar, y cada fuente necesita su crédito con enlace. Decide Miguel;
  - [ ] el catálogo de la Microsoft Store: no hecho, sus condiciones prohíben copiar su contenido. El id de la tienda sí se guarda, desde Wikidata. Decide Miguel si se descarta.
- [x] **Arte de fondo (background/hero) de PS4, PS5, Xbox One y Xbox Series.** Hecho en PR #68 y PR #84 con lo que trae el juego, SteamGridDB (también por id exacto) y ScreenScraper. Petición de Miguel (2026-11-01): estas consolas muestran detrás de cada juego un fondo a pantalla completa, y queremos el mayor número posible de fuentes abiertas para ese arte.
  - Primero, el arte que trae el propio juego: `pic1.png` en PS4, `pic0.png` en PS5 y los recursos visuales de los GDK/ERA de Xbox.
  - Después, fuentes de la comunidad, como los «heroes» de SteamGridDB y los fanart de ScreenScraper.
  - Por último, los catálogos oficiales, consultados bajo demanda y guardados solo en la caché local.
  - Hace falta un hueco de «fondo» en el modelo de arte y mostrarlo en las vistas.
  - Investigación hecha: [`docs/02-research/background-art-sources.md`](docs/02-research/background-art-sources.md). Ninguna fuente tiene licencia abierta para estas imágenes (son de las editoras), así que se descargan bajo demanda, se guardan solo en local y nunca se empaquetan.
  - Orden de búsqueda:
    1. Lo incrustado:
       - PS4: `pic1` del parche y luego del juego, y en un PKG sin cifrar sus entradas;
       - PS5: `pic0` y luego `pic1`;
       - Xbox: la imagen de carga de los GDK y ERA.
    2. TheGamesDB `fanart` (16:9).
    3. Heroes de SteamGridDB (`/heroes/game/{id}`, recortados de 3:1 a 16:9; también `/logos` e `/icons`).
    4. ScreenScraper `fanart`.
    5. Steam `library_hero`, solo para los juegos que también están en PC.
    6. IGDB artworks, opcional.
    7. El catálogo de la Microsoft Store, solo para Xbox: apagado por defecto, con aviso de copyright.
    8. RAWG, como último recurso.
  - Puente: Wikidata (CC0) con los ids de SteamGridDB (P12561), Microsoft Store (P5885), Steam (P1733) e IGDB (P5794).
  - Descartadas:
    - la PS Store, porque sus términos prohíben montar bases de datos y el scraping;
    - tmdb2 de Sony, porque pide una clave del firmware;
    - las herramientas de fPKG;
    - LaunchBox, que no tiene términos.
  - Avance en PR #68: el hueco `Media::Background` con su límite, los heroes de SteamGridDB, el fanart de ScreenScraper, `fanart` en ES-DE y Batocera, y el fondo en la ficha; en `feat/art-followups`, `splash/` de muOS y la opción de recortar los heroes a 16:9 (Ajustes › Arte › Fondos). En PR #84: el fondo y el icono que traen los juegos, los heroes por el id exacto de Wikidata, el filtro «Sin fondo» y la columna en Huecos de arte.
  - Sin hacer, a la espera de Miguel:
    - [ ] TheGamesDB: no publica condiciones de uso.
    - [ ] Steam `library_hero`: necesita permiso de Valve. El id de Steam sirve para encontrar el juego en SteamGridDB.
    - [ ] IGDB artworks: Coverly no guarda valores de IGDB, y una imagen se queda guardada.
    - [ ] RAWG: último recurso, pide enlace en cada página.
    - [ ] Pegasus: aún no es un formato de Coverly (ver 6).
  - Tareas: hueco `Media::Background` con su propio límite de tamaño; leer lo incrustado; pedirlo a SteamGridDB y ScreenScraper; proveedores nuevos (TheGamesDB, Steam); escribirlo en cada frontend (`fanart` en ES-DE, `background` en Pegasus…); fondo en Detalles y Galería, columna «Fondo» en Huecos de arte y filtro «sin fondo».
  - Comprobar antes: los términos de SteamGridDB, la cobertura real con una muestra de unos 20 juegos y el tamaño de `pic1` en PS4.
- [x] **SteamGridDB completo** (petición de Miguel, 2026-11-01). Hecho en PR #68: portada ancha y cuadrada, fondo, logo e icono, estilos, animadas y filtros en Ajustes, galería en la ficha, logo sobre el fondo y portada ancha en Detalles. La parte de guardarlo por juego en la biblioteca sigue en el bloque 3, y la clave propia para Coverly, pendiente. Hoy Coverly solo pide portadas verticales estáticas (`/grids/game/{id}`, 600×900 y 342×482) y su modelo de arte solo tiene tres huecos: portada, captura y pantalla de título (`Media` en `profiles/mod.rs`). El plugin de Decky ofrece cinco tipos y la API v2 tiene más variantes:

  | Tipo en Decky    | Endpoint de la API v2                                                                                                              | Variantes que ofrece la API (comprobar al empezar)                                      | Hueco en Coverly                                                 |
  | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
  | Cápsula          | `/grids` vertical (600×900, 342×482, 660×930)                                                                                      | estilos `alternate`, `blurred`, `white_logo`, `material`, `no_logo`; estática o animada | Portada (ya existe)                                              |
  | Cápsula ancha    | `/grids` horizontal (920×430, 460×215)                                                                                             | los mismos estilos                                                                      | Nuevo: «portada ancha»                                           |
  | Imagen principal | `/heroes` (1920×620, 3840×1240, 1600×650)                                                                                          | `alternate`, `blurred`, `material`                                                      | Nuevo: «fondo» (el mismo del arte de fondo de arriba)            |
  | Logotipo         | `/logos`                                                                                                                           | `official`, `white`, `black`, `custom` (PNG/WebP transparente)                          | Nuevo: «logo» (las marquesinas de ES-DE y Batocera)              |
  | Icono            | `/icons`                                                                                                                           | `official`, `custom` (PNG/ICO, varios tamaños)                                          | Nuevo: «icono»                                                   |
  | —                | `/grids` cuadrado (512×512, 1024×1024)                                                                                             | los mismos estilos                                                                      | Nuevo: «portada cuadrada» (muOS y algunas portátiles)            |
  | —                | Búsqueda por plataforma: `/{tipo}/steam/{appid}` y `/{tipo}/{plataforma}/{id}` (egs, gog, origin, uplay, bnet, flashpoint, eshop…) | —                                                                                       | Buscar por id exacto (vía Wikidata o Steam) antes que por nombre |
  - **Por juego y por sistema** (ligado a la biblioteca del bloque 3 y a los perfiles del 6): cada perfil de frontend dice qué huecos usa y con qué forma. Por ejemplo, ES-DE: `covers`, `marquees` (logo), `fanart` (fondo), `screenshots` y `titlescreens`. Las portátiles usan portada o cuadrada. La biblioteca guarda todos los tipos disponibles y Organizar escribe solo los que pide el perfil.
  - **Para ajustar en Ajustes:** tipos activos, estilos preferidos, animadas sí/no, y los filtros que ya existen (NSFW, humor, epilepsia).
  - **En la interfaz:** galería para elegir entre las opciones de cada tipo, como hace Decky; el logo sobre el fondo en Detalles; la portada ancha en la vista de lista o filas.
  - Respetar los límites de la API y la caché local. La clave de API la sigue poniendo el usuario.
  - Opcional: pedir a SteamGridDB una clave propia para Coverly. La del plugin de Decky es exclusiva suya y está prohibido reutilizarla. Si la dan, iría dentro de la app; si no, sigue la del usuario.
  - Respuestas de Miguel a las preguntas de la tanda 1 (2026-12-18), hechas en `feat/art-followups` (spec §17):
    - [x] Pruebas reales con su clave: todos los tipos, tamaños, estilos, animadas, filtros, desempate, búsqueda por nombre y por id de Steam. La API manda 0 votos en todo, así que se respeta su orden; las miniaturas de las animadas son vídeo y se descartan. El id de `eshop` no está documentado y ninguna forma probada responde: sigue sin enviarse.
    - [x] Términos: las dos cosas. Sigue apagado por defecto y con la clave del usuario, y la consulta para que Miguel la envíe está en [`docs/09-legal/steamgriddb-request.md`](docs/09-legal/steamgriddb-request.md).
    - [x] Los tipos nuevos siguen apagados por defecto en los rellenos (fijado por test).
    - [x] Fondos: ajuste en Ajustes › Arte, «Enteros» (por defecto) o «Recortados a 16:9 (centro)», en la ficha y en lo que se escribe; el original no se toca.
    - [x] muOS: `splash/` es su hueco de fondo.
    - [x] «Quitar» en una imagen que solo guarda Coverly sigue sin poder deshacerse, con el aviso del diálogo (aprobado por Miguel).
    - [x] Windows: lista de pruebas manuales en [`docs/07-build-and-release/windows-manual-tests.md`](docs/07-build-and-release/windows-manual-tests.md).
    - [x] Revisión (2026-12-19): el recorte a 16:9 también se aplica al elegir un fondo en la galería y en su vista previa; «Enteros» muestra la imagen completa en la ficha (antes era una franja 3:1); la lista de Windows comprueba lo que la CLI enseña de verdad, explica cómo bajar la CLI y añade la prueba de ARM64 sobre x64.

- [x] **Redump y No-Intro** para identificar por hash o serial, con las listas que publica libretro-database. No tocar la sección de claves de disco de Redump. (Por hash ya estaba; por serial y prefijo STFS, PR #84)
- [x] **IGDB** como proveedor opcional con la clave del propio usuario, igual que SteamGridDB. (PR #75)
- [ ] Pendiente de revisar antes de usarlas: SerialStation (operador y términos) y DBox. Los términos de No-Intro ya están revisados: uso libre ([nota legal](docs/09-legal/sources-2-terms.md)).
- [ ] **Descartadas** (no usar):
  - 3dsdb.com, hax0kartik/3dsdb, nswdb y XboxUnity, por la scene o las claves;
  - Tinfoil, por ser propietaria;
  - el buscador y las imágenes de Nintendo Europa, que su página de copyright prohíbe usar;
  - tmdb2 de Sony y el uso masivo de su web;
  - MobyGames, por ser de pago, y LaunchBox, por no tener términos.

### Auditoría de capacidades: tareas para las fuentes y los huecos (2026-11-01)

Detalle con archivo y línea: [`docs/02-research/source-capabilities.md`](docs/02-research/source-capabilities.md). El §4.1 da los **14 huecos de arte**, cada uno con sus fuentes por orden de prioridad:

- portada, portada ancha y cuadrada;
- fondo, logo, marquesina e icono;
- captura y pantalla de título;
- trasera, lomo, caja 3D, cartucho o disco, y bezel.

Vídeo, manual, mapas y flyer van aparte, como adjuntos bajo demanda. Tareas, por valor:

- [x] Ampliar `Media` con los huecos del §4.1, cada uno con su propio límite de tamaño. En PR #68 llegaron portada ancha y cuadrada, fondo, logo e icono; en PR #84, marquesina, trasera, lomo, caja 3D, soporte y bezel.
- [x] **ScreenScraper, fallo:** `parse_game` descarta los medios sin región o con región desconocida (`screenscraper.rs`), y por eso nunca llegan el fanart, el steamgrid, el vídeo ni la marquesina. Corregirlo antes que nada de ScreenScraper. Hecho en PR #35 (`8f05b86`).
- [ ] Hueco logo, en este orden. Los pasos 1 a 3 están hechos en PR #68. Faltan IGDB (no se guarda, ver arriba) y el logo local de GDK y ERA; de esos juegos PR #84 saca el icono y el fondo:
  1. `Named_Logos` de libretro, gratis y sin clave;
  2. `wheel-hd` y `wheel` de ScreenScraper;
  3. `/logos` de SteamGridDB, en el idioma del usuario;
  4. logos de IGDB con transparencia;
  5. GDK y ERA locales.
- [x] SteamGridDB completo (ver arriba). Hecho en PR #68.
  - Desempatar por `release_date` y `verified`.
  - Mostrar en Ajustes los filtros NSFW, humor y epilepsia.
  - Las animadas, con su propio límite de tamaño.
- [x] Pasar el serial, el title ID y los ids externos a las consultas de arte (`ArtQuery`). (PR #84)
- [x] Identificar por serial y por prefijo STFS, no solo en Duplicados. (PR #84: al rellenar y en un repaso en segundo plano tras escanear; el escaneo sigue sin abrir ningún juego.) Es lo que hace útiles los DAT de GameTDB en GameCube, Wii, Wii U y PS3, que no traen CRC.
- [x] ScreenScraper, búsqueda: (PR #84, probado solo con respuestas grabadas)
  - por `serialnum` cuando no hay hash, y `romtype` según el contenedor;
  - reusar el `gameid` en las repeticiones;
  - mandar md5 y sha1 desde Organizar.
- [x] ScreenScraper, cuotas: (PR #84; la espera ante un 429 ya existía)
  - leer las cuotas diarias y las de error;
  - ante un 429, esperar y reintentar;
  - mostrar las cuotas en Ajustes.
- [x] ScreenScraper, imágenes: pedir el tamaño y el formato que usa cada perfil. (PR #84) El CRC de la imagen local no se manda: si el original está guardado, Coverly lo usa sin pedir nada.
- [x] Huecos de caja y soporte: (PR #84, sin xdb; la caja completa de GameTDB se corta en trasera y lomo)
  - trasera, lomo y soporte de ScreenScraper;
  - caja 3D, disco y caja completa de GameTDB;
  - trasera y soporte de xdb.
- [x] Marquesina de arcade y bezels de ScreenScraper, en 4:3 o 16:9 según el perfil. (PR #84) En ES-DE y Batocera la marquesina sigue siendo el logo; si Miguel prefiere la de arcade, se cambia.
- [x] (PR #84) Puente de ids con Wikidata, primero con `haswbstatement` y después con `wbgetentities`, y SPARQL solo en lotes pequeños.
- [ ] Proveedores nuevos:
  - [x] titledb por title ID: icono, banner y capturas (PR #84);
  - [x] GameTDB por ID6 o ID4, de uno en uno y a 30 segundos (PR #84);
  - [x] Xbox: x360db (texto) y el icono local del XBE (PR #84). xdb y Microsoft Store, ver arriba;
  - [ ] IGDB: el texto llegó en PR #75; sus imágenes no se guardan;
  - [ ] TheGamesDB: sin condiciones publicadas.
- [x] Guardar con cada imagen su procedencia (autor, idioma, URL, formato, tamaño y hash). (PR #84)
- [x] (PR #84: ya existía para el arte; ahora también en la ficha) Orden de regiones configurable: la del usuario, luego mundial, EE. UU., Europa y Japón.
- [ ] Usar como último recurso las imágenes de RetroAchievements (caja, título y captura). Sin hacer: en la tanda D se decidió que nunca se escriben. Decide Miguel.
- [x] Puente CRC → serial con `metadat/serial` para cartuchos. (PR #84)
- [x] Opcional: DAT de TOSEC para los sistemas sin No-Intro. (Solo los que publica libretro-database, que ya se leían; PR #84 lo fija con tests.)
- [ ] Comprobar antes de integrar (términos y licencias: [`docs/09-legal/sources-2-terms.md`](docs/09-legal/sources-2-terms.md)):
  - los tipos de ScreenScraper que no están en su tabla oficial;
  - el `platformId` de eShop en SteamGridDB;
  - el cupo de TheGamesDB;
  - los términos de SteamGridDB, Redump, No-Intro y RetroAchievements;
  - si la licencia de Wikidata es CC0.

## 3.2. Almacenamiento: ubicaciones y lo que ocupa cada juego

> **Dependencias:** depende de 3 (la biblioteca con ubicaciones, tandas A y A.2). Lo usa 4: las mismas barras dicen qué cabe en la SD al sincronizar. Idea de Miguel (2026-12-18), inspirada en el gestor de almacenamiento de Steam; se toma la idea, no su aspecto, y la interfaz se hace con /impeccable y /frontend-design. Investigación: [`docs/02-research/library-locations.md`](docs/02-research/library-locations.md) (§3 P2, §5.2 y §5.5).

- [x] Pantalla «Almacenamiento»: cada ubicación con su disco, estado (conectada o no), una barra de lo que ocupan tus juegos, otros archivos y el espacio libre, y cuántos juegos y cuánto ocupan. (PR #82)
- [x] Tamaño de cada juego desglosado: juego base, actualizaciones, DLC, demos, mods y trucos, extras y arte (y partidas cuando llegue el bloque 5). También por sistema y por ubicación. (PR #82)
- [x] Ordenar por tamaño y filtrar por sistema; seleccionar varios. (PR #82)
- [x] Mover juegos entre ubicaciones con su carpeta entera (actualizaciones, DLC, extras), también en lote: comprobar antes el espacio, verificar la copia y poder deshacer. (PR #82)
- [x] Ubicación principal (por defecto para lo nuevo) y reglas opcionales por sistema («PS3, PS4 y Switch, al disco externo»): pocas y visibles, porque muchas reglas se vuelven inmanejables (RomVault, LaunchBox). (PR #82)
- [x] Añadir y quitar ubicaciones; quitar una nunca borra sus archivos. (PR #82)
- [x] Verificar una ubicación: volver a leerla y marcar lo que falta o cambió. (PR #82)
- [x] Liberar espacio: sugerir duplicados, actualizaciones viejas y demos de juegos que ya están completos, siempre con confirmación y deshacer. (PR #82)
- [x] Ubicaciones desconectadas: sus juegos siguen listados con su tamaño, marcados como no disponibles. (PR #82)
- [x] Decidido con Miguel (2026-12-19): **una sola ubicación por disco, como Steam.** Varias carpetas del mismo disco como ubicaciones distintas serían difíciles de mantener y se verían mal; lo que haya en otras carpetas se **importa** a la ubicación de ese disco (copiar o mover, con deshacer, como ya hace Importar).
- [x] Aplicarlo: «Añadir ubicación» rechaza una carpeta de un disco que ya tiene ubicación, explica por qué y ofrece «Importar a {ubicación}» con esa carpeta; la guía de primer uso y la CLI (`coverly library location add`) dicen lo mismo. Bibliotecas que ya tengan dos ubicaciones en el mismo disco: se respetan, se avisa una vez y se ofrece importar una en la otra (nunca se fusionan solas). (PR #82)
- [x] Duplicados entre todas las ubicaciones conectadas en un mismo plan (hoy se abren en la principal o en la primera conectada; spec A.2 §5.6 y Q16). (PR #82)
- [x] Exportar la auditoría de todas las ubicaciones en un archivo: columna `location` en el CSV y el JSON, un solo archivo (decidido en la spec, S31) (hoy usa la principal o la primera conectada y lo dice en el nombre; spec A.2 Q15). (PR #82)

Queda para más adelante:

- [ ] Las partidas como una parte más del tamaño de cada juego (con el bloque 5).
- [ ] Enlaces duros (varios nombres del mismo archivo) en Windows: hoy se cuentan una vez en macOS y Linux, y en Windows cada nombre suma.
- [ ] Reanudar un movimiento cuyo disco vuelve montado en otra ruta (hoy se avisa y espera a que vuelva a la suya).
- [ ] Que las entradas de `gamelist.xml` sigan a un juego que cambia de ubicación.
- [ ] Recordar las etiquetas y el estado de los juegos de una ubicación que se quita, por si vuelve (hoy se olvidan, con confirmación y copia de la base de datos).
- [ ] Aplicar «Liberar espacio» a actualizaciones viejas de más sistemas que Switch, 3DS y Wii U.
- [ ] Llevar a otro disco los juegos con archivo de licencia (hoy no se mueven y se dice qué archivo es).
- [ ] Mover muchos juegos pequeños más deprisa: 12.000 tardan cerca de un minuto (dos si cada uno tiene su carpeta), casi todo en asegurar cada archivo en el disco.
- [ ] Decirle a la persona cómo distinguir dos copias que Coverly no puede distinguir (dos nombres de una carpeta de red de solo lectura): hoy no se tocan y se dice por qué.
- [ ] Confirmar por sus juegos, y no solo por la ruta, un disco sin identidad del sistema justo antes de empezar un movimiento (deshacer y reanudar ya lo hacen).
- [ ] Distinguir dos tarjetas sin identidad que son copia exacta una de otra (la misma imagen clonada): por sus archivos son la misma, y solo se nota en lo que un trabajo dejó en una de ellas.
- [ ] Dos tarjetas con la **misma** identidad (clonadas) y un «Organizar» desde la tarjeta que se interrumpió: al deshacer se acepta la otra tarjeta si sus archivos se copiaron de nuevo después, o si todos tienen fechas futuras. El juego queda entonces solo en esa tarjeta. Se acepta como límite conocido de las tarjetas clonadas, a cambio de poder repetir un deshacer que se quedó a medias; la versión anterior lo rechazaba.
- [ ] Deshacer en una tarjeta sin identidad de la que queda muy poco: con menos de tres archivos que ningún trabajo haya tocado, en la raíz de la tarjeta, puede pedir confirmar el disco aunque sea el bueno (no cambia nada; se devuelven con «Mover a…»).
- [ ] En Windows, una tarjeta FAT no da un número fijo a cada archivo: si Coverly se cierra justo entre anotar un cambio de nombre y hacerlo, y hay un gemelo con el mismo tamaño y fecha en el destino, la ficha puede quedar en el gemelo (los archivos no se tocan).
- [ ] En Linux y Windows, dos tarjetas sin identidad rellenadas igual se dan por un solo archivo y sus duplicados no se tocan (en macOS ya se distinguen).
- [ ] Si se borra un juego y otro ocupa su misma ruta, una mudanza a medias puede dejar sus etiquetas en el que está ahora en esa ruta (los archivos no se pierden).
- [ ] Si otro juego ocupa la ruta antigua justo mientras se deshace un movimiento, el juego se queda donde está y se dice, pero su partida guardada puede volver sola a la carpeta antigua (no se pierde nada).
- [ ] Comparar por dentro dos CHD, o un NSP y un XCI, y las copias que solo comparten title ID: hoy solo se informan y no se apartan.
- [ ] Detectar un CIA, un paquete de PS4 o un `.wua` con el tamaño correcto y datos dañados por dentro: su cabecera dice que está entero. Afecta a «Liberar espacio» y a un `.wua` frente a su carpeta.
- [ ] Volver a sugerir actualizaciones viejas de Wii U que no son `.wua`: no se puede saber si la nueva está entera, así que ya no se sugieren.
- [ ] Deshacer o reanudar un trabajo cuyos archivos se devolvieron o borraron a mano: como no queda rastro suyo, no se distingue el disco de una copia y se rechaza sin cambiar nada.
- [ ] Organizar en una tarjeta sin identidad en la que cambió más del 20 % de los archivos desde el plan: se rechaza y hay que volver a planificar.
- [ ] Una tarjeta sin identidad añadida como ubicación mientras su gemela estaba puesta puede salir luego como desconectada: hay que usar «Actualizar ruta» (los archivos no se tocan).
- [ ] Actualizaciones y DLC del mismo juego repetidos en dos ubicaciones: hoy solo se informan, para no separar una actualización de su juego.
- [ ] Expulsar un disco sin forzar mientras un trabajo lo usa: el sistema dice que está en uso hasta que el trabajo acaba o se pausa.
- [ ] Comprobar también el número de archivo al deshacer un «Organizar archivos sueltos» (hoy solo en movimientos e importaciones).
- [ ] Anotar el disco al escribir carátulas y extras en una carpeta abierta sin biblioteca, para que deshacer rechace otra tarjeta en la misma ruta (hoy se comprueba cada archivo, no el disco).
- [ ] Si Coverly se cierra en mitad de un movimiento, se reanuda y luego se deshacen varios seguidos, un juego puede perder el nombre y el arte elegidos a mano (los archivos no se tocan).
- [ ] Si se juega una partida en la copia nueva tras un cierre a mitad de un movimiento y luego se deshace, quedan los dos juegos enteros, uno en cada disco (no se borra nada).
- [ ] Si se juega en los dos discos con un movimiento de carpeta a medias, la reanudación no puede seguir y deja las dos partidas donde están; si entretanto se volvió a leer el disco de origen, las etiquetas, el nombre y el arte pueden quedarse en la ficha del destino, que sale como desaparecida (los archivos no se pierden).
- [ ] Tras varios movimientos interrumpidos entre juegos que comparten nombre de archivo, las etiquetas o el arte elegido de uno pueden acabar en otro que ocupa ahora su ruta (uno de cada mil casos en las pruebas al azar; los archivos no se tocan).
- [ ] Dos copias con el mismo nombre en una carpeta (`Été.gba` y `Été.zip`) comparten portada y trucos: si el plan aparta las dos y una cambia antes de empezar, la que se queda pierde esos archivos, que se van con la otra (están en la carpeta de duplicados y vuelven al deshacer).
- [ ] Dos juegos de discos con nombres distintos en una misma carpeta, los dos con un disco que falta o está dañado: al apartar uno, la carpeta puede quedarse sin el disco bueno que completaba el otro (de ese disco queda una copia buena en otra ubicación o carpeta).
- [ ] En Windows, la biblioteca reconoce una ubicación por el identificador del volumen, que en un lector puede ser el de la ranura y no el de la tarjeta: otra tarjeta podría pasar por la ubicación al empezar un trabajo nuevo (deshacer y reanudar ya comparan el número de serie; sin comprobar en un equipo real).
- [ ] «Liberar espacio» sabe que se jugó una demo por la fecha de su partida: una copiada de otro equipo con fecha antigua, guardada mientras se leía la ubicación, o de una tarjeta de memoria con nombre de serial, no la retiene (la demo se aparta y su partida se queda donde está; se deshace).
- [ ] Las partidas de una carpeta propia de un sistema (`GBA/saves/`) de otra ubicación no cuentan para los juegos de esta; las de su `saves/` común sí.
- [ ] Una partida en una carpeta común (`saves/`) cuenta para los juegos de ese nombre de todos los sistemas: puede quedarse la copia que no se jugó como preferida, y no se borra nada.
- [ ] Las claves de PS3 (`.dkey`, `.key`) solo se comparan por nombre y tamaño, porque Coverly nunca las abre.
- [ ] Un juego con un nombre de archivo tan largo que no admite el prefijo temporal: una partida escrita en el instante de borrar el original puede perderse (hoy se mira una vez más justo antes).
- [ ] Un archivo abierto que el sistema no deja ver a Coverly: lo tiene un programa de otro usuario o del sistema, otro ordenador en una carpeta de red, o un programa que lo asignó a memoria y lo cerró. Al mover ese juego a otro disco, lo que guarde después puede perderse (los demás archivos abiertos ya se detectan y el original se queda).
- [ ] Un juego que estaba abierto al moverlo queda entero en los dos discos: hay que cerrarlo y decidir a mano, porque Coverly no lo vuelve a intentar solo.
- [ ] Si tras mover un juego se guarda por primera vez una partida de otro cuyo título empieza igual (`Aurora.sfc` y `Aurora.2.srm`), deshacer deja el primero donde está (no se pierde nada; se devuelve con «Mover a…»). Las partidas que ya estaban allí no cuentan.
- [ ] Los movimientos hechos con versiones anteriores no anotan qué partidas había en el destino: al deshacerlos, un juego con una partida de su nombre al lado se queda donde está y se dice.
- [ ] Si otro archivo ocupa el nombre de un original que Coverly iba a borrar (un cierre forzado, o un juego que guarda dos veces en ese instante), el original queda al lado con un número (`Aurora (1).sav`). La terminal dice el nombre nuevo en movimientos, duplicados y «Organizar archivos sueltos», también al reanudar; en la app solo lo dice la ventana de un movimiento: faltan Duplicados y «Organizar archivos sueltos». Al deshacer un trabajo cortado también se dice; si es una copia la que cambia de nombre mientras se deshace, no.
- [ ] Un juego que un movimiento parado dejó repartido entre dos discos no se deja mover a otro sitio, pero solo si los dos están conectados. Con uno desconectado sí se mueve, y lo que quedaba en el otro se queda allí (el trabajo parado lo dice al reanudarlo o deshacerlo).
- [ ] Un juego que quedó en los dos discos porque estaba abierto: si se cambia de nombre a mano una de las copias antes de borrar la otra, las etiquetas pueden quedarse en la ficha de la borrada. Con la tarjeta de la copia vaciada, deshacer ese movimiento se rechaza porque no se puede confirmar el disco (no queda nada que deshacer).
- [ ] La tarjeta correcta sin número de serie se puede rechazar al deshacer o reanudar cuando tiene pocos juegos y se borraron algunos (por ejemplo, dos de seis), y no solo con la carpeta de duplicados en el ordenador. No cambia nada; hoy no hay forma de decir «sí, es esta».
- [ ] Mover y deshacer es más lento desde que se mira si cada archivo está abierto justo antes de borrarlo: 300 juegos tardan de 40 a 48 s en vez de 34 a 37 s. Preguntar menos veces dejaría un hueco en el que se pierde una partida; habría que encontrar una forma más barata de preguntar.
- [ ] Cambiar la tarjeta por otra en los milisegundos entre comprobar el disco y empezar a reanudar, deshacer o apartar duplicados (al mover, importar y organizar ya se rechaza).
- [ ] Al leer una ubicación, un archivo nuevo del mismo sistema, tamaño y fecha que otro que ya no está se toma por el mismo juego renombrado, con sus etiquetas: borrar un juego y poner otro así entre dos lecturas se las pasa. Con las fechas iguales de muchas colecciones (1996-12-24) puede ocurrir. Ya era así antes; comprobarlo pide guardar la suma de cada archivo.
- [ ] Un juego que quedó en los dos discos al moverlo: si se borra el original, lo que se dijo de él después del movimiento queda en su propia ficha, como juego que falta, no en la de la copia. Nada prueba ya que lo que hubo en ese sitio fuera el original y no un juego nuevo con su nombre, y unirlas mezclaba los datos de los dos. Falta que la app ofrezca unir las dos fichas a mano.
- [ ] Si se corta a la fuerza un movimiento con el juego abierto, el usuario borra a mano la copia nueva y el disco del original se desconecta antes de que Coverly lo mire, el nombre y la portada elegidos a mano se quedan en la ruta de la copia borrada y el juego los pierde. No se toca ningún archivo ni pasan a otro juego. Visto en una prueba al azar (semilla 3210000174).
- [ ] Un juego que quedó en los dos discos al moverlo (estaba abierto), con una de las dos copias movida después a otro sitio: si el usuario borra a mano la copia que lleva el nombre y la portada elegidos, la otra no los tiene, y siguen en la ruta borrada. No se toca ningún archivo ni pasan a otro juego. Dejar los datos también en la otra copia no basta: si se cambian después y se deshace el movimiento, ganarían los viejos. Visto en pruebas al azar (9 de 1509 rondas; semillas 158, 228 y 305, entre otras).
- [ ] Si Coverly se cierra a la fuerza justo entre terminar la copia de un juego y borrar su original, y el usuario borra a mano la copia en vez de pulsar «Reanudar» o «Deshacer», las etiquetas, las notas, el nombre y la portada se quedan en la ficha de la copia, que sale como desaparecida. Reanudar o deshacer ese movimiento las devuelve al juego. Si además se cortó a la fuerza un deshacer antes de borrar la copia, reanudar después puede dejarlas en la ficha desaparecida. No se toca ningún archivo, y las versiones anteriores hacen lo mismo o peor (semilla 3310000050).
- [ ] Deshacer un trabajo terminado cuando **todos** los archivos que se llevó ya se pusieron a mano en su sitio antes de deshacerlo por primera vez: se rechaza con «no es el disco», porque una copia del disco hecha antes del trabajo se ve igual. Pasa lo mismo, tras un deshacer a medias, en una tarjeta sin identidad, sin número de serie y con la biblioteca en su raíz. Quitar uno de esos archivos permite deshacer; el mensaje no lo dice.
- [ ] Windows, con la biblioteca en una carpeta de red (`\\equipo\…` o, desde SQLite 3.54, también una unidad de red con letra): si dos partes de Coverly abren o cierran la base de datos a la vez, SQLite puede dejar un bloqueo puesto; tras unos 10 s sale el error «locking protocol». No se ha visto perder nada escrito. Era también la causa de los fallos sueltos del CI de Windows (ejecuciones 51226821795, 51389360192, 51411969053, 51426673011 y 51458732829): SQLite 3.53.2 tomaba por red las rutas que empiezan por `\\?\C:\`, que son las de las pruebas; arreglado con rusqlite 0.41 (SQLite 3.54.1). Una instalación normal usa `C:\` y no lo tenía.
- [ ] Deshacer Duplicados, «Organizar archivos sueltos» o «Liberar espacio» después de haber jugado: si el juego ya está cerrado, vuelve a su sitio sin la partida nueva, que se queda donde se jugó (en Duplicados y «Liberar espacio», en la carpeta de apartados). No se pierde nada, pero hay que juntarlos a mano, y si es la primera partida de ese juego no se dice cuál es. Al deshacer un movimiento entre discos o una importación no pasa: el juego se queda entero. Hacer lo mismo aquí pide no devolver ese juego a `gamelist.xml`, dejar el trabajo abierto para deshacerlo otra vez y anotar qué partidas había antes. Mientras tanto: cerrar los juegos y deshacer antes de jugar.
- [ ] Al deshacer un trabajo que cambió un `gamelist.xml` o una lista que ya existía, Coverly comprueba que nadie la tocó y la sustituye por la de antes: si un programa la escribe en ese mismo instante, ese cambio se pierde (nunca una partida ni un juego). Las listas que creó el trabajo ya no tienen este hueco. Cerrarlo pide apartar la lista antes de sustituirla.
- [ ] Leer 12.000 juegos midiendo su tamaño cuesta más del 20 % previsto cuando el disco ya está en caché (spec S8); el resto de la pantalla va dentro de presupuesto.

## 3.3. Colecciones y vista general de la biblioteca

> **Dependencias:** depende de 3 (la biblioteca, el id estable de cada juego, D12) y aprovecha la tanda B (metadatos para las reglas: género, año, jugadores; arte ancho, fondo y logo para los estantes). Lo usa 4: un dispositivo puede seguir colecciones («lo que quiero en la Anbernic»). Idea de Miguel (2026-12-19), inspirada en las colecciones y la página de inicio de la biblioteca de Steam: se toma la idea, no su aspecto ni su nombre, y la interfaz se hace con /impeccable y /frontend-design. Sustituye a la parte de colecciones de la tanda C.
>
> Investigación con fuentes (Steam, Playnite, LaunchBox, RomM, ES-DE, GOG Galaxy, Plex, Apple Music): [`docs/02-research/collections-and-overview.md`](docs/02-research/collections-and-overview.md).

**Lo que hay hoy:** la vista «Estantes» ya muestra filas horizontales con «Ver los N», pero solo una agrupación a la vez (sistema, carpeta…). No hay colecciones, favoritos, ocultos ni «añadidos recientemente», y la interfaz no recibe el id estable del juego (`EntryView.id` es un índice de sesión).

**Ideas que se toman y fallos de Steam que se evitan:**

- Una colección es una etiqueta, nunca una copia de archivos. Un juego puede estar en todas las que quiera.
- Se guardan en la base de datos de la biblioteca, con deshacer y en la copia de seguridad (las de Steam se pierden porque viven en una caché opaca).
- Las reglas de las inteligentes admiten «O» dentro de un campo y «no es» (Steam solo tiene «Y», la queja más repetida).
- Los juegos de un disco desconectado siguen en sus colecciones, en gris.

### Tareas

Base:

- [x] Llevar el id estable del juego (`games.id`) a la interfaz, para que una colección no pierda juegos al volver a escanear, mover o cambiar de disco. ([#76](https://github.com/MAECLY/coverly-roms/pull/76))
- [x] Colecciones manuales: crear, renombrar y borrar con deshacer; color o icono. Añadir desde el menú contextual, desde la selección múltiple («Añadir a colección…» con búsqueda y «Nueva colección…») y arrastrando al lateral. ([#76](https://github.com/MAECLY/coverly-roms/pull/76))
- [x] Colecciones del sistema: **Favoritos** (estrella en la portada y en la ficha) y **Ocultos** (fuera de todas las vistas salvo con «Mostrar ocultos»). No se pueden borrar. ([#76](https://github.com/MAECLY/coverly-roms/pull/76))
- [x] Colecciones inteligentes = un filtro guardado: sistema, género, región, idioma, año, ubicación, jugadores, arte que falta, favorito, estado del jugador (cuando exista). «Y» entre campos, «O» dentro de un campo y «no es», con el número de juegos en vivo mientras se edita. «Guardar este filtro como colección» desde la barra de filtros y «Convertir en manual». «Estado del jugador» espera a que exista. ([#76](https://github.com/MAECLY/coverly-roms/pull/76))
- [x] Pestaña «Colecciones» en el lateral y una cuadrícula con todas las colecciones (mosaico de portadas o una portada elegida, número de juegos, icono en las inteligentes). ([#76](https://github.com/MAECLY/coverly-roms/pull/76))
- [x] Agrupar por colección en las vistas que agrupan, con un grupo «Sin colección». ([#76](https://github.com/MAECLY/coverly-roms/pull/76))
- [x] Orden propio por colección (nombre, sistema, año, añadido, última partida o manual); el orden manual, solo en las manuales. «Última partida» espera al estado del jugador. ([#76](https://github.com/MAECLY/coverly-roms/pull/76))

Vitrina (vista general de la biblioteca):

- [x] Un modo de la biblioteca con estantes: «Añadidos recientemente», «Favoritos», «Sin portada» y uno por cada colección fijada; «Seguir jugando» cuando haya estado del jugador. Añadir, quitar y reordenar estantes, cada uno con su orden. Reutiliza la vista «Estantes» y el arte ancho, el fondo y el logo de la tanda B. «Seguir jugando» espera al estado del jugador. ([#76](https://github.com/MAECLY/coverly-roms/pull/76))
- [x] Fijar una colección en el lateral. ([#76](https://github.com/MAECLY/coverly-roms/pull/76))
- [ ] Carpetas de colecciones, de un solo nivel, solo para agruparlas.
- [x] Exportar e importar colecciones: JSON (por id y hash, avisando de lo que no encuentre) y, para frontends, colecciones propias de ES-DE y listas `.lpl` de RetroArch (enlaza con §6). ([#76](https://github.com/MAECLY/coverly-roms/pull/76))
- [x] Importar favoritos de RetroArch y ES-DE a Favoritos, con vista previa y nunca solo. ([#76](https://github.com/MAECLY/coverly-roms/pull/76))

Más adelante:

- [ ] Reglas anidadas (cualquiera / todas) y límites («los 25 añadidos más recientes»).
- [ ] Colecciones automáticas por saga, desarrolladora y editora (con los metadatos de la tanda B).
- [ ] Bloque 4: un dispositivo sigue un conjunto de colecciones y la sincronización copia sus juegos.
- [ ] Modo mando con las colecciones fijadas como pestañas.

Decisiones de Miguel (2026-12-19, todas las opciones por defecto):

1. Sin carpetas de colecciones al principio: colecciones planas y fijadas; las carpetas, cuando haya muchas.
2. Una colección inteligente no se ordena a mano: se ofrece «Convertir en manual».
3. Los ocultos desaparecen de todas las vistas, la búsqueda y los recuentos, salvo con «Mostrar ocultos».
4. La vista general no es la de por defecto: se abre la última vista usada.
5. Nombre de la vista general: **Vitrina** (en inglés, _Showcase_).
6. Los dispositivos del bloque 4 siguen colecciones como origen de lo que se copia; el dispositivo nunca es dueño de las colecciones.

**Tanda:** 3.3 va como una tanda propia justo después de la tanda B (usa sus metadatos y su arte), antes de la tanda C.

## 3.4. Ver todas las imágenes (versión 0.6.6)

Miguel, 2026-12-26: no hay ninguna vista que enseñe todas las imágenes que has añadido. De cinco opciones eligió dos, el **Mural** y **Por juego**, con un visor. Sale en la 0.6.6, sobre la línea de la 0.6.5 (sin Dispositivos y sin cambiar el esquema de la biblioteca).

- [x] Entrada «Imágenes» en la barra lateral, con su número. Elige entre «Añadidas por ti» y «Todas»; filtra por tipo, sistema y fuente, y busca un juego.
- [x] **Mural:** todas juntas, cada una con su proporción real; control de tamaño; se agrupa por día, juego o tipo. Tiene que ir fluido con miles de imágenes (solo se dibuja lo que se ve).
- [x] **Por juego:** una fila por juego y una columna por tipo, con el hueco de puntos en lo que falta. Pulsar un hueco busca esa imagen para ese juego.
- [x] **Visor en ventana:** un clic abre la imagen en grande, con anterior y siguiente, su fuente, fecha y tamaño, y las acciones Cambiar, Ver el juego y Quitar (se puede deshacer).
- [x] **Zoom y pantalla completa en el visor:** ampliar, reducir y ajustar, con botones, teclado, rueda y gesto del trackpad; arrastrar para moverse por la imagen ampliada. Escape sale primero de la pantalla completa y después cierra. Partir de `src/components/media/MediaViewer.tsx`, que ya amplía, reduce y ajusta, y darle también la pantalla completa a los Extras.
- [x] Comprobar qué se sabe de las imágenes añadidas antes de que se guardara su origen (tabla `art_origins`): salen igual, sin inventar la fecha ni la fuente. Hecho el 2026-12-27: con el diario del relleno (o lo que se apuntó de él al borrarlo) se sabe la fecha y no la fuente; sin nada que lo pruebe dice «No se sabe», y «Ya estaba» solo si el archivo es anterior a Coverly.
- [ ] Visor, tres detalles pequeños: el botón verde cuando la ventana ya estaba en pantalla completa; el estado de pantalla completa se lee una sola vez, 400 ms después del último cambio de tamaño; al arrastrar más allá del borde de la ventana, WebKit selecciona texto.
- [ ] Mural con el tamaño mínimo en una ventana grande: dibuja hasta 486 imágenes y la memoria de imágenes (`artCache`) guarda 400.

## 4. Sincronizar con dispositivos

> **Dependencias:** depende de 3 (la biblioteca que se compara) y de 2.1 (saber que una actualización o DLC pertenece a un juego, las carpetas fijas del juego —cuyo contenido el usuario elige sincronizar— y los traductores por emulador). Se coordina con 5.4 (sincronizar partidas).

Origen de la idea: tener una Anbernic RG SP y una Ayaneo Pocket DS y poder llevar la biblioteca a cada una, sabiendo qué juegos hay en la biblioteca, cuáles hay en el dispositivo y cuáles solo en uno de los dos.

### Respuestas de Miguel (2026-12-22)

Diseño: [`2026-12-22-devices-design.md`](docs/superpowers/specs/2026-12-22-devices-design.md). Plan de la primera tanda (A1: añadir una tarjeta y compararla, sin escribir nada en ella): [`2026-12-22-devices-1.md`](docs/superpowers/plans/2026-12-22-devices-1.md). La tanda A1 está programada y sin probar en ninguna consola; lo demás, no. Donde esta lista y las casillas de abajo no coincidan, manda esta lista.

- **Juego borrado en la consola:** se muestra y decide él. No se borra ni se vuelve a copiar solo.
- **Quitar un juego de la consola:** antes se comprueba entero. Solo se guarda una copia en el ordenador si la biblioteca no tiene uno idéntico.
- **Archivo propio de Coverly en la tarjeta: sí.** Que pese poco, que sirva para manejar lo que hace falta y que se actualice, para no leer muchas veces una tarjeta con muchos juegos.
- **Al conectar una tarjeta:** solo avisar y leer.
- **Al añadir una consola:** lo que está en los dos sitios se queda como está; lo que falta se ofrece.
- **Cuándo parar y preguntar:** si falta el 20 % de los juegos y son al menos 10.
- **Carátulas en una carpeta equivocada:** se ofrece moverlas y se puede deshacer.
- **Preferir la versión de RetroAchievements:** apagado, y se elige por consola.
- **Orden:** Anbernic, muOS y Knulli; después ES-DE y RetroArch en Android.
- **Android por cable: sí, con la consola en modo depuración (ADB).** Pasa a ser el camino principal; MTP queda como alternativa, para el final.
- **Un juego nuevo lleva:** el juego, su última actualización, sus DLC y la carátula. Sin mods, trucos ni extras.
- **Cómo se pregunta:** uno por uno o en bloque, a elegir.
- **Actualizaciones y DLC que se instalan dentro del emulador:** se quedan en la biblioteca, sin carpeta aparte.
- **Orden del trabajo:** primero copiar; después cambiar versiones y quitar.
- **Sus consolas:** Anbernic RG Rotate, Anbernic RG SP y Ayaneo Pocket DS. No sabe qué sistema llevan ni dónde está ES-DE. Traerá las tarjetas del sistema y de los juegos para analizarlas, pero no hay que meterlas en el ordenador hasta tener el script que evita que el Mac escriba en ellas.

Quedan cuatro preguntas para él, con lo que se hará si no contesta, en el apartado 20.2 del diseño.

### Límites conocidos de la tanda A1

- Los nombres de catálogo usan la suma del archivo entero: un juego con cabecera (NES, por ejemplo) no encuentra el suyo y puede quedar en «Puede ser el mismo».
- Una lista de discos de la **biblioteca** a la que le falta una pista no se marca; en el dispositivo, sí.
- En la primera lectura, la tabla se llena al terminar de mirar toda la tarjeta, no sistema por sistema.
- Un sistema tiene una sola carpeta en cada dispositivo.
- Los enlaces de una tarjeta no se siguen. Si uno ocupa el lugar de juegos que ya se habían leído, la lectura queda incompleta y lo dice; si no, una nota nombra los enlaces que se han pasado por alto, salvo los que son otro nombre de una carpeta ya leída. Un enlace con una ruta de la propia consola (`/userdata/roms/snes`) siempre se nombra, aunque sea uno de esos.
- «Sin comprobar» en un juego que está en un solo lado: donde el juego tiene código de título o de disco (Switch, PSX…), un solo archivo sin leer de ese sistema en el otro lado basta para dudar, sea del tamaño que sea, porque puede ser otra versión. Lo mismo con un CHD sin leer, del que no se sabe cuánto ocupa lo que contiene.
- Un ROM suelto y un comprimido con contenido del mismo tamaño se comprueban leyendo entero el suelto. Con imágenes de disco de tamaño fijo (GameCube, Wii) sin emparejar pueden ser muchos GB la primera vez; se puede parar y seguir. Si el comprimido ya se emparejó por el nombre con otro juego («Puede ser el mismo»), no se busca a su verdadero gemelo: se arregla con «Comprobar del todo» y emparejando a mano.
- Al añadir un dispositivo, la cuenta de juegos de la ventana no se puede parar: en una tarjeta grande hay que esperar a que termine, aunque se cierre la ventana.

### Límites conocidos de la tanda A2

- Lo que Coverly relee después de escribir la ficha puede salir de la memoria del ordenador y no de la tarjeta. La comprobación desde la tarjeta llega con las copias (V32).
- Un clon de una tarjeta que nunca se ha visto no se distingue de ella hasta que una de las dos se usa.
- Un clon con la ficha de otra tarjeta guardada, si no se quiere ficha en él, pregunta cuál es en cada conexión.
- Dos programas de Coverly del mismo ordenador escribiendo a la vez en la misma tarjeta: gana el último. Se pierde lo que hubiera aprendido el otro, no la ficha.
- Cuando una versión nueva aprenda más de cada archivo, la tarjeta se leerá entera una vez. También se lee más entre ordenadores con versiones distintas o con carpetas corregidas de otra forma.
- La primera ficha, si se corta justo al escribirse y quedan datos viejos de la tarjeta en su sitio, se toma por algo que no es de Coverly: hay que borrar a mano la carpeta `.coverly`.
- Si no cabe la primera ficha, puede quedar solo `card.coverly`. No molesta y se borra con «Borrar la ficha».
- Si se cambia un disco por otro en la misma ruta en los microsegundos entre la comprobación y la escritura, una parte de la ficha puede quedar en el otro. Nunca encima de un archivo suyo.
- Entre dos ordenadores con zonas horarias distintas, la ficha de una tarjeta FAT32 se reescribe en cada comparación.
- Un nombre con `:` o `\` (posible en ext4) hace que Windows no use la ficha: lee la tarjeta entera.
- La puerta que comprueba la tarjeta antes de escribir no repite el aviso de «parece tu biblioteca vista por otro camino», que sí sale al añadirla.
- Al confirmar una tarjeta que lleva otro número y cuya ficha no se puede leer, se conserva el historial del número anterior: puede preguntar una vez de más.
- Después de aceptar que faltan juegos, la ficha se actualiza en el siguiente «Comparar ahora».
- Al olvidar un dispositivo que solo se conoce por una respuesta, borrar también su ficha se rechaza: antes hay que decir «Sí, es esta» en su pantalla.
- Al olvidar un dispositivo que no está conectado y en el que se eligió «No usar ficha», no se dice que la que tenga se queda en la tarjeta.
- «Leer todo otra vez» pedido mientras otra lectura está en marcha no actualiza la ficha al terminar. En la ventana no se puede pedir: el botón está apagado.
- En la línea de comandos, `card-file` sin `--apply` dice «It would write» también cuando después no podría: ficha de otra versión, algo que no es de Coverly o tarjeta protegida.

### Límites conocidos de la tanda B1

- Las copias de un formato hechas antes conservan sus rutas; se cambian a mano a `{system_folder}`. Una copia de ES-DE, nueva o vieja, no sigue la carpeta `ES-DE/` cuando aparece.
- Si ES-DE tiene su carpeta de medios (`MediaDirectory`) fuera de la tarjeta, se escribe donde lo hacía la 0.6.0 y no se ofrece mover nada.
- En Batocera y Knulli, al organizar, los juegos de Amiga van a `amiga500`; uno AGA necesita `amiga1200` y hay que moverlo a mano.
- En Batocera y Knulli, los juegos de CPS1, CPS2 y CPS3 van a `fbneo`; un set hecho para MAME puede no abrir ahí.
- Una carpeta de juegos que el frontend no lista (`ROMs/a2600` en ES-DE) se sigue usando y Coverly lo dice, pero no ofrece cambiarle el nombre: esos juegos no salen en el frontend.
- muOS: la carpeta `splash/`, donde van los fondos, ya no sale en su documentación. Se sigue escribiendo como en la 0.6.0; falta verlo en una consola.
- Un sistema que el frontend no tiene conserva sus imágenes viejas sin ofrecer moverlas.
- Una tarjeta con la carpeta `ES-DE/`, la de RetroArch o la configuración de Knulli o Batocera, y además carpetas `Imgs` de otro firmware, se abre como Anbernic la primera vez. Al elegir su formato, la app lo recuerda en ese ordenador; en otro ordenador hay que elegirlo otra vez, y en la línea de comandos pasar `--profile`. La 0.6.0 dejaba `downloaded_media/` o `thumbnails/` en la raíz al rellenar, y con eso la reconocía. Una tarjeta que ya se abría como ES-DE o RetroArch sigue igual después de mover sus imágenes, en cualquier ordenador.
- Con el mismo juego en dos carpetas de un sistema (`ROMs/moto` y `ROMs/to8`), cambiar la portada de uno puede quitar la imagen vieja que compartían. Hay copia y se deshace.
- Con dos carpetas de un sistema, un archivo suelto con el nombre del juego en la otra (`ROMs/megadrive/Sonic.srm`) hace que la portada vieja de `ROMs/genesis/Sonic.md` cuente como que falta: rellenar la descargaría otra vez.
- Al mover imágenes, se quedan vacías `downloaded_media/` o una carpeta de `thumbnails/`: es lo que dice de quién es la tarjeta.
- muOS: solo las portadas se ajustan a 250 x 360. Las capturas (`preview/`) salen en una pantalla aparte y conservan su tamaño; no se ha mirado cómo se ve ahí una muy grande. Una portada grande que ya estaba en su carpeta no se toca, y una en WebP, GIF u otro formato se mueve sin ajustar.
- Organizar con el paso de duplicados apagado puede hacer una segunda copia de un juego si está en la más antigua de dos carpetas del mismo sistema.
- En muOS, FBNeo y MAME comparten la imagen de un juego con el mismo nombre: al cambiarla en uno, la fila del otro no se actualiza hasta releer la carpeta.
- Mover muchas imágenes tarda: cada una se apunta en el disco antes de moverse (unos 5 ms por imagen; 36.000, 3 minutos y medio en el disco del ordenador). Deshacerlo mira la carpeta entera por cada una, como al deshacer cualquier movimiento: con miles en una sola carpeta tarda más que en proporción.
- Abrir una tarjeta con imágenes por mover tarda un 16 % más que en la 0.6.0 (12.000 juegos: 0,45 s en vez de 0,39 s), hasta que se mueven.
- Si una tarjeta se saca a mitad de un movimiento de imágenes, el movimiento no se reanuda: se vuelve a ofrecer lo que falta.

### Piezas de la tanda B1b que pasan a otra

Hoy no las lee nadie; van a la primera tanda que las usa (plan de B1b, apartado 1).

- [x] **B2:** la raya de las carátulas en «Anbernic con Android»: «Todavía no sabemos dónde guarda las carátulas esta consola» (V19).
- [x] **Antes de publicar una versión con dispositivos: B2a y B2b salen juntas.** Las dos están hechas.
- [ ] **En las notas de esa versión: volver a la 0.6.1.** La 0.6.1 no abre una biblioteca que esta versión ya abrió: lo dice y no cambia nada. Para volver hay que poner a mano la copia de `backups/` de antes del cambio, que dura alrededor de una semana de uso, y se pierde lo hecho desde entonces.
- [x] **C1a: «lo quitaste» (V29) para los juegos que ya estaban en la tarjeta.** Hecho en C1a-1. Antes salían en «Solo en la biblioteca». Todo lo que hace falta está guardado: la elección `as_is` de `device_picks`, que ninguna lectura borra, y la fila de `device_games` con su juego y su `missing_since`. Hay que mirarlas antes de ofrecer un juego, también con «toda la biblioteca», y pasarlo a `device_held`.
- [x] **C1a:** no copiar a una consola un juego en un formato que su frontend no muestra, y decir por qué, también con los que solo faltan en Android, como `zso` de PS2 (V20). En «Anbernic con Android», qué carpeta recibe un sistema nuevo y «No sabemos si esta consola lo abre» (V19).
- [x] **C1a: resolver los juegos «Por decidir».** Hecho en C1a-1. Si en el dispositivo hay otra versión u otro formato de un juego elegido, el juego espera una decisión y no se añade nada. C1a solo añade: deja quedarse con el que hay allí y, si caben los dos con sus nombres, tener los dos. Cambiarlo es de C2-1: `coverly device change`.
- [x] **C1b: las carátulas van con los juegos** (V18). Hecho en C1b-1, donde la consola las busca por su nombre.
- [x] **C1b-3: Batocera y Knulli.** Hecho: Coverly añade líneas a su lista de juegos (`gamelist.xml`), con una copia antes en el ordenador. Miguel dijo que sí el 2026-12-26.
- [x] **C1b-2: extraer al copiar los archivos comprimidos que la consola no abre.** Hecho, con un solo juego dentro, como en Organizar.
- [x] **La biblioteca enseña los juegos comprimidos (`.zip`, `.7z`) de PS1, PSP, PS2, Dreamcast, Saturn y Sega CD.** Lo aprobó Miguel el 2026-12-26. Solo si dentro hay un juego; los límites están abajo.
- [ ] Llevar a un dispositivo un disco con sus pistas (`.cue` y `.bin`, `.gdi`) que está en un comprimido. Hoy se queda, con «no es un solo juego»: solo se extrae el que tiene un único archivo dentro.
- [ ] Decir en la app, y no solo con `coverly audit`, qué comprimidos no se enseñan y por qué. La pantalla de la biblioteca solo da el número de avisos cuando está vacía.
- [x] **C1b: «Expulsar» también en la pantalla del dispositivo.** Hecho en C1b-1: en su menú.

- [x] **B3-1: qué se lleva, por sistema** (V21, V22, §11.5). Hecho: la tabla con el dispositivo y sus sistemas, «PS2 no», el panel, la ficha del juego y `device rules --system`.
- [x] **B3-2: plantillas** (V26) y `coverly device template`. Hecho: «Plantilla» en «Qué se lleva», con las tres de Coverly y las que guarde el usuario.
- [ ] **Llevar solo la carátula.** Hoy las imágenes de un juego van todas o ninguna, también con «Poca tarjeta», que lo dice. Hace falta una tercera respuesta en `device_rules`, en el espacio, en el plan y en las pantallas.
- [x] **B3-3: mods sueltos que van junto al juego.** Hecho: se marcan uno a uno en la ficha del juego o con `device pick --item`. Los trucos y los extras quedan fuera: no hay un sitio seguro en la tarjeta que Coverly conozca ([plan](docs/superpowers/plans/2026-12-26-devices-b3.md) §1).

- [x] **C2-1: quitar juegos y cambiar de versión, en la línea de comandos** (V30, V31, V33). `device remove`, `device change`, `device kept` y `device rules --prefer-ra`. Lo que la biblioteca no tiene se copia antes al ordenador.
- [x] **C2-2: lo mismo en las pantallas** (§11.6). Hecho: «Quitar juegos…», «Cambiar por el de la biblioteca…», seguir y deshacer, «Preferir la versión compatible con RetroAchievements», y lo que guarda el ordenador en Configuración › Seguridad. No publicar C2-1 sin C2-2.

### Límites conocidos de la tanda C2-1

- Nada se ha probado en una consola. Para Miguel (diseño §16.2): el punto 13, cambiar la versión de un juego con partida, y el 14, quitar un juego y deshacerlo.
- Un juego que es una carpeta con un archivo que Coverly no conoce no cambia de versión, y solo se quita con `--only-known`, que deja ese archivo.
- Para saber si la consola escribió en un juego que es una carpeta, la vista previa lee enteros los archivos cuya fecha no es la que dejó Coverly. Si el juego lo copió el usuario, o cambió la hora de la tarjeta, puede tardar minutos y no enseña el avance.
- Un juego que es una carpeta, de otra versión y copiado por el usuario, no cambia de versión: no se sabe si lo que hay distinto es de esa versión o de la consola.
- Si se pierde el diario de un trabajo, se devuelve lo que guarda el ordenador con su lista (`manifest`). Lo que aún estaba apartado en la tarjeta, con un nombre temporal, no se busca.
- Si al quitar un juego falla algo cuando ya se había empezado a borrar, el trabajo puede darlo por no quitado. Lo que falte está en la biblioteca, en el ordenador o apartado en la tarjeta con un nombre temporal, pero «Deshacer» no lo devuelve solo.
- Solo se cambia lo que se sabe que es otra versión u otro formato. Dos nombres que solo se distinguen por la región, sin catálogo, son «Puede ser el mismo», y se quedan.
- Si en la tarjeta hay dos versiones viejas del mismo juego, solo cambia la primera.
- Los parches y los mods de la versión vieja se quedan en la tarjeta. La vista previa los enseña.
- Quitar un juego no escribe «este no» si queda otra copia suya en la tarjeta.
- Después de deshacer dos veces, las líneas de la lista de la consola pueden quedar en otro orden. Lo que dicen es lo mismo.
- Si la versión nueva ya tenía su propia línea en la lista de la consola, se queda con ella, sin lo que decía la vieja.
- Si se cambia de tarjeta con un trabajo a medias, el trabajo espera a la suya hasta «Continuar» o «Deshacer».
- En una tarjeta ext4, btrfs, XFS o F2FS, lo que vuelve al deshacer es del usuario que tiene abierto Coverly, con sus permisos, y no del dueño que tenía.
- En Linux, btrfs deja de aceptar escrituras cuando el disco da errores, y XFS deja de responder. Coverly dice entonces «No se puede escribir» o «Se desconectó», y no que da errores. No se pierde nada, y se puede continuar.
- Un NTFS sacado de un Linux sin expulsarlo queda marcado, y el controlador `ntfs3` no deja escribir en él hasta que lo revisan Windows o `ntfsfix`. Coverly solo dice que no se puede escribir, y que se repare si está dañado.
- [ ] En Linux con `ntfs3`, sacar el disco puede dejar `.coverly/index-a.coverly` o `index-b.coverly` sin poder leerse (`ESTALE`), y `ntfsfix` no lo arregla. Los juegos están bien, pero cada trabajo dice que la ficha no se pudo actualizar. Coverly intenta escribirla de nuevo, y probado en ese disco (2027-01-01) no basta: el sistema no lo deja. Haría falta otro nombre para la ficha: escribir encima de la única copia buena la perdería en un corte.
- «Compatible con RetroAchievements» es la versión que la biblioteca sabe que tiene logros, o la que RetroAchievements nombra en otra versión del mismo juego. Sin esos datos no cambia nada.

### Límites conocidos de la tanda C2-2

- [ ] **Avisar en la biblioteca** cuando se borra un juego que hace falta para deshacer (plan C2, tarea 9). No se hizo: Coverly manda los juegos a la Papelera o los aparta, no los borra para siempre, y al deshacer ya se dice «Tu biblioteca ya no lo tiene».
- Al quitar, la barra avanza por juegos y no por bytes: con un solo juego grande no dice cuánto falta.
- Con todo un filtro marcado en la tabla normal, «Quitar de…» no sale si aún no se cargaron todas las filas. «Quitar juegos…», en el menú, sí vale para el filtro entero.
- Cambiar de versión se hace desde la fila de cada juego, uno a uno.

### Límites conocidos de los juegos de disco comprimidos

- Se decide por los nombres y los tamaños de lo que hay dentro, sin extraer nada. Un juego de otro sistema con un nombre y un formato válidos (un `.iso` de PS2 en la carpeta de PSP) sale como juego, igual que si estuviera suelto.
- No se miran los `.rar`, ni los comprimidos de los demás sistemas de disco (3DO, PC Engine CD, PC-FX, Neo Geo CD, CD-i, CD32, CDTV, Jaguar CD, FM Towns, GameCube, Wii).
- Varios discos son un juego solo si tienen el mismo título y cada uno su número. Con pistas que no se llaman como su `.cue`, solo si hay un único disco.
- Las actualizaciones y los DLC comprimidos de estos sistemas siguen sin salir bajo su juego.
- Duplicados: un disco con sus pistas en un comprimido y el mismo suelto se enseñan juntos cuando coincide su serial, sin comparar sus bytes. El comprimido no se aparta ni cuenta para los demás: si hay varias copias sueltas, se eligen entre ellas como si no estuviera, y él sale en un grupo aparte. Con un solo archivo dentro sí se comparan, mientras todas las copias del grupo sean iguales byte a byte; con otro formato en el grupo, también va aparte.
- Integridad: solo se comprueba un `.zip` con un único archivo dentro, de hasta 4 GB. Un `.7z`, o un disco con sus pistas, se conoce solo por el nombre. RetroAchievements no calcula el hash de un disco comprimido y lo dice.
- El espacio que hará falta en un dispositivo sale como aproximado mientras no se sepa lo que ocupa el juego fuera de su comprimido.
- Un comprimido que no cambió no se vuelve a abrir en los análisis de la app ni en `coverly dedupe`. Organizar y los demás comandos los listan cada vez. Listar 5000 tarda medio segundo en un disco interno.

### Límites conocidos de la tanda B3-1

- La tabla no tiene columnas de trucos ni extras mientras no se copien, ni de mods, que se eligen uno a uno. Lo que se diga de ellos por sistema solo se puede decir y ver con `device rules --system`; en la pantalla cuenta como elección propia del sistema.
- El resumen de la tabla de juegos («Con cada juego van…») dice lo normal del dispositivo, no lo que diga cada sistema.
- Un sistema que no va sigue enseñando sus otras respuestas: valen para los juegos suyos que se eligen uno a uno.
- Lo que un sistema ya dice igual que el dispositivo no se guarda. Si el dispositivo cambia después, el sistema cambia con él.
- Con el dispositivo en «todas las actualizaciones», desmarcar y volver a marcar las de un sistema deja «la última» como elección propia. «Volver a lo de…» lo arregla.
- «Usarlo también para los demás» no llega a un sistema con su propia elección. El panel lo dice solo de los sistemas de los juegos que enseña.
- Si una regla cambia en otra parte (por ejemplo, en la línea de comandos) con el panel abierto, las líneas que nadie tocó siguen la regla nueva y no las marcas que se ven.
- Una elección propia de un sistema sobre algo que su emulador ya no usa sigue diciendo «sí», aunque no se copia.

### Límites conocidos de la tanda B3-2

- Una plantilla solo dice las cuatro partes que se copian: actualizaciones, DLC, imágenes y demos. Los mods, los trucos, los extras y lo que diga un sistema no se guardan en ella.
- Aplicar una plantilla no se deshace con un botón: se vuelve atrás con otra, o parte por parte.
- «Quitar también las excepciones» quita también las de los juegos que ya no están en la biblioteca, que no se cuentan en la ventana.
- Una plantilla guardada no se puede cambiar ni renombrar: se elimina y se guarda otra vez.
- Las plantillas van en la exportación de la biblioteca solo si se incluyen los dispositivos (D2-2).

### Límites conocidos de la tanda B3-3

- Solo van los parches (`.ips`, `.bps`, `.ups`, `.xdelta`, `.ppf`) y la música MSU-1 que el emulador lee junto al juego. Los packs de texturas, los trucos y lo que va en la carpeta de un emulador se quedan: Coverly no sabe dónde está esa carpeta en la tarjeta.
- Se miran en la carpeta `Mods/` del juego, y solo con su ubicación conectada. Un juego suelto en la carpeta de su sistema no tiene carpeta propia, así que un parche a su lado no se ofrece.
- Un juego que está en un comprimido, o que es una carpeta, no lleva parches.
- El panel de «Llevar» no pregunta por los mods: se marcan en la ficha de cada juego. El espacio que enseña el panel sí cuenta los que ya estén marcados.
- Para cambiar de parche hay que borrar en la consola el que está allí: Coverly no reemplaza ningún archivo.
- Si se borra en la consola un parche con su ubicación desconectada, su marca se quita cuando la ubicación vuelve y la tarjeta se lee otra vez.
- En macOS, con tarjetas FAT32 o exFAT, un juego con acentos en el nombre que Coverly extrajo de un archivo puede salir como «Otro formato»: la tarjeta escribe los acentos de otra manera.
- Que un parche es para otra versión se sabe por el tamaño que dice (`.bps`, `.ups`). Un `.ips` no lo dice, y se ofrece siempre.
- Al quitar un parche en la consola se quita su marca. Al deshacer la copia no: sigue marcado y la próxima copia lo vuelve a poner.

### Límites conocidos de la tanda B2a

- Trucos y extras: `device rules` guarda lo que se diga, pero no cuentan en el espacio y nada los usa todavía.
- Qué carátulas le faltan a un dispositivo se dice al ver qué se copiaría, no en la tabla. En el espacio cuentan con un máximo de 512 KB por imagen, y solo si van en la tarjeta.
- Un disco que comparten dos listas `.m3u` se cuenta una vez. Si solo se elige la segunda lista, el espacio sale corto en ese disco.
- Solo se sabe cuál es la última actualización en Switch, 3DS, Wii U y PS4. En los demás sistemas van todas.
- Marcar un juego y ver el espacio nuevo tarda 163 ms con 12.000 juegos si todos tienen una actualización y un DLC (objetivo, 100 ms). Con 600 que los tengan, la lectura baja a 78 ms. Si se nota, guardar los totales por juego en memoria (diseño §15).
- `coverly device missing --take dlc` elige el juego con sus DLC y deja escrito que sus actualizaciones no van, si también le faltan. Para cambiarlo: `device pick --game ID --updates latest` o `device rules --game`.
- Una actualización o un DLC que es una carpeta con muchos archivos pequeños cuenta como un solo archivo: el espacio sale corto y no se dice que sea aproximado.
- Si un juego marcado sale de la biblioteca antes de pulsar «Llevar», falla toda la elección con un error general y las marcas se quedan.
- Con miles de filas cargadas, cada recarga pide otra vez todas las páginas. Durante una lectura empieza una cada segundo y cancela la anterior, así que la tabla puede no cambiar hasta que la lectura acaba.
- Decir que no a una demo que va con su juego no hace nada. La línea de comandos lo dice; para que no vaya, `device rules --skip demo`.

### Límites conocidos de la tanda B2b

- **Por decidir por Miguel:** un juego que sale de una colección seguida se queda en el dispositivo y deja de estar elegido. Es lo que se hace mientras no diga otra cosa.
- Trucos y extras se contestan en «Qué se lleva», que dice que Coverly todavía no los copia ni los cuenta. El panel de los juegos no los pregunta.
- Una colección con una regla sobre el arte no sabe si entran los juegos de un disco sin conectar: lo dice y no los cuenta hasta que el disco vuelve.
- «Llevar a…» lleva la versión que la biblioteca enseña de cada juego, no todas.
- El espacio de lo que se dice en el panel y el de toda la biblioteca se calculan guardando la respuesta y deshaciéndola: cada cifra toma el permiso de escritura de la base de datos y espera hasta 5 s si lo tiene otro. Una escritura muy larga en otra parte de Coverly podría enseñar un error en la barra. No se ha visto pasar.
- En la línea de comandos, `device pick --collection` no admite respuestas por juego: se dicen con `device rules`.

### Límites conocidos de la tanda C1a-1

- Una tarjeta copiada sector a sector **después** de que Coverly escribiera en ella su ficha tiene el mismo número, los mismos juegos y la misma ficha: no se pregunta hasta que una de las dos cambie.
- Donde el sistema no sabe cambiar un nombre sin pisar otro (tarjetas FAT en macOS), Coverly mira y después lo cambia: un programa que escribiera justo ese nombre en esos microsegundos podría perderlo (C1a-2).
- «Tener los dos» mira los nombres en todas las carpetas de ese sistema de la tarjeta: puede decir que no se puede cuando el otro está en una subcarpeta.
- Al volver a elegir un juego se olvida lo que se dijo de la otra versión, y se pregunta otra vez.
- Un juego que parece incompleto en la biblioteca no se copia salvo que se diga que vaya igualmente. Solo se puede con uno que parece cortado, no con un disco al que le falta un archivo.
- En la carpeta de un juego, un archivo con nombre de partida se copia como parte del juego; solo se queda lo que está en su carpeta `Saves/`.

### Límites conocidos de la tanda C1a-2

- Los trucos y los extras no se copian todavía.
- Una carpeta de la biblioteca en red que sea en realidad la propia tarjeta no se reconoce: al deshacer, sus archivos contarían como los de la biblioteca. Las que están en un disco del ordenador sí se reconocen.
- Con miles de archivos pequeños la copia es lenta: cada uno se asegura en el disco y se relee antes del siguiente (26 ms por archivo en el disco del ordenador). Con archivos grandes no se nota.
- En Linux con FAT32, si la tarjeta se saca justo entre que un archivo recibe su nombre y se guarda dónde empieza (milésimas de segundo), queda vacío en ella. Al continuar se dice que no es lo que se copió, y ese juego no se copia otra vez solo. El resto de Coverly (organizar una biblioteca que está en una tarjeta FAT32 en Linux) no guarda el archivo después de renombrarlo, y ahí la ventana es de segundos.
- En Windows, sacar la tarjeta en mitad de un archivo no está probado: las pruebas mueven la carpeta de la tarjeta, y Windows no mueve una con un archivo abierto. Entre pasos sí se prueba. Tampoco hay allí pruebas con imágenes de disco.
- En Linux, un disco cifrado que esté en la misma tarjeta se tiene en cuenta para no expulsarla, pero no se desmonta con ella. Con el sistema en ZFS o en un contenedor no se sabe en qué disco está, así que «Expulsar» lo dice y no expulsa.
- Lo que tiene abierto otro usuario del ordenador no se ve: ese archivo se borra al deshacer como si estuviera libre.
- El aviso «Esta tarjeta no guarda bien lo que se copia», también en el historial, dura hasta cerrar Coverly.
- Al olvidar un dispositivo, sus copias siguen en el historial. Para seguir o deshacer hay que volver a añadirlo; se reconoce por el volumen y la carpeta, no por la ficha.
- El historial con las copias está en la ventana de trabajos de la biblioteca. La pantalla del dispositivo solo enseña la copia que se paró.
- En la línea de comandos, la tarjeta se enseña en una orden y se confirma en la siguiente: si se cambia entre las dos por otra con el mismo identificador y casi los mismos juegos, no se nota.
- Al continuar en la línea de comandos no se puede parar con orden: Ctrl+C corta el programa, y la copia queda en pausa.

### Límites conocidos de la tanda C1b-3

- Nada se ha probado en una Batocera ni en una Knulli, ni que un favorito siga ahí después de una copia.
- Solo se apuntan los juegos que reciben una imagen en esa copia. Un juego cuya línea ya dice una imagen propia se queda como está y no recibe carátula.
- Si la lista de un sistema no se puede leer, sus carátulas no van. Los juegos sí.
- Lo que la consola no guardó (`system/configs/emulationstation/recovery/`) se conoce por su código fuente, el de Batocera y el de Knulli, y no por una consola. Se busca la carpeta con el nombre de la del sistema: si la consola llama al sistema de otra forma, no se ve. Con una tarjeta que solo tiene los juegos tampoco se ve, y solo se avisa.
- Los nombres con acentos se apuntan compuestos en las tarjetas FAT y exFAT desde macOS, que los lista descompuestos. No está probado en una tarjeta de verdad. Un archivo que ya tuviera el nombre descompuesto en la tarjeta quedaría mal apuntado: la consola no enseñaría su carátula.
- [ ] Apuntar en la lista una imagen que ya está en la tarjeta, cuando su juego no tiene línea o la tiene sin imagen. Hoy dice que ya tiene carátula, y no se ve. Pasa si la lista no se pudo cambiar en la copia que la llevó: hay que deshacer esa copia y repetirla. Hace falta un trabajo que solo cambie la lista.
- Si Coverly se cierra a la fuerza justo entre los dos cambios de nombre de la lista, la tarjeta la tiene con un nombre `.coverly-…tmp` hasta que se sigue o se deshace la copia. Si se da por terminada sin eso, queda así; la copia está en `backups/`, en el ordenador.
- Una copia que se da por terminada antes de apuntar la lista deja imágenes que ninguna copia posterior apunta.
- Si la consola escribe en una línea que Coverly añadió o completó, deshacer la deja entera, con lo nuestro, y lo dice.
- Con una copia parada a la que solo le falta la lista, el aviso dice que todos los juegos están copiados y no nombra la lista.

### Límites conocidos de la tanda C1b-2

- Solo cuenta un juego que esté solo en su archivo. Con un texto, una partida u otro disco al lado se queda en la biblioteca, y Coverly dice por qué.
- Los `.rar` se quedan: abrirlos necesita otro programa.
- La tabla no abre archivos: el espacio de un juego que se va a extraer es aproximado hasta que una comparación haya leído su lista. La lista de lo que se copia lo dice exacto.
- La tabla enseña el juego extraído como «Otro formato», no como «Al día».
- La segunda mirada a trozos de lo copiado no mira los juegos extraídos de más de 4 MB. Todos se releen enteros al copiarse.
- Un `.7z` que diga un tamaño enorme y falso cuenta con ese tamaño en el espacio. No llega a copiarse.
- Un `.7z` con un diccionario muy grande (256 MB, `-mx=9` con un juego de 300 MB) se queda con «no se pudo leer», aunque está bien.
- Un `.7z` que no trae suma de comprobación solo se compara por tamaño con lo que dice el archivo. Lo escrito sí se relee.
- Un juego de arcade en un formato que la consola no enseña puede hacer que el espacio de la tabla salga «aproximado» sin motivo.

### Límites conocidos de la tanda C1b-1

- Nada se ha probado en una consola: ni que las carátulas salgan, ni qué hace la RG SP con dos tarjetas (diseño §16.2, puntos 5 y 10).
- Coverly nunca cambia una carátula que ya está en la tarjeta, aunque la de la biblioteca sea otra.
- Un juego de varios discos sin lista `.m3u` recibe la carátula solo con el nombre del último disco.
- Una carátula que no cabe en una carpeta llena, o cuyo nombre no vale en la tarjeta, no va y no se dice aparte.
- Con uno o dos archivos copiados, decir que sí a otra tarjeta con el mismo identificador basta para seguir en ella. Solo se añade, como siempre.
- Una carátula `.jpg` que se añade a la tarjeta con una copia parada no impide que llegue la nuestra, `.png`: quedan las dos.
- Si un programa tiene abierta una carátula, la línea de comandos dice que ya es otra, y no que está abierta.
- `undo --same-as` y la ventana se paran si no hay nada de la copia en una tarjeta que solo se conoce porque lo dice el usuario. Si es la suya y se vació, la copia no se puede deshacer, solo dar por terminada.

### Límites conocidos de la tanda B1b

- Solo se conocen los formatos de ES-DE, Batocera y Knulli. Con los demás, y con un formato hecho o copiado por el usuario, Organizar no dice nada.
- ES-DE no lista lo mismo en todas partes: `zso` de PS2 y `solarus` faltan en Android, `pak` de OpenBOR solo está en macOS y los de Type X dependen del sistema. Organizar no sabe para cuál es la tarjeta y no avisa.
- Una compilación de Batocera para una máquina concreta puede listar menos formatos de los que miramos.
- Si se añade una extensión a `systems.toml`, hay que mirar a mano si estos tres la listan.
- Un `.zip` o `.7z` que el frontend no muestra solo se extrae si dentro hay un único juego, con una extensión de ese sistema que el frontend muestra, y nada más. Con varios discos, una partida, un léeme o cualquier otro archivo dentro, con contraseña, o si el nombre ya está cogido, se copia como está, con el aviso.
- Si la tarjeta ya tiene el `.zip` que copió la 0.6.1, Organizar lo da por repetido: no lo cambia por el juego extraído ni avisa de que no se ve.
- Si ese `.zip` o `.7z` está dañado y solo se nota al extraerlo, ese juego no se copia y el resultado lo dice; la 0.6.1 copiaba el archivo dañado. Si lo extraído no cabe, el trabajo no empieza aunque el `.zip` sí cupiera.
- La 0.6.1 no puede reanudar un trabajo en pausa de esta versión si su plan lleva el aviso nuevo: no lo entiende. No cambia ningún archivo.

### Cómo lo resuelve hoy la gente (investigación)

- **Syncthing** es lo más usado entre portátiles retro, pero exige firmware personalizado (Knulli lo trae instalado; en el firmware de fábrica de Anbernic no se puede) y se recomienda sincronizar solo las partidas, no la carpeta de ROMs entera, porque bloquea la SD durante minutos u horas ([Knulli](https://knulli.org/configure/syncthing/), [Retro Game Corps](https://retrogamecorps.com/2024/08/11/guide-using-syncthing-with-retro-handhelds/)).
- **RetroArch** tiene sincronización en la nube por WebDAV solo para sus propias partidas.
- **EmuDeck** sincroniza partidas en la nube (Google Drive, Box…) y está pensado para Steam Deck y PC ([EmuSync](https://github.com/emu-sync/EmuSync/wiki/Setting-up-a-game-sync) es otra herramienta parecida).
- **RomM** es un gestor de ROMs en servidor propio con apps para Android y portátiles y un protocolo de sincronización de dispositivos en desarrollo, pero exige montar un servidor ([RomM](https://github.com/rommapp/romm/)).
- No se ha encontrado ninguna app de escritorio que compare juego a juego una biblioteca con varios dispositivos y los sincronice con el formato de carpetas de cada uno. Ese es el hueco que puede cubrir Coverly.

### Dispositivos

- [ ] Añadir dispositivo: una ruta (SD montada, carpeta) o un dispositivo Android por USB-C.
- [ ] **Seudónimo**: nombre propio para mostrar («Mi Ayaneo»), guardado solo en Coverly. Nunca se renombra el dispositivo, el volumen ni la carpeta.
- [ ] **Icono**: elegir cualquier icono del pack de `SystemIcon` (siluetas de RetroArch Assets) o uno de consola portátil.
- [ ] Reconocer el dispositivo al volver a conectarlo: UUID de volumen para SD y discos; número de serie USB / identificador MTP para Android.
- [ ] Perfil por dispositivo: qué frontend usa (Anbernic stock, muOS, Knulli, Batocera, ES-DE, RetroArch Android…), qué sistemas acepta y dónde guarda las partidas (bloque 5). Detección automática como la actual de perfiles, con corrección manual.
- [ ] **Android por USB (MTP)**: un dispositivo Android conectado por USB no aparece como disco en macOS, así que hace falta MTP. Opción en Rust puro: [`mtp-rs`](https://docs.rs/crate/mtp-rs/0.32.0) (sin dependencias de C, listar / subir / bajar / mover; no cubre Android anterior a 5.0). Alternativa: [libmtp](https://manpages.debian.org/bookworm/libmtp-doc/mtp_basic.3), que además lee el «friendly name» del dispositivo para proponerlo como nombre inicial. Investigar permisos en macOS (Android File Transfer bloquea el acceso exclusivo), Windows y Linux.
- [ ] Detalles conocidos, pequeños:
  - «Connect it again to continue.» se queda en pantalla al volver a conectar la tarjeta, aunque «Continuar» ya funciona.
  - Un dispositivo añadido desde una subcarpeta también sale en la lista de conectados como si no estuviera añadido.
  - En Windows, una unidad de red asignada puede salir dos veces en la lista.
  - Un juego de DOS o ScummVM se compara solo por el archivo que lo abre: `device compare` puede decir «an equal copy» aunque el resto de su carpeta sea distinto o falte. Ya pasaba antes de D1. Traerlo sí se niega si hay archivos que Coverly no conoce.
  - `coverly audit` con una ruta relativa cuenta también los juegos que una importación dejó a medias.
  - `coverly library scan` no mira el ajuste de juegos ocultos y los da por desaparecidos (`sync_root`; ya pasaba antes de D1).
  - `undo --include-later` no puede con una importación posterior que se quedó en pausa: dice que el dispositivo está ocupado, y hay que deshacer esa antes.
  - Deshacer una importación pisa dos cosas que el usuario cambió después a mano: un «no» a llevar el juego (`choice.rs`) y una pareja separada (`pairs.rs`).
  - Quitar duplicados e importar a la vez en dos procesos: solo se mira un momento que no haya otro (`no_import_runs`).
  - Si el disco de la biblioteca cambió de ruta dos veces, deshacer puede no ver un trabajo posterior hecho en la ruta de en medio (`later_jobs_at`).
  - Si el programa muere al empezar a deshacer una importación terminada, antes de borrar nada, la limpieza de trabajos viejos puede quitar su registro y ya no se puede deshacer.
  - Un juego que se quedó al deshacer y que el usuario mueve a mano deja ese trabajo esperando, y los anteriores también.
  - Una carpeta o unidad de red sin identidad, ni archivo de Coverly, a la que le falta más del 20 % de la muestra de juegos sale como «no conectada», también con `--same-as`.
- [ ] Alternativas a MTP para Android: carpeta compartida por red (SMB/WebDAV) o un modo «cable» con ADB, si MTP resulta poco fiable.

### Qué se lleva a cada dispositivo (elección del usuario)

Cada juego de la biblioteca tiene sus carpetas fijas (2.1): el juego base, `Updates/`, `DLC/`, `Mods/`, `Cheats/`, `Extras/` (y sus categorías) y `Saves/`. El usuario decide qué se sincroniza, con tres niveles que se heredan de arriba abajo:

1. **Por dispositivo (valor por defecto):** p. ej. en la Anbernic RG SP «base + Updates + DLC + Saves», sin `Mods/` ni `Extras/`; en la Ayaneo «todo menos `Extras/Videos`».
2. **Por sistema:** sobrescribe el del dispositivo (p. ej. en PS2 llevar también `Cheats/`).
3. **Por juego:** sobrescribe los anteriores (p. ej. este juego con su pack de texturas de `Mods/` y su manual de `Extras/Manuals`, aquel sin DLC).

- [ ] Matriz de selección en la interfaz: casillas por carpeta (y por categoría de `Extras/`), con el estado heredado visible («como el dispositivo», «como el sistema», «personalizado») y un botón para volver al heredado.
- [ ] Selección por elementos sueltos dentro de una carpeta (este DLC sí, aquel no; esta actualización concreta, no todas).
- [ ] Ver el espacio que ocupa cada elección antes de sincronizar y avisar si no cabe.
- [ ] Respetar lo que el emulador del dispositivo puede usar: si su frontend no admite mods o extras, la opción aparece pero se explica que no se usará, en vez de copiar sin sentido.
- [ ] Guardar la elección con el dispositivo (por su identidad, no por la ruta) para que se mantenga al volver a conectarlo.
- [ ] Plantillas de selección reutilizables («mínimo: solo base y partidas», «completo», «para portátil con poca SD»).

### Comparar y sincronizar

- [ ] Comparación juego a juego (por identidad de contenido, no por nombre): **en ambos**, **solo en la biblioteca**, **solo en el dispositivo**, **distinta versión** (región, revisión, formato: p. ej. CHD en la biblioteca y CUE/BIN en el dispositivo).
- [ ] Vista de diferencias: reutilizar las vistas actuales (Detalles, Columnas) con un filtro por estado de sincronización, o una pantalla nueva de dos columnas «Biblioteca ↔ Dispositivo». Investigar UX de herramientas de sincronización (FreeFileSync, Syncthing, Beyond Compare, la de iTunes / Finder con iPhone) antes de decidir.
- [ ] Selección de qué llevar: por colección («lo que quiero en la Anbernic»), por sistema o juego a juego. Avisar del espacio libre.
- [ ] Llevar al dispositivo con su formato: carpetas del perfil, arte en el sitio del frontend, `gamelist.xml` o equivalentes, y conversión si el dispositivo no acepta el formato (p. ej. extraer un 7z).
- [ ] Traer del dispositivo a la biblioteca los juegos que solo están allí (importación del bloque 3). **Motor, línea de comandos y pantallas hechos (D1, 2027-01-02).** Falta:
  - Probarlo con una tarjeta y una consola reales (§5 del plan).
  - Copiar a la tarjeta con otro nombre, cuando allí ya hay algo con el mismo.
  - «Usar la de la biblioteca» para una carátula distinta: ahora solo se cuentan.
  - Un juego traído no guarda cómo estaba en los dos lados: si luego cambia en la consola sale como «otra versión», no como «cambiado».
  - Si Coverly se cierra justo al acabar de deshacer, el juego de la biblioteca no recupera su sitio en la elección del dispositivo. No se pierde ningún archivo.
- [ ] Dirección y conflictos: biblioteca → dispositivo, dispositivo → biblioteca, o en los dos sentidos; nunca borrar en el destino sin confirmación; todo con deshacer y registro, como los trabajos actuales.
- [ ] Sincronizar varios dispositivos con la misma biblioteca y ver de un vistazo qué tiene cada uno. **Verlo de un vistazo, hecho (D2-1, 2027-01-02):** «Ver todos», el filtro de la biblioteca, la ficha y `coverly device all`. **Los dispositivos en la exportación, hecho (D2-2, 2027-01-02):** con una casilla que empieza apagada, y `coverly library export --devices`. Falta el resto de la tanda D2 ([plan](docs/superpowers/plans/2027-01-02-devices-d2.md)). Límites:
  - La primera vez que se abre después de cambiar la biblioteca tarda más: antes se comparan otra vez los dispositivos (1,4 s con cinco de 12.000 juegos).
  - La tabla va por título y no se puede ordenar de otra forma.
  - Un complemento sin su juego base sale «Por comparar» si el dispositivo tiene juegos de ese sistema: no se compara con lo que hay junto a cada juego.
  - Con un sistema quitado, un juego en duda sigue «Por comparar»: la lectura que lo aclara no mira los sistemas quitados.
  - La ficha y «Ver todos» van por revisión, y el filtro de la biblioteca por juego. La ficha dice aparte dónde hay solo otra versión; «Ver todos» no.
  - Lo que se buscó en «Ver todos» se pierde al ir a Ajustes y volver.
  - `coverly library game show` construye la tabla entera para un solo juego.
  - El primer filtro después de bajar unas 1.900 filas y parar un par de segundos tarda de 152 a 185 ms; el objetivo es 100. Medio segundo después de bajar son 46 ms. Causa sin averiguar.
  - Un dispositivo que nunca se leyó viaja sin nada que reconozca su tarjeta: en el otro ordenador sale sin conectar y hay que añadirlo otra vez.
  - Un dispositivo que es una carpeta de un disco de este ordenador viaja sin decir dónde está, porque sería una ruta con el nombre del usuario: en el otro ordenador hay que añadirlo otra vez.
  - Las carpetas que Coverly no reconoce y los enlaces sin leer no viajan: en el otro ordenador, lo que falta en un dispositivo dice «Por comparar» hasta leerlo.
  - En la línea de comandos, cada `device compare` de una tarjeta importada pide `--same-as` hasta que una copia o la app confirman cuál es.
- [ ] **La exportación de la biblioteca lleva el identificador del volumen, el nombre y la ruta de cada ubicación de la biblioteca.** Es de antes de D2-2 y sirve para encontrarlas al importar. Hay que decidir si se quitan o se avisa. De los dispositivos no va nada de eso.

## 5. Partidas guardadas (saves)

> **Dependencias:** depende de 2.1 (la carpeta del juego donde va `Saves/`, el title ID para asociar la partida, la relación demo → juego completo para 5.3.1 y la versión del juego para restaurar) y de 3 (la ficha del juego). 5.4 depende además de 4.

Rescatar, ordenar, respaldar y sincronizar las partidas del usuario. Es parte de lo que hace que la biblioteca sea mejor que una carpeta de ROMs. Ninguna herramienta revisada lo hace para emuladores junto con la biblioteca de juegos: [Ludusavi](https://github.com/mtkennerly/ludusavi) respalda partidas de juegos de PC con un manifiesto de rutas (YAML, sacado de PCGamingWiki) y entradas propias, pero no cubre emuladores; RetroArch, EmuDeck y Syncthing solo copian carpetas.

### 5.1 Un juego, una carpeta

- [ ] Opción en Organizar: guardar cada juego en su propia carpeta, junto a sus partidas.
  - Ahora: `ROMS/SFC/Tetris 2.zip`
  - Propuesta: `ROMS/SFC/Tetris 2/Tetris 2.zip` (y la partida `ROMS/SFC/Tetris 2/Tetris 2.srm` al lado).
- [ ] Comprobar en cada frontend antes de activarla: algunos muestran una carpeta como subcarpeta en vez de como juego (ES-DE la trata como juego solo si la carpeta se llama `Tetris 2.zip/` o con su configuración de directorios como juegos; el firmware de fábrica de Anbernic y muOS pueden mostrarla como carpeta). Debe ser una opción por perfil, no la regla general.
- [ ] Mover también el arte y `gamelist.xml` para que el frontend no pierda la portada.

### 5.2 Dónde guarda cada emulador

Primera lista, a completar con una investigación por emulador y plataforma (escritorio, Android, firmwares de portátiles). Fuente inicial: [Joey's Retro Handhelds](https://joeysretrohandhelds.com/guides/where-to-find-save-files-for-every-emulator-and-custom-firmware/).

- **RetroArch**: carpeta `saves/` propia por defecto; con `savefiles_in_content_dir` la partida va junto a la ROM; con `sort_savefiles_by_content_enable` / por núcleo se crean subcarpetas. Cambiar la opción no mueve las partidas que ya existen.
- **melonDS** y **mGBA**: por defecto junto a la ROM (`.sav`).
- **PPSSPP**: `PSP/SAVEDATA/` (partidas) y `PSP/PPSSPP_STATE/` (estados).
- **DuckStation**: `memcards/` y `savestates/` en su carpeta de datos.
- **PCSX2 / AetherSX2 / NetherSX2**: `memcards/` y `sstates/` en su carpeta de datos.
- **Dolphin**: `GC/<región>/` para GameCube y `Wii/title/` para Wii, en sus datos de usuario.
- **Azahar (3DS)**: `sdmc/Nintendo 3DS/<id>/<id>/title/…`.
- Pendiente de investigar: Flycast, Redream, Mupen64Plus / ParaLLEl, Snes9x y bsnes independientes, Citra, Yuzu / Ryujinx / sus sucesores, Vita3K, RPCS3, Xemu, Cemu, Lime3DS, Drastic, y las rutas de cada firmware (Anbernic stock, muOS, Knulli, ROCKNIX, ArkOS, Batocera, Android).
- [ ] Guardar todo esto como datos (un manifiesto por emulador y plataforma, al estilo del de Ludusavi), no en el código, para poder ampliarlo sin publicar versión.

### 5.3 Rescatar y respaldar

- [ ] Buscar partidas junto a las ROMs y en las carpetas conocidas de cada emulador del perfil.
- [ ] Carpeta personalizada: el usuario elige la carpeta de partidas de un emulador (muchos la permiten cambiar); Coverly trae las partidas y recuerda la carpeta para sincronizarlas después.
- [ ] Asociar cada partida a su juego de la biblioteca (por nombre de la ROM, id del juego o serial; memorias de PS1/PS2 compartidas como caso aparte).
- [ ] Copia de seguridad versionada en la biblioteca: varias versiones por partida, con fecha y dispositivo de origen; restaurar una versión anterior.
- [ ] Distinguir partidas (`.srm`, `.sav`, memorias) de estados (`.state`, savestates): los estados dependen de la versión del emulador y se tratan aparte.

### 5.3.1 Partidas de demos

Algunas demos generan partidas, y en varios sistemas la partida (o lo desbloqueado en ella) pasa al juego completo: demos de PS4/PS5 con progreso transferible, demos de Switch y de 3DS cuyo avance o objetos se heredan en el juego final, demos de Xbox con «continúa tu progreso». La demo es un juego aparte en la biblioteca (2.1), pero su partida es del mismo juego.

- [ ] Detectar las partidas de una demo y asociarlas a la demo y, a la vez, al juego completo relacionado (mismo título sin `(Demo)`, o el title ID base cuando el sistema lo enlaza).
- [ ] Guardarlas en la carpeta de la demo (`… (Demo)/Saves/`) y mostrarlas también en la ficha del juego completo como «Partida de la demo».
- [ ] No mezclarlas nunca con las del juego completo: son archivos distintos aunque el emulador las lea desde la misma carpeta o con el mismo id.
- [ ] Al borrar o apartar una demo (duplicados, Organizar), avisar si tiene partida y conservarla en la copia de seguridad.
- [ ] Investigar por sistema qué demos dejan heredar la partida y cómo (mismo id de partida, archivo de transferencia, desbloqueo por cuenta en línea que no se puede copiar) y anotarlo junto a la tabla de 5.2.

### 5.4 Sincronizar partidas

- [ ] Llevar y traer partidas con cada dispositivo (bloque 4), traduciendo la ruta y el nombre según el emulador de cada lado (p. ej. RetroArch `saves/` en la Anbernic ↔ junto a la ROM en la Ayaneo).
- [ ] Conflictos: si la partida cambió en los dos lados, quedarse con las dos versiones y preguntar; nunca sobrescribir sin copia.
- [ ] Convertir formatos cuando haga falta y se pueda (p. ej. extensiones `.srm` ↔ `.sav`, tamaños de memoria distintos según el emulador).

## 6. Organización y exportación para frontends

> **Dependencias:** usa los perfiles de consola actuales (`crates/coverly-core/src/profiles/builtin.rs`) y las tablas de carpetas investigadas en las Tandas 1–3. Se coordina con 4 (sincronizar), que usará estos mismos traductores al llevar la biblioteca a cada dispositivo, y con 2.1 (carpetas maestras del juego).

Hoy Coverly organiza y rellena portadas para varios perfiles (Anbernic stock, muOS, Knulli, Batocera, ES-DE, MinUI, Onion…), sobre todo de consolas portátiles, y no todos los detalles de cada frontend están cubiertos. La idea es ampliarlo a los frontends populares de Windows, Linux, macOS, Android e iOS. Es una tarea grande que necesita su propia investigación.

### Frontends a cubrir (Windows, Linux, macOS, Android e iOS)

Objetivo: dar soporte a la mayor cantidad posible de frontends populares en cada plataforma, no solo a los de consolas portátiles. Antes de implementar hay que **investigar uno por uno**: carpeta de ROMs y nombre de cada sistema, dónde y con qué nombre espera cada medio, el formato de la lista de juegos o metadatos y cómo lanza los juegos. La lista es el punto de partida y hay que confirmarla y ampliarla con fuentes oficiales al empezar. Como siempre, Coverly no enlaza, recomienda ni descarga emuladores; solo escribe lo que cada frontend lee.

- **Windows:** LaunchBox / Big Box, Playnite, RetroBat, ES-DE, Pegasus, RetroArch (playlists y thumbnails), Attract-Mode Plus, Steam ROM Manager (accesos y arte en Steam), HyperSpin y CoinOPS como legado.
- **Linux:** ES-DE, Pegasus, RetroArch, Attract-Mode Plus, Steam ROM Manager, RetroDECK y EmuDeck (Steam Deck), y las distribuciones Batocera, Knulli, ROCKNIX, Recalbox, RetroPie, Lakka y AmberELEC.
- **macOS:** OpenEmu (biblioteca propia con importación), ES-DE, Pegasus, RetroArch y Attract-Mode Plus.
- **Android:** Daijishō, ES-DE para Android, LaunchBox para Android, Pegasus, Beacon, Reset Collection, Console Launcher, DIG y los lanzadores propios de las portátiles Android (Retroid, AYN, Anbernic).
- **iOS / iPadOS:** no hay frontends separados porque las apps no pueden lanzar otras apps; cada app tiene su propia biblioteca (Delta, Provenance, RetroArch, Folium…). Aquí «soporte» significa exportar una carpeta lista para importar desde Archivos, con los nombres y las portadas que lee cada app.
- **Portátiles Linux (ya soportadas en parte):** Anbernic stock, muOS, Knulli, Onion, MinUI / NextUI, SpruceOS, CrossMix, Allium y ArkOS. Revisar que cada una esté completa.

Tareas:

- [ ] Investigación por frontend con fuentes primarias: documentación oficial y código. Por cada uno, una ficha en `docs/02-research/frontends/` con carpetas de sistema, medios, formato de metadatos, lanzadores, plataformas y licencia.
- [ ] Priorizar por uso real: primero ES-DE, RetroArch, LaunchBox, Playnite, Batocera/Knulli, Daijishō, Pegasus y RetroBat; después el resto.
- [ ] Un perfil (o traductor) por frontend en `profiles/`, con pruebas que comparen la estructura generada con la que espera la documentación.

### Portadas y medios en la carpeta que espera cada frontend

- **Problema detectado:** para ES-DE las portadas se escriben en `downloaded_media/{id de Coverly}/covers/` (`builtin.rs`), pero ES-DE las busca con **su** nombre de sistema (`gc`, `n3ds`, `atarijaguar`, `cdimono1`, `sg-1000`…), así que en esos sistemas no las muestra. Pasa también con la Atari 2600 desde antes y con los catálogos de muOS.
- [ ] Por cada frontend de la lista de arriba: dónde espera cada tipo de medio (portada, captura, título, marquesina, caja 3D, vídeo, manual) y con qué nombre de carpeta de sistema.
- [ ] Sustituir `{system_id}` por un `{system_folder}` del frontend en las plantillas de rutas.
- [ ] Migración para usuarios actuales: mover las portadas ya escritas a la carpeta nueva, con deshacer y sin duplicarlas.

### Metadatos y listas de juegos

- [ ] Exportar `gamelist.xml` (ES-DE, Batocera, Knulli, RetroBat, Recalbox, RetroPie), playlists `.lpl` de RetroArch, `metadata.pegasus.txt`, los XML de LaunchBox, la biblioteca de Playnite, los `.json` de plataforma de Daijishō, las listas de Attract-Mode y los accesos de Steam ROM Manager, con nombre, descripción, fecha, género, jugadores, valoración y rutas de medios.
- [ ] Respetar lo que ya haya escrito el usuario o el frontend (fusionar, no sobrescribir), como ya se hace con `gamelist.xml`.

### Lanzadores para juegos instalados

Algunos frontends lanzan juegos de PS3, Vita y otros sistemas «instalados» en el emulador mediante un archivo lanzador en la carpeta de ROMs en vez del juego: `.psvita` (ES-DE/Batocera con Vita3K, contiene el title ID), `.psn`/`.ps3` (RPCS3 para juegos instalados en `dev_hdd0`), y equivalentes para Switch o Wii U según el frontend.

- [ ] Investigar por frontend qué lanzadores usa cada sistema, su contenido y su nombre.
- [ ] Opción para crear el lanzador al organizar o sincronizar cuando el juego está instalado en el emulador y no hay archivo jugable en la carpeta.
- [ ] Reconocer los lanzadores existentes en la biblioteca como entrada del juego (no como archivo raro).

### Exportar la biblioteca a un frontend

- [ ] «Exportar para…»: generar desde la biblioteca la estructura completa de un frontend (carpetas de sistema, ROMs, medios, listas de juegos, lanzadores) en una carpeta o tarjeta de destino, con vista previa y deshacer. Es la base de la sincronización del bloque 4.

### De la auditoría de fuentes (2026-11-01)

- [x] **Fallo en el perfil RetroArch:** `{stem}` no cambia por `_` los caracteres ``&*/:`"<>?\|`` y RetroArch sí lo hace al buscar las miniaturas. Por eso no encuentra la de «Mario & Luigi». Aplicar `sanitise_libretro` en ese perfil. Hecho en PR #35 (`8f05b86`): token `{libretro_stem}`.
- [ ] Escribir los huecos nuevos en cada frontend: el logo en `marquees/` de ES-DE, en `marquee` de Batocera y en `Named_Logos/`; el fondo, la caja 3D y el disco donde los admita cada uno.
- [ ] Exportar los metadatos (género, jugadores, fecha, desarrolladora, editora, descripción) a `gamelist.xml`, Pegasus y LaunchBox, solo los campos que la licencia permita:
  - nunca los de RAWG;
  - los de ScreenScraper, con la atribución CC BY-NC-SA.
- [ ] `.lpl` completos: rutas con `#` dentro de un zip, `crc32` o serial, `db_name` y `base_content_directory`.
- [ ] Pasar la rotación y la resolución al frontend para los arcades verticales.
- [ ] Arte de sistema (logos de consola) desde ScreenScraper, TheGamesDB e IGDB.

## 7. Agradecimientos y créditos

Petición de Miguel (2026-11-01): una pestaña nueva en Ajustes, **«Agradecimientos»**, que dé crédito con claridad a todo lo que no es nuestro y que Coverly usa. Incluye fuentes de portadas, APIs, bases de datos, DAT, documentación técnica, bibliotecas, tipografías e iconos. Por ejemplo, hoy: libretro-thumbnails, SteamGridDB y ScreenScraper.

> **Dependencias:** ninguna para empezar. Cada fuente nueva (titledb en la tanda de ajustes, las del 3.1) añade aquí su entrada al integrarse. Inventario completo de lo que se usa hoy, con licencias, textos de crédito obligatorios y lo que falta verificar: [`docs/02-research/credits-inventory.md`](docs/02-research/credits-inventory.md). **Autorizado por Miguel dentro de la tanda de ajustes (ajuste 7).**

- [x] Pestaña «Agradecimientos» en Ajustes (es/en), con el lenguaje visual de la app, agrupada por tipo:
  - fuentes de portadas y metadatos;
  - bases de datos y DAT;
  - documentación y wikis técnicos;
  - convenciones de frontends y firmwares;
  - bibliotecas;
  - tipografías e iconos.
- [x] Cada entrada lleva el nombre, para qué la usa Coverly en una línea, un enlace a su web o repo oficial, su licencia y el texto de crédito exacto cuando la licencia o los términos lo exijan.
  - Nunca enlaces a ROMs, claves ni emuladores.
- [x] Una fuente única de datos (un archivo de créditos en el repo) que alimenta la pestaña, el README y la landing, para no repetir la lista. Hecho para la pestaña y el README (`credits/credits.json`); la landing vive en su propio repo y aún no lo lee.
- [x] Un test que falle si un proveedor de red o un conjunto de datos nuevo no tiene su entrada de crédito.
- [x] Avisos de terceros de las dependencias (Rust y JS) generados al compilar, para cumplir con MIT, BSD, Apache y las demás. Se muestran desde la misma pestaña («Ver licencias de terceros»).
- [x] Buscable desde el buscador de Ajustes, como el resto de secciones.
- [ ] Créditos que añade la auditoría de fuentes:
  - «ScreenScraper y sus fuentes», que cubra textos, vídeos y manuales;
  - libretro-database «y metadatos»;
  - autor de cada imagen de SteamGridDB;
  - filas para RAWG, Steam/Valve, xdb (con MobyGames como origen), x360db, Microsoft Store y `blawar/nut` (RetroAchievements y rcheevos, hechos en PR #80).
- [x] Corregir a la vez los fallos de cumplimiento que encontró el inventario:
  - el bundle no incluye `LICENSES/*.txt` ni los OFL de las tipografías;
  - `THIRD-PARTY-NOTICES.md` cita TheGamesDB, que no se usa, y remite a términos en `docs/09-legal/` que no existen;
  - faltan los avisos de las dependencias JS y de varios crates (MPL de option-ext, CDLA de webpki-roots, ISC/BoringSSL de ring, Unicode-3.0);
  - falta el enlace que pide GameTDB;
  - falta el crédito CC BY 4.0 de los iconos de RetroArch Assets en la interfaz.

## 8. Integraciones (cuentas, claves y servicios)

> **Dependencias:** ninguna para empezar, y conviene hacerlo antes o junto a 3.1 (cada fuente nueva trae su cuenta o clave) y al bloque 3 (cuenta de RetroAchievements). Cada integración enlaza su entrada de 7 (Agradecimientos).

Petición de Miguel (2026-11-02): mejorar la parte de «Cuentas» de Fuentes y crear una pestaña nueva en Ajustes, **«Integraciones»**, con todas las integraciones que necesitan usuario, contraseña, clave de API o permiso, bien diseñada y enlazada desde cada sitio donde se usa.

### Cómo está hoy

- «Cuentas» es un bloque al final de **Ajustes → Fuentes**, debajo del orden de fuentes y del catálogo de Switch (`src/components/settings/SourcesSection.tsx`).
- Solo hay tres claves (`crates/coverly-core/src/credentials.rs`): `steamgriddb-api-key`, `screenscraper-user` y `screenscraper-password`.
  - Se guardan en el llavero del sistema (`src-tauri/src/keychain.rs`): Keychain en macOS, Credential Manager en Windows y Secret Service en Linux.
  - Nunca vuelven a la interfaz ni a los registros.
- «Probar» existe para SteamGridDB, y para ScreenScraper solo cuando la build trae las credenciales de desarrollador.
- Lo relacionado está repartido en otras pestañas:
  - el catálogo de Switch (titledb y su respaldo nlib), en Fuentes;
  - el proxy y los límites de red, en Red;
  - el canal de actualizaciones, en General.

### Qué tiene que ser la pestaña

- [x] **Una tarjeta por servicio**, agrupadas en portadas y arte, nombres y metadatos, logros, catálogos y actualizaciones. Cada tarjeta muestra:
  - el nombre del servicio, para qué lo usa Coverly en una línea y qué desbloquea (por ejemplo, «fondos y logos» o «nombres de Switch»);
  - un **estado visible**: sin configurar, conectado, error (con el motivo y cómo arreglarlo), cuota agotada o desactivado;
  - los **campos que pida**: usuario, contraseña, clave de API, client ID y secret. Van ocultos, con «Mostrar», y nunca se rellenan de vuelta con el valor guardado (solo «guardado ✓»);
  - **«Probar conexión»**, con un resultado claro: funciona, credenciales incorrectas, sin red o servicio caído;
  - **«Cómo conseguir la clave»**, que enlaza a la página oficial de cuenta o API del servicio (nunca a webs de ROMs, claves o emuladores) con los pasos en una línea;
  - la **cuota y los límites** cuando el servicio los da: peticiones de hoy y el máximo, e hilos (ScreenScraper);
  - **activar o desactivar** el servicio sin borrar la clave, y **«Olvidar credenciales»**, que la borra del llavero con confirmación dentro de la propia página;
  - una nota de privacidad: qué se envía a ese servicio (nombre, hash, title ID…) y qué nunca;
  - enlace a su entrada en Agradecimientos y a su posición en el orden de fuentes.
- [ ] **Enlaces cruzados** en los dos sentidos:
  - Desde Fuentes, cada fuente que necesite cuenta muestra «Configurar en Integraciones».
  - Desde el relleno, Organizar, Duplicados, la ficha del juego y la CLI, cuando falta una cuenta o una cuota se agota, un aviso enlaza directamente a la tarjeta del servicio. Por ejemplo, «SteamGridDB sin clave: configurar».
  - Desde Integraciones se enlaza a Red (proxy), a Fuentes (orden) y a Agradecimientos.
  - Cada tarjeta tiene un enlace profundo propio, como ya hace `SettingsLink`.
  - Hecho en PR #42: Fuentes, Rellenar (asistente y simulación), Organizar, CLI e Integraciones → Red, Fuentes y Agradecimientos, con un enlace profundo por tarjeta. Pendiente: el aviso en la ficha del juego. Duplicados no tiene aviso porque ninguna integración alimenta la búsqueda de duplicados (queda para que Miguel lo decida en el PR).
- [x] **El buscador de Ajustes** encuentra cada integración por su nombre y por sus campos («api key», «contraseña», «token»).
- [x] **Diseño** con el skill frontend-design y los tokens de la app.
  - Antes, ver cómo resuelven esta pantalla Playnite (complementos), LaunchBox, RomM, Raycast, Linear, VS Code (Cuentas) y GitHub (aplicaciones conectadas).
  - Estado vacío útil: qué conviene configurar primero y por qué.
  - No usar logos oficiales de los servicios si sus normas no lo permiten; usar el nombre y un icono propio.

### Integraciones que entran

| Servicio                                    | Qué pide                                                                 | Hoy                            | Para qué                                                        |
| ------------------------------------------- | ------------------------------------------------------------------------ | ------------------------------ | --------------------------------------------------------------- |
| SteamGridDB                                 | Clave de API (o una clave propia de Coverly si la conceden)              | Existe                         | Portadas; luego anchas, cuadradas, fondos, logos e iconos (3.1) |
| ScreenScraper                               | Usuario y contraseña (más las credenciales de desarrollador de la build) | Existe                         | Medios, identificación por hash y fichas (3.1)                  |
| Catálogo de Switch (titledb, respaldo nlib) | Nada, solo activarlo; URL de respaldo configurable                       | En Fuentes                     | Nombres e iconos de Switch                                      |
| IGDB                                        | Client ID y secret de Twitch                                             | Previsto (3.1)                 | Arte, metadatos e ids externos                                  |
| RetroAchievements                           | Usuario y clave de la API web (guardar su ULID)                          | Existe                         | Logros por juego                                                |
| TheGamesDB                                  | Clave de API                                                             | Previsto (3.1)                 | Fanart, logos y fichas                                          |
| RAWG                                        | Clave de API                                                             | Previsto (3.1, último recurso) | Fondos y fichas, solo para ver                                  |
| Microsoft Store / GameTDB / Wikidata        | Nada, solo activarlos                                                    | Previstos (3.1)                | Arte y nombres por id                                           |
| Actualizaciones (GitHub)                    | Nada; canal estable o beta                                               | En General                     | Enlazado desde aquí, sin moverlo                                |

### Detrás de la pantalla

- [x] **Un registro único de integraciones** (id, tipo, campos, prueba, enlaces de ayuda, id de crédito, qué funciones usa y enlaces a ajustes). De él salen la pestaña, el buscador, los avisos enlazados y la CLI. Un test falla si una integración no tiene su crédito en `credits.json` o si un proveedor de red pide credenciales que no están en el registro.
- [ ] Ampliar `CredentialKey` con las claves nuevas sin romper las guardadas (mismos nombres en el llavero).
  - Las de IGDB (PR #75) y RetroAchievements (PR #80) ya están; los nombres de todas se mantienen fijos por test. Quedan las de TheGamesDB y RAWG, con 3.1.
- [x] Mensajes del llavero por sistema operativo (bloqueado, no disponible, permiso denegado) con qué hacer en cada caso.
- [x] **CLI:** `coverly integrations list|test|set|forget`. `set` lee el secreto por stdin o una variable de entorno y nunca como argumento visible en el historial.
- [x] Exportar o importar ajustes nunca incluye secretos. Los registros y los informes de fallo nunca muestran valores, solo «guardado» o «no guardado».
- [x] Migración: las cuentas de hoy aparecen solas en Integraciones. En Fuentes queda solo el orden y el enlace «Configurar».

### Pendientes tras la 0.4.0

- [ ] Mover las credenciales del proxy de `settings.json` al llavero del sistema, como las demás claves, sin perder las que ya estén guardadas.
- [ ] El aviso en la ficha del juego cuando falta una cuenta, con su enlace a la tarjeta del servicio (lo único que queda de los enlaces cruzados).

### Pendientes de «una fuente que falla no para el relleno» (#119)

- [ ] libretro, `system_page`: un 429 marca el servidor como caído a través de `rest()`, y `wake()` no lo limpia, así que la segunda pasada dice «no responde» sin preguntar.
- [ ] En un relleno de varias ubicaciones, cada una vuelve a preguntar a una fuente que pidió esperar, también tras un `Retry-After` largo. Recordarlo entre ubicaciones.
- [ ] Si las ubicaciones difieren, la vista conjunta guarda solo el primer problema de cada fuente (`src-tauri/src/jobs/view.rs`).
- [ ] «Pedía esperar a las {time}» se puede leer mal (¿a esa hora lo pidió, o hasta esa hora?): buscar otra frase.
- [ ] Prueba frágil de Duplicados: `a_big_card_written_within_the_same_tick_is_not_lost` fija su hora al empezar, y con la Mac muy cargada pasan más de 4 s antes de la lectura. Sola, pasa. Quitarle la dependencia del reloj.

### Pendientes de «Integraciones en la barra de estado» (#121)

- [ ] IGDB: un 400 del servidor de tokens es una clave rechazada, y `watch.rs` no lo anota.
- [ ] `watch.rs` toma dos direcciones del mismo juego por una caída; `is_fault` pide dos juegos distintos. Usar la misma regla.
- [ ] Tras negar el llavero, «Probar conexión» no lo vuelve a pedir.

### Pendientes de «Ver el relleno mientras ocurre» (#124)

- [ ] Una fuente que empieza a fallar solo se ve con el siguiente evento que se envía, no en ese momento (`ProgressEvent::Troubles` en `src-tauri/src/jobs/mod.rs`).

> **Nota (macOS):** la CLI pide permiso al llavero después de cada actualización, porque las builds se firman ad hoc y el sistema las trata como una app distinta. Seguirá así hasta firmar con un certificado de Apple.

## 9. Rediseño del panel derecho (ficha del juego) con varios diseños

> **Pedido por Miguel el 2026-11-15.** No se empieza hasta que Miguel lo diga. **Dependencias:** se revisa después de 3 y 3.1, porque traen la mayor parte de los datos nuevos de la ficha (metadatos, huecos de arte nuevos, galería, logros), y lo completan 4, 5 y 6 (dispositivos, partidas y exportación). Investigación y diseños de partida: [`docs/02-research/right-panel-layouts.md`](docs/02-research/right-panel-layouts.md).

El panel derecho (`DetailDrawer`) ya tiene mucha información y va a tener más. Lo que pidió Miguel:

1. Varias pestañas, en vertical y en horizontal.
2. El diseño actual, como una opción más.
3. Revisar el panel con frontend-design e impeccable, entenderlo y proponer más opciones a partir del actual. Faltan bloques (3 y otros) que añadirán o cambiarán cosas según los datos, así que se volverá sobre esto al llegar aquí, pero sirve como punto de partida. Investigar también cómo resuelven otras apps y la industria este tipo de información.

> **Decisión de Miguel (2026-11-15):** se implementan los ocho diseños de la investigación (A actual, B pestañas horizontales, C rail vertical, D resumen fijo + secciones plegables, E panel ancho de dos columnas redimensionable, F ficha completa, G densidad compacta, H secciones a medida + barra de comandos) y el usuario elige cuál usar. Un registro único de secciones alimenta todos; se revisa después de 3 y 3.1 porque cambian los datos. Maquetas: [`docs/02-research/right-panel-layouts/mocks.html`](docs/02-research/right-panel-layouts/mocks.html).

### Tareas

- [x] **«: done» sin nombre de fuente** junto a «Actualizar desde las fuentes» (visto en Windows y Linux el 2027-01-02; venía de antes). Era lo que dice el propio archivo, que no es una fuente: ya no tiene línea.
- [x] Investigar cómo lo resuelven otras apps (gestores de juegos, de medios e inspectores), inventariar el panel actual y proponer diseños con maquetas: [`docs/02-research/right-panel-layouts.md`](docs/02-research/right-panel-layouts.md), maquetas en [`docs/02-research/right-panel-layouts/mocks.html`](docs/02-research/right-panel-layouts/mocks.html).
- [x] Decidir con Miguel qué diseños se ofrecen: los ocho (2026-11-15).
- [ ] **Base común (primero):** registro único de secciones (id, título, icono, resumen de una línea, número o aviso, si tiene datos, bloque del que vendrá); todas las secciones actuales pasan a él sin cambiar lo que muestran; `data-panel-section` y `usePanelSection` funcionan en todos los diseños.
- [ ] **Elegir diseño:** desde el panel y desde Configuración, recordado entre sesiones, con la misma sección abierta al cambiar. Decidir el predeterminado (la investigación recomienda D).
- [ ] **A. Actual («Lista»):** el panel de hoy servido desde el registro, sin cambios visibles.
- [ ] **B. Pestañas horizontales:** resumen fijo y pestañas con su número (patrón Tabs del APG, ←/→, Inicio/Fin); qué hacer cuando no caben (desplazar la fila o «Más»).
- [ ] **C. Rail vertical:** columna de iconos con número o aviso, tooltip y nombre accesible, `aria-orientation="vertical"` con ↑/↓.
- [ ] **D. Resumen fijo + secciones plegables:** cabecera fija, barra de saltos que marca la sección visible, secciones plegables con resumen de una línea, plegado recordado por sección y opción «solo una abierta».
- [ ] **E. Panel ancho de dos columnas:** borde que se arrastra (`role="separator"` con ←/→), ancho guardado y paso a dos columnas por encima de ~560 px.
- [ ] **F. Ficha completa:** página u overlay en el área central con fondo, portada, pestañas y columnas; Escape vuelve con la selección intacta. Cobra sentido con los datos de 3 y 3.1.
- [ ] **G. Densidad compacta:** ajuste que vale para todos los diseños; una línea por sección que abre la sección.
- [ ] **H. Secciones a medida + barra de comandos:** mostrar, ocultar y reordenar (también con botones Subir/Bajar) con «Restablecer»; barra de comandos del panel (⌘K) con acciones y secciones.
- [ ] Arreglos que valen para cualquier diseño: no mostrar «.» ni «0 B» en juegos que son carpetas (Type X), y abrir el taller de arte al elegir un hueco en vez de tenerlo siempre abierto.
- [ ] Revisar diseños y secciones al terminar 3 y 3.1 (los datos cambian), y otra vez con 4, 5 y 6.

## 10. Refactor de todas las pantallas

> **Pedido por Miguel el 2027-01-01, con prioridad:** va antes que lo que tenía detrás, que bajó un puesto (varios equipos pasó de 10 a 11 y el MCP, de 11 a 12). No se empieza hasta que Miguel lo diga.

### Lo que pidió Miguel

1. Refactorizar **cada una de las pantallas**. Por qué: hay muchísimas funciones, muchas aportan valor y varias están desorganizadas.
2. Sobre todo la **pantalla principal** (la biblioteca) y la **de entrada** (Inicio).
3. **Configuración** está bien organizada, pero necesita mejoras.
4. Acercar la app a lo que se ofrece en la landing: las **animaciones** que ya se hicieron y demás quedarían genial dentro de la app, como bonus.
5. El **núcleo y el backend están bien**; aun así, conviene revisarlos y aplicar los distintos «alignments» que ya tenemos (entendido como las normas y criterios del proyecto; confirmarlo con Miguel al empezar).
6. Usar **varias skills y plugins** en el refactor, y cuidar que todo **funcione y se vea bien en distintos tamaños**.

### Tareas (propuesta, sin decidir)

- [ ] **Inventario antes de mover nada:** cada función de la app, desde dónde se llega hoy, cuántos pasos cuesta y si se encuentra. Ejemplo real: en la 0.6.6, Miguel no encontró desde dónde ver todas las imágenes de un juego; «Imágenes» está abajo en la barra lateral y la ficha del juego no lleva a ella.
- [ ] **Organización común:** qué va en la barra de arriba, en la lateral, en los menús y en la ficha, igual en todas las pantallas.
- [ ] Enseñar maquetas de varias opciones a Miguel y que elija antes de programar, empezando por la biblioteca y por Inicio.
- [ ] **Biblioteca** (pantalla principal): `LibraryScreen`.
- [ ] **Inicio** (pantalla de entrada): `StartScreen`.
- [ ] **Configuración**, mejoras sin cambiar su organización: `SettingsScreen`.
- [ ] **Organizar**, **Duplicados**, **Almacenamiento** y **Dispositivos**: `OrganizeScreen`, `DuplicatesScreen`, `StorageScreen`, `DeviceScreen`.
- [ ] **Imágenes**, **Colecciones**, la **ficha del juego** (con el bloque 9, sin hacerlo dos veces) y los diálogos: Rellenar, Trabajos, Integraciones y Comprobar la biblioteca.
- [ ] **Animaciones de la landing en la app:** elegir cuáles ayudan a entender una función o una espera. Sin frenar el trabajo, quietas con «reducir movimiento» y sin gastar cuando no se ven.
- [ ] **Distintos tamaños:** de la ventana mínima a una pantalla grande, en español e inglés, claro y oscuro, con letra grande y solo con teclado. Corregir de paso la barra que se corta a 900x600 en español (ver «Fallos conocidos»).
- [ ] **Núcleo y backend:** revisión contra las normas del proyecto, sin cambiar lo que hacen.
- [ ] Ninguna función se pierde: comparar el inventario de antes con el de después. Una pantalla por PR, probada en la ventana real.

Skills y plugins con los que se cuenta: `impeccable`, `frontend-design`, revisión de accesibilidad y `simplify` / revisión de código.

## 11. Una biblioteca en varios equipos de la red

> **Pedido y definido por Miguel el 2026-12-19.** No se empieza hasta que Miguel lo diga. **Dependencias:** necesita «Exportar / importar la biblioteca y su base de datos» (§3, la misma pieza que usan el cambio de principal y la adopción), el id estable de cada juego (§3, D12), y para la fase 2, mover juegos entre ubicaciones (§3.2). Lo completa el bloque 4: una consola conectada a cualquier equipo enlazado es un dispositivo de la biblioteca. Investigación con fuentes (Steam, RomM, Plex, Jellyfin, Roon, Kodi, Calibre, Lightroom, Playnite, LaunchBox, Syncthing, SQLite): [`docs/02-research/multi-computer-library.md`](docs/02-research/multi-computer-library.md).

Una persona con varios equipos en casa (Mac, Windows, Linux) gestiona **una sola biblioteca** por la red. Un Coverly es el **equipo principal** y guarda la base de datos; los demás son **equipos enlazados**: ven y gestionan la misma biblioteca y sus discos pasan a ser ubicaciones (una por disco, §3.2). Todo dentro de la red de casa, sin nube ni puertos abiertos a internet.

**Por qué un principal y no sincronizar:** nadie comparte el archivo de la base de datos entre equipos (Calibre y Lightroom lo prohíben, Playnite y LaunchBox no lo soportan, y SQLite recomienda dejarla en un equipo y que los demás le pidan los cambios). Sincronizar dos bibliotecas en las dos direcciones crea conflictos difíciles de explicar; el modelo que funciona es el de Roon, Plex o RomM: uno guarda, los demás piden.

**Nombres:** «Equipo principal / Main computer», «Equipo enlazado / Linked computer», «Ubicación de {equipo}», «Adoptar biblioteca / Adopt library», «Enlazar un equipo», «Puede cambiar la biblioteca / Solo ver». Nunca «servidor», «núcleo» ni «maestro».

### Fase 1: una biblioteca en varios equipos

- [ ] Identidad de cada instalación (par de claves). Anuncio en la red local (mDNS) y «Conectar por dirección» como alternativa.
- [ ] Enlazar con un código de un solo uso que caduca a los 5 minutos y un intercambio seguro de claves (PAKE), con un número de verificación a la vista. Solo el principal muestra el código. Lista de equipos enlazados, permisos y «Desenlazar».
- [ ] Conexión cifrada con certificados fijados al enlazar. Puerto fijo por defecto y configurable. Reglas de cortafuegos en los instaladores (Windows: solo redes privadas), las claves de red local de macOS 15+ y el aviso de mDNS en Linux.
- [ ] Equipo enlazado = cliente del principal: ve la biblioteca entera desde una copia local de solo lectura con cambios en vivo, y manda las órdenes al principal. Un aviso arriba: «Biblioteca de {equipo} · conectada».
- [ ] Ubicaciones remotas: la clave pasa a ser (equipo, UUID del volumen). «Equipo apagado» y «disco desconectado» son estados distintos, los dos en gris y en solo lectura.
- [ ] Trabajos remotos: rellenar arte, organizar y verificar se planean desde cualquier equipo y corren en el que tiene el disco, con progreso, pausa al momento, sin reanudar solos y con deshacer (las reglas de PR #70 y #72).
- [ ] Principal apagado: los equipos enlazados ven la biblioteca en solo lectura, con «La biblioteca está en {equipo}, que está apagado. Puedes mirar, pero no cambiar nada.»
- [ ] Cambiar el principal desde Ajustes › Equipos › «Hacer principal a este equipo»: comprobar (los dos encendidos, misma versión, sin trabajos), congelar el viejo y hacer copia completa sin claves, pasarla y verificarla, anunciar el nuevo con una época nueva, archivar la base de datos vieja sin abrirla. «Volver a hacer principal a {anterior}» mientras no haya cambios nuevos.
- [ ] Principal roto: «El equipo principal no volverá» en un enlazado, desde una copia de seguridad (o la copia local, confirmando y mostrando de cuándo es), con época nueva. Si el viejo vuelve, ve uno más nuevo, deja de hacer de principal y ofrece adoptar lo que tenga de más.
- [ ] El principal manda su última copia de seguridad a cada equipo enlazado (sin claves, mostrando cuánto ocupa).
- [ ] La misma versión de Coverly en todos los equipos; si no coincide, se dice cuál actualizar.
- [ ] Las claves y licencias de consola (`prod.keys`, `title.keys`, `.rap`, zRIF, `.tik`, `keys.txt`…) nunca viajan por la red; las cuentas y claves de API (SteamGridDB, ScreenScraper…) se quedan en el principal y no se copian a los enlazados.

### Fase 2

- [ ] Adoptar la biblioteca de otro equipo, una sola vez:
  - vista previa antes de nada: juegos nuevos, juegos que ya están (con dónde está cada copia) y conflictos;
  - el mismo juego se reconoce por su contenido (hash, serial o title ID), nunca por el nombre; el mismo juego en dos equipos es un juego con dos copias, no un duplicado que borrar; los ids de la otra biblioteca se guardan como alias;
  - lo editado a mano gana a lo descargado; si los dos lo editaron, gana el principal y el otro valor queda en el historial, con una pantalla de revisión antes de aplicar;
  - colecciones: se juntan por nombre; una inteligente con otras reglas entra como «{nombre} ({equipo})»;
  - estado del jugador: jugado si lo está en cualquiera, el mayor tiempo de juego, y la valoración del principal si difiere;
  - los archivos no se mueven: los discos del otro equipo pasan a ser ubicaciones;
  - copia de seguridad antes y «Deshacer adopción», que deja la otra biblioteca intacta (solo se leyó).
- [ ] Copiar o mover juegos entre equipos (amplía mover entre ubicaciones de §3.2): espacio comprobado antes, cada archivo verificado por hash, se puede reanudar y deshacer.
- [ ] Coverly en segundo plano para compartir los discos de un equipo sin abrir la app, con un icono visible mientras está activo.
- [ ] La pantalla «Almacenamiento» (§3.2) agrupa las ubicaciones por equipo.

### Más adelante

- [ ] Una consola o SD conectada a cualquier equipo enlazado aparece como dispositivo de la biblioteca y se sincroniza desde cualquiera (bloque 4).
- [ ] Encender por red (Wake-on-LAN) el equipo que tiene un disco que hace falta.
- [ ] Cambios pequeños sin el principal (favoritos, colecciones), en cola hasta que vuelva.
- [ ] Transporte QUIC para copias más rápidas.

### Decisiones de Miguel (2026-12-19, todas las opciones por defecto)

1. Con el principal apagado, los demás solo miran: no se cambia nada.
2. Solo el principal enlaza equipos nuevos, que empiezan en «Solo ver»; Miguel les da «Puede cambiar la biblioteca».
3. Un equipo con «Puede cambiar» puede borrar o mover archivos de otro equipo, siempre a la papelera de ese equipo, registrado y con deshacer.
4. Claves y licencias dentro de la carpeta de un juego que se mueve entre equipos: se saltan y se avisa; nunca viajan por la red. Revisión legal pendiente, junto a la del §2.
5. Coverly en segundo plano al iniciar sesión: apagado; se propone al enlazar.
6. Ascender un enlazado con su copia local si el principal murió: sí, solo confirmando y mostrando de cuándo es; mejor una copia de seguridad real si existe.
7. El principal manda su última copia de seguridad a los enlazados, sin claves.
8. Al adoptar: lo manual gana; si los dos son manuales, gana el principal y el otro queda en el historial, con revisión antes.
9. Dos bibliotecas separadas en la misma red: se permiten, pero primero se ofrece «Unirse» o «Adoptar».
10. No se escucha en redes que Windows marca como públicas; se explica cómo marcarla como privada.
11. Enlazar con código de un solo uso e intercambio seguro de claves, con número de verificación a la vista.
12. Móviles y tabletas como cliente: fuera de este item; el protocolo lleva versión para poder añadirlos.
13. Puerto fijo por defecto y configurable.

### Orden

1. Exportar e importar la biblioteca (§3). 2. Identidad y enlazar. 3. Cliente de solo lectura. 4. Ubicaciones remotas. 5. Trabajos remotos. 6. Cambiar el principal y recuperarse de uno roto. 7. Fase 2: adoptar, mover entre equipos (después de §3.2), segundo plano. 8. Bloque 4 en equipos enlazados y Wake-on-LAN.

## 12. Un MCP de Coverly con todas sus herramientas

> **Pedido por Miguel el 2027-01-01:** «Coverly ROMs MCP de todas sus tools». No se empieza hasta que Miguel lo diga. El pedido es ese; lo de abajo es una propuesta para cuando toque, sin decidir.

Que un asistente de IA compatible con MCP (Model Context Protocol) pueda usar Coverly en este equipo: preguntar por la biblioteca y pedirle trabajos, con las mismas reglas que la app y la línea de comandos.

### Propuesta

- [ ] Servidor MCP local, arrancado por el propio asistente (por ejemplo `coverly mcp`, por entrada y salida estándar), sin puertos abiertos ni nube. Usa el mismo núcleo que la app y la CLI, sin repetir la lógica.
- [ ] **Todas las herramientas de Coverly**, una por cada cosa que hoy se puede hacer: biblioteca y búsqueda, auditoría, rellenar arte, portadas mal puestas, organizar, duplicados, colecciones, imágenes, catálogos, perfiles y sistemas, integraciones (solo su estado), dispositivos, historial y deshacer, y actualizaciones.
- [ ] Una lista que compare las herramientas con los comandos de la CLI y las acciones de la app, y una prueba que falle si se añade algo y se olvida en el MCP.
- [ ] Leer no pide nada. Lo que escribe se simula primero y devuelve el plan; aplicarlo es otra llamada que nombra ese plan, y queda en el historial con su deshacer.
- [ ] Herramientas marcadas como de solo lectura o que cambian archivos, para que el asistente pida permiso donde toca.
- [ ] Trabajos largos con progreso, cancelar y reanudar; respuestas por páginas en bibliotecas de miles de juegos.
- [ ] Nunca devuelve claves ni contraseñas de las integraciones, ni lee claves o licencias de consola.
- [ ] Los nombres de archivo y los metadatos descargados se entregan como datos, no como instrucciones para el asistente.
- [ ] Guía en español e inglés para conectarlo, y su sitio en la app, el README y la web.

### Por decidir con Miguel

1. Si puede aplicar cambios desde la primera versión o empieza solo leyendo y simulando.
2. Si se enciende desde Ajustes, apagado de fábrica, o basta con configurarlo en el asistente.
3. Qué hacer si la app está abierta con un trabajo en marcha.
4. Su sitio en el orden: las herramientas de dispositivos esperan al bloque 4.
