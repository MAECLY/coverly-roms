# Cómo comparan y sincronizan otros programas una biblioteca con un dispositivo

Investigación de UX para el bloque 4 («Sincronizar con dispositivos»). Todas las fuentes se leyeron el 2026-12-22.

**Cómo leer las marcas**

- Sin marca: leído en el texto de la fuente.
- **(sec.)**: foro o prensa, no documentación del fabricante.
- **(extracto)**: solo visto en el resumen de un buscador; la página no se pudo abrir.
- **(inferencia)**: conclusión propia, no de una fuente.

No se conectó ni se leyó ningún dispositivo, y no se probó ninguno de estos programas. Todo sale de documentación y quejas publicadas.

## 1. Resumen

1. **El plan se enseña antes de tocar nada.** Lo hacen FreeFileSync, Beyond Compare y Tender (cliente de RomM para Steam). Tender es el más cercano a lo que necesita Coverly: tabla de cambios por sistema, tiempo estimado, plan que caduca y resumen de lo que cambió de verdad [T1].
2. **Las peores pérdidas ocurren cuando «no veo los archivos» se toma por «los borraste».** Hay un caso con una SD de Android que aún no se había descifrado: Syncthing la vio vacía y borró los archivos del PC [S6] (sec.). «No se pudo leer» y «vacío» tienen que ser estados distintos.
3. **Sin una foto de la última sincronización no se sabe qué lado cambió.** FreeFileSync la guarda en `sync.ffs_db` y la crea tras la primera sincronización [F1]. En la primera de Coverly no se debe deducir ningún borrado.
4. **Ninguno de los programas revisados documenta una herencia visible de tres niveles** (dispositivo, sistema, juego). Lo más parecido son los ajustes locales por par de carpetas de FreeFileSync [F6] y el núcleo por sistema con excepción por juego de Tender [T4]. Esa parte hay que diseñarla y probarla sin modelo previo.
5. **El modelo de Apple, en el que el dispositivo copia a la biblioteca, es el que no hay que seguir.** Borrar algo del Mac lo borra del iPhone en la siguiente sincronización [A2], y cambiar de ordenador ofrece borrar todo el contenido de ese tipo [A1].
6. **En partidas, lo más cuidadoso es:** hash, estado por dispositivo, copia antes de sobrescribir y «Omitir» como opción inicial en un conflicto (Grout) [R2].

Recomendación: **una tabla por juego con su estado en el dispositivo, un plan que se revisa y se aplica, y borrados siempre fuera del plan normal**. No dos paneles de archivos enfrentados.

## 2. Comparativa

