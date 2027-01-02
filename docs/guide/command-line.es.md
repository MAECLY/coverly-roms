# Línea de comandos

[Coverly ROMs](../../README.es.md) › Línea de comandos · **Español** · [English](command-line.md)

`coverly` es la misma lógica que la app, para la terminal. Como la app, no
escribe nada salvo que pases `--apply`.

| Orden          | Qué hace                                                                                                       |
| -------------- | -------------------------------------------------------------------------------------------------------------- |
| `audit`        | Informa de qué ROMs no tienen portada, captura o título (solo lectura)                                         |
| `catalog`      | Gestiona los catálogos opcionales de Switch y GameTDB (`switch` o `gametdb`, y `status`, `update`, `remove`)                     |
| `fill`         | Rellena las imágenes que faltan desde las fuentes activas (simulación salvo con `--apply`)                     |
| `integrations` | Lista, prueba, guarda u olvida las cuentas y claves de servicios en línea (`list`, `test`, `set`, `forget`)    |
| `library`      | La biblioteca de este ordenador: crearla, gestionar sus ubicaciones, leerlas e importar en ella (copia salvo `--move`) |
| `organize`     | Reparte un montón de ROMs sueltas en una carpeta por sistema (simulación salvo con `--apply`)                  |
| `dedupe`       | Encuentra el mismo juego guardado dos veces en un sistema y aparta las copias (simulación salvo con `--apply`) |
| `profiles`     | Lista los perfiles de formato, de serie y propios                                                              |
| `systems`      | Lista los sistemas conocidos y sus nombres de carpeta                                                          |
| `undo`         | Deshace el último trabajo (relleno, organización o duplicados), o el que indiques con `--job`                  |
| `update`       | Comprueba si hay un `coverly` más nuevo, o lo instala (verificado con minisign)                                |

La ayuda de `coverly` está en inglés; la tabla traduce su descripción.

