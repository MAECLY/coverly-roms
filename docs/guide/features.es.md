# Funciones

[Coverly ROMs](../../README.es.md) › Funciones · **Español** · [English](features.md)

## El problema

El firmware de fábrica de muchas consolas portátiles enseña una ficha vacía
cuando un juego no tiene portada. En una tarjeta con unos miles de ROMs, son
muchas fichas vacías. Las herramientas que lo arreglan funcionan solo en
Windows, piden montarlas a mano o van mejor con una cuenta de ScreenScraper.
Coverly ROMs es la opción segura en los tres sistemas de escritorio: sin
cuenta, con una simulación antes de escribir nada y con deshacer después.

Coverly ROMs no incluye ROMs, BIOS ni imágenes de juegos.

## Qué hace

**Auditar, solo lectura.** Abre una carpeta o una tarjeta SD y Coverly lista
cada sistema, cada ROM (los juegos de varios archivos, como `.cue`/`.bin`,
`.m3u` y `.gdi`, cuentan una vez) y qué imágenes tiene cada uno: portada,
captura, pantalla de título. Exporta el informe a CSV o JSON.

**Rellenar los huecos de una vez.** Cada ROM se identifica por su huella (CRC32,
MD5 y SHA1 contra libretro-database) y, si no, por su nombre, traduciendo los
nombres cortos de arcade. Cuando encajan varias imágenes, una estrategia elige
una: **Región de la ROM** (la de serie, con el orden de regiones
`rom,world,usa,europe,japan`), **Prioridad de fuentes** (el orden que les das) o
**Popularidad** (los votos de SteamGridDB). Las coincidencias seguras van solas;
las dudosas esperan en una cola de revisión. En Batocera y Knulli también
fusiona `gamelist.xml`, con copia de seguridad, y deshacer lo deja byte a byte
como estaba.

**No sobrescribe salvo que lo pidas.** Por defecto solo escribe lo que falta.
Si eliges sustituir imágenes (`--overwrite backup`), antes guarda una copia en
la carpeta de datos de la app, no en la tarjeta. No escribe nada fuera de la
carpeta que abriste.

**Ver todas tus imágenes.** «Imágenes», en la barra lateral, enseña las que has
añadido, o todas las de la biblioteca. En **Mural** están juntas, cada una con
su forma real; en **Por juego** hay una fila por juego y una columna por tipo, y
al pulsar un hueco se busca esa imagen. Un clic abre la imagen en grande, con su
fuente, su fecha y su tamaño, y desde ahí se cambia o se quita. Se puede
recuperar.

**Organizar ROMs sueltas.** Elige una carpeta de descargas llena de zips y
Coverly propone una carpeta por sistema, con el formato que elijas (de serie,
Anbernic de fábrica: `ROMS/GBA/`, `ROMS/GB/`, `ROMS/SFC/`…). Cada archivo se
identifica por el CRC del catálogo (también dentro de los zip), luego por la
cabecera, la extensión y el nombre, y por ScreenScraper con el CRC si lo tienes
configurado, y muestra una confianza y un motivo. Los comprimidos se reconocen
por su contenido, no por su nombre, así que un 7z guardado como `.zip` se abre
como 7z: zip, 7z, RAR, tar, gzip, bzip2, xz, zstd, lz4 y ROMs sueltas
comprimidas como `juego.gba.gz`. Los juegos de disco dentro de un comprimido
(PlayStation, Saturn, Dreamcast, Sega CD, PC Engine CD, Neo Geo CD) se
identifican por el propio disco, con su número de serie, y al aplicar se
extraen su `.cue`/`.gdi` y sus pistas a la carpeta del sistema, cada pista
comprobada contra el comprimido. Las descargas sin terminar, las BIOS, las
páginas web guardadas como `.zip` y los archivos dañados o con varios juegos se
quedan donde están. Un juego que ya tienes en la biblioteca, con cualquier
nombre o formato, se aparta en vez de copiarse otra vez. No pisa ningún
archivo, las copias entre discos se verifican y un trabajo interrumpido se
puede reanudar o deshacer.