| Programa | Qué se elige | Espacio | Solo en el dispositivo | Conflicto | Borrados | Interrupción | Volver a conectar |
|---|---|---|---|---|---|---|---|
| **FreeFileSync** | Filtros incluir/excluir; una excepción compleja pide dos pares de carpetas [F4] | Ordena la sincronización para evitar cuellos de botella de espacio [F5] | Categoría «solo izquierda/derecha» [F2] | Categoría propia: misma fecha, distinto tamaño [F2] | Según variante: Espejo borra, Actualizar no [F1]; papelera o versiones [F3] | «Copia a prueba de fallos» [F5]; sin detalle de reanudación | Etiqueta de volumen o GUID en lugar de la letra [F7] |
| **Syncthing** | `.stignore`: gana el primer patrón que coincide [S3] | Se para bajo un mínimo libre [S5] | Se propaga; en «solo recibir» hay «Revert Local Changes», que borra lo añadido [S2] | Guarda una copia `.sync-conflict`; pierde la de fecha más antigua [S1] | Se propagan a todos [S4] | Archivo temporal conservado hasta un día [S1] | Marcador `.stfolder`; si falta, se para [S4] |
| **Beyond Compare** | Filtros y «Exclude» por elemento [B1] | No encontrado | «Orphans»: copiar, borrar o dejar [B1][B2] | No tocar, salvo orden explícita [B2] | Se ven en la vista previa; papelera si es posible, no en unidades de red ni servicios remotos [B1][B3] | No encontrado | Sesiones guardadas [B4] |
| **Finder / iPhone** | Todo, o listas, artistas, álbumes y géneros [A3] | Barra con lo que quedará libre **después** de sincronizar [A2] | No encontrado como lista | No encontrado para medios | Borrar en el Mac borra en el dispositivo, con aviso en la ayuda [A2] | Quejas de bloqueos sin registro [A5] (sec.) | Puede arrancar sola al conectar [A4]; una sola biblioteca por dispositivo [A1] |
| **Calibre** | Selección y «Enviar al dispositivo»; formato y plantilla de carpetas [C1] | No encontrado | Vista del dispositivo; se arrastra a la biblioteca [C1] | No encontrado | Acción aparte: «Remove matching books from device» [C1] | Registro por trabajo [C1] | Vista y búsqueda `ondevice` solo con el lector conectado [C1] |
| **Steam** | Juego a juego o en grupo [V1] (sec.) | Uso por disco: juegos, DLC y otros [V1] (sec.) | No aplica | Fuera de alcance | Desinstalar es explícito [V1] (sec.) | No encontrado | La SD se cambia entre equipos según Valve [V2] (sec.), con fallos contados por usuarios [V3][V4] (sec.) |
| **Playnite** | Escáner por carpeta y exclusiones [P1] | No encontrado | No hay sincronización con dispositivos en lo revisado | No aplica | Nunca quita solo un juego importado [P2] | No aplica | Exclusiones relativas a la carpeta [P1] |
| **RomM (Grout, Argosy, Tender)** | Plataformas, colecciones, juegos [R3][T1] | Tender: «Selected: X of Y · Z free» para las copias previas al borrado, y bloquea si no cabe [T3] | Partidas sin juego asociado: se omiten [R2] | `keep_both` por defecto en el protocolo [R1]; pregunta en Grout [R2] | Una sincronización normal no borra archivos ni partidas [T3] | Guarda el avance cada ~200 juegos y sigue [T1] | Identidad registrada [R1] |
| **EmuDeck CloudSync** | Partidas de los sistemas admitidos [E1] | No encontrado | No aplica | Avisa de «posibles conflictos» en el siguiente arranque [E1] | No encontrado | Aviso al siguiente arranque [E1] | Prueba manual con un archivo para saber si sube [E2] |

«No encontrado» significa que no apareció en las páginas revisadas, no que el programa no lo haga.

## 3. Lo que enseña cada uno

### FreeFileSync

- Compara por **ruta relativa**; solo si coincide mira fecha, tamaño o contenido [F2]. En Coverly eso no vale: cada perfil cambia carpetas y nombres. La pareja tiene que ser el juego (inferencia).
- Tres variantes con intención clara: en dos sentidos, Espejo y Actualizar. **Actualizar** es la más interesante: no borra en el destino y **tampoco vuelve a copiar lo que se borró allí** [F1]. Es lo que espera alguien que quitó un juego en la Anbernic para hacer sitio.
- Admite que en algunos móviles la fecha no se conserva y que por MTP puede hacer falta comparar por tamaño o contenido [F2]. Tolera 2 segundos de diferencia porque FAT guarda la fecha con esa precisión [F8], y en Windows un cambio de hora puede desplazar una hora todas las fechas de una tarjeta FAT o exFAT [F9].
- Los movimientos no se detectan en la primera sincronización, y algunos en FAT tampoco [F1].
- **Quejas (extracto):** en su foro hay usuarios que eligieron Espejo al revés y perdieron la carpeta buena (un caso habla de 150 GB) [F10]. El programa avisa cuando el cambio afecta a más de la mitad de los elementos, pero el usuario no lo vio. No pude abrir esos hilos (403).

### Syncthing

- **Marcador de carpeta:** si falta `.stfolder`, se detiene porque no sabe si se desmontó la unidad o se borró todo [S4]. Buena idea con un límite serio: si el marcador reaparece en una carpeta vacía, lo que falta cuenta como borrado [S4], y crear el marcador a mano es la causa habitual de los borrados masivos según el foro [S7] (sec.).
- «Override Changes» y «Revert Local Changes» **borran archivos** [S2], y su nombre no lo dice.
- La documentación avisa de que no es una copia de seguridad: los errores se propagan a todos los dispositivos [S4].
- Con portátiles retro: Knulli avisa de que sincronizar toda la carpeta de ROMs puede bloquear la SD minutos u horas [S8], y la guía de Retro Game Corps habla de gasto de batería en Android y de riesgo al sincronizar estados guardados [S9] (sec.).
- La configuración por rutas confunde: un usuario con Batocera y una Retroid tardó mucho en saber a qué carpeta apuntaba `~/` [S10] (sec.).

