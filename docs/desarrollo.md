# Desarrollo

## Requisitos

- **Rust** estable (`rustup`).
- **Linux:** cabeceras de fontconfig y xkbcommon.

  | Distro | Paquetes |
  |---|---|
  | Debian / Ubuntu | `libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev` |
  | Arch | `fontconfig libxkbcommon libxkbcommon-x11` |
  | Fedora | `fontconfig-devel libxkbcommon-devel libxkbcommon-x11-devel` |

- **Windows:** nada aparte de Rust (MSVC).

## Compilar

```sh
cargo build            # desarrollo: optimizado a nivel 1, dependencias a nivel 2, sin depuración
cargo build --release  # distribución: tamaño (opt-level "s"), LTO, panic=abort, strip
```

El binario queda en `target/<perfil>/mc-server-tool` (`.exe` en Windows). La primera compilación tarda unos minutos; `build.rs` vuelve a compilar la interfaz cuando cambian `ui/` o `i18n/strings.tsv`.

## Probar

```sh
cargo test                          # tests unitarios
cargo test crash -- --nocapture     # análisis de crashes, mostrando los resúmenes
MCST_LIVE=/ruta/vacía cargo test create_start_stop -- --ignored --nocapture
```

| Test | Qué comprueba |
|---|---|
| `crash::tests::neoforge_report` | Crash report de NeoForge: mod sospechoso, causa, entidad, jugador e informe en `logs/`. |
| `crash::tests::fabric_console` | Crash sin report (Fabric): mod por mixin, jugador, y que un apagado normal no cuenta como crash. |
| `server::…::captures_stderr` | La consola recoge stdout y stderr del proceso. |
| `mods::…::world_types_of_dir` | Tipos de mundo de un servidor real (`MCST_TEST_DIR`, `MCST_TEST_MC`). |
| `server::live::create_start_stop` | Crea un servidor Vanilla real, lo enciende y lo apaga (ignorado por defecto; descarga ~50 MB). |
| `host::tests::e4mc_installs_mod` | Descarga e4mc de Modrinth en un servidor Fabric temporal y recoge su dirección (ignorado por defecto; necesita red). |
| `fallen::tests::*` | Cuándo sale Fallen Cities, qué archivo de la release se elige, versiones de sus dependencias y que no se pisan los archivos del usuario. |
| `rtf::tests::cave_switches_only_with_fallen_cities`, `worldgen::tests::cave_options` | Los interruptores de cuevas: solo salen con Fallen Cities y escriben su sección de la config, exista o no. |
| `pack::tests::export_speed` | Mide la página de Mods y la exportación con la copia de servidor de `MCST_TEST_DIR` (ignorado por defecto; con `--release`). |
| `fallen::tests::installs` | Instala Fallen Cities con todos sus mods en el servidor NeoForge 1.21.1 de `MCST_TEST_DIR` (ignorado por defecto; necesita red y acceso al repositorio, o el jar en Descargas). |

### Variables de entorno

| Variable | Efecto |
|---|---|
| `MCST_LANG` | Fuerza el idioma: `es`, `en`, `pt`, `de`, `ru`, `zh`, `ja`. |
| `MCST_PAGE` | Abre una página al arrancar (0 consola … 6 ajustes). |
| `MCST_OPEN` | Abre algo al arrancar: `wizard`, `world`, `browse` o `power` (enciende el servidor elegido). |
| `MCST_OPEN=rtf` | Abre el editor de ReTerraForged del servidor elegido. |
| `MCST_RTF_TAB`, `MCST_RTF_MODE`, `MCST_RTF_MOD`, `MCST_RTF_SAVE`, `MCST_RTF_PRESET` | Con el editor abierto: página inicial, modo del mapa, mods que marcar (slugs de Modrinth separados por comas) y, en cuanto la vista previa esté lista, guardar el mundo o un preset con ese nombre. |
| `MCST_RTF_HOVER` | Con el editor abierto: baja hasta ese mod (slug) y enseña su descripción. |
| `MCST_OPEN=draft`, `MCST_OPEN=generate` | Configura o crea el mundo guardado `MCST_WORLD`; con `MCST_START` enciende el servidor al acabar. |
| `MCST_NW_TYPE`, `MCST_RTF_NEW` | Con `MCST_OPEN=world`: tipo de mundo elegido (1 ReTerraForged, 2 Epic Terrain) y versión de ReTerraForged que instalar (0 la más nueva). |
| `MCST_SNAP` | Guarda una captura de la ventana en ese PNG cada 2 s (sirve aunque la ventana esté tapada). |
| `MCST_CLICK` | `x,y[,editor]`: pulsa ese punto a los 4 s. Con `;` se encadenan varios, uno por segundo. Con `editor`, antes abre encima el editor de ReTerraForged vacío, para comprobar que no deja pasar clics. Con un número en su lugar, gira la rueda esos píxeles en vez de pulsar. |
| `MCST_OPENCL` | Da por bueno el driver de la gráfica, para probar C2ME OpenCL en equipos que no lo tienen. |
| `XDG_DATA_HOME` | (Linux) Carpeta de datos alternativa: útil para probar con ajustes limpios. |