**Juegos de disco comprimidos.** En la biblioteca, un `.zip` o `.7z` en la
carpeta de PS1, PSP, PS2, Dreamcast, Saturn o Sega CD aparece si dentro hay un
juego: una imagen de disco, un `.cue` o `.gdi` con sus pistas, o todos los
discos de un título. Sigue comprimido, y su tamaño es el del comprimido. Los que
tienen varios juegos, contraseña, daños o nada de ese sistema no aparecen;
`coverly audit` dice por qué. Al copiarlo a un dispositivo, Coverly lo extrae si
dentro hay un solo archivo; un disco con sus pistas se queda, y el plan lo dice.

**133 sistemas, de los cartuchos a las consolas actuales.** De la Atari 2600 a
la PlayStation 5, cada uno con los nombres de carpeta que usan los formatos.
Las imágenes de disco y los comprimidos se identifican por lo que llevan
dentro. Los juegos de GameCube, Wii, Wii U, 3DS, Switch, PS Vita, PS3, PS4,
PS5, Xbox, Xbox 360 y Xbox One se reconocen por la cabecera en claro de su
propio formato, leyendo unos pocos kilobytes; no se lee nada cifrado, y Coverly
nunca lee, pide, descarga ni incluye claves de consola. Si su hash no está en ningún
catálogo, un juego se nombra por el serial o el title ID que lleva dentro, se
llame como se llame el archivo. Los nombres de Switch
salen del title ID, sin claves, con un catálogo opcional (blawar/titledb, MIT)
que está apagado hasta que lo activas en Configuración → Integraciones; sin red se
usa el nombre del archivo, y un juego cuyo nombre no se puede leer sin claves
aparece como «Cifrado» en vez de adivinarse. Un juego que es una carpeta (PS3,
PS Vita, Wii U, PS4, Xbox…) se mueve como un solo elemento y nunca se parte,
también desde dentro de un zip o un 7z, donde se reconoce por el listado sin
extraer. Los juegos de varios discos sueltos se agrupan en un solo conjunto con
un `.m3u` donde el frontend lo muestra, con un aviso si falta un disco. Para
ES-DE, Batocera y Knulli, Coverly dice qué juegos no van a mostrar por su
formato, y extrae un `.zip` o `.7z` que no muestran si dentro hay un solo juego y
nada más. Cada elemento que escribe 10 GB o
más pregunta antes («Sí / Sí a todo / No»), con su tamaño y el espacio libre
que queda en el destino. En arcade están Cave CV1000 y Taito Type X, donde cada
carpeta es un juego; Coverly nunca abre nada dentro de un juego de Type X.

**Una carpeta por juego, con sus actualizaciones y DLC.** En 3DS, Switch, Wii U,
Wii, PS3, PS4, PS5, Vita, PSP, Xbox 360, Xbox One y Series se reconocen las
actualizaciones, los DLC, las demos y los títulos de sistema, y Organizar puede
mover un juego junto con ellos a `<Sistema>/<Juego>/`, las actualizaciones en
`Updates/` y los DLC en `DLC/` (activado con el formato «Coverly»; los demás
formatos tienen un interruptor en Configuración → Biblioteca). Las
actualizaciones se nombran con la versión leída del archivo, y la región leída
del título o del código de producto se añade al nombre del juego. Las
revisiones retro como `(Rev 1)` se agrupan como versiones de un mismo juego. Lo
que no está claro se queda donde está, y el trabajo entero se puede deshacer.

**Mods, parches de traducción y trucos.** Los parches (`.ips`, `.bps`, `.ups`,
`.xdelta`, `.ppf`) se enlazan con su juego por el CRC32 de la ROM para la que
se hicieron, por su nombre o por su léeme; los trucos, por el nombre, el número
de serie o el title ID del juego; los packs de texturas y otras carpetas de
mods, por su carpeta. Con el formato «Coverly» van a la carpeta `Mods/` o
`Cheats/` del juego. Organizar también puede ordenar un sistema como lo espera
su emulador (shadPS4, RPCS3, Azahar, Cemu, Vita3K, Ryujinx y yuzu, RetroArch,
DuckStation, PCSX2, Dolphin, PPSSPP, Xenia, Flycast, Mesen) o para frontends
como ES-DE. Nunca se extrae, descifra ni instala nada, y nada se borra.