```bash
coverly audit /Volumes/SD --missing-only --format csv --output informe.csv
coverly fill /Volumes/SD                      # simulación: el plan, sin escribir nada
coverly fill /Volumes/SD --apply --auto-only --system gba,snes --media cover
coverly fill /Volumes/SD --sources libretro,steamgriddb --strategy popularity
coverly organize ~/Downloads/roms             # simulación: propuesta por sistema
coverly organize ~/Downloads/roms --target /Volumes/SD --copy --apply
coverly dedupe /Volumes/SD                    # simulación: qué copia se queda y adónde van las demás
coverly dedupe /Volumes/SD --apply            # las aparta en /Volumes/SD/_Duplicados
coverly dedupe /Volumes/SD --apply --trash    # o las manda a la Papelera
coverly catalog switch update                 # descarga el catálogo opcional de nombres de Switch
coverly catalog gametdb update                # las listas de GameTDB, una cada 30 segundos; GameTDB debe estar activado en Configuración
coverly fill /Volumes/SD --profile esde --media background,box-3d,physical   # cualquiera de los tipos de arte que guarde el formato
coverly integrations list                     # qué servicios están activos y qué claves hay guardadas
coverly integrations set steamgriddb          # guarda una clave, escrita en un aviso oculto
coverly integrations test steamgriddb         # una petición con la clave guardada
coverly library create --name "Mi biblioteca" --location ~/ROMs
coverly library status                        # la biblioteca, sus carpetas y las últimas importaciones
coverly library scan                          # vuelve a leer las carpetas conectadas (solo lectura)
coverly library import /Volumes/SD            # simulación: qué se copiaría
coverly library import /Volumes/SD --apply    # lo copia; el origen no se toca
coverly library game show --location ID --path "gba/Game (USA).gba"   # la ficha, cada dato con su fuente
coverly library game edit --game GAME_ID --field developer --value "Estudio" # tu valor manda
coverly library game edit --game GAME_ID --field developer --revert          # vuelve a la fuente
coverly library game ids --game GAME_ID --set wikidata=Q42                   # corrige un id externo
coverly library game refresh --game GAME_ID --offline                        # vuelve a reunir con datos locales
coverly library collection create "De bolsillo"               # una colección manual
coverly library collection add "De bolsillo" --location ID --path "gb/Tetris (World).gb"
coverly library collection add @favorites --game GAME_ID      # @favorites y @hidden vienen de serie
coverly library collection create "SNES" --rule '{"v":1,"all":[{"field":"system","in":["snes"]}]}'
coverly library collection show "De bolsillo"                 # sus juegos, en su orden
coverly library collection export "De bolsillo" --format esde --out ~/Desktop --rom-path /userdata/roms   # un archivo que ya existe se conserva; --force lo sustituye
coverly library collection delete "De bolsillo" --yes         # sin --yes pregunta antes; imprime un id para deshacer
coverly library collection undo 42                            # deshace el cambio con ese id
coverly library collection import --format retroarch ~/Desktop/De\ bolsillo.lpl          # vista previa: no escribe nada
coverly library collection import --format retroarch ~/Desktop/De\ bolsillo.lpl --apply  # la importa
coverly library game tag --game GAME_ID --add "Con Ana" --remove "Difícil"   # etiquetas libres; un nombre nuevo crea la etiqueta
coverly library game state --game GAME_ID --status completed --rating 5 --play-time 12:30 --last-played 2026-12-01
coverly library game state --game GAME_ID --revert play-time              # vuelve a lo que decía RetroArch o ES-DE
coverly library game variants --game GAME_ID --set hack,translation      # corrige las etiquetas; --none o --revert
coverly library tag list                                      # todas las etiquetas y cuántos juegos llevan cada una
coverly library tag rename "Con Ana" "Con Ana y Leo"          # imprime un id para deshacer
coverly library tag delete "Difícil" --yes                    # sin --yes pregunta antes
coverly library tag undo 7
coverly library play import ~/RetroArch/playlists/logs --from retroarch-logs   # simulación: no escribe nada
coverly library play import ~/ES-DE/gamelists --from esde --apply              # lo importa; los archivos solo se leen
coverly library play undo 3
coverly library check                                         # compara cada juego con los DAT (los juegos solo se leen)
coverly library check --location ID --offline                 # una ubicación, con los catálogos que ya están en el equipo
coverly library check --ra                                    # busca además cada juego en RetroAchievements (con tu cuenta)
coverly library game integrity --game GAME_ID                 # la última comprobación de un juego: good, bad o unknown, y por qué
coverly library game achievements --game GAME_ID --refresh    # sus logros y los tuyos, pedidos otra vez
coverly library export ~/Desktop/mi-biblioteca                # escribe mi-biblioteca.coverly-library; --no-art para un archivo pequeño
coverly library import ~/Desktop/mi-biblioteca.coverly-library   # vista previa: qué lleva y dónde están sus ubicaciones
coverly library import ~/Desktop/mi-biblioteca.coverly-library --apply   # en una biblioteca nueva o vacía
coverly library storage                                       # lo que ocupa cada ubicación; --by system o --by game para más detalle
coverly library storage --by game --system switch --limit 20  # los 20 juegos de Switch más grandes, con su id
coverly library move --game GAME_ID --to UBICACION            # simulación: qué se movería y si cabe
coverly library move --from UBICACION --system ps3 --to UBICACION --apply   # copia, comprueba y luego borra el original
coverly library reclaim                                       # simulación: actualizaciones viejas y demos de juegos que tienes
coverly library reclaim --updates --trash --apply             # manda las actualizaciones viejas a la papelera
coverly library location main ID                              # los juegos nuevos van aquí
coverly library location rule set ps3 ID                      # pero los de PS3 nuevos van allí
coverly library location verify ID                            # qué falta o cambió (código de salida 1 si hay algo)
coverly dedupe --library                                      # duplicados de todas las ubicaciones conectadas, en un plan
coverly audit --library --format csv --output auditoria.csv   # todas las ubicaciones conectadas en un archivo, con la columna `location`
coverly device add /Volumes/TARJETA --name "Mi Anbernic"       # una tarjeta o carpeta de una consola; añadirla no escribe nada en ella
coverly device list                                           # tus dispositivos, conectados o no
coverly device compare ID                                     # lo lee y muestra sus juegos junto a los de la biblioteca
coverly device compare ID --status only-library               # lo que no tiene
coverly device compare ID --check --system gba                # lee enteros, en los dos sitios, los juegos que están en ambos y los que quizá tenga tu biblioteca
coverly device pair ID GAME_ID GAME_ID_BIBLIOTECA             # estos dos son el mismo juego
coverly device pick ID --system gba                           # elige qué va en él y mira si cabe; no se copia nada
coverly device pick ID --collection "Para el tren"             # sigue una colección: van sus juegos, también los que entren después
coverly device pick ID --search zelda --keep-theirs            # si tiene otra versión, se queda esa; con --both, las dos
coverly device sync ID                                        # lo lee y enseña qué escribiría una copia; no se copia nada
coverly device sync ID --apply --yes-this-card                # lo copia, con sus carátulas: solo archivos nuevos, sin cambiar ni borrar nada de allí
coverly device remove ID --game roms/gba/Juego.gba            # enseña qué borraría y qué guardaría quitar un juego; --apply lo hace
coverly device change ID --game roms/gba/Juego.zip            # lo mismo, para tener la versión de la biblioteca en vez de la de allí
coverly device import ID                                      # enseña los juegos que solo tiene el dispositivo; --all --apply los trae a la biblioteca
coverly device sync ID --both-ways                            # en los dos sentidos: qué iría, qué vendría y qué necesita respuesta
coverly device kept                                           # qué guarda este ordenador de los juegos que salieron de una tarjeta
coverly device missing ID --take updates,dlc                  # elige las actualizaciones y los DLC que les faltan a sus juegos
coverly device rules ID --skip dlc                            # qué va con cada juego; con --system o --game, con esos
coverly device rules ID --system ps2 --games no                # los juegos de PS2 no van, salvo los elegidos uno a uno
coverly device template apply ID small-card                   # empieza con una plantilla; también minimal, full o la tuya
coverly undo --list
coverly undo                                  # deshace el último trabajo
```