### Beyond Compare

- Separa bien **elegir método, ver el plan y ejecutar**, y deja excluir una operación suelta desde el plan [B1].
- Una carpeta con contenido mixto muestra que lleva copias **y** borrados [B2]. Sirve para la fila de un sistema.
- «Orphan» y «Mirror to Right» obligan a pensar en lados. **Queja (extracto):** un usuario eligió ver solo las diferencias sin huérfanos en la comparación, y la sesión de sincronización no lo respetó y quiso traerlo todo [B5]. La sincronización debe actuar sobre lo mismo que se está viendo, o decir claramente que no.

### Finder / iTunes con un iPhone

- Lo mejor es la **barra de espacio con el resultado previsto** y el detalle al pasar el puntero [A2]. También que «Aplicar» esté separado de marcar casillas [A1].
- Lo peor: «Erase and Sync» si el dispositivo venía de otro ordenador [A1], y que limpiar la biblioteca vacíe el dispositivo [A2].
- **Quejas (sec.):** Macworld recogió pasos eternos («Waiting for items to copy»), un archivo malo que lo para todo sin decir cuál, ausencia de registro, carátulas que no llegan, y una categoría «Other» que crece hasta impedir la sincronización aunque la barra diga que hay sitio [A5]. Es de la época de iOS 8. Hay hilos recientes parecidos, pero no pude abrirlos.

### Calibre con lectores

- El dispositivo es **otra vista de la misma ventana**: se abre, se ordena y se arrastra en los dos sentidos [C1].
- Permite tratar **cualquier carpeta como dispositivo** [C1]. Coverly ya piensa en «una ruta»; además es la forma de probarlo sin hardware.
- «Remove books» actúa sobre la biblioteca o el dispositivo según la vista abierta [C1]. Es peligroso: el mismo botón borra cosas distintas.
- El emparejamiento automático depende de los metadatos o del nombre del archivo; cuando falla, se empareja a mano y **uno por uno** [C2] (sec.).
- En macOS y Linux solo un programa puede usar un Android a la vez [C3]. El error tiene que decir qué otra app puede tenerlo abierto.

### Steam y Steam Deck

- El gestor de almacenamiento muestra cada unidad, ordena por tamaño y mueve en grupo [V1] (sec.). Ya inspiró §3.2; el bloque 4 debería parecerse a esa pantalla.
- **Quejas (sec.):** una SD con juegos no siempre se reconoce en otra Deck. A un usuario le ofreció formatearla; otros movieron carpetas a mano y acabaron con dos bibliotecas [V3][V4]. Uno dice haberlo hecho cinco veces [V4]. **Ante una tarjeta con datos que no se reconoce, nunca se ofrece borrarla.**
- En la nube, varios usuarios piden un botón para forzar subida o bajada cuando no se detecta la diferencia [V5] (sec.).

### Playnite y LaunchBox

- Playnite no quita solo un juego ya importado [P2]. Pero en el otro sentido eso deja juegos «instalados» que ya no están [P2]. Hace falta mostrar cuándo se comprobó por última vez.
- En LaunchBox piden quitar automáticamente los juegos que faltan, y la propia petición sugiere que siga siendo manual por defecto «para evitar sorpresas» [P3] (sec.).

### RomM y sus clientes

- El protocolo de RomM separa bien los papeles: el dispositivo manda su inventario con hashes y recibe una lista de operaciones `upload`, `download`, `conflict` o `noop` [R1]. Es un buen modelo para el plan de Coverly, aunque aquí no haya servidor.
- El diseño original preveía «gana la más reciente» y a la vez reconocía que **la hora de los dispositivos no es fiable** [R4]. Hoy hay estado por dispositivo.
- **Grout:** copia la partida local antes de bajar otra y aborta si la copia falla. En los conflictos, todo empieza en «Skip» y lo pendiente se vuelve a ofrecer [R2]. Al mapear plataformas, propone la carpeta correcta del firmware y deja «Skip», otra existente o una propia [R3].
- **Argosy:** una partida vacía cuenta como «sin partida» y nunca sustituye a una real [R5]. Tender también pregunta si la partida local parece vaciada o recortada [T2].
- **Tender:** si se cancela, lo terminado se queda; las limpiezas solo corren cuando la sincronización acaba entera; el plan caduca a los 30 minutos pero sigue legible; un sistema que ya no se sincroniza se marca en vez de desaparecer; el resumen cuenta lo que cambió, no el total [T1].
- **Límite:** emparejar por nombre falla cuando los nombres no coinciden. Grout pide mantenerlos iguales [R2]. Coverly ya tiene identidad por contenido y no debería heredar ese problema.