**Extras.** La carpeta `Extras/` de un juego guarda su banda sonora, manuales,
arte, vídeos, temas y guías, en categorías a las que puedes añadir archivos,
cambiar de nombre y poner etiquetas. Los archivos se copian con comprobación, y
cada cambio se puede deshacer. Los extras oficiales (temas de PS3, Vita y PSP,
temas e imágenes de jugador de Xbox 360, bandas sonoras de 3DS) se reconocen y,
con el formato «Coverly», Organizar los coloca. El audio suena en un minirreproductor que sigue mientras
navegas; los vídeos, las imágenes, los manuales en PDF y los archivos de texto
se abren en un visor dentro de la app.

**Encontrar duplicados.** Coverly encuentra el mismo juego guardado más de una
vez en un sistema por su contenido, nunca por su nombre: los mismos datos
exactos, sea cual sea el nombre, el contenedor, la cabecera de copiadora o la
compresión (`Tetris.gb` y `Tetris (1).zip`), y el mismo disco en otro formato
por su número de serie (`Crash Bash.bin` y `Crash Bash.PBP`). Las otras
versiones de un juego (revisiones, regiones, betas) se enumeran, y solo se
apartan con «Una ROM por juego». Para cada juego elige la copia que se queda,
con su motivo («Se queda: tiene tu partida»), y puedes elegir otra. Las demás
copias se apartan en `_Duplicados/` dentro de la biblioteca, con sus carpetas,
sus partidas y sus imágenes; o van a la Papelera si lo prefieres. Las copias
con partidas distintas no se tocan. Las actualizaciones y los DLC se listan
debajo de su juego, y también se encuentra el mismo juego guardado dos veces
con un mismo title ID, quedándose la versión más nueva. Cada trabajo se puede
deshacer y nada se borra.

**Una biblioteca en todos tus discos.** Tu biblioteca puede guardar juegos en
varios sitios: una carpeta de este ordenador, un disco externo, una tarjeta.
Coverly los enseña juntos, y puedes filtrar o agrupar los juegos por ubicación.
Los juegos de un disco sin conectar siguen a la vista, en gris, con el nombre
del disco. Si un disco vuelve con otro nombre, **Actualizar ruta…** comprueba
una muestra de los archivos de la carpeta nueva antes de cambiar nada. Rellenar
arte trabaja en todas las ubicaciones conectadas en un solo trabajo, y un solo
deshacer lo revierte entero. Si desconectas un disco mientras el trabajo
escribe, se pausa al momento y dice qué disco es; conéctalo y reanuda, o sigue
sin él. Nunca se reanuda solo.

Coverly usa una ubicación por disco. Si añades otra carpeta de un disco que ya
tiene una, te ofrece importar sus juegos a esa ubicación. Una biblioteca que ya
tenía dos en el mismo disco conserva las dos.

**Almacenamiento: qué ocupa el espacio.** La pantalla Almacenamiento enseña cada
ubicación con una barra de tus juegos, otros archivos y espacio libre, y cada
juego con su tamaño repartido en juego base, actualizaciones, DLC, demos, mods
y trucos, extras y arte. Las partidas no se cuentan. Ordena por tamaño, filtra,
elige varios y usa **Mover a…** para llevarlos a otra ubicación: Coverly
comprueba el espacio, copia, vuelve a leer la copia y solo entonces borra el
original. Las etiquetas, el estado, las colecciones y el arte van con el juego.
Si el disco se llena o se desconecta, el movimiento se pausa; reanúdalo o
deshazlo. Deshacer nunca pisa nada: si otro juego ocupa ya el sitio antiguo, ese
juego se queda donde está y Coverly lo dice. Los juegos con un archivo de licencia dentro se quedan en su disco,
porque Coverly nunca lee esos archivos. También puedes elegir la ubicación
principal y enviar los juegos nuevos de algunos sistemas a otra, verificar una
ubicación para ver qué falta o cambió, y liberar espacio de duplicados,
actualizaciones viejas y demos de juegos que ya tienes.