### Opciones útiles

**`fill`:** `--media cover,cover-wide,cover-square,background,logo,icon,screenshot,title,marquee,box-back,box-spine,box-3d,physical,bezel`,
`--profile ID|auto`, `--regions rom,world,usa,europe,japan`,
`--match hash-then-name|hash-only|name-only`, `--scope missing|all` (`all`
necesita `--overwrite backup`), `--concurrency 1-6`, `--refresh` (ignora los
candidatos e índices en caché), `--report table|json`, `--output ARCHIVO`. Lo que
se quedó sin buscar, porque una fuente no respondía o le falta la clave, se
cuenta aparte de lo que no tiene arte. Código de salida 5: no se pudo preguntar a
ninguna fuente y no se rellenó nada.

**`organize`:** `--layout PERFIL`, `--target CARPETA`, `--flat`,
`--copy`/`--move`, `--names keep|catalogue`, `--assign ARCHIVO=SISTEMA`
(repetible), `--resume TRABAJO`, `--include-review`, `--offline`,
`--no-external-tools` (no usa unrar, 7-Zip ni bsdtar),
`--duplicates set-aside|report|off` (copias que ya están en la biblioteca),
`--yes-large` (confirma un trabajo que escribe 10 GB o más), `--skip-large`
(deja esos elementos donde están), `--game-folders`/`--no-game-folders`
(en esta ejecución, cada juego moderno en su carpeta con `Updates/` y `DLC/`,
o todo suelto; por defecto, lo que diga el perfil),
`--emulator SISTEMA=EMULADOR|none` (repetible; ordena un sistema como lo
espera ese emulador, por ejemplo `ps4=shadps4`), `--emulator-data
EMULADOR=CARPETA` (repetible, ruta absoluta; dónde guarda ese emulador sus
trucos, parches y mods).

**`catalog switch`:** `status`, `update`, `remove`, `--data-dir CARPETA`.

**`catalog gametdb`:** `status`, `update`, `remove`, `--cache-dir CARPETA`.
`update` se niega (código de salida 2) si GameTDB está apagado en Configuración.

**`library game show`:** enseña también los ID leídos del juego y el origen de
cada imagen que escribió Coverly, y avisa si la imagen ha cambiado o ya no está;
con `--json`, `ids` y `art_origins` (su `state` es `current`, `changed`,
`missing` o `unknown`). «On» y «Maybe on» dicen qué dispositivos lo
tienen; `--cache-dir DIR` es para los catálogos de nombres con que se comparan.