### EmuDeck

- Avisa de posibles conflictos, pero en el **siguiente** arranque [E1].
- Su ayuda para una partida que no aparece pide crear un archivo de prueba y mirar en la web del proveedor si llegó; en un caso, vaciar a mano las carpetas del equipo con partidas viejas [E2]. Coverly debería decir por juego: última vez leído, última vez enviado y dónde quedó.

## 4. Respuestas por tema

### 4.1 Reglas de selección y herencia

Los demás usan patrones de archivo, y las excepciones se complican pronto: FreeFileSync recomienda dos pares de carpetas con filtros distintos [F4], y en Syncthing cambia el resultado según el orden de las líneas [S3]. Para una persona con dos consolas eso sobra.

Propuesta (inferencia):

- **Un valor efectivo y su origen, siempre juntos:** «Mods: no · como Anbernic», «Cheats: sí · como PS2», «Mods: sí · solo este juego».
- **Tres valores internos:** heredar, sí, no. La casilla muestra el valor efectivo; un punto y un texto indican que está personalizado. No usar el guion de la casilla parcial para «heredado», porque ya significa «algunos».
- **«Volver al valor de PS2»**, con el nombre del nivel, en lugar de «Restablecer».
- **Aviso al cambiar un nivel alto:** «Cambia 212 juegos. 3 tienen su propia elección y se quedan como están.»
- **Lista de excepciones** por dispositivo, para encontrarlas meses después.
- **Separar dos preguntas:** qué juegos van y qué partes de cada juego van. Una sola matriz para las dos sería ilegible.
- Una parte que el emulador no usa se ve apagada con el motivo. No se copia en silencio ni desaparece.

### 4.2 Espacio

- Barra con **ahora** y **después**, y la cifra escrita: «Quedarán 12,4 GB de 128 GB».
- Desglose: juegos nuevos, partes nuevas, arte y listas, lo que se libera, otros archivos.
- Contar el **pico**, no solo el final: archivo temporal, copia previa al sobrescribir y conversiones.
- **La papelera en la misma tarjeta no libera espacio.** `.coverly-trash/` ya existe para discos sin Papelera. Si se usa en la SD, «Quitar 20 GB» deja el mismo libre. O la copia se guarda en el ordenador, o la barra lo dice.
- Si no cabe, explicar cuánto falta y qué quitar del plan. No elegir por el usuario, al revés que el «llenar el espacio libre» de Apple [A3].
- Un sistema de archivos con bloques grandes ocupa más que la suma de los tamaños. Dejar margen y llamarlo «aproximado» hasta medirlo.

### 4.3 Elementos solo en el dispositivo

No son sobrantes. Pueden ser juegos que solo existen ahí. Tres casos distintos:

1. **Coverly lo llevó y luego se quitó de la biblioteca o de la selección:** «Ya no está en tu selección». Se queda, con «Quitar del dispositivo…» aparte.
2. **Nunca pasó por Coverly:** «Solo en Anbernic», con «Traer a la biblioteca…».
3. **No se reconoce:** «Otros archivos». Se cuentan en la barra y no se tocan.

Licencias y claves (`prod.keys`, `.rap`, zRIF, `.tik`…): se reconocen solo por el nombre, no se abren ni se copian en ningún sentido. El plan dice «1 archivo de licencia no se copia» y nombra el archivo.

### 4.4 Conflictos

Para juegos, casi nunca hay un conflicto real, sino una **versión distinta**: región, revisión o formato. CHD frente a CUE/BIN es el mismo juego en otro formato y no debería pedir una decisión.

| Biblioteca desde la última vez | Dispositivo desde la última vez | Resultado |
|---|---|---|
| Igual | Igual | Nada |
| Cambió | Igual | Proponer actualizar |
| Igual | Cambió | Decir «Cambió en Anbernic»; no sobrescribir por defecto |
| Cambió | Cambió, mismo contenido | Nada; anotar como igual |
| Cambió | Cambió, distinto | Conflicto; empieza en «Dejar las dos como están» |
| Igual | Falta | «Lo quitaste en Anbernic»; no volver a copiar sin preguntar |
| Falta | Igual | Se queda; ver 4.3 |
| Sin foto anterior | Cualquiera | Primera vez: solo comparar y añadir |