**Primer uso.** Si aún no hay biblioteca, una guía corta ofrece dos caminos:
«Ya tengo juegos» lee la carpeta que elijas y enseña lo que ha encontrado;
«Empiezo de cero» crea las carpetas de los sistemas que elijas y enseña cómo se
organiza la carpeta de un juego. Las carpetas creadas se pueden quitar desde el
último paso. La guía nunca dice dónde conseguir juegos. «Ahora no» la cierra;
«Ver la guía de primer uso» en Inicio la vuelve a abrir.

**Explorar la biblioteca.** Vistas por carpeta, sistema, fecha y lista plana;
filtros por imágenes que faltan, sistema, extensión y región; búsqueda; y una
ficha de detalle donde cambias a mano la imagen de cada hueco o buscas por
título. Seis formas de verla, todas fluidas con más de 10.000 juegos:
**Portadas** (cinco tamaños), **Detalles** (columnas a elegir y de ancho
ajustable, miniaturas, filas compactas), **Columnas** (sistema → carpeta →
juego → vista previa), **Galería** (la imagen de un juego en grande, con tira
de miniaturas), **Huecos de arte** (portada, título y captura lado a lado, para
ver lo que falta) y **Estantes** (una fila por sistema). Cambia con
⌘/Ctrl+1–6, ajusta el tamaño de las portadas con ⌘/Ctrl +/−, agrupa por
sistema, carpeta, región, estado del arte o inicial, escribe un nombre para
saltar a él y pulsa Espacio para una Vista rápida. Cada biblioteca recuerda su
vista.
Las actualizaciones, los DLC, las demos y las revisiones se ven dentro de su
juego en todas las vistas, y la ficha del juego los lista con la versión
instalada, el arte de los DLC y cuántos mods, trucos, extras y partidas guardan
las carpetas del juego.

**La ficha del juego.** Cada juego de la biblioteca tiene su ficha:
desarrolladora, editora, fecha de lanzamiento, géneros, jugadores, nota,
clasificaciones por edad, serie, idiomas y descripción, cada dato con la fuente
de la que viene. Los datos salen de lo que Coverly ya tiene en tu equipo
(GameTDB, `metadat/` de libretro, titledb para Switch), de ScreenScraper con tu
cuenta (las versiones publicadas aún no lo incluyen) y, solo si lo activas con
tus claves de Twitch, de IGDB, que se muestra
en vivo y no se guarda. Edita cualquier campo en el sitio: tu valor manda sobre
todas las fuentes, sobrevive a un nuevo escaneo o a un cambio de nombre, y
«Volver a GameTDB» (o a la fuente que sea) recupera el de la fuente. Wikidata
y x360db añaden más datos, y las listas completas de GameTDB también si las
activas. Cada
imagen dice de dónde viene: fuente, autor, idioma, formato y tamaño, con un
enlace al original. Los ids
externos (ScreenScraper, SteamGridDB, IGDB, Wikidata, Steam, RetroAchievements,
Microsoft Store) se corrigen a mano y abren la página del juego en ese sitio.
«Ver ficha completa» muestra el fondo del juego a todo el ancho con su logo
encima. El arte que eliges en la galería lo guarda la biblioteca, marcado como
«Elegida», así que un juego de un disco que no está conectado sigue mostrando
su ficha y su arte, en solo lectura. MobyGames no está incluido (ver [la nota
legal](../09-legal/igdb-mobygames.md)).