**`device all`:** la biblioteca y todos los dispositivos en una tabla, según la
última lectura y sin las tarjetas. `--in DISPOSITIVO`, `--nowhere` (en ninguno),
`--only-on-devices` o `--different`, con `--system`, `--search`, `--limit` y
`--json`. Lo que no se leyó entero nunca sale como `not-there`, y cada filtro
dice lo que no puede saber. `--nowhere` habla solo de los dispositivos leídos.
En `--json`, `not_known` tiene los dispositivos cuya lista puede no estar
completa: `never_read`, `maybe` (juegos de la biblioteca que pueden estar allí) y
`unsettled` (juegos del dispositivo que la biblioteca puede tener, y que
`--only-on-devices` no muestra). Cada dispositivo lleva también `skipped_links` y
`unknown_folders`, que no se leyeron: lo que hay dentro puede salir como
`not-there`.

**`device add`:** `--profile ID` si no se sabe qué usa la consola,
`--folder SISTEMA=NOMBRE` (repetible), `--not-same`/`--is-copy` para una
tarjeta que se parece a otra ya añadida, `--other-folder` si solo se parece a
la biblioteca. **`device compare`:** `--stored` (la última lectura, sin la
tarjeta), `--fresh` (lee otra vez todos los archivos),
`--same-as ID`/`--not-same` (qué tarjeta es, para este comando),
`--accept-missing` (faltan muchos juegos, y es correcto), `--json`.
**`device set`**, **`split`** y **`forget`** corrigen un dispositivo, separan
dos juegos y olvidan un dispositivo; no se toca ninguno de sus archivos. Uno
con un trabajo a medias no se olvida: antes hay que terminarlo o deshacerlo.
`set --emulator SISTEMA=ID` dice qué emulador abre un sistema en él: sin eso,
puede que Coverly no sepa si sus actualizaciones y DLC pueden ir.