En partidas (5.4): dos versiones con fecha, tamaño y dispositivo; copia antes de escribir; si la copia falla, no se escribe; una partida vacía o recortada nunca gana sola. La fecha orienta, no decide.

### 4.5 Borrados

- El botón principal **solo añade y actualiza**. Nunca borra.
- «Quitar del dispositivo…» es otra acción, con lista, tamaño y verbo claro.
- Antes de quitar, comprobar si la biblioteca tiene una copia legible. Si no la tiene, decirlo: «Es la única copia que Coverly conoce».
- Antes de quitar un juego, mirar si tiene partida en el dispositivo; se conserva.
- Si el plan toca una parte grande de la tarjeta, parar y decir la causa probable. El umbral se decide con pruebas.
- Vetar «espejo», «sobrescribir remoto» y «revertir» como nombres.

### 4.6 Interrupciones

- Escribir en un archivo temporal, comprobar y luego renombrar. Es lo que hace Syncthing [S1].
- Guardar el avance por juego. Al cancelar, lo terminado se queda.
- Las listas del frontend (`gamelist.xml` o equivalente) solo deben nombrar juegos completos. No dejar para el final de una copia de horas lo que hace visible el juego.
- Un archivo malo no para el resto. Se anota con su motivo y «Reintentar los 2 que fallaron».
- Al volver a conectar: «Se cortó con 38 de 52 juegos. Continuar». **Nunca sola**, igual que las reglas de PR #70 y #72. Antes, comprobar que es el mismo dispositivo.

### 4.7 Dispositivo que vuelve

- Reconocer por identidad, no por ruta ni por nombre visible.
- Cuatro estados distintos: **Conectado**, **No conectado**, **Conectado pero bloqueado o sin permiso** y **Es otro dispositivo o la tarjeta cambió**.
- Una lectura incompleta o vacía de un dispositivo que antes tenía juegos **no actualiza la foto**. Se dice «No se pudo leer Ayaneo. Desbloquéala y vuelve a intentarlo».
- Con el dispositivo ausente, enseñar lo último visto con su fecha. Calibre pierde esa columna al desconectar [C1].
- Al conectar, leer y avisar; no copiar. Apple permite lo contrario [A4].
- Una SD clonada puede compartir identidad con la original (inferencia). Si aparecen dos iguales o el contenido no encaja, preguntar.
- Una SD formateada o cambiada en la misma consola debe poder conservar la selección: «¿Es la nueva tarjeta de Anbernic?».

## 5. Qué hacer en Coverly

### 5.1 Patrones que tomar

| # | Patrón | De dónde |
|---|---|---|
| 1 | Comparar → revisar → aplicar, con el plan como objeto propio | FreeFileSync, Beyond Compare, Tender |
| 2 | Plan que caduca y sigue legible; se rehace si algo cambió | Tender |
| 3 | Barra con el espacio de después | Finder |
| 4 | El dispositivo como una vista más de la biblioteca | Calibre |
| 5 | No volver a copiar lo que se quitó en el dispositivo | FreeFileSync, «Actualizar» |
| 6 | Foto de la última sincronización por dispositivo | FreeFileSync, RomM |
| 7 | «Omitir» como inicio en conflictos y copia previa obligatoria | Grout |
| 8 | Pararse si no se puede asegurar que la carpeta es la buena | Syncthing |
| 9 | Resumen de cambios reales e historial | Tender |
| 10 | Una carpeta cualquiera como dispositivo | Calibre |
| 11 | Carpetas del firmware propuestas, con corrección manual | Grout |

### 5.2 Patrones que evitar

