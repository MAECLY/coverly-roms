# Cómo gestionan otros programas una «biblioteca» repartida en varias carpetas o discos
*Nota de investigación para «Mi biblioteca» de Coverly ROMs (diciembre 2026)*

Sale de los hallazgos ya verificados de 32 productos: gestores de ROMs, frontends, lanzadores de PC y gestores de medios. Cada afirmación lleva un número de fuente entre corchetes [n]. **(sec.)** marca lo que solo encontré en fuentes secundarias (foros, prensa o blogs). «No encontrado» significa que no hay dato, no que no exista. Sobre Steam casi todo es secundario, porque Valve no documenta este comportamiento.

---

## 1. Resumen en una frase

Los programas que mejor lo resuelven tienen **una sola biblioteca lógica**. Las carpetas o discos son **ubicaciones físicas** dentro de ella, no bibliotecas aparte. Si un disco falta, sus juegos **se quedan en la lista marcados como no disponibles y nunca se borran solos**. Los que fallan son los que borran entradas al limpiar o escanear con un disco desconectado, y los que identifican el disco por letra o punto de montaje.

---

## 2. Tabla comparativa

| Producto | Qué es una biblioteca | Varias carpetas o discos | Vista unida o por carpeta | Disco desconectado | Copia o referencia |
|---|---|---|---|---|---|
| **RomM** | 1 por servidor (`/romm/library`) [1] | No desde la app: montajes de Docker, mergerfs o symlinks [2] | Unida por plataforma, sin dimensión de disco [1][4] | Se marca «missing from the filesystem», sin borrar [1]. Con NFS caído hay que reiniciar el contenedor [3] | Referencia. Las subidas se escriben dentro de la biblioteca [1] |
| **Igir** (CLI) | No hay: cada ejecución es independiente [5] | Varios `--input` por ejecución | No tiene UI | La caché solo se purga en discos accesibles. Al volver a montar, re-hashea despacio [6] | El usuario elige copiar, mover, enlazar o comprimir |
| **RomVault** | 1 colección (DatRoot/RomRoot/ToSort) [10] | Reglas por directorio. No admite 2 rutas para 1 DAT: hace falta rclone Union [8] | Árbol unido según los DAT [10] | Errores «Path Not Found» y «not accessible» [9] | Gestionada: mueve los archivos a RomRoot [7] |
| **clrmamepro** | 1 perfil por DAT | Lista de rutas con casilla de activación [11] | Lista de rutas | «Paths which don't exist will be disabled!» [11] | Audita en el sitio. Puede enlazar en vez de copiar [12] |
| **RomCenter** | 1 base de datos por datafile [13] | «File\Add rom path», varias rutas [13] | Árbol con un nodo por ruta [13] | No encontrado | Trabaja en el sitio [13] |
| **Playnite** | 1 base de datos por instalación [14] | Una configuración de escaneo por carpeta, tantas como quieras [14][20] | Unida. Se puede agrupar por «Install Drive» [16] | Nunca borra sola [15]. Si cambia la letra, busca la ruta en todas las unidades [18] | Referencia [17] |
| **LaunchBox** | 1 por instalación [22] | 1 carpeta por plataforma (piden más [25]). Cada juego puede apuntar a cualquier sitio [21] | Unida por plataforma. Sin filtro por disco [21] | El juego se sigue viendo pero no arranca [22]. Hay petición de «ocultar no disponibles» [26] | El usuario elige: usar en el sitio, copiar o mover [21] |
| **RetroBat** | `roms\<sistema>` [29] | Solo con symlinks o junctions [29] | Por sistema. El symlink oculta el disco | Si el NAS falta al arrancar, «the linked systems appear empty» [29] | El usuario gestiona los archivos |
| **ES-DE / EmuDeck** | 1 ROMDirectory [32] | Symlinks dentro del árbol estándar [32][34] | Por sistema. Las carpetas se ven como carpetas [32] | Se oculta. La metadata queda «orphaned» y solo se borra con limpieza manual (con backup) [32] | Referencia (ES-DE). EmuDeck tiene una importación que copia [35] |
| **Batocera v43+** | 1 `/userdata/roms` [38] | mergerfs une los discos con «GAME DRIVE DETECTED… Merge?» [37][39] | Totalmente unida [37] | Al arrancar se salta la rama que falta. Si se arranca en caliente lo trata como «Drive Unplugged» y recarga [37] | Referencia (montaje) [37] |
| **Knulli** | 1 `/userdata` [41] | No se pueden usar 2 SD a la vez [41] | Solo el dispositivo activo | No documentado [41][42] | Lee la SD en el sitio |
| **RetroArch** | Playlists por sistema con rutas absolutas [43] | Un escaneo por playlist [43] | Por sistema | Las entradas siguen hasta que Clean/Refresh/Validate las borra [43] | Referencia |
| **Pegasus** | Lista de directorios de juegos [45] | «Set game directories» [45] | Colecciones unidas por nombre [46] | Se ocultan los juegos sin archivo existente [46] | Referencia |
| **Daijisho** (Android) | Plataformas con carpetas [48] | Carpeta por plataforma. Piden una carpeta raíz [47] | Por plataforma | No documentado | Referencia |
| **Attract-Mode** | Romlists por emulador | `rompath` separados por `;` [49] | Una lista por emulador | Lista estática hasta regenerarla (inferido) [49] | Referencia |
| **Steam** | 1 por cuenta [55] (sec.) | Settings > Storage > «Add Drive». Una carpeta por disco [50][55] (sec.) | Biblioteca unida, más un Storage Manager por disco con barra de uso y mover en lote [50][51] (sec.) | Quejas: juegos no detectados, solo ofrece «hide this game» [52]. Si falta el disco por defecto, no deja instalar [53] (sec.) | Gestionada (`SteamLibrary/steamapps`) [50] (sec.) |
| **GOG Galaxy 2.0** | 1 unificada [57] | Una carpeta por defecto y «Scan folder» (sec.) | Unida con filtros [57] | Al reconectar, los juegos no aparecían como instalados [58] (sec.) | Referencia (sec.) |
| **Heroic** | 1 unificada [60] | Solo una ruta por defecto | Unida con filtro «Non-available» [61] | «Game not available», visible por defecto. Vuelve sola al aparecer la ruta [89][61] | Referencia [60] |
| **Lutris** | 1 local [63] | Carpeta por defecto. Cada juego guarda su ruta | Unida con categoría «Missing» [63] | Marca el juego como missing y pone una insignia en la portada. No borra nada [62] | Referencia (Import ROMs) [64] |
| **App de Xbox (PC)** | 1 por cuenta [65] (sec.) | Una carpeta por disco [65] (sec.) | Unida | Solo hay «known issues» de la beta [66] | Gestionada [65] (sec.) |
| **Plex** | Varias, cada una de un tipo [67] | Varias carpetas por biblioteca, «consolidated together» [67] | Unida [67] | Pasa a «trash» con estado «Unavailable» y vuelve si reaparece el archivo. Riesgo si la papelera se vacía sola [68] | Referencia |
| **Jellyfin / Emby** | Biblioteca virtual de varias rutas [70] | Varias rutas por biblioteca [70] | Unida [70] | Raíz inaccesible: se salta y se conservan los ítems. Un subdisco bajo una raíz accesible sí se borra [71] | Referencia [71] |
| **Lightroom Classic** | 1 catálogo con muchos volúmenes [75] | Se añaden carpetas al importar o con «+ Add Folder» [73] | Panel Folders por volumen, con LED verde/rojo y espacio libre [73] | Carpeta en gris con «?». «Find Missing». Solo se borra a mano [74][73] | El usuario elige: Add, Copy o Move [75] |
| **Apple Fotos / Música** | 1 abierta a la vez | No vigila carpetas. Archivos referenciados opcionales [78][79] | Unida | «Photos won't be able to locate them» [78]. Música muestra «!» (sec.) [80] | Gestionada por defecto, referencia opcional [78][79] |
| **Calibre** | Varias que se alternan [81] | No: 1 biblioteca es 1 carpeta [81] | Una cada vez | Si cambia la letra, arranca con una biblioteca vacía [81][82] | Gestionada: copia los archivos [81] |
| **digiKam** | 1 base de datos con varias «Collections» [84] | Local, Removable o Network, con UUID y «Update Path» [83] | Árbol con una raíz por colección [86] | Raíz con X roja [86]. Desde la 8.0 ya no borra álbumes si el disco falta [85] | Referencia [84] |
| Skraper, ARRM, Retool, Beacon | Herramientas sin biblioteca propia o sin datos verificados | — | — | No encontrado | — |
| OneLauncher | No identificado | — | — | — | — |