**`device pick`:** `--game ID` (repetible), o `--system` y `--search` (juntos,
los juegos que cumplen los dos); `--no` para no llevarlos más,
`--updates latest|all|none`, `--dlc all|none`, `--art yes|no`,
`--item RUTA=yes|no` para una actualización, un DLC o un mod de un juego, `--json`.
Dice cuántos juegos se copiarán, cuántos esperan una decisión porque en el
dispositivo hay otra versión u otro formato, y qué actualizaciones y DLC se
quedan en la biblioteca, y por qué. Una actualización sin su juego solo se
elige con `--game`.
`--collection NOMBRE` hace que el dispositivo siga una colección de la
biblioteca: van sus juegos, y también los que entren después. Un juego que sale
de ella deja de estar elegido, y no se quita nada del dispositivo. Con `--no`
deja de seguirla. No admite `--updates`, `--dlc`, `--art` ni `--item`: lo que
va con sus juegos se dice con `device rules`.
`--keep-theirs` y `--both` contestan a los juegos que esperan una decisión: se
queda la versión que hay en el dispositivo, o la tuya se copia a su lado. Solo
pueden estar las dos si se llaman distinto y se sabe que no son el mismo juego
(`device compare --check`).
**`device sync`:** lee el dispositivo y enseña cada archivo que escribiría una
copia y cada juego elegido que se quedaría fuera, con el motivo: un formato que
la consola no muestra, un sistema sin carpeta, un archivo demasiado grande para
la tarjeta, un nombre ocupado, un disco al que le falta una pista, un juego que
quitaste allí… `--same-as
ID`/`--not-same`, `--accept-missing` y `--json`.
`--apply` los copia, vuelve a leer lo que escribió, y nunca cambia ni borra un
archivo de la tarjeta. Si la tarjeta no demuestra cuál es, no se escribe nada:
la orden la enseña y termina, y `--yes-this-card` dice que es esa, solo para esa
orden. `--large` permite una copia muy grande. Una copia que se paró sigue con
`--apply --resume ID_TRABAJO`, también si el sistema conecta la tarjeta con otro
nombre, y se deshace con `coverly undo --job ID_TRABAJO
--yes-this-card`: un juego que cambió en la tarjeta, o que la biblioteca ya no
tiene, se queda. Si Coverly no puede saber qué tarjeta es, como con menos de
tres archivos conocidos, las dos órdenes necesitan también `--same-as
ID_DISPOSITIVO`. Si la tarjeta no parece la de esa copia, `--only-what-matches`
deshace solo lo que haya de ella. `coverly undo` a secas nunca elige una copia a
un dispositivo. Termina con 1 si algo no se copió, y con 3 si el dispositivo no
está.
Las carátulas van con los juegos, donde la consola las busca, y también las
demás imágenes que ella muestra y tu biblioteca tiene. Una que ya está en la
tarjeta se queda, y no se descarga ninguna. `--missing-covers` copia también las
de los juegos que ya estaban allí, o cuya carátula quitaste en la consola. Batocera
y Knulli solo enseñan las que diga su lista de juegos (`gamelist.xml`), así que
Coverly añade ahí los juegos: antes guarda una copia de la lista en este
ordenador, y no cambia nada de lo que dice. Si la consola se apagó de golpe, esa
lista se queda como está y esos juegos van sin carátula: enciéndela y apágala
desde su menú antes de copiar. Si la consola las guarda en su
memoria, Coverly lo dice.
**`device remove`** y **`device change`:** `--game` es la ruta del juego en la
tarjeta, o su id (se puede repetir). Sin `--apply` solo enseñan qué se
borraría, qué se queda y qué guardaría este ordenador. Un juego que la
biblioteca no tiene con seguridad, o que está en un disco sin conectar, se copia
antes a este ordenador, y no se borra nada de la tarjeta hasta haber releído esa
copia. Las partidas, las licencias, las claves, los archivos de BIOS y los que
Coverly no conoce se quedan. Un juego que es una carpeta con archivos así se
queda entero; `device remove --only-known` quita solo los que Coverly conoce.
`change` necesita saber que son dos versiones, o dos formatos, del mismo juego:
si no lo sabe, prueba con `device compare --check`. Si caben las dos, la vieja
se queda hasta que la nueva está entera; si no, la vieja sale antes, y vuelve si
la copia falla. Las dos órdenes necesitan `--yes-this-card` igual que `sync`,
siguen con `device sync ID --apply --resume ID_TRABAJO` y se deshacen con
`coverly undo --job ID_TRABAJO --yes-this-card`. Terminan con 1 si algún juego
se quedó como estaba, y con 3 si el dispositivo no está.
**`device import`:** copia juegos del dispositivo a tu biblioteca. En el
dispositivo no cambia nada y en la biblioteca no se sustituye nada. Sin `--apply`
solo los muestra. `--game` es la ruta de un juego en la tarjeta, o su id (se puede
repetir), y `--all` son todos los que solo tiene el dispositivo.
`--also-incomplete` trae los que parecen incompletos, y `--other-name JUEGO`
añade el nombre del dispositivo a uno cuyo nombre ya está ocupado. Partidas,
licencias, claves y BIOS se quedan en el dispositivo, y las carátulas no vienen.
Un juego con archivos en su carpeta que Coverly no conoce también se queda, y dice
cuántos son: quizá no funcione sin ellos. Si la biblioteca quizá tiene un juego,
`device compare --check` lee los dos y lo dice. Si se detiene, sigue con `--apply
--resume ID_TRABAJO`, y se deshace con `coverly undo --job ID_TRABAJO`, también si
el sistema conecta la tarjeta o el disco de la biblioteca con otro nombre: hace
falta la tarjeta, y un juego sin otra copia se queda. Lista los juegos que no
vinieron, y acaba con 1 si hay alguno. Los que la biblioteca ya tiene, también en
otro formato, salen en la lista pero no cuentan. Acaba con 0 si no había nada que
traer, y con 3 si el dispositivo no está.
**`device sync --both-ways`:** copia lo que elegiste y después trae lo que digan
tus respuestas. Sin respuestas enseña en qué no coinciden los dos lados, y cada
juego se queda como está. `--answer only-device=bring` es para todos los de un
tipo, y `--answer-game JUEGO=leave` para uno. Los de un tipo que no pueden venir
salen con el motivo, y los demás vienen. Si la copia se detiene, no se trae
nada. Sustituir y quitar juegos no se hace aquí: muestra la orden que lo hace.
**`device kept`:** las copias que hacen falta para deshacer. `--empty --apply`
las borra para siempre, menos las que no tienen otra copia: esas necesitan
también `--also-only-copies`. `--job ID_TRABAJO` para algunas.
**`device missing`:** sin `--take` solo los muestra, también lo que ya
está elegido; `--game ID` para algunos.
**`device rules`:** sin opciones enseña qué va y quién lo dijo;
`--prefer-ra yes|no` (de varias versiones, la que tu biblioteca sabe que es
compatible con RetroAchievements; apagado hasta que lo digas);
`--games all|chosen` (toda la biblioteca, o lo que elijas), `--take`, `--skip`
e `--inherit` (vuelve a lo que diga el dispositivo) con `updates`,
`updates=all`, `dlc`, `demo`, `cheats`, `art` o `extras:manuals`.
`--game ID` enseña también los mods de un juego que van a su lado (parches de
traducción y música MSU-1). Ninguno va hasta que lo digas con `device pick ID
--game JUEGO --item "Mods/ARCHIVO=yes"`, y de los parches de un juego solo va
uno: el emulador lo aplica solo, así que allí ya no arranca el original.
`--system ID` lo dice para los juegos de un sistema: con `--games no` no van, ni
por una colección, salvo los que elijas uno a uno; `--games inherit` lo quita.
Lo del juego manda sobre lo de su sistema, y lo del sistema sobre lo del
dispositivo.
**`device template`:** `list` enseña las tres de Coverly y las tuyas.
`apply ID NOMBRE` copia al momento en el dispositivo lo que dice de las
actualizaciones, los DLC, las imágenes y las demos, y cuenta qué cambió;
después nada los une. Lo que digan aparte los sistemas, los juegos y los
archivos sueltos se queda, salvo con `--drop-exceptions`. `small-card` deja
fuera los DLC y las demos, y lleva todas las imágenes que muestra la consola, no
solo la carátula. `save ID NOMBRE` guarda lo que el dispositivo dice ahora, y
`delete NOMBRE` olvida una tuya. Los juegos que elegiste son los mismos; si cambia lo
de las demos, irán con su juego o dejarán de ir.
`pick`, `missing`, `rules` y `template` solo cambian la lista de Coverly. Lo que digas de
trucos y extras se guarda, pero todavía no se copian.