**Colecciones.** Agrupa los juegos como quieras. Una colección es una
etiqueta, nunca una copia: un juego puede estar en todas las que quieras y sus
archivos no se mueven. Añade juegos desde el menú de un juego, desde la barra
de selección (⌘/Ctrl-clic o Mayús-clic en varios y «Añadir a colección…») o
arrastrándolos a una colección del lateral. Todo se puede deshacer.
**Favoritos** (la estrella de la portada o de la ficha) y **Ocultos** vienen
con cada biblioteca; los ocultos salen de todas las vistas, la búsqueda y los
recuentos hasta que activas «Mostrar ocultos» en Opciones de vista o abres
Ocultos. Una **colección inteligente** es un filtro guardado: sistema, género,
región, idioma, año, ubicación, jugadores, arte que falta (cualquier tipo
que uses, de la portada al fondo o la caja 3D) o favorito, con «o»
dentro de un campo y «no es», y el número de juegos en vivo mientras la
editas. «Guardar este filtro como colección» convierte los filtros activos en
una. Cada colección tiene su propio orden y las manuales se pueden ordenar a
mano. Los juegos de un disco desconectado siguen en sus colecciones, en gris.
Las colecciones se exportan en JSON de Coverly, como colección propia de ES-DE
o como lista de RetroArch, y se importan con una vista previa que dice cómo se
encontró cada juego. Los favoritos de RetroArch y ES-DE se pueden importar a
Favoritos.

**La Vitrina.** Una vista de toda la biblioteca en estantes: «Añadidos
recientemente», «Favoritos», «Sin portada» y uno por cada colección fijada.
Añade, quita y reordena estantes, cada uno con su orden. Cuando el juego más
reciente del primer estante tiene fondo, abre la página con su logo encima.
Fijar una colección la pone en el lateral y en la Vitrina.

**Logros.** Conecta tu cuenta de RetroAchievements en Configuración →
Integraciones y la ficha enseña cuántos logros tiene un juego, cuántos has
conseguido (normal y hardcore), tus puntos y el último que desbloqueaste. Las
portadas llevan un trofeo pequeño cuando el juego tiene logros, cuando ya los
tienes todos o cuando tu versión no es la que admite RetroAchievements; la
ficha dice entonces cuáles sí valen. Puedes filtrar y crear colecciones
inteligentes con ellos, por ejemplo la de juegos con logros pendientes. Sin
cuenta no se pide ni se enseña nada.

**Integridad.** «Comprobar la biblioteca…», en la barra de estado, compara cada
juego con su catálogo y dice cuáles están bien, cuáles son defectuosos y cuáles son desconocidos, con el motivo. Solo lee, se puede cancelar y se salta los
discos que no están conectados. La ficha avisa además si falta un archivo o si
cambió desde el último escaneo.

**Llévate tu biblioteca.** Configuración → Biblioteca la exporta a un único
archivo `.coverly-library`: juegos, fichas, el arte que elegiste, colecciones,
etiquetas y estado del jugador; nunca juegos, claves de consola ni contraseñas.
En otro ordenador, «Importar una biblioteca exportada…» enseña qué lleva el
archivo y dónde está cada ubicación antes de cambiar nada.

**Iconos de sistema.** Cada nombre de sistema en la app lleva su icono al lado:
una silueta sencilla del hardware (del tema Monochrome de RetroArch,
CC BY 4.0) o una etiqueta corta cuando no hay un dibujo neutro.

**Trabajos bajo control.** El asistente de relleno te enseña el plan entero
antes de ejecutarlo. Los trabajos se pueden pausar, reanudar, cancelar y
deshacer.

**Configuración.** General, Biblioteca, Organizar, Duplicados, Perfiles, Arte,
Coincidencias, Fuentes, Integraciones, Red, Seguridad, Avanzado,
Agradecimientos y Acerca de, en tres grupos. Las opciones comunes van primero y
el resto espera en _Opciones avanzadas_. Busca con ⌘F (Ctrl+F en Windows y
Linux) y llega al ajuste. Las pantallas de Duplicados y Organizar abren su
pestaña y vuelven con lo que habías elegido. Los perfiles de formato propios
tienen vista previa de las rutas.

