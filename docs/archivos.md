# Archivos y formatos

MC Server Tool guarda poco y en texto plano: todo se puede leer y editar a mano, y un servidor creado con la aplicación arranca sin ella.

## Carpeta de la aplicación

| Sistema | Ruta |
|---|---|
| Linux | `$XDG_DATA_HOME/mc-server-tool`, normalmente `~/.local/share/mc-server-tool` |
| Windows | `%APPDATA%\mc-server-tool` |
| macOS | `~/Library/Application Support/mc-server-tool` |

| Archivo | Contenido |
|---|---|
| `settings.properties` | Ajustes de la aplicación (ver abajo). |
| `runtimes/` | Las Java descargadas (GraalVM, Temurin, Zulu), compartidas por todos los servidores. Son archivos comprimidos descomprimidos aquí: no se instala nada en el sistema ni se añaden entradas al menú de aplicaciones. |
| `sha1.tsv` | Caché de las huellas SHA-1 de los mods, para no volver a leerlos enteros. |
| `modrinth-sides.json` | Caché de qué lado (cliente o servidor) es cada mod según Modrinth. |
| `rtf-presets.json` | Presets propios del editor de ReTerraForged. |
| `fallencities/` | Opcional, lo pones tú: edificios (`packs/`) y vehículos (`vehicles/`) para Fallen Cities. Se copian a `config/fallencities/` de cada servidor donde se instala. |
| `logo.png` | Icono de la entrada del menú de aplicaciones (Linux). |
| `instance` | Puerto local y clave de la aplicación abierta: abrirla otra vez enseña esa. |

### settings.properties

| Clave | Valor |
|---|---|
| `location` | Carpeta donde se crean los servidores nuevos. Por defecto `~/Documents/mcservers` (o `~/mcservers`). |
| `servers` | Rutas de los servidores de la lista, una por línea. |
| `selected` | Ruta del servidor elegido al cerrar. |
| `curseforgeKey` | Clave de API de CurseForge, si se ha puesto. |
| `browseGrid` | `true` si el buscador se muestra en cuadrícula. |
| `trayNotice` | `true` cuando ya se explicó que al cerrar sigue en segundo plano. |

## Carpeta de cada servidor

Además de los archivos normales de Minecraft (`server.properties`, `eula.txt`, `mods/`, `world/`…), la aplicación usa:

| Archivo | Contenido |
|---|---|
| `mc-server-tool.properties` | Datos del servidor para la aplicación (ver abajo). |
| `jvm-flags.txt` | Flags JVM, uno por línea. Las líneas que empiezan por `#` se ignoran. |
| `start.sh` / `start.bat` | Arrancan el servidor sin la aplicación, con la misma Java y los mismos flags. |
| `mc-server-tool-icon.png` | Icono grande que muestra la aplicación. |
| `server-icon.png` | Icono de 64×64 px que ven los jugadores en Minecraft. |
| `mods/*.jar.disabled` | Mods y plugins desactivados. |
| `mc-server-tool-rtf.json` | Lo que quedó a medias en el editor de mundos. |
| `<mundo>/mc-server-tool-world.json` | Mundo preparado en el editor: semilla, mods, preset, pregeneración… |
| `mc-server-tool-pregen.txt` | Punto de aparición y pregeneración pendientes para el primer arranque. |
| `mods-retirados/` | Mods que la app ha dejado de ofrecer porque no funcionan bien (Infinite Railways y Flowing Rivers). Se apartan aquí sin borrarse. |
| `<mundo>/datapacks-disabled/` | Datapacks desactivados. |
| `backups/<mundo>@<mes>-<día>-<hora>.<minuto>.zip` | Copias de seguridad de mundos. |
| `logs/mcst-crash-<fecha>.txt` | Informe completo de cada crash: resumen, crash report y final de la consola. |

### mc-server-tool.properties

| Clave | Valor |
|---|---|
| `name` | Nombre que se ve en la lista. |
| `loader` | `VANILLA`, `CALCITE`, `PAPER`, `PURPUR`, `FABRIC`, `QUILT`, `FORGE` o `NEOFORGE`. |
| `mc` | Versión de Minecraft. |
| `java` | Ruta del ejecutable de Java, o `local` para `java/bin/java` dentro del servidor. |
| `javaMajor` | Versión principal de Java (8, 17, 21…). |
| `ramMb` | RAM máxima en MB. |
| `gc` | Recolector: `AIKAR` (G1) o `ZGC`. |
| `premium` | `true` para cuentas premium (`online-mode=true`). |
| `host` | `playit`, `tailscale`, `zerotier`, `e4mc`, `own` o `lan`. |
| `zerotierNet` | ID de la red de ZeroTier. |
| `jar` | Jar del servidor (Vanilla, Paper, Purpur, Fabric, Quilt). |
| `unixArgs` / `winArgs` | Archivo de argumentos de Forge y NeoForge modernos (`@libraries/…/unix_args.txt`). |
| `exe` | Ejecutable nativo, sin Java (Calcite). |
| `plannedWorld` | Mundo creado en **Nuevo mundo** que se genera al encender. |
| `iconGenerated` | `true` si el icono son las iniciales generadas, no una imagen elegida. |

El comando de arranque se forma así:

- con `exe`: `<exe> nogui`;
- si no: `<java> <jvm-flags.txt> -jar <jar> nogui`, o `@<unixArgs>` en lugar de `-jar` para Forge y NeoForge.

## Migración desde ServerSetup

Los servidores y ajustes de **ServerSetup**, la versión anterior en Java, se migran solos la primera vez: el archivo de datos antiguo de cada servidor se renombra a `mc-server-tool.properties`.
