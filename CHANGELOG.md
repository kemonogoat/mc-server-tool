# Cambios

Formato basado en [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/); las versiones siguen [SemVer](https://semver.org/lang/es/).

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
