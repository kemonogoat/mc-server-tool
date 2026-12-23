# Arquitectura

MC Server Tool es un único binario de Rust. La interfaz se describe en Slint (`ui/*.slint`), se compila a Rust en `build.rs` y se dibuja con el renderizador por software de Slint sobre winit. Todo lo demás es Rust sin runtime asíncrono: hilos del sistema y `std::sync`.

## Mapa del código

```
build.rs            Compila la interfaz y genera los .po de traducción desde i18n/strings.tsv
ui/
  widgets.slint     Tema (global T) y controles propios: Btn, Field, Combo, Check, Switch, Avatar, Modal…
  app.slint         La ventana: lista de servidores, cabecera, páginas, diálogos y menús
i18n/strings.tsv    Tabla de textos: es (original) + en, pt, de, ru, zh, ja
tools/i18n_check.py Comprueba la tabla contra el código (textos que faltan, sobran o con huecos distintos)
vendor/winit         winit 0.30.13 con los archivos soltados: Wayland (no lo traía) y arreglos en X11 y Windows (ver Cargo.toml)
src/
  main.rs           Arranque, estado global, lista de servidores, cabecera, asistente, menús y temporizador
  pages.rs          Páginas del servidor elegido: consola, mods, datapacks, mundos, configs, miembros, ajustes, logs
  server.rs         Un servidor en marcha: proceso, consola, jugadores, CPU/RAM, ping, arranque y parada
  core.rs           Versiones, descargas, instaladores, Java, flags, creación de servidores, mundos y copias
  browse.rs         Buscador de Modrinth y CurseForge: filtros, resultados, iconos y descarga con dependencias
  pack.rs           Lado de cada mod, importación de modpacks, pack para clientes y modSyncer
  optimize.rs       «Optimizar servidor»: lista de mods de rendimiento, comprobación e instalación
  mods.rs           Lectura de metadatos de mods/plugins/datapacks, detector de mods de cliente, tipos de mundo
  fallen.rs         Fallen Cities: su jar (GitHub o Descargas), sus dependencias y la comprobación de versiones
  crash.rs          Análisis de crashes y lectura de logs
  host.rs           playit.gg, Tailscale, ZeroTier, e4mc, UPnP y detección de CGNAT
  nbt.rs            NBT binario y SNBT, para inventarios
  icons.rs          Iconos de servidor (grande y server-icon.png de 64 px)
  i18n.rs           Idioma, búsqueda de traducciones y la macro trf!
  tray.rs           Segundo plano: icono en la bandeja (Slint o la clásica de X11) y una sola app abierta
  util.rs           .properties, HTTP, archivos comprimidos, rutas, portapapeles, progreso y memoria
```

## Hilos y estado

```
            ┌───────────────────────────── hilo de la interfaz ─────────────────────────────┐
            │  Slint event loop                                                             │
            │   ├─ callbacks de la UI ──► with(|st| …)  estado St (thread_local, RefCell)   │
            │   ├─ Timer 150 ms: tick() ──► lee server::VERSION; si cambió, refresca        │
            │   └─ invoke_from_event_loop ◄── resultados de bg()                            │
            └──────────────▲───────────────────────────────────────────▲────────────────────┘
                           │ bg(work, done)                            │ VERSION.fetch_add
       ┌───────────────────┴──────────┐              ┌─────────────────┴─────────────────────┐
       │ hilos de trabajo (bg)        │              │ por cada servidor en marcha           │
       │ descargas, instaladores,     │              │  lector de stdout, lector de stderr,  │
       │ lectura de mods, búsquedas   │              │  espera del proceso + análisis crash, │
       └──────────────────────────────┘              │  muestreo CPU/RAM (5 s), ping (6 s)   │
                                                     └───────────────────────────────────────┘
```

- **Estado de la interfaz.** `St` vive en un `thread_local` del hilo de la interfaz y se usa con `with(|st| …)`. No se comparte entre hilos, así que no necesita mutex.
- **Trabajo pesado.** `bg(work, done)` ejecuta `work` en un hilo nuevo y devuelve el resultado a `done` en el hilo de la interfaz con `slint::invoke_from_event_loop`. La interfaz nunca se bloquea.
- **Servidores.** Cada `server::Server` guarda su estado en un `Mutex<Inner>` (consola, jugadores, CPU, RAM, historial de las gráficas). Los hilos del proceso escriben ahí y suben el contador global `server::VERSION`.
- **Refresco.** Un temporizador de 150 ms (`tick`) compara `VERSION` con el último valor visto y solo toca la interfaz si cambió. Así no hay trabajo en reposo y la interfaz no depende de cuántas líneas lleguen por segundo.
- **Progreso.** Las tareas largas escriben con `util::log` en un registro compartido que el diálogo de progreso lee mientras está abierto.

