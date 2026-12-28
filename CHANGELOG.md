# Cambios

Formato basado en [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/); las versiones siguen [SemVer](https://semver.org/lang/es/).

## [4.17.0] — 2026-12-28

### Añadido
- **Cuevas de Fallen Cities:** dos interruptores para el mundo nuevo, «Menos cuevas» y «Cavernas de cristal gigantes», que se pueden combinar. Están en la página «Cuevas» de ReTerraForged (sin vista previa, en «Mundo nuevo») y solo salen con Fallen Cities marcado.

### Cambiado
- **Fallen Cities 2.11.0:** se instalan también Create Nuclear, Power Grid (con Architectury) e Immersive Vehicles con sus paquetes de coches y aviones.
- La página de Mods abre antes: los `.jar` se leen en varios hilos y sus huellas se guardan entre sesiones.
- Exportar la instancia tarda menos: las huellas para Modrinth se calculan en varios hilos.

### Quitado
- **Infinite Railways:** queda Railways Untold para las vías. El `.jar` que ya esté en un servidor pasa a `mods-retirados/`, sin borrarse, y la app lo avisa.
- **Dynamic Waters: Flowing Rivers:** con ReTerraForged solo da corriente al último tramo de los ríos, junto al mar, y deja el mundo sin barrancos; con sus propios ríos el mundo no llega a generarse. Su `.jar` también pasa a `mods-retirados/`, salvo si el servidor puede tener ríos hechos por el mod, que sin él se vaciarían.

### Arreglado
- La instancia exportada lleva todos los mods, también los de terreno, estructuras y rendimiento que antes se quedaban fuera por ser de servidor.

## [4.16.0] — 2026-12-27

### Cambiado
- **Fallen Cities 2.10.0:** se instalan como obligatorios Create Aeronautics, Sable, Copycats+, Create: Connected y Diesel Generators. Ya no se ponen Crafts & Additions, Drive By Wire, Big Cannons ni FramedBlocks, que el mod dejó de usar.

### Arreglado
- La app reconoce los mods que van dentro de otro `.jar`: «Optimizar servidor» ya no vuelve a instalar Structure Layout Optimizer si Fallen Cities lo trae.

## [4.15.0] — 2026-12-23

### Añadido
- **Optimizar servidor:** un botón en Mods que instala los mods de rendimiento solo de servidor que haya para tu versión y loader (Lithium, FerriteCore, ModernFix, C2ME, ServerCore…). Los enseña antes, comprueba que encajen con lo que ya tienes y los jugadores no instalan nada.
- **Instancia para Prism** con los argumentos de Java puestos, válidos con cualquier RAM; la RAM la sigue eligiendo cada jugador. Para Modrinth y CurseForge, que no los admiten, van en un `.txt`.

### Cambiado
- Un servidor nuevo ya no enseña en Mundos un «world» que no existe. Se genera al encender, y «Nuevo mundo» propone ese nombre.
- **Descargas:** solo el `.AppImage` para Linux y el `.exe` para Windows, ahora suelto y sin necesitar Visual C++. Ya no se publican el `.tar.gz` ni el `.zip`.

### Arreglado
- **Arrastrar archivos en Wayland** (KDE Plasma, GNOME, Hyprland…): no funcionaba nada, ni mods ni datapacks ni imágenes.
- Al arrastrar, un archivo con un nombre raro o que ya no existe no impide soltar los demás.
- En Windows, soltar una imagen sobre un servidor de la lista usa ese servidor aunque el ratón no se mueva después.
- Las librerías que piden los mods de Fabric cuentan para decidir qué va en el pack para clientes.

## [4.14.1] — 2026-12-23

### Añadido
- **Fallen Cities puesto a mano:** si su `.jar` ya está en la carpeta `mods`, sale marcado en «Nuevo mundo», también cuando había un mundo a medias. La app usa ese archivo y descarga solo los mods que le falten. Si lo desactivaste, sigue desactivado.

### Cambiado
- Las líneas y paradas de Infinite Railways quedan un 50 % más separadas en los mundos nuevos.

## [4.14.0] — 2026-12-22

### Añadido
- **Buscador de mods sin fin:** al bajar se cargan más resultados. Además de la lista hay una **cuadrícula** con solo el icono y el nombre; la app recuerda cuál usas.
- **Exportar como instancia:** el pack para clientes también sale completo, con su versión de Minecraft, su loader y los mods, en `.mrpack` (Prism, Modrinth; pesa poco porque los mods se descargan de Modrinth) y `.zip` (CurseForge). El zip con solo mods sigue estando.
- **TPS del servidor** en la cabecera, junto a la CPU y la RAM, con los ms por tick. En Vanilla y Fabric, desde la 1.20.3.
- **Semilla anterior:** una flecha junto a la semilla vuelve a las últimas 50.
- **C2ME OpenCL sin tener Java 25:** se puede marcar y la app instala la 25 del mismo proveedor que ya usa el servidor, avisando antes.

### Cambiado
- **Todos los servidores nuevos usan el puerto 25565**, también las copias, salvo que se cambie a mano. Antes, el segundo se creaba en el 25566 sin avisar. Si al encender uno el puerto está ocupado, la app dice por quién.
- **Cerrar la ventana ya no cierra la app:** sigue en segundo plano con un icono en la bandeja del sistema, y los servidores no se apagan. La primera vez lo explica y deja salir del todo; después, se sale con clic derecho en el icono.
- Abrir la app cuando ya está abierta enseña esa ventana en vez de arrancar otra.
- Los presets propios guardan también la semilla y la recuperan al cargarlos. Los guardados antes no la tienen y dejan la que haya.
- La zona que se pregenera se ve más transparente en el mapa.
- Sound Physics y otros mods de gráficos o sonido que Modrinth marca como «opcionales» en el servidor cuentan ya como mods de cliente, igual que las librerías que solo usan ellos.

### Arreglado
- **Tailscale ya instalado:** si estaba apagado o sin sesión, la app creaba un segundo equipo en la red y volvía a pedir la cuenta. Ahora conecta el que ya hay.
- Al lado de la dirección para compartir sale la de este PC (`localhost:25566`) cuando el puerto no es el normal: sin él Minecraft no lo encuentra.
- En Linux no se podían arrastrar archivos a la ventana: el cursor decía «no permitido».
- En el editor de ReTerraForged, los clics en zonas vacías llegaban a la pantalla de detrás: podía abrirse «Importar mundo» al tocar encima del mapa.

## [4.13.0] — 2026-12-22

### Añadido
- Fallen Cities instala también los mods de sus trenes: Steam 'n' Rails (desde la 0.3.0) y FramedBlocks. Copia además los trenes y estaciones que tengas en `fallencities/`.

### Cambiado
- Fallen Cities se descarga directamente de su repositorio, que ahora es público: ya no hace falta una cuenta de GitHub ni se usa tu sesión.

## [4.12.0] — 2026-12-22

### Añadido
- **Fallen Cities** en los mods complementarios, solo en servidores NeoForge 1.21.1: ciudades abandonadas enormes. Instala también Create, Create Deco, Another Furniture y los mods de sus coches (Create Aeronautics, Sable, Copycats+, Create: Connected, Diesel Generators, Crafts & Additions, Drive By Wire y Big Cannons), y reactiva los que estuvieran desactivados. Su repositorio es privado: la app lo descarga con tu sesión de GitHub o usa el `.jar` de tu carpeta de Descargas.
- Antes de poner Fallen Cities se comprueba que sus mods encajan entre sí y con el NeoForge del servidor. Si no, avisa y no lo deja a medias.
- Si tienes edificios o vehículos propios en `fallencities/`, dentro de la carpeta de la aplicación, se copian al servidor sin pisar lo que ya haya.

### Arreglado
- Los jugadores reciben por modSyncer (y en el pack para clientes) los mods que necesita cualquiera de los suyos. Create se quedaba fuera porque Modrinth lo da por opcional en el cliente.

## [4.11.0] — 2026-12-22

### Añadido
- **Guardar preset** en el editor de ReTerraForged: guarda los ajustes del terreno con tu nombre y aparecen en todos tus servidores. Se pueden cambiar y borrar.
- **Lo que dejas a medias se conserva**: si sales del editor o se cierra la app, al volver sigue todo como estaba, también al configurar un mundo guardado.
- **Zona de pregeneración a tu medida**: escribes el radio en bloques (al lado salen los chunks) y eliges forma cuadrada, de rombo o circular. El mapa la enseña en rojo, a escala.
- Si pregeneras sin elegir punto de aparición, el mapa propone uno en tierra y lo usa.

### Cambiado
- El deslizador de estructuras se llama **Separación universal de estructuras**.
- Los mods de YUNG ya no están en la lista de complementarios.
- Icono con líneas más gruesas y colores más vivos. Cambia de archivo para que los menús no sigan enseñando la miniatura vieja.

## [4.10.0] — 2026-12-22

### Añadido
- **Epic Terrain** como tipo de mundo (NeoForge y Fabric, de 1.20 a 1.21.8), con sus mods complementarios y sin vista previa. Con mods de biomas usa solo su variante compatible.
- **Guardar mundo**: el editor deja el mundo preparado en la lista de Mundos, y allí eliges **Crear mundo** o **Configurar**. Los mods se instalan al crearlo.
- **Mods complementarios** en una sola lista, solo con los que tienen versión para tu servidor y un botón (i) que abre la página de cada uno. Nuevos: William Wythers' Overhauled Overworld, Dungeons and Taverns, Towns and Towers, Explorify, YUNG's (mazmorras, minas, fortalezas del Nether e isla del End), Dynamic Waters, Create: Infinite Railways (o Railways Untold donde no exista) y C2ME OpenCL (GPU), este último solo si hay Java 25 y un driver compatible.
- **Separación de estructuras**: un deslizador de ×0.25 a ×4 para todas, también las de los mods.
- **Punto de aparición** con clic derecho en el mapa; la pregeneración se centra ahí.
- **22 presets propios** para ReTerraForged: 10 serios y 12 «Fun».

### Cambiado
- El resource pack **Sparkles** va solo con cualquier mod de Stardust Labs y llega a los jugadores por modSyncer, opcional. Ya no se pone en `server.properties`.
- Dynamic Waters con ReTerraForged usa los ríos del terreno y solo les da corriente: con los suyos el mundo no llegaba a generarse.
- Infinite Railways se ajusta para que las vías sigan el suelo, y se instala con una versión de Railways Untold que sí funciona con él.
- Volver a un mundo creado desde la app reactiva los mods que otro mundo hubiera desactivado.
- Icono nuevo: el bloque solo, más grande, sin fondo y con colores vivos.

### Arreglado
- La dirección IP ya no se monta sobre la CPU en la cabecera: las gráficas ceden el ancho necesario.
- La pregeneración empieza aunque Chunky recordara una tarea de otro mundo.

## [4.9.0] — 2026-12-22

### Añadido
- **ReTerraForged como tipo de mundo** en «Mundos → Nuevo mundo»: eliges la versión (salen todas las de su repositorio para tu Minecraft y loader), la app la descarga, comprueba su huella y abre el editor con el nombre y la semilla que pusiste. En NeoForge y Fabric de otras versiones (desde 1.21.1) crea el mundo con el preset por defecto.
- **Mods de Stardust Labs** en el editor: Incendium, Nullscape, Structory, Structory: Towers y Amplified Nether, además de Terralith. «Todo Stardust Labs» los pone de una vez (menos Amplified Nether, incompatible con Incendium).
- **Sparkles**, su resource pack: se pone en `server.properties` y cada jugador lo recibe al entrar.

### Arreglado
- La vista previa ya no reserva de golpe toda la RAM del servidor, y se cierra en el acto si cancelas o cierras la app mientras arranca.
- Los jars que NeoForge 1.21 rechazaría (como Structory: Towers 1.0.17) se cambian por la versión anterior que sí funciona.
- Los errores de la vista previa enseñan la causa en vez de la traza de Java.

## [4.8.0] — 2026-12-21

### Añadido
- **Editor de ReTerraForged** en «Mundos → Nuevo mundo»: si el servidor es NeoForge 1.21.1 y tiene ReTerraForged, se abre su creador de mundos completo fuera del juego. Incluye sus 13 presets y sus 11 páginas de ajustes (con el texto del propio mod en cada idioma), un buscador de ajustes y marcas en las páginas cambiadas; el clic derecho devuelve un ajuste al valor del preset.
- Su **vista previa**, dibujada por el propio mod: tipos de bioma, biomas, puntos de transición, temperatura, humedad, regiones de bioma, ruido macro y regiones de terreno. Se puede arrastrar, hacer zoom con la rueda y pasar el ratón para ver terreno, bioma y altura; el clic copia las coordenadas.
- **Mods de biomas** desde el editor: Terralith, Biomes O' Plenty o Regions Unexplored se descargan de Modrinth con sus dependencias y la vista previa se reinicia para cargarlos. Con Terralith, el modo «Biomas» ya enseña sus biomas.
- **Pregeneración con Chunky** (y C2ME opcional): al crear el mundo eliges un radio y, al encender el servidor, la app lanza Chunky sola alrededor del spawn.
- `bridge/`: mod NeoForge pequeño (`mcst-bridge.jar`) que arranca el servidor en modo vista previa, sin abrir puerto ni mundo, y atiende al editor por 127.0.0.1. Solo se copia en `mods/` mientras el editor está abierto.
- `tools/rtf_schema.py` genera la lista de ajustes del editor a partir del mod descompilado.

### Cambiado
- Icono nuevo: un bloque de hierba que se carga por franjas de abajo arriba (`assets/icon.svg`). El acceso directo de Linux se actualiza solo.

## [4.7.0] — 2026-12-21

### Añadido
- **e4mc** como método de host: la app instala el mod en servidores Fabric, Quilt, Forge y NeoForge si existe para su versión, y muestra la dirección que da al arrancar.
- Pros y contras de cada método de host en el selector; playit.gg primero (el más fácil) y Tailscale después (la mejor conexión).
- `tools/i18n_check.py`: comprueba la tabla de traducciones contra el código; el CI lo ejecuta en cada versión.
- `CONTRIBUTING.md` y secciones del README sobre cómo entran tus amigos, la clave de API de CurseForge e idiomas.

### Cambiado
- Limpieza de código sin usar (funciones, propiedades y callbacks de la interfaz) y de traducciones que ya no se usaban.
- La ayuda del host en el asistente tiene sitio para cuatro líneas.

## [4.6.1] — 2026-12-21

### Documentación
- README nuevo y documentación completa en `docs/`: guía de uso, host y conexión, solución de problemas, archivos y formatos, arquitectura y desarrollo.
- Historial de cambios recopilado en este archivo.

## [4.6.0] — 2026-12-20

### Añadido
- **Análisis de crashes:** si el servidor se cae, la consola termina con `CRASH SUSPECT:` en grande con los mods sospechosos, la causa, la entidad o bloque, el jugador y explicaciones para casos conocidos (sin memoria, puerto ocupado, dependencias que faltan). El informe completo se guarda en `logs/`.
- **Visor de logs:** botón «Abrir logs» con todos los logs y crash reports por fecha, `.gz` incluidos.
- **Gráficas** de CPU y RAM en la cabecera (una muestra cada 5 s, últimos 3 minutos) y temperatura de la CPU.

### Cambiado
- Consola: avisos en amarillo, errores en rojo y las trazas con el color de su error.
- Reiniciar y Encender/Apagar con el mismo ancho; mismo espacio entre todos los elementos de la lista de servidores.
- La IP parpadea una sola vez (1/4 s) al copiarla. «Whitelist activada» sin aclaración.

## [4.5.0] — 2026-12-20

### Añadido
- **Siete idiomas** (español, inglés, portugués, alemán, ruso, chino y japonés) según el idioma del sistema.
- Buscador: filtros propios de Modrinth (entorno, categorías, código abierto) y de CurseForge (árbol de categorías), orden de cada web y clic derecho → «Abrir página».

### Cambiado
- Iconos del buscador en paralelo, con caché y soporte WebP; conexión HTTP reutilizada.
- Ajustes: el icono se cambia con «Elegir imagen» o arrastrando, no al pulsarlo.
- Clic derecho en toda la fila de un servidor; zonas de clic del tamaño que se ve.
- Menos memoria: arenas de glibc limitadas y `malloc_trim` tras las tareas.

### Corregido
- Las descripciones del buscador se montaban sobre la fila siguiente.
- Los logos de Modrinth y CurseForge desaparecían con el botón activo.

## [4.4.0] — 2026-12-20

### Cambiado
- Interfaz cuadrada y más compacta: asistente centrado al alto de su contenido, desplegables compactos, interruptor de cada mod a la izquierda.
- Modrinth y CurseForge con su logo y su color.

## [4.3.0] — 2026-12-20

### Añadido
- Quilt como tipo de servidor.
- modSyncer universal (Forge, NeoForge, Fabric, Quilt) en todos los servidores con mods.
- AppImage para Linux.
- Buscador: categorías, orden y pestaña de modpacks.

### Cambiado
- El host queda en segundo plano y se reconecta al abrir la aplicación.
- Vuelo y PvP activados por defecto; modo Hardcore.

## [4.2.0] — 2026-12-20

### Añadido
- **Host:** playit.gg, Tailscale, ZeroTier o IP propia (UPnP); la aplicación instala y conecta el servicio y muestra la IP.
- **Calcite** como tipo de servidor (sin Java).
- Descarga de mods, plugins, datapacks y modpacks de **Modrinth** y **CurseForge**, con dependencias automáticas.
- Importación de jars, zips, carpetas y modpacks, también arrastrando.
- Pack para clientes con modSyncer y detección cliente/servidor vía Modrinth.

## [4.1.0] — 2026-12-17

### Cambiado
- Asistente y ajustes más limpios; RAM, puerto y distancias se escriben a mano.
- `server-icon.png` generado con las iniciales para servidores sin icono.
- Tipo de mundo «Custom».

## [4.0.2] — 2026-12-17

### Cambiado
- La ventana se abre maximizada.

## [4.0.1] — 2026-12-17

### Corregido
- La página Miembros cerraba la aplicación.
- Escala incorrecta en X11 sin `Xft.dpi`.

## [4.0.0] — 2026-12-17

### Cambiado
- **Reescrita en Rust + Slint:** un solo binario, unos 30 MB de RAM frente a ~200 MB de la versión en Java, y texto con antialiasing.

### Añadido
- Detector de mods de cliente.
- Mundo nuevo con semilla y tipos de mundo de los mods.
- Selección arrastrando en todas las listas.

## [3.0.0] — 2026-12-17

### Cambiado
- ServerSetup pasa a llamarse **mc-server-tool**, con toda la interfaz en una sola ventana: lista de servidores a la izquierda y páginas del servidor elegido a la derecha.
- Los servidores y ajustes de ServerSetup se migran solos.

## [2.0.0] — 2026-12-17

- Primera versión pública como **ServerSetup** (Java Swing): creación de servidores Vanilla, Paper, Purpur, Fabric, Forge y NeoForge, consola, mods, datapacks, mundos, configs y whitelist.