**Integraciones.** Configuración → Integraciones tiene una tarjeta por cada
servicio con el que Coverly habla en tu nombre: SteamGridDB (clave de API),
ScreenScraper (cuenta), RetroAchievements (cuenta), el catálogo de nombres de Switch y un enlace a
Actualizaciones. Cada tarjeta dice para qué sirve el servicio, muestra su
estado (sin configurar, guardada, conectado, error con qué hacer, cuota
agotada, desactivado) y tiene «Probar conexión», «Cómo conseguir la clave» (la
página de cuenta del propio servicio), desactivar sin borrar y «Olvidar
credenciales». Las claves se guardan en el llavero del sistema y nunca se
vuelven a mostrar; si el llavero está bloqueado o niega el acceso, el aviso
dice qué hacer en tu sistema. La cuota diaria de ScreenScraper se muestra
cuando el servicio la informa. Rellenar, Organizar y la línea de comandos
llevan a la tarjeta cuando falta una cuenta o se agota una cuota. Las claves
que ya habías guardado siguen funcionando. Cómo configurar cada una está en
[Integraciones](integrations.es.md).

**Agradecimientos.** Configuración → Agradecimientos lista cada fuente de
portadas y metadatos, base de datos, referencia técnica, biblioteca y
tipografía que usa Coverly, con su licencia, su enlace y el crédito que pide, y
enseña los textos completos de las licencias de terceros. La misma lista está
en [Agradecimientos](credits.es.md) y en
[THIRD-PARTY-NOTICES.md](../../THIRD-PARTY-NOTICES.md).

**Además:** una herramienta de línea de comandos, `coverly`; interfaz en
inglés y español; temas claro y oscuro; actualizaciones desde la app.

Todas las funciones, una a una, están en la [página de
funciones](https://coverly-roms.maecly.com/features/), y lo que viene después,
en la [hoja de ruta](https://coverly-roms.maecly.com/roadmap/).

## Cómo funciona

Cuatro pasos. Los dos primeros no escriben nada.

1. **Abre la carpeta o la tarjeta SD.** Coverly reconoce el formato de tu
   firmware o frontend y te enseña cada sistema con lo que le falta.
2. **Prueba el trabajo antes de hacerlo.** La simulación identifica cada ROM,
   elige la imagen y te enseña el plan entero. Hasta que pulsas **Ejecutar**
   (o pasas `--apply`), no se escribe nada. Antes de buscar ves qué fuentes se
   van a usar y a cuál le falta la clave. Si ninguna puede responder, Coverly
   dice cuál falla y por qué, y puedes buscar otra vez. Si solo falla una, se
   sigue con las demás. Mientras tanto ves cómo queda cada juego: con imagen,
   sin ella o sin buscar.
3. **Decide solo las dudosas.** Esperan en una cola que recorres con el
   teclado, y la elegida dice por qué.
4. **Aplica, y deshaz si no te convence.** Las imágenes se escriben de una en
   una, sin dejar archivos a medias. Deshacer devuelve la tarjeta a como
   estaba.
   Después, **Trabajos** dice cuántos juegos tienen ya su portada y qué pasó
   con cada una de las demás imágenes: sin buscar, porque su fuente no respondía
   o le falta la clave, o buscada y nadie la tiene. Desde ahí revisas lo que
   queda, y luego buscas solo lo pendiente cuando la fuente responda.

<table>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="../assets/shots/es/fill-dark.webp">
        <img src="../assets/shots/es/fill-light.webp" alt="El asistente para rellenar imágenes, en el último paso. Indica que todavía no se ha escrito nada y lista cada sistema con cuántas imágenes van solas, cuántas hay que revisar y cuántas no tienen imagen. Los botones permiten revisar las dudosas o ejecutar el plan.">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="../assets/shots/es/review-dark.webp">
        <img src="../assets/shots/es/review-light.webp" alt="El diálogo para revisar coincidencias dudosas. El hueco de la pantalla de título actual está vacío y se muestran tres candidatas de libretro-thumbnails, de Europa, Japón y EE. UU., cada una con su porcentaje. La de Europa está elegida, con el motivo: región preferida en tu orden. Abajo, los atajos de teclado para moverse, elegir, aceptar, saltar y aceptar todas las restantes.">
      </picture>
    </td>
  </tr>
</table>

Más detalle (en inglés): [proceso de relleno](../04-architecture/fill-pipeline.md),
[identificación](../04-architecture/identification.md),
[organizar](../04-architecture/organize.md).