---

## 3. Patrones que se repiten

### P1. Una biblioteca unida, con las carpetas como propiedad o ubicación
**Quién:** Playnite (agrupa por «Install Drive») [16], Lightroom (panel Folders por volumen dentro de un catálogo) [73], digiKam (Collections) [83], Plex/Jellyfin («consolidated together», «shown under the same library») [67][70], Heroic, Lutris, GOG.
**A favor:** se siente como UNA biblioteca. El disco es un dato más, que se puede filtrar o agrupar.
**En contra:** hay que guardar en cada juego a qué ubicación pertenece y tratar el estado offline juego a juego.

### P2. Modelo Steam: las carpetas son «almacenamiento» y los juegos son una sola lista
**Quién:** Steam (sec.) [50][51][55], app de Xbox (sec.) [65].
- Hay una biblioteca unida y, aparte, una vista de **almacenamiento por disco** con barra de usado/libre, la lista de juegos de ese disco y acciones en lote (mover, desinstalar) [50] (sec.).
- Hay un disco por defecto, marcado con estrella, al que van las instalaciones nuevas [50] (sec.).
- Solo admite una carpeta de biblioteca por disco [55] (sec.).
**A favor:** el modelo mental está claro («dónde está guardado» es una cosa y «qué tengo» es otra). PC Gamer elogió el Storage Manager precisamente para quien gestiona varios discos [51] (sec.).
**En contra:** Steam GESTIONA la carpeta (`steamapps`), y Coverly trabaja con carpetas que el usuario ya tiene. Las quejas de Steam son todas por discos desconectados: juegos no detectados [52], el disco por defecto ausente bloquea todo [53], o el disco desaparece del panel y no se puede reparar [56].