**`dedupe`:** `--system gb,psx`, `--level exact,format,version`,
`--one-game-one-rom`, `--keep RUTA` (esta copia se queda; repetible),
`--keep-rules has_save,verified,…`, `--reset-choices`, `--quarantine CARPETA`,
`--trash`, `--resume TRABAJO`, `--offline`, `--no-external-tools`,
`--report table|json`, `--output ARCHIVO`.

**`library`:** `--library-dir CARPETA` (la carpeta de la base de datos; por
defecto, la de la app, `<carpeta de datos>/library`), y después `create --name
NOMBRE --location CARPETA [--location CARPETA…] [--layout PERFIL]` (la primera
ubicación es la principal; no se escribe nada en ellas), `list`, `status
[--json]`, `location list|add CARPETA|remove ID|update-path ID CARPETA`, `scan
[--location ID]` e `import ORIGEN [--location ID] [--move] [--apply]
[--duplicates set-aside|report|off] [--offline] [--data-dir CARPETA]
[--cache-dir CARPETA]`. `update-path` mueve de una vez una ubicación cuya unidad
no se encuentra por su identidad (no se permite mientras está conectada).
Importar copia por defecto; los juegos que ya están en la biblioteca solo se
informan. Se deshace con `coverly undo --job TRABAJO`; `coverly organize
--resume TRABAJO [--library-dir CARPETA]` continúa una importación en pausa y la
anota en la biblioteca. Las formas de la tanda A, `--root` y `add-root`, siguen
funcionando. Códigos de salida: 0 bien, 1 fallo, 2 uso incorrecto, 3 la
ubicación no está conectada o está en dos discos iguales. `location add` no
admite una segunda carpeta de un disco que ya tiene ubicación (impórtala en
ella). `location remove` nunca toca archivos; si la ubicación tiene juegos pide
`--forget-games`, que olvida sus etiquetas, estado, colecciones y logros después
de guardar una copia de la base de datos.

**`library storage`:** `--by location|system|game`, `--system ID` (repetible),
`--location ID`, `--sort size|title`, `--limit N`, `--json`. Varios nombres de un
mismo archivo (enlaces duros) cuentan una vez en macOS y Linux; en Windows cuenta
cada uno.