## Flujo de un servidor

1. **Creación** (`core::create`). Descarga el servidor y la Java, ejecuta el instalador si toca, escribe `mc-server-tool.properties`, `jvm-flags.txt`, `server.properties`, `eula.txt` y los scripts de arranque.
2. **Arranque** (`Server::start`). `core::start_command` arma el comando. El proceso se lanza con stdin, stdout y stderr en tuberías.
3. **Salida.** Cada línea pasa por `Server::line`, que detecta el estado (*Done*, jugadores que entran y salen, comandos) y la guarda en un anillo de 5000 líneas.
4. **Muestreo.** Cada 5 s se leen la RAM residente y el tiempo de CPU del proceso (`/proc` en Linux, `sysinfo` en Windows) y la temperatura de la CPU (`hwmon`). Se guardan 36 muestras para las gráficas.
5. **Parada.** `stop` envía `stop` por stdin; a los 60 s se ofrece forzar. Al terminar el proceso, `crash::looks_crashed` decide si fue un crash y `crash::analyze` añade el resumen a la consola y escribe el informe en `logs/`.

## Análisis de crashes

`crash.rs` no usa modelos ni servicios externos. Combina:

- el **crash report** más reciente creado durante esta ejecución (`crash-reports/*.txt`), del que lee *Description*, *Suspected Mods* y las secciones de entidad y bloque;
- las **trazas** de la consola: jars de NeoForge/Forge (`~[mod.jar%23…]`), mixins de Fabric (`handler$xxx$modid$…`) y, en último caso, los paquetes ajenos a Minecraft, buscados en los jars de `mods/` (solo se lee el índice del zip);
- patrones conocidos: `OutOfMemoryError`, puerto ocupado, dependencias que faltan;
- las últimas líneas de la consola para encontrar al jugador.

Las líneas que empiezan por el carácter `\u{1}` (`crash::BIG`) se dibujan en grande en la consola.

## Interfaz

- **Tema y controles** en `widgets.slint`. Todos los tamaños de letra, colores y anchos de etiqueta salen del global `T`. Los anchos de etiqueta (`T.lw`, `T.lw2`) cambian según el idioma para que los textos no se corten.
- **Listas** con `ListView`, que solo crea las filas visibles. Los modelos son `VecModel` y se actualizan fila a fila (`set_row_data`) o por bloques, nunca reconstruyendo la lista entera en cada línea de consola.
- **Menús contextuales** comunes: el Rust arma una lista de acciones (`act`, `danger`) y la interfaz la muestra en la posición del puntero.
- **Gráficas** como `Path` de Slint con comandos SVG generados en Rust (`spark` en `main.rs`), en una caja de 100×30 que se escala al ancho disponible.

## Red

- Un único `ureq::Agent` compartido (`util::agent`), con TLS por rustls y reutilización de conexiones.
- Las fuentes oficiales: Mojang (piston-meta), PaperMC, Purpur, Fabric, Quilt, Forge, NeoForge, Modrinth, CurseForge, Adoptium, Azul y Oracle GraalVM.
- Las descargas se verifican con SHA-1, SHA-256 o MD5 cuando la fuente publica el hash.

## Memoria

La aplicación ronda los 30 MB de RSS, de los que unos 8 MB son anónimos (exclusivos del proceso). Medidas aplicadas:

- **Compilación** con `opt-level = "s"`, LTO, `codegen-units = 1`, `panic = "abort"` y `strip`.
- **glibc:** `M_ARENA_MAX = 2` al arrancar (`util::limit_arenas`) y `malloc_trim(0)` tras cada tarea y al cerrar el buscador (`util::trim_memory`).
- **Traducciones:** solo se indexa la columna del idioma elegido y los textos se usan desde el binario, sin copiarlos.
- **Caches acotadas:** iconos del buscador (300 como máximo), consola (5000 líneas) y gráficas (36 muestras).
- El buscador vacía resultados e iconos al cerrarse.

## Traducciones

El español es el texto original. `i18n/strings.tsv` tiene una fila por texto y una columna por idioma, y alimenta las dos mitades:

- **Interfaz:** `build.rs` genera un `.po` por idioma en `OUT_DIR` y Slint los incluye en el binario (`@tr(...)`).
- **Código:** `i18n::tr("…")` devuelve el `&'static str` traducido y `trf!("… {}", x)` además rellena huecos.

El idioma sale de `MCST_LANG` o de la configuración regional del sistema (`sys-locale`); un idioma sin traducción usa el inglés. Cómo añadir textos o idiomas: [desarrollo](desarrollo.md#traducciones).