### P3. Unir los discos por debajo (symlinks, mergerfs, Docker) para que la app vea un solo árbol
**Quién:** RomM [2], RetroBat [29], ES-DE/EmuDeck [32][34], Batocera (mergerfs automático) [37], RomVault (rclone Union) [8].
**A favor:** la app no tiene que saber nada de discos.
**En contra:** la UI **no sabe ni puede mostrar** en qué disco está cada juego. Si falta el disco, el sistema aparece vacío sin explicación [29]. Hay que usar terminal o ser administrador [31]. Cuando la misma consola está en dos discos, el resultado es raro [31]. En RomM, una caída de NFS obliga a reiniciar [3]. Para un usuario de Mac sin conocimientos técnicos es mala opción.

### P4. Si falta el disco, el juego se queda listado y marcado, y nunca se borra solo
**Quién:**
- Lightroom: carpeta en gris con «?», «Photo is missing», y solo se borra a mano [74][73].
- digiKam: X roja en la raíz y protección contra el borrado desde la 8.0 [85][86].
- Heroic: «Game not available», visible por defecto y recuperación automática [89][61].
- Lutris: categoría «Missing» e insignia en la portada [62][63].
- Plex: «trash» con estado «Unavailable» [68].
- LaunchBox: se ve pero no arranca [22].
- Playnite: nunca borra automáticamente [15].

**Lo contrario, que es lo que genera quejas:**
- Pegasus y ES-DE ocultan el juego [46][32].
- Calibre abre una biblioteca vacía [81].
- RetroArch, ES-DE, Plex y Jellyfin **borran entradas** si se ejecuta una limpieza o escaneo con el disco fuera [43][32][69][71].