| # | Evitar | Por qué |
|---|---|---|
| 1 | Dos árboles de archivos enfrentados como vista principal | Los nombres cambian entre perfiles; a 900 px no caben |
| 2 | Espejo como modo, y más aún por defecto | Pérdidas por dirección equivocada |
| 3 | Sincronizar al conectar | El usuario puede haber conectado solo para cargar |
| 4 | Borrar en el dispositivo por limpiar la biblioteca | El caso de Apple |
| 5 | Ofrecer formatear o borrar una tarjeta desconocida | Quejas de Steam Deck |
| 6 | Un botón «Quitar» cuyo efecto depende de la vista | Calibre |
| 7 | Decidir por la fecha del dispositivo | FAT, MTP y relojes |
| 8 | Patrones de texto como forma de elegir | Orden y excepciones difíciles |
| 9 | «Error al sincronizar» sin juego ni motivo | iTunes, EmuDeck |
| 10 | Emparejar a mano de uno en uno | Calibre |
| 11 | Llamar «pendiente» a todo lo que solo está en la biblioteca | Miles de juegos no elegidos parecerían un problema |

### 5.3 Vocabulario

| Texto | Cuándo |
|---|---|
| **Al día** | Está y coincide con lo elegido |
| **Por copiar** | Elegido y no está |
| **Por actualizar** | Está, pero faltan partes o hay versión nueva |
| **Otra versión** | Otra región, revisión o formato |
| **Cambió en {dispositivo}** | Distinto de la última vez |
| **Solo en {dispositivo}** | No está en la biblioteca |
| **No elegido** | Está en la biblioteca y no se quiere llevar; oculto por defecto |
| **Sin comprobar** | No se ha leído todavía o la lectura falló |

Cada estado lleva icono y texto. «Al día» debe distinguir por dentro entre comprobado por contenido y supuesto por tamaño y fecha; leer una SD entera en cada conexión sería demasiado lento.

### 5.4 Pantalla a 1440×900

```
‹ Volver   Anbernic RG SP   Conectada            [Qué se lleva…]  [⋯]

████████████████████▓▓▓▓░░░░░░░░░░░░░░░░░▒▒
Juegos 71 GB    Se añaden 9,2 GB    Otros 4 GB    Quedarán 34 GB de 119 GB

[Por copiar 42] [Por actualizar 6] [Otra versión 3] [Solo en Anbernic 11] [Al día 812]
[Todos los sistemas ▾]  [Buscar…]

☑ Juego            Sistema   En la biblioteca   En Anbernic     Qué pasará      Tamaño
☑ Aurora Tales     GBA       Base, 1 DLC        No está         Copiar          18 MB
☑ Night Harbor     PS1       v1.1               v1.0            Actualizar     412 MB
☐ Bright Circuit   SNES      USA                Europa          Dejar igual          —

48 juegos, 9,2 GB, unos 14 min                 [Revisar y copiar]
```