### Servidor falso

Para probar la consola, las gráficas o el análisis de crashes sin Minecraft, crea una carpeta con un `mc-server-tool.properties` que use `exe`:

```properties
exe=fake.sh
loader=FABRIC
mc=1.21.1
name=Prueba
```

`fake.sh` puede imprimir líneas de log y salir con un código distinto de cero. Añade la carpeta con **Añadir** y enciéndela (o arranca con `MCST_OPEN=power`).

### El puente de ReTerraForged

`bridge/` es un mod NeoForge 1.21.1 (`mcst-bridge.jar`, embebido en la app desde `assets/rtf/`). Con `-Dmcst.bridge.port` se queda esperando en `ServerAboutToStartEvent`: para entonces los registros ya están cargados, pero no hay ningún mundo. Atiende al editor por 127.0.0.1 con JSON por líneas: `hello`, `render`, `export` y `quit`. Para compilarlo hacen falta JDK 17 y el jar de ReTerraForged en `bridge/libs/`:

```sh
cd bridge && ./gradlew build && cp build/libs/mcst-bridge-neoforge-1.21.1-1.0.0.jar ../assets/rtf/mcst-bridge.jar
```

`assets/rtf/schema.json` (las páginas del editor) se genera desde el mod descompilado con `python3 -I tools/rtf_schema.py <descompilado> <reterraforged.jar> assets/rtf/schema.json`.

## Estilo

- Código y comentarios en español, como el texto original de la interfaz.
- Sigue el estilo del archivo que tocas; la compilación no debe dar avisos.
- Nada de bloquear el hilo de la interfaz: el trabajo lento va en `bg(work, done)`.
- Textos visibles siempre con `@tr` (Slint), `tr` o `trf!` (Rust).

## Traducciones

Todos los textos están en `i18n/strings.tsv`: una fila por texto, columnas separadas por tabulador, en el orden `es en pt de ru zh ja`. La columna `es` es la clave y debe coincidir exactamente con el texto del código.

### Añadir un texto

1. Escríbelo en español en el código:
   - Slint: `text: @tr("Abrir logs");` o con huecos `@tr("{} elegido(s): {}", a, b)`.
   - Rust: `tr("Abrir logs")` o `trf!("Jugador: {}", nombre)`.
2. Añade su fila a `i18n/strings.tsv` con las siete columnas.
3. Ejecuta `python3 tools/i18n_check.py`: avisa de los textos sin fila (**FALTA**), las filas que ya no se usan (**SOBRA**, se borran con `--prune`) y las traducciones con distinto número de huecos `{}` o de `\n` (**MAL**).

Un texto sin fila se muestra en español.

### Qué no se traduce

- Comandos que se envían al servidor (`save-all flush`, `whitelist add …`).
- Contenido que se escribe en archivos del servidor y claves de configuración.
- Cabeceras HTTP/SOAP, expresiones regulares y nombres propios (playit.gg, Tailscale, Premium…).

### Añadir un idioma

1. Añade la columna a `i18n/strings.tsv` y su código a `LANGS` en `src/i18n.rs`.
2. Si sus palabras son más largas, ajusta `T.lw` / `T.lw2` para ese idioma en `main.rs`.
3. Revisa la interfaz con `MCST_LANG=<código>`.

## Publicar una versión

1. Sube la versión en `Cargo.toml`, añade la entrada en `CHANGELOG.md` y comprueba `python3 tools/i18n_check.py`.
2. Haz commit y sube la rama.
3. Crea la etiqueta y súbela aparte:

   ```sh
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```

El workflow [`build.yml`](../.github/workflows/build.yml) compila en Windows y Linux (Ubuntu 22.04, para que funcione en distros con glibc antiguo) y publica la release con:

| Archivo | Contenido |
|---|---|
| `mc-server-tool-windows-x64.exe` | la aplicación, con el runtime de C++ incluido |
| `mc-server-tool-linux-x64.AppImage` | binario, icono, entrada de escritorio y libxkbcommon de respaldo |

El workflow también se puede lanzar a mano desde *Actions* para compilar sin publicar.