**Conflicto entre fuentes:** Jellyfin protege la raíz inaccesible, pero no un subdisco montado bajo una raíz accesible [71]. El seguro de Plex falla si el punto de montaje es un directorio no vacío [69] (sec.).

### P5. Identificar el disco de forma estable (UUID frente a letra o ruta)
**Quién lo hace bien:** digiKam guarda el UUID del volumen y tiene «Update Path» [83].
**Quién sufre:**
- Playnite tuvo que añadir la búsqueda «en todas las unidades» porque se duplicaban ROMs al re-escanear [18], y en P11 lo cambiará por una reparación permanente al actualizar [19].
- En Lightroom, cambiar la letra deja todo con «?» [74][77].
- Calibre arranca vacío [81].
- RetroArch rompe las playlists [44] (sec.).
- Batocera empareja por ruta `/media/<LABEL>` y, si la etiqueta choca, trata el disco como nuevo [37].
- RomVault y LaunchBox usan rutas relativas a una raíz para poder mover sin re-escanear [10][21].

### P6. Gestionada frente a referenciada, y adónde van los juegos nuevos
- **Referencia en el sitio:** la mayoría de frontends y lanzadores (Playnite, ES-DE, Pegasus, Lutris, Heroic, digiKam, Plex).
- **El usuario elige en cada importación:** LaunchBox («Use files in their current location / Copy / Move»), que recomienda «usar en el sitio» la primera vez [21][24]. Lightroom (Add/Copy/Move más carpeta de destino) [75].
- **Gestionada:** Steam, Xbox, Calibre, RomVault y Apple por defecto.
- **Destino por defecto:** suele ser una carpeta o disco por defecto (Steam: el disco con estrella [50]; Heroic y Lutris: «Default installation folder» [60][63]; LaunchBox: la carpeta de juegos de cada plataforma [21]).
- **Reglas por sistema:** existen (RomVault, Lutris por runner), pero RomVault admite que con decenas de reglas «become difficult to manage» [7]. LaunchBox recibe quejas por permitir una sola carpeta por plataforma cuando el disco se llena [25].

---

## 4. De qué se quejan y qué elogian los usuarios

**Quejas:**
- **Disco lleno y ninguna forma oficial de usar otro.** LaunchBox: «I ran out off space… now have a bunch of games on another drive» [25]. RetroBat: «a disk is already full» [31]. RomM #5453 [2]. RomVault admite que una colección que «cannot fit on a single physical drive» es problemática [7].
- **Perder entradas o metadata por escanear o limpiar con el disco desconectado:** Plex [69], Jellyfin/Emby [72][88], digiKam antes de la 8.0 [85], y el riesgo de Clean Playlist en RetroArch [43].
- **No saber qué disco hay que conectar.** En digiKam #463263, un usuario con varios discos no sabía cuál montar [86].
- **Cambio de letra o ruta:** en Playnite había que corregir los juegos «one at a time» [18]. Lightroom [77] (sec.). GOG [58] (sec.).
- **Estado incoherente:** Playnite #3872 pide que se avise al usuario si la ruta de un juego no es válida, en vez de resolverla solo al lanzar [19].
- **Petición de ocultar los no disponibles** (LaunchBox), de quien guarda copias en varios discos o usa discos que no siempre están conectados [26].
- **Configurar demasiadas carpetas a mano:** Daijisho pide una carpeta raíz porque configurar «more than 50 systems three times» es pesado [47].
- **Bloqueos y crashes con un disco ausente:** LaunchBox se colgaba al editar una plataforma de un disco desconectado. Se arregló en la 14.0, pero siguen llegando quejas [27]. GOG se quedó congelado al añadir el disco E: [59] (sec.).

**Elogios (escasos y casi siempre de prensa o deducibles del producto):**
- El Storage Manager de Steam: biblioteca unida, vista por disco y movimiento en lote [51] (sec.).
- Lightroom: LED de online/offline y espacio libre por volumen, Smart Previews que se sincronizan al reconectar [73][76]. Es un hecho del producto, no un elogio verificado.
- La X roja de digiKam: los elogios no están verificados.

