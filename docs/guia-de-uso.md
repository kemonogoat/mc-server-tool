# Guía de uso

Esta guía recorre la aplicación de izquierda a derecha: la lista de servidores, la cabecera y cada página del servidor elegido.

- [La ventana](#la-ventana)
- [Cerrar la aplicación](#cerrar-la-aplicación)
- [Lista de servidores](#lista-de-servidores)
- [Crear un servidor](#crear-un-servidor)
- [Cabecera](#cabecera)
- [Consola](#consola)
- [Mods y plugins](#mods-y-plugins)
- [Descargar de Modrinth y CurseForge](#descargar-de-modrinth-y-curseforge)
- [Pack para clientes](#pack-para-clientes)
- [Datapacks](#datapacks)
- [Mundos](#mundos)
- [Configs](#configs)
- [Miembros](#miembros)
- [Ajustes](#ajustes)
- [Atajos y gestos](#atajos-y-gestos)

## La ventana

```
┌──────────────┬──────────────────────────────────────────────────────────────┐
│ + Añadir  📁 │  [Icono] Nombre  [IP]  TPS 20  CPU ▁▂▅  RAM ▁▁▂ Reiniciar Encender │
│              ├────────────┬─────────────────────────────────────────────────┤
│  Servidor A  │  Consola   │                                                 │
│  Servidor B  │  Mods      │            Página elegida                       │
│              │  Datapacks │                                                 │
│ + Nuevo      │  Mundos    │                                                 │
│              │  Configs   │                                                 │
│              │  Miembros  │                                                 │
│              │  Ajustes   │                                                 │
└──────────────┴────────────┴─────────────────────────────────────────────────┘
```

A la izquierda, tus servidores. Arriba, el servidor elegido con su estado. En el centro, la navegación entre páginas.

## Cerrar la aplicación

Al cerrar la ventana, la aplicación sigue en segundo plano y los servidores siguen encendidos. Queda un icono en la bandeja del sistema: clic para volver a abrirla y clic derecho para **salir del todo**, que apaga antes los servidores guardando el mundo. La primera vez se explica en un aviso, que también deja salir directamente.

Si el escritorio no tiene bandeja, basta con abrir la aplicación otra vez: enseña la que ya estaba en marcha.

## Lista de servidores

| Control | Qué hace |
|---|---|
| **Añadir** | Añade un servidor que ya tienes en disco. Detecta el tipo (Vanilla, Paper, Fabric, Forge, NeoForge…) y la versión a partir de sus archivos. |
| **Abrir ruta** | Abre la carpeta donde se crean los servidores nuevos. |
| **Nuevo servidor** | Abre el asistente de creación. |
| Clic en un servidor | Lo selecciona. |
| Clic derecho en un servidor | Encender o apagar, reiniciar, cambiar el icono, renombrar, abrir la carpeta, copiar el servidor o borrarlo. |

Cada fila muestra el icono, el nombre y el estado: apagado, encendiendo, encendido (con jugadores conectados) o apagando.

## Crear un servidor

El asistente pide, en orden:

| Campo | Notas |
|---|---|
| **Nombre** y **Descripción** | La descripción es el MOTD que ven los jugadores en su lista de servidores. |
| **Icono** | Opcional. Una imagen cualquiera, con el botón o arrastrándola; se recorta y se genera el `server-icon.png` de 64 px. Sin imagen, se usan las iniciales. |
| **Carpeta** | Dónde se crea. Por defecto, dentro de la ubicación de servidores. |
| **Tipo** | Vanilla, Calcite, Paper, Purpur, Fabric, Quilt, NeoForge o Forge. |
| **Versión** | Solo las versiones que existen para ese tipo. |
| **Java** | Se elige sola (ver abajo). Se puede cambiar. |
| **RAM** | En GB. Se convierte en `-Xms`/`-Xmx`. |
| **Recolector** | G1 con los flags de Aikar (recomendado) o ZGC generacional (Java 21+, para mucha RAM). |
| **Cuentas** | Premium (`online-mode=true`) o no premium. |
| **Host** | Cómo entrarán tus amigos: playit.gg, Tailscale, ZeroTier, e4mc, IP propia o solo LAN, cada uno con sus pros y contras en el propio selector. Ver [host y conexión](host.md). |
| **Puerto** | Siempre 25565 salvo que lo cambies, aunque haya más servidores. Para tener dos encendidos a la vez, cambia el de uno. |

Al pulsar **Crear servidor**, la aplicación:

1. Descarga el servidor de su fuente oficial y comprueba el checksum cuando lo hay.
2. Ejecuta el instalador si es Forge o NeoForge.
3. Prepara Java, en este orden de preferencia:
   1. GraalVM, si existe para esa versión de Java, por su compilador JIT.
   2. Una Java ya instalada en el sistema con la versión correcta.
   3. Eclipse Temurin o Azul Zulu, descargadas (Zulu cubre Java 8).

   Las Java descargadas se guardan en `runtimes/` y se comparten entre servidores. Se descomprimen ahí sin instalarse en el sistema, así que no aparecen en el menú de aplicaciones.
4. Escribe la EULA aceptada, `server.properties`, los flags JVM y los scripts `start.sh` y `start.bat`, para poder arrancar el servidor sin la aplicación (por ejemplo, en una VPS).

**Calcite** es un servidor vanilla escrito en Rust ([tinuxongit/calcite](https://github.com/tinuxongit/calcite)): no usa Java, gasta mucha menos RAM y admite datapacks, pero no mods y solo versiones modernas.

## Cabecera

| Elemento | Qué hace |
|---|---|
| **IP** | La dirección para compartir según el host elegido. Un clic la copia; el recuadro parpadea una vez para confirmarlo. |
| **TPS** | Ticks por segundo (20 es lo normal) y, al lado, los milisegundos que tarda cada tick; verde, amarillo o rojo según vaya. Se consulta cada 10 s sin escribir en la consola de la aplicación. En Vanilla y Fabric, desde la 1.20.3. |
| **CPU** | Uso de CPU del servidor y temperatura del procesador (Linux), con su gráfica. |
| **RAM** | Memoria usada sobre el máximo (`-Xmx`), con su gráfica. |
| **Reiniciar** | Apaga y vuelve a encender. |
| **Encender / Apagar** | Mientras arranca, el botón cancela. Si un apagado tarda más de 60 s, la aplicación pregunta si forzarlo. |
| Carpeta | Abre la carpeta del servidor. |

Las gráficas toman una muestra cada 5 segundos y enseñan los últimos 3 minutos.

## Consola

Muestra la salida del servidor en tiempo real (las últimas 5000 líneas).

- **Colores:** avisos en amarillo, errores y sus trazas (`at …`, `Caused by:`) en rojo, mensajes de la aplicación en verde y tus comandos en azul.
- **Comandos:** escríbelos sin `/` y pulsa Enter.
- **Selección:** clic, Mayús+clic para un rango, Ctrl+clic para sueltas, o arrastrar. **Copiar** copia la selección o, sin selección, toda la consola.
- **Limpiar** vacía la consola. **Guardar mundo** envía `save-all flush`.
- **Abrir logs** abre el visor de logs: todos los archivos de `logs/` y `crash-reports/` ordenados por fecha, también los `.gz`, con su contenido al lado.

### Análisis de crashes

Si el servidor se cae, la última línea de la consola aparece en grande:

![Consola con el resumen de un crash](img/consola-crash.png)

```
CRASH SUSPECT: Create (create)
[mc-server-tool] Causa: Ticking entity — java.lang.NullPointerException: …
[mc-server-tool] Entidad: create:carriage_contraption «Carriage Contraption» en 10.50, 64.00, -3.25
[mc-server-tool] Jugador: Steve (issued server command: /summon create:train)
[mc-server-tool] Informe completo: logs/mcst-crash-2026-12-20_22.00.00.txt (botón «Abrir logs»)
```

| Línea | De dónde sale |
|---|---|
| **CRASH SUSPECT** | Los mods que nombra el crash report (*Suspected Mods*), los jars que aparecen en la traza, los mixins de Fabric que la tocan y, si no hay nada de eso, el jar de `mods/` que contiene los paquetes de la traza. |
| **Causa** | La descripción del crash report y la excepción de fondo (la última `Caused by`). |
| **Entidad / Bloque** | Las secciones *Entity being ticked* y *Block entity being ticked* del report, con su posición. |
| **Jugador** | El jugador de la entidad o, si no, el último que ejecutó un comando, escribió o entró antes del crash. |
| Explicaciones | Casos conocidos con solución directa: sin memoria, puerto ocupado o dependencias que faltan. |

El informe completo (resumen, crash report y las últimas 600 líneas de consola) se guarda en `logs/mcst-crash-<fecha>.txt`.

## Mods y plugins

La página se llama **Plugins** en Paper y Purpur, y **Mods** en el resto. También está en servidores Vanilla: al añadir un mod, el servidor se pasa a Fabric.

| Control | Qué hace |
|---|---|
| **Añadir…** | Elige `.jar`, `.zip` con mods dentro, carpetas o modpacks (`.mrpack` de Modrinth o `.zip` de CurseForge). También se pueden arrastrar a la ventana. |
| **Descargar…** | Abre el buscador de Modrinth y CurseForge. |
| **Optimizar servidor** | Busca en Modrinth los mods de rendimiento que hay para tu versión y loader, los enseña y, si aceptas, los instala con sus librerías. Son solo de servidor: los jugadores no instalan nada y no van en el pack para clientes. Ver [abajo](#optimizar-el-servidor). |
| **Activar / Desactivar** | Un mod desactivado se renombra a `.jar.disabled` y el servidor lo ignora. |
| **Borrar** | Lo elimina del disco. |
| **Buscar** | Filtra la lista por nombre. |

Cada fila muestra el icono, el nombre, la versión y el autor, leídos del propio `.jar`. Los mods de solo cliente llevan una marca:

- **Detector de mods de cliente:** Sodium, Iris, OptiFine, minimapas y similares no hacen nada en un servidor y a veces lo rompen. Se detectan por `environment: client` (Fabric/Quilt), `clientSideOnly` o `displayTest` (Forge/NeoForge), los datos de Modrinth y una lista de mods conocidos. Una librería que solo usan mods de cliente cuenta también como de cliente. Los que hacen algo en el servidor se quedan activados aunque parezcan cosméticos: AppleSkin, por ejemplo, envía desde ahí la saturación. **Desactivar N de cliente** los desactiva todos de una vez.

## Descargar de Modrinth y CurseForge

El buscador funciona como el de un launcher: buscas, marcas varios y confirmas al final.

![Buscador de Modrinth con filtros](img/buscador.png)

- **Fuente:** Modrinth o CurseForge. CurseForge necesita una clave de API gratuita de [console.curseforge.com](https://console.curseforge.com) → *API keys*; se pide una vez y se guarda.
- **Pestañas:** mods, modpacks, plugins o datapacks, según el servidor.
- **Filtros:** los mismos que usa cada web, en la barra lateral:
  - **Modrinth:** entorno (cliente/servidor), categorías y licencia de código abierto.
  - **CurseForge:** árbol de categorías con sus subcategorías.
- **Lista o cuadrícula:** los dos botones junto a **Buscar**. La cuadrícula enseña solo el icono y el nombre, para quien ya conoce los mods. En las dos, al bajar se cargan más resultados.
- **Orden:** el de cada web (relevancia, descargas, seguidores, actualizados, más nuevos…).
- **Clic derecho en un resultado:** *Abrir página* lo abre en el navegador; también se puede elegir o quitar de la selección.
- **Confirmar e instalar:** descarga los elegidos en la versión compatible con el servidor y **añade solas las dependencias obligatorias**.

Si un autor de CurseForge no permite descargas desde otras aplicaciones, se abre su página de descarga y la aplicación detecta el archivo en tu carpeta de Descargas para añadirlo.

### Optimizar el servidor

La lista es fija y cubre la lógica del juego (Lithium), la memoria (FerriteCore, ModernFix), los chunks (C2ME o Noisium), la luz (ScalableLux o Starlight), la red (Krypton), la redstone (Alternate Current), las estructuras, los mobs, la experiencia (Clumps) y el servidor en general (ServerCore, VMP). De cada grupo se pone el que exista para tu versión; lo que ya tengas, activado o no, se respeta.

Antes de tocar la carpeta `mods` se comprueba lo que declara cada jar: si uno pide otro Java, otro loader u otro Minecraft, o choca con un mod que ya tienes, no se pone y se dice por qué. C2ME y VMP solo se publican como alfa, aunque se usan mucho: si algo va raro al generar terreno, desactiva C2ME primero.

Un servidor Vanilla se pasa antes a Fabric. Paper y Purpur no llevan el botón: usan plugins y ya vienen optimizados.

## Pack para clientes

**Exportar pack para clientes** prepara lo que necesitan tus jugadores. Pregunta en qué formato y lo guarda en `client-pack/`:

| Formato | Archivos | Para qué |
|---|---|---|
| **Instancia** | `<servidor>-prism.zip`, `<servidor>.mrpack`, `<servidor>-curseforge.zip` y `<servidor>-java.txt` | Se importa entera: versión de Minecraft, loader y todos los mods, también los que un jugador no necesita para entrar (así sirve para jugar solo). Quedan fuera los que solo funcionan en un servidor dedicado, los que marcaste como de servidor y C2ME OpenCL, que depende de la gráfica. El `-prism.zip` es para Prism Launcher y lleva además los argumentos de Java. El `.mrpack` es para Modrinth, y pesa poco porque el launcher descarga de Modrinth los mods que están allí; los demás van dentro. El `.zip` es para CurseForge y los lleva todos dentro. |
| **Solo mods** | `<servidor>-clientes.zip` | Para descomprimir en una instancia que ya exista. Sin los mods de solo servidor. |

**Java en la instancia:** los argumentos sirven con cualquier cantidad de RAM y reducen los tirones del recolector de basura. La RAM no se toca: la elige cada jugador. La versión de Java la pone el launcher según la de Minecraft. Los formatos de Modrinth y CurseForge no admiten argumentos; para esos, copia los de `-java.txt` en los ajustes de Java de la instancia.

 Incluye [modSyncer](https://github.com/kemonogoat/modSyncer): un único jar para Forge, NeoForge, Fabric y Quilt (1.7.10 en adelante) que, al conectarse, descarga del servidor los mods y resourcepacks que faltan. Los cosméticos y los resourcepacks son opcionales para el jugador.

## Datapacks

Lista los datapacks del mundo activo (`<mundo>/datapacks`). Funciona como la página de mods: añadir, arrastrar, activar, desactivar y borrar. Los desactivados se mueven a `<mundo>/datapacks-disabled`.

## Mundos

| Control | Qué hace |
|---|---|
| **Nuevo mundo** | Nombre, semilla (vacía = al azar), tipo de mundo y estructuras. Los tipos incluyen los que añaden los mods instalados (`world_preset` en 1.19+, `generator.*` antes). |
| Lista de mundos | Solo los que existen o has creado tú. En un servidor nuevo está vacía: el mundo se genera al encenderlo, o antes con **Nuevo mundo**. |
| **Copia de seguridad** | Comprime el mundo en `backups/<mundo>@<mes>-<día>-<hora>.zip`. |
| **Importar / Exportar** | Desde o hacia una carpeta o un `.zip`. |
| Clic derecho en un mundo | Usarlo como mundo activo (cambia `level-name`), hacer copia de seguridad, exportarlo, abrir su carpeta o borrarlo. |
| Clic derecho en una copia | Restaurarla sobre su mundo, usarla como mundo activo con el nombre de la copia, mostrarla en la carpeta o borrarla. |
| Clic derecho en un archivo del explorador | Abrirlo, abrir su carpeta, copiar la ruta, ver el inventario (archivos de `playerdata`) o borrarlo. |

El explorador explica qué es cada carpeta del mundo: `region` (Overworld), `DIM-1` (Nether), `DIM1` (End), `playerdata`, `advancements`, `stats`, `data`…

### Mundos con ReTerraForged o Epic Terrain

En **Nuevo mundo** elige el tipo y pulsa **Configurar**:

- **[ReTerraForged](https://github.com/Vladeezyy/reterraforged):** la app descarga de su repositorio la versión que elijas (con el servidor apagado). En **NeoForge 1.21.1** se abre su editor completo con vista previa del mapa. En las demás versiones usa su preset por defecto y solo eliges los complementos.
- **[Epic Terrain](https://modrinth.com/datapack/epicterrain):** montañas enormes, sin vista previa.

En el editor:

- **Páginas de ajustes y vista previa:** las mismas que dentro del juego, con buscador; el clic derecho devuelve un ajuste al valor del preset. En el mapa, arrastra para moverte, usa la rueda para el zoom y haz clic para copiar las coordenadas.
- **Preset:** los del mod y 22 de la app. Los que empiezan por «Fun» son mundos raros a propósito.
- **Guardar preset:** guarda los ajustes del terreno y la semilla con el nombre que quieras; sale como «Mío · …» en todos tus servidores. Con uno tuyo elegido, la papelera lo borra. Al cargarlo vuelve también su semilla.
- **Semilla:** escríbela o genera otra con la flecha circular. La flecha invertida vuelve a las anteriores, hasta 50.
- **Separación universal de estructuras:** ×1 es lo normal, ×2 las separa el doble. Afecta a todas, también a las de los mods.
- **Mods complementarios:** solo salen los que tienen versión para tu servidor; la (i) abre su página. Los de biomas de la superficie se instalan al momento para verlos en el mapa; el resto, al crear el mundo. Los incompatibles se desmarcan solos.
- **Fallen Cities** (solo NeoForge 1.21.1): ver [abajo](#fallen-cities).
- **Stardust Labs:** con cualquiera de sus mods, tus jugadores reciben por modSyncer el resource pack Sparkles, opcional.
- **C2ME OpenCL (GPU):** necesita un driver OpenCL compatible; si no lo hay, la lista lo dice. También necesita Java 25: si el servidor usa una anterior, la app avisa y, al crear el mundo, instala la 25 del mismo proveedor (GraalVM, Temurin o Zulu; con cualquier otro, Temurin).
- **Punto de aparición:** clic derecho en el mapa → **Aparecer aquí**.
- **Pregenerar el terreno:** escribe el radio en bloques y elige la forma: cuadrado, rombo o círculo. El mapa enseña la zona en rojo, a escala, y al lado ves cuántos chunks son. La app instala Chunky y, al encender el servidor, empieza sola centrada en el punto de aparición; `chunky pause` la detiene. Si no eliges punto, se usa el que propone el mapa.

**Salir** no pierde nada: al volver sigue todo como lo dejaste. **Guardar mundo** lo deja en la lista de Mundos sin generarlo. Elígelo allí y pulsa **Crear mundo** (instala los mods y lo pone como activo) o **Configurar** para cambiar algo. Los mods del catálogo que no marques se desactivan, no se borran; al volver a otro mundo creado así con **Usar este mundo**, se reactivan los suyos.

Para la vista previa, la app arranca tu servidor en un modo especial que no abre puerto ni carga ningún mundo. Tarda entre 30 y 60 s la primera vez, y al cerrar el editor esa memoria se libera.

#### Fallen Cities

[Fallen Cities](https://github.com/kemonogoat/FallenCities) genera ciudades abandonadas enormes. Solo existe para **NeoForge 1.21.1**, así que en otros servidores no sale en la lista. Úsalo en mundos nuevos.

- **Qué instala:** el mod, los que necesita para arrancar (Create, Create Deco, Another Furniture, Create Aeronautics, Sable, Copycats+, Create: Connected, Create: Diesel Generators, Create Nuclear, Power Grid, Architectury e Immersive Vehicles con sus dos paquetes oficiales) y Steam 'n' Rails (desde la 0.3.0) para sus trenes, con sus dependencias. Los que ya tengas desactivados se activan. Al desmarcarlo solo se desactiva Fallen Cities.
- **De dónde sale:** de la última versión de [su repositorio](https://github.com/kemonogoat/FallenCities), sin necesidad de cuenta. Sin conexión con GitHub, deja `FallenCities-1.21.1-<versión>.jar` en tu carpeta de Descargas.
- **Cuevas:** «Menos cuevas» deja el subsuelo casi macizo, con muy pocas cuevas, largas y estrechas; «Cavernas de cristal gigantes» añade cavernas enormes con lagos de lava y cristales. Se pueden combinar. Están en la página «Cuevas» del editor (sin vista previa, en «Mundo nuevo») y se guardan con cada mundo.
- **Tus jugadores** necesitan los mismos mods: modSyncer se los envía, y Fallen Cities lo reciben directamente del servidor. Si usan Sodium, Sable les pide la 0.8.14 o posterior.
- **NeoForge:** algunos de esos mods piden una versión reciente (21.1.248 o posterior). Si la del servidor es más antigua, la app lo dice: lo más fácil es crear un servidor nuevo, que lleva la última.
- **Edificios, vehículos, trenes y estaciones propios:** lo que haya en `fallencities/packs/`, `vehicles/`, `trains/` y `stations/`, dentro de la [carpeta de la aplicación](archivos.md#carpeta-de-la-aplicación), se copia a `config/fallencities/` del servidor sin cambiar lo que ya esté.

## Configs

Editor de texto para `server.properties`, `config/`, `serverconfig/`, `defaultconfigs/` y las configuraciones de plugins. **Guardar** escribe el archivo, **Recargar** descarta los cambios y **Abrir fuera** lo abre con tu editor.

## Miembros

| Pestaña | Contenido |
|---|---|
| **Conectados** | Jugadores en línea, con su IP, el tiempo conectado y el ping. |
| **Whitelist** | Lista blanca, y el interruptor **Whitelist activada**. |
| **Operadores** | Jugadores con OP y su nivel. |
| **Baneados** | Jugadores e IPs baneados, con motivo y autor. |

Clic derecho en un jugador para ver su inventario, expulsar, banear (por nombre o por IP), dar o quitar OP y copiar su nombre, IP o UUID. **Doble clic** abre su inventario (armadura, inventario, barra rápida y mano secundaria): en vivo si está conectado, o el guardado en `playerdata` si no. Clic en un objeto para ver sus datos.

Con el servidor encendido, los cambios se aplican con comandos; apagado, se editan los archivos JSON.

## Ajustes

| Grupo | Campos |
|---|---|
| **Servidor** | Icono, nombre, descripción (MOTD). |
| **Recursos** | Java, RAM, recolector y flags JVM (editables; **Deshacer** vuelve a los recomendados). |
| **Red** | Host, ID de red de ZeroTier y puerto. |
| **Juego** | Cuentas (premium/no premium), modo de juego, dificultad, jugadores máximos, distancia de renderizado y de simulación, PvP, vuelo y bloques de comandos. |

Los cambios se guardan en `server.properties` y en `mc-server-tool.properties`. Algunos necesitan reiniciar el servidor.

## Atajos y gestos

| Gesto | Dónde | Efecto |
|---|---|---|
| Arrastrar archivos | Mods, plugins, datapacks | Los añade. |
| Arrastrar una imagen | Ajustes, asistente | Cambia el icono. |
| Clic derecho | Servidores, mods, mundos, jugadores, resultados del buscador | Menú contextual. |
| Doble clic | Jugador | Ver su inventario. |
| Enter | Campo de comando, buscador | Enviar / buscar. |
| Mayús / Ctrl + clic | Listas y consola | Selección por rango / suelta. |