**`library move`:** `--game ID` (repetible) o `--from ID` con `--system ID`,
`--to ID`, `--apply`, `--yes-large`, `--skip-large`, `--resume TRABAJO`,
`--json`. Un juego se queda donde está, con el motivo, si ya hay algo en su sitio
de la otra ubicación o si lleva dentro un archivo de licencia.

**`library reclaim`:** `--updates`, `--demos`, `--location ID`, `--trash`,
`--apply`, `--json`. Una actualización es vieja solo en Switch, 3DS y Wii U,
cuando hay otra más nueva del mismo juego al lado y se pueden comparar las
versiones de todos sus nombres. Sin `--trash` los archivos se apartan en el mismo
disco: el espacio vuelve cuando borras esa carpeta.

**`library check`:** `--game ID` (repetible), `--location ID`,
`--no-integrity` (solo con `--ra`), `--ra`, `--offline` (ninguna petición),
`--json`, `--cache-dir CARPETA`. Lee cada archivo una vez y no escribe nada en
tus ubicaciones. De un juego en zip se comprueba el archivo que lleva dentro.
**Good** (correcto): todos los archivos coinciden con un mismo juego del
catálogo. **Bad** (defectuoso): el nombre dice un juego y el contenido es otro,
el nombre lo marca como mal volcado, o falta un archivo. **Unknown** (desconocido): todo lo demás, con el motivo; si el catálogo solo lleva la primera
pista de un disco, se compara esa pista y el resto queda sin demostrar. La
segunda vez solo se lee lo que cambió. Cada catálogo se descarga una vez por
sistema.

**`library export ARCHIVO`:** `--no-art`, `--devices`, `--force` (reemplaza el
archivo), `--json`. El archivo lleva la base de datos de la biblioteca (juegos, fichas,
colecciones, etiquetas, estado del jugador, comprobaciones, logros) y el arte
que elegiste. Nunca lleva juegos, claves ni licencias de consola, ni las cuentas
y claves de tus servicios. Con `--devices` lleva también tus dispositivos: sus
nombres, sus juegos y lo que elegiste para ellos, y de ninguno un número de serie
ni una ruta de este ordenador. **`library import ARCHIVO.coverly-library`:** vista
previa salvo con `--apply`; `--json`. Solo en una biblioteca nueva o vacía:
exporta antes si la tuya tiene juegos. Cada ubicación se reconoce por su unidad,
o por su nombre y una muestra de sus archivos; las demás quedan sin conectar
hasta que actualices su ruta. La biblioteca que había se guarda junto a la nueva
como `library.sqlite3.replaced-…`; para volver a ella, cierra Coverly y cambia
el nombre de ese archivo a `library.sqlite3`. Los dispositivos de esa biblioteca
se apartan con ella. De los que llegan, Coverly pregunta cuál es cada tarjeta
cuando la conectas: responde con `--same-as`, como te dice.

**`undo`:** `--list`, `--job ID`, `--include-later` (con `--job`: deshace
también los trabajos posteriores que tocaron la misma carpeta, del más nuevo al
más antiguo).

**`integrations`:** `list [--json]`, `test ID [--json]`, `set ID [--field
user|password|api-key] [--from-env VARIABLE]`, `forget ID [--yes]`. `set` nunca
recibe el secreto como argumento: lo lee de stdin (sin eco si lo escribes) o
de la variable que indique `--from-env`. Ninguna salida muestra un valor, solo
`set` o `not set`. Códigos de salida: 0 bien, 1 la prueba falló (clave
incorrecta, falta, servicio caído) o el llavero lo rechazó, 2 uso incorrecto,
5 sin red o límite de peticiones.

**Variables de entorno:** `COVERLY_SGDB_KEY` (clave de SteamGridDB),
`COVERLY_SS_USER` y `COVERLY_SS_PASSWORD` (cuenta de ScreenScraper, para
`organize`), `COVERLY_RA_USER` y `COVERLY_RA_KEY` (RetroAchievements). Si la variable está definida, manda; si no, la CLI usa la clave
que la app guardó en el llavero del sistema, y solo hacia la dirección del
propio servicio (nunca con `--steamgriddb-url` ni otro destino propio).
`COVERLY_NO_KEYCHAIN=1` desactiva el llavero.

`coverly <orden> --help` lista todas las opciones.