---

## 5. Recomendación para «Mi biblioteca» de Coverly

### 5.1 Modelo mental
**Una sola biblioteca. Cada carpeta o disco es una «Ubicación» dentro de «Almacenamiento»**, como en Steam (P2), pero con referencia en el sitio y estado offline a la manera de Lightroom, digiKam y Heroic (P4). Nunca se presentan como «bibliotecas» distintas.

Frase para la UI: *«Tu biblioteca es una sola. Tus juegos pueden estar guardados en varias ubicaciones: una carpeta del Mac, un disco externo…»*

### 5.2 Cómo aparecen las ubicaciones
- La sección **Almacenamiento** (en Ajustes o en una pestaña de la biblioteca) lista cada ubicación con nombre, disco, estado (conectada o desconectada), una barra de usado/libre y el número de juegos y el tamaño. Es el Storage Manager de Steam [50] más el panel Folders de Lightroom [73].
- **Ubicación principal** con estrella: ahí van los juegos nuevos (Steam [50]).
- **Añadir ubicación**: se elige una carpeta y Coverly detecta qué sistemas contiene.
- Al estilo Steam, se podría limitar a una ubicación por disco [55] (sec.). Lo dejo como **opción a decidir**: simplifica, pero no permite tener dos carpetas en el disco interno.
- **Mostrar cuánto pesa cada juego y cada sistema por ubicación.** Encaja con lo que pediste del modelo Steam («cuánto pesa cada juego»). Ojo: que Steam muestre el tamaño de cada juego no está en los hallazgos; solo consta la barra de usado/libre y la lista de juegos por disco [50].

### 5.3 Vista
- **Unida por defecto**: todos los juegos por sistema, sin importar dónde estén.
- **Filtro o agrupación por Ubicación**, como la agrupación «Install Drive» de Playnite [16].
- En el detalle del juego: la ubicación y la ruta, con «Mostrar en Finder».

### 5.4 Disco desconectado
**Al arrancar:**
- Los juegos de esa ubicación **siguen en la lista**, en gris, con la insignia «Disco desconectado: <nombre>» y en **solo lectura**. Así lo hacen Lightroom [74], Heroic [89] y Lutris [62].
- Un aviso no bloqueante dice **qué disco conectar**, por nombre. Es la queja de digiKam [86].
- Nunca se abre una biblioteca vacía, que es el error de Calibre [81].
- Si la principal está desconectada, las importaciones nuevas piden elegir otra ubicación o esperar. No se bloquea todo, que es el error de Steam [53].

**En vivo, con la app abierta:**
- Detectar el montaje y desmontaje del volumen. Batocera lo hace con «Drive Unplugged» y recarga [37]. Para la implementación en macOS, una propuesta es vigilar los montajes de volúmenes; los hallazgos no lo cubren.
- Pasar esos juegos a gris en el momento.
- Si había un trabajo en curso que escribía en ese disco, se pausa o cancela con un mensaje claro.

**Nunca borrar automáticamente:**
- Las acciones de limpieza («quitar juegos que faltan») son manuales, enumeran lo que se va a borrar y **se niegan a ejecutarse sobre una ubicación desconectada**. Es la lección de LaunchBox [22], RetroArch [43], ES-DE [32], Plex [69] y Jellyfin [71].
- Si hay que borrar, se ofrece copia de seguridad, como el CLEANUP de ES-DE [32].

**Reconexión:**
- La ubicación se identifica por el **UUID del volumen** más la ruta relativa, como digiKam [83]. No se identifica por ruta absoluta ni por nombre.
- Al reconectar, los juegos se reactivan solos, como en Heroic [89].
- Si el disco vuelve montado con otro nombre de punto de montaje, la ubicación se reasocia por UUID sin duplicar nada. Batocera falla con las colisiones de etiqueta [37] y Playnite duplicaba [18].
- Si el UUID no se encuentra, la acción manual «Actualizar ruta» corrige la ubicación entera de una vez, no juego a juego (digiKam [83]; queja de Playnite [18]).