- **Una fila por juego**, no por archivo. Se abre en el sitio y enseña las partes, como en Almacenamiento.
- La columna «Qué pasará» es la importante. Es texto, no solo flechas.
- El panel derecho no hace falta para el plan; la fila abierta basta.
- La barra puede partir de `DiskBar` y la tabla de `GamesTable`, que ya es virtual (`src/components/storage/`, ramas de PR #83 y #84). `DiskBar` dibuja hoy el estado actual; el «después» sería nuevo.

### 5.5 Pantalla a 900×700

900 px es el ancho mínimo actual de la ventana (`src-tauri/tauri.conf.json`, PR #83).

- Columnas: casilla, juego con el sistema debajo, «Qué pasará» y tamaño. Las otras dos pasan a la fila abierta.
- Los filtros de estado pasan a un menú con el número: «Por copiar 42 ▾».
- La barra de espacio queda en una línea con dos cifras: «Se añaden 9,2 GB · Quedarán 34 GB».
- La barra de acción se queda fija abajo; cabecera y espacio no deberían pasar de un tercio de la altura.
- «Qué se lleva…» ocupa la pantalla, no un diálogo sobre la tabla.

### 5.6 Qué se lleva

Orden: plantilla, partes, sistemas y excepciones.

```
Qué se lleva a Anbernic RG SP
Juegos    (•) Los que elijo   ( ) Una colección ▾   ( ) Sistemas enteros
Partes    ☑ Actualizaciones  ☑ DLC  ☐ Mods  ☐ Trucos  ☐ Extras ▸

Distinto en algunos sistemas
  PS2      Trucos: sí                               [Volver al valor de Anbernic]
Distinto en 3 juegos                                                    [Ver]
```

El juego base va siempre y no necesita casilla. En la ficha de un juego basta una línea por dispositivo: «Anbernic: al día · Ayaneo: por copiar, 1,2 GB».

### 5.7 Dos dispositivos

Con una Anbernic y una Ayaneo no hace falta un panel de flota:

- Dos entradas junto a las ubicaciones, bajo **Dispositivos**, separadas de los discos. Un dispositivo no guarda la biblioteca.
- Filtro en la biblioteca: «En Anbernic», «En Ayaneo», «En ninguna».
- Cada una con su selección y su plan. Un plan conjunto obliga a explicar dos barras y dos fallos a la vez.
- «Usar la misma selección que Anbernic» copia una vez; no las enlaza.
- La Ayaneo por USB puede ser más lenta y dar menos datos. Mostrar el mismo flujo, con el motivo cuando algo quede «Sin comprobar».

### 5.8 Primer uso

1. Conectar y elegir: «Encontramos una tarjeta con carpetas de Anbernic».
2. Nombre, icono y perfil, con la detección corregible.
3. Leer. **No se escribe nada.**
4. Mostrar lo encontrado: «812 juegos que ya tienes, 11 que solo están aquí».
5. Proponer que lo que ya está en los dos sitios sea la selección inicial. Así el primer plan sale casi vacío y no asusta.

## 6. Pruebas que salen de esta investigación

- Montaje vacío, a medias o sin permiso con foto anterior: cero borrados propuestos.
- Dispositivo retirado a mitad de un archivo: ni juego roto con nombre final ni entrada en la lista.
- Fechas desplazadas una hora y dos segundos: ningún juego «Por actualizar» si el contenido coincide.
- Juego quitado en el dispositivo: no vuelve a copiarse solo.
- Juego quitado de la biblioteca: sigue en el dispositivo.
- Dos tarjetas con la misma identidad: Coverly pregunta.
- Plan abierto y tarjeta cambiada por otra: no se aplica.
- Archivo de licencia: aparece en el plan como no copiado y no se abre.
- Cambio de regla en un nivel alto: las excepciones no cambian.

## 7. Límites de esta investigación

- El soporte de Steam carga el texto con JavaScript y no se pudo leer. Lo de Steam es prensa y foro.
- El foro de FreeFileSync, el de Beyond Compare y los hilos de Apple no se pudieron abrir. Lo que sale de ellos está marcado o no se usa.
- La documentación de Apple citada es de distintas versiones de macOS; el Finder actual puede variar.
- No se encontraron cifras de cuántos usuarios sufren cada problema. Las quejas muestran que existe, no su frecuencia.
- No se confirmó cómo resuelve EmuDeck un conflicto por dentro.

## 8. Fuentes

Leídas el 2026-12-22.

**FreeFileSync**
- [F1] https://freefilesync.org/manual.php?topic=synchronization-settings
- [F2] https://freefilesync.org/manual.php?topic=comparison-settings
- [F3] https://freefilesync.org/manual.php?topic=versioning
- [F4] https://freefilesync.org/manual.php?topic=exclude-files
- [F5] https://freefilesync.org/faq.php
- [F6] https://freefilesync.org/manual.php?topic=tips-and-tricks
- [F7] https://freefilesync.org/manual.php?topic=variable-drive-letters
- [F8] https://freefilesync.org/manual.php?topic=expert-settings
- [F9] https://freefilesync.org/manual.php?topic=daylight-saving-time
- [F10] Resultados de búsqueda del foro, sin poder atribuir cada dato a un hilo concreto: https://freefilesync.org/forum/viewtopic.php?p=37957, https://freefilesync.org/forum/viewtopic.php?p=42031, https://freefilesync.org/forum/viewtopic.php?p=42963 (extracto; 403 al abrirlos)

**Syncthing**
- [S1] https://docs.syncthing.net/users/syncing.html
- [S2] https://docs.syncthing.net/users/foldertypes.html
- [S3] https://docs.syncthing.net/users/ignoring.html
- [S4] https://docs.syncthing.net/users/faq.html
- [S5] https://docs.syncthing.net/users/config.html
- [S6] https://forum.syncthing.net/t/syncthing-deleted-all-files-on-every-device/20518 (sec.; la causa exacta no quedó confirmada en el hilo)
- [S7] https://forum.syncthing.net/t/an-understandable-conflict-with-mass-deletion-using-st-with-a-very-old-mobile-phone/19009 (sec.)
- [S8] https://knulli.org/configure/syncthing/
- [S9] https://retrogamecorps.com/2024/08/11/guide-using-syncthing-with-retro-handhelds/ (sec.)
- [S10] https://forum.syncthing.net/t/syncthing-directory-on-batocera/23667 (sec.)

**Beyond Compare**
- [B1] https://www.scootersoftware.com/v5help/dir_sync_how_to_sync.html
- [B2] https://www.scootersoftware.com/v4help/dir_sync_understanding_the_display.html (versión 4)
- [B3] https://www.scootersoftware.com/v5help/sessiondirsynchandling.html
- [B4] https://www.scootersoftware.com/v5help/viewdirsync.html
- [B5] https://www.scootersoftware.com/vbulletin/forum/beyond-compare-3-discussion/folder-compare/333-folder-sync-first-impressions?p=16373 (extracto; versión 3)

**Apple**
- [A1] https://support.apple.com/102471
- [A2] https://support.apple.com/guide/mac-help/mchlde9a31f1/15.0
- [A3] https://support.apple.com/en-euro/guide/mac-help/-mchlbf6a1fab/13.0/mac/13.0
- [A4] https://support.apple.com/guide/mac-help/mchl923c1147
- [A5] https://www.macworld.com/article/224715/itunes-syncing-is-broken-apple-please-fix-it.html (sec.; época de iOS 8)

**Calibre**
- [C1] https://manual.calibre-ebook.com/gui.html
- [C2] https://www.mobileread.com/forums/showthread.php?p=3956731 (sec.)
- [C3] https://manual.calibre-ebook.com/faq.html

**Steam**
- [V1] https://www.pcgamer.com/steam-now-has-a-better-downloads-page-and-storage-manager (sec.)
- [V2] https://www.pcgamer.com/hardware/valve-recommends-sharing-your-game-library-on-sd-card-between-steam-deck-steam-frame-and-steam-machine (sec.)
- [V3] https://steamcommunity.com/app/1675200/discussions/0/7529517132613883658 (sec.)
- [V4] https://steamcommunity.com/app/1675200/discussions/0/5057002258672548404 (sec.)
- [V5] https://steamcommunity.com/app/1675200/discussions/0/3269060419609227517 (sec.)

**Playnite y LaunchBox**
- [P1] https://api.playnite.link/docs/manual/features/emulationSupport/addingEmulatedGames.html
- [P2] https://api.playnite.link/docs/manual/library/games/faq.html
- [P3] https://feedback.launchbox-app.com/p/auto-remote-titles-from-lb-when-game-no-longer-exists (sec.)

**RomM y clientes**
- [R1] https://docs.romm.app/4.9.0/developers/device-sync-protocol/
- [R2] https://grout.romm.app/usage/save-sync/
- [R3] https://grout.romm.app/usage/guide/
- [R4] https://github.com/rommapp/romm/discussions/2199 (propuesta inicial)
- [R5] https://github.com/rommapp/argosy-launcher/wiki/Save-Sync
- [T1] https://danielcopper.github.io/romm-tender/user-guide/syncing-your-library/
- [T2] https://danielcopper.github.io/romm-tender/user-guide/save-sync/
- [T3] https://danielcopper.github.io/romm-tender/user-guide/managing-games/
- [T4] https://raw.githubusercontent.com/danielcopper/romm-tender/main/README.md (leído a través de la dirección anterior del repositorio, `decky-romm-sync`)

**EmuDeck**
- [E1] https://manual.emudeck.com/using-app/10_cloud_saves
- [E2] https://emudeck.github.io/cloudsync

## Sin confirmar

- Steam Support pages load their text with JavaScript and could not be read; Steam findings rest on press and forum posts.
- FreeFileSync forum threads returned 403; the 150 GB loss and the warning above 50% of items come only from a search summary and cannot be tied to a specific thread.
- The Beyond Compare forum thread returned 403; the complaint is from a search summary and concerns version 3.
- Apple community threads could not be opened, so recent complaints about stuck Finder syncs are unconfirmed; the documented complaints are from the iOS 8 era.
- How EmuDeck CloudSync resolves a conflict internally was not found.
- Free-space preview in Beyond Compare, calibre and Playnite was not found in the pages read; that does not prove it is absent.
- How often each problem happens: no figures were found, only individual complaints.
- Whether the Ayaneo or the Anbernic preserves modification times, reports free space correctly or returns an empty listing when locked was not tested; that is the user's hardware test.
- The proposed layouts, vocabulary and inheritance model are inferences and have not been tested with a user.