### 5.5 Adónde van los juegos importados
- Por defecto, a la **ubicación principal**, en la carpeta del sistema que corresponda.
- **Opcional**, más adelante: reglas por sistema («Arcade → Disco externo»). Que sean pocas y visibles: RomVault advierte de que muchas reglas se vuelven inmanejables [7], y LaunchBox recibe quejas por imponer una sola carpeta por plataforma [25].
- **Mover entre ubicaciones** como acción explícita, también en lote: «Mover a…» de Steam [50] y «Move Game Installation» de Heroic [60].

### 5.6 Copiar o referenciar
- **Referencia en el sitio por defecto** cuando el usuario añade una carpeta que ya tiene. Es lo más común y lo que recomienda LaunchBox para empezar [24].
- **Al importar archivos sueltos**, dejar elegir entre «Dejar donde están», «Copiar a mi biblioteca» y «Mover a mi biblioteca» (LaunchBox [21], Lightroom [75]).
- Toda operación que escriba o mueva va con vista previa y confirmación.

### 5.7 Primera vez, para alguien sin ninguna ROM
Referencias: el diálogo de ES-DE «Create directories» [32], la creación automática de carpetas de Knulli [41], el asistente de digiKam que pregunta dónde guardar [84] y el consejo de LaunchBox de empezar con pocos juegos [23].

1. **Pantalla de explicación** en una frase y con un dibujo: «Coverly guarda tu biblioteca en una carpeta principal. Si un día no te cabe, podrás añadir un disco externo como otra ubicación y todo seguirá viéndose como una sola biblioteca.»
2. **Dos caminos:**
   - **«Ya tengo juegos»:** elegir la carpeta, detectar sistemas y mostrar un resumen.
   - **«Empiezo de cero»:** proponer una ubicación principal (por ejemplo `~/Documents/ROMs`, editable), crear las carpetas por sistema con una nota breve de qué va en cada una, y mostrar un estado vacío por sistema con «Arrastra aquí tus archivos».
3. Al final, enseñar dónde está **Almacenamiento** para añadir discos más tarde.
4. Recordatorio: no enlazar ni sugerir sitios de descarga.

### 5.8 Implicaciones para el borrador actual y fases
El borrador tiene **una Session y unos jobs atados a una sola raíz** y un **selector de raíz**. Ese selector es justo lo que hace que «no se sienta una sola biblioteca». Propuesta:

- **Fase 0, modelo de datos (sin cambiar la UI):**
  - Introducir `Library` (una sola) y `Location { id, volume_uuid, rel_path, label, is_primary, status }`.
  - La raíz actual pasa a ser la ubicación nº 1 y principal.
  - Cada juego guarda `location_id` y una ruta relativa a la ubicación, igual que las rutas relativas de RomVault y LaunchBox [10][21].
  - La Session pasa a referirse a la biblioteca, no a una raíz.
- **Fase 1, varias ubicaciones y vista unida:**
  - Eliminar el selector de raíz.
  - El escaneo recorre todas las ubicaciones conectadas.
  - Vista unida con filtro y agrupación por ubicación.
  - Estado offline calculado al arrancar: gris y solo lectura.
  - Los jobs reciben la lista de `location_id` que tocan y hacen una comprobación previa: si alguna está desconectada, no escriben en ella y las limpiezas se niegan a ejecutarse.
- **Fase 2, en vivo:**
  - Detectar montaje y desmontaje mientras la app está abierta.
  - Pausar o cancelar los jobs afectados.
  - Reasociar por UUID al reconectar.
  - «Actualizar ruta» manual.
- **Fase 3, Almacenamiento estilo Steam:**
  - Barras de usado/libre y tamaño por juego y por sistema.
  - «Mover a otra ubicación» en lote.
  - Ubicación principal con estrella.
  - Reglas opcionales por sistema.
- **Onboarding (en paralelo a la Fase 1):** los dos caminos de 5.7.

---

## 6. Fuentes

1. https://docs.romm.app/latest/getting-started/folder-structure/
2. https://github.com/rommapp/romm/issues/5453
3. https://github.com/rommapp/romm/issues/4249
4. https://github.com/rommapp/romm/issues/4692
5. https://igir.io/advanced/file-cache/
6. https://github.com/emmercm/igir/issues/1593
7. https://wiki.romvault.com/doku.php?id=faq
8. https://wiki.romvault.com/doku.php?id=merging_drives
9. https://wiki.romvault.com/doku.php?id=error_messages
10. https://wiki.romvault.com/doku.php?id=directory_settings
11. https://mamedev.emulab.it/clrmamepro/docs/htm/settings.htm
12. https://mamedev.emulab.it/clrmamepro/binaries/readme.html
13. http://www.romcenter.com/wiki/doku.php?id=getstart:menu
14. https://api.playnite.link/docs/manual/features/emulationSupport/addingEmulatedGames.html
15. https://api.playnite.link/docs/manual/library/games/faq.html
16. https://github.com/JosefNemec/Playnite/blob/master/source/PlayniteSDK/Models/Game.cs
17. https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Emulators/Scanner.cs
18. https://github.com/JosefNemec/Playnite/issues/1065
19. https://github.com/JosefNemec/Playnite/issues/3872
20. https://github.com/JosefNemec/Playnite/blob/master/source/Playnite/Localization/LocSource.xaml
21. https://feedback.launchbox-app.com/help/articles/3760208-managing-game-files-folders-and-paths
22. https://feedback.launchbox-app.com/help/articles/5942000-using-launchbox-with-nas-network-drives-cloud-sync-and-multiple
23. https://feedback.launchbox-app.com/help/articles/7016587-choosing-the-right-way-to-import-your-games
24. https://feedback.launchbox-app.com/help/articles/7404002-your-first-15-minutes-install-launchbox-and-play-your-first
25. https://feedback.launchbox-app.com/p/tool-to-add-more-than-one-rom-path-per-emulator
26. https://feedback.launchbox-app.com/p/filter-to-hide-unavailable-roms-by-globallyplaylist
27. https://feedback.launchbox-app.com/p/crash-when-editing-platform-with-missing-game-directory
28. https://feedback.launchbox-app.com/help/articles/9811353-automated-rom-imports
29. https://wiki.retrobat.org/tutorials/symbolic-links
30. https://retrobat.forumgaming.fr/t682-resolved-roms-on-external-disk-usb
31. https://retrobat.forumgaming.fr/t1109-script-to-add-roms-mixed-from-multiple-external-storages-at-the-same-time
32. https://gitlab.com/es-de/emulationstation-de/-/blob/master/USERGUIDE.md
33. https://gitlab.com/es-de/emulationstation-de/-/blob/master/FAQ.md
34. https://emudeck.github.io/file-management/steamos/file-management
35. https://manual.emudeck.com/using-app/3_import-games/
36. https://manual.emudeck.com/install-guide/1_index
37. https://raw.githubusercontent.com/batocera-linux/batocera.linux/master/package/batocera/core/batocera-scripts/scripts/batocera-storage-manager
38. https://raw.githubusercontent.com/batocera-linux/batocera.linux/master/board/batocera/fsoverlay/etc/init.d/S11share
39. https://raw.githubusercontent.com/batocera-linux/batocera-emulationstation/master/es-core/src/Window.cpp
40. https://raw.githubusercontent.com/batocera-linux/batocera.linux/master/batocera-Changelog.md
41. https://knulli.org/play/add-games/game-storage/
42. https://knulli.org/play/add-games/second-sd-card/
43. https://raw.githubusercontent.com/libretro/RetroArch/master/intl/msg_hash_us.h
44. https://steamcommunity.com/discussions/forum/1/3543798390533973325 (sec.)
45. https://pegasus-frontend.org/docs/user-guide/getting-started/
46. https://pegasus-frontend.org/docs/user-guide/meta-files/
47. https://github.com/TapiocaFox/Daijishou/issues/364
48. https://github.com/TapiocaFox/Daijishou/wiki/How-to-Use-Daijish%C5%8D
49. https://raw.githubusercontent.com/mickelson/attract/master/config/language/en.msg
50. https://www.makeuseof.com/how-to-use-steam-storage-manager/ (sec.)
51. https://www.pcgamer.com/steam-now-has-a-better-downloads-page-and-storage-manager (sec.)
52. https://steamcommunity.com/discussions/forum/1/3815166994158679313 (sec.)
53. https://steamcommunity.com/groups/SteamClientBeta/discussions/0/2790495976039949994 (sec.)
54. https://www.seagate.com/sg/en/support/kb/running-pc-games-from-a-seagate-gaming-device/
55. https://www.pcworld.com/article/406664/how-to-change-where-steam-installs-your-pc-games.html (sec.)
56. https://steamcommunity.com/discussions/forum/1/3802778645094900483 (sec.)
57. https://www.gog.com/galaxy
58. https://www.gog.com/forum/general/games_wont_display_from_external_hard_drive (sec.)
59. https://www.gog.com/forum/general_beta_gog_galaxy_2.0/galaxy_20_doesnt_like_multiple_drives_for_gog_games (sec.)
60. https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher
61. https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher/blob/main/src/frontend/screens/Library/index.tsx
62. https://github.com/lutris/lutris/blob/master/lutris/util/path_cache.py
63. https://github.com/lutris/lutris/blob/master/lutris/gui/widgets/sidebar.py
64. https://github.com/lutris/lutris/blob/master/lutris/gui/dialogs/game_import.py
65. https://www.pcworld.com/article/623123/how-to-install-or-move-your-xbox-pc-games-to-any-folder.html (sec.)
66. https://news.xbox.com/en-us/2021/11/18/advanced-installation-and-management-features-available-for-insiders-through-the-xbox-app-for-windows/
67. https://support.plex.tv/articles/200288926-creating-libraries/
68. https://support.plex.tv/articles/200289326-emptying-library-trash/
69. https://forums.plex.tv/t/have-automatically-empty-trash-skip-libraries-with-unavailable-folders/655964 (sec.)
70. https://jellyfin.org/docs/general/server/libraries/
71. https://github.com/jellyfin/jellyfin/blob/master/MediaBrowser.Controller/Entities/Folder.cs
72. https://forum.jellyfin.org/t-jellyfin-removes-all-movies-that-are-on-unmounted-drives?pid=74533 (sec.)
73. https://helpx.adobe.com/lightroom-classic/help/create-folders.html
74. https://helpx.adobe.com/lightroom-classic/help/locate-missing-photos.html
75. https://helpx.adobe.com/lightroom-classic/help/import-photos-video-catalog.html
76. https://helpx.adobe.com/lightroom-classic/desktop/viewing-photos/lightroom-smart-previews.html
77. https://community.adobe.com/t5/lightroom-classic-discussions/external-hard-drive-letter-changed/m-p/12710237/highlight/true (sec.)
78. https://support.apple.com/en-kz/guide/photos/pht1ed9b966d/mac
79. https://support.apple.com/guide/music/mus69248042d/mac
80. https://discussions.apple.com/thread/253870828 (sec.)
81. https://manual.calibre-ebook.com/faq.html
82. https://github.com/kovidgoyal/calibre/blob/master/src/calibre/gui2/main.py
83. https://docs.digikam.org/en/setup_application/collections_settings.html
84. https://docs.digikam.org/en/getting_started/quick_start.html
85. https://bugs.kde.org/show_bug.cgi?id=371535
86. https://bugs.kde.org/show_bug.cgi?id=463263
87. https://www.skraper.net/
88. https://emby.media/community/topic/93483-option-to-not-remove-library-items-if-library-storage-is-offline/ (sec.)
89. https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher/blob/main/src/backend/storeManagers/gog/games.ts
90. https://github.com/lutris/lutris/blob/master/lutris/gui/lutriswindow.py
