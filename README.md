<p align="center">
  <img src="assets/logo.png" width="96" alt="MC Server Tool">
</p>

<h1 align="center">MC Server Tool</h1>

<p align="center">
  Crea, configura y administra servidores de Minecraft desde una sola ventana.<br>
  Vanilla · Calcite · Paper · Purpur · Fabric · Quilt · Forge · NeoForge — Linux y Windows
</p>

<p align="center">
  <a href="https://github.com/kemonogoat/mc-server-tool/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/kemonogoat/mc-server-tool"></a>
  <a href="https://github.com/kemonogoat/mc-server-tool/actions/workflows/build.yml"><img alt="Build" src="https://img.shields.io/github/actions/workflow/status/kemonogoat/mc-server-tool/build.yml"></a>
  <a href="LICENSE"><img alt="Licencia" src="https://img.shields.io/github/license/kemonogoat/mc-server-tool"></a>
</p>

---

MC Server Tool simplifica todo el ciclo de crear un servidor, desde descargar el modloader, configurar java y argumentos JVM, tuneles de enrutamiento gratuito mediante playit.gg u otros servicios para jugar con amigos de forma rápida y sencilla sin pagar hosts, gestionar mods, datapacks, plugins, mundos y jugadores, asistente de crashes y recomendaciones para separar mods de cliente vs mods de server, optimizando la experiencia y rendimiento para ambas partes.

Escrito en **Rust** con interfaz **Slint** renderizada por software: un solo binario, sin dependencias, sin GPU y un uso de aprox. 30 MB de RAM.

<p align="center">
  <img src="docs/img/consola-crash.png" width="49%" alt="Consola con el análisis de un crash">
  <img src="docs/img/buscador.png" width="49%" alt="Buscador de mods de Modrinth con filtros">
</p>
<p align="center"><sub>Izquierda: consola con colores y resumen de un crash. Derecha: buscador de Modrinth con sus filtros.</sub></p>

## Índice

- [Características](#características)
- [Instalación](#instalación)
- [Primeros pasos](#primeros-pasos)
- [Cómo entran tus amigos](#cómo-entran-tus-amigos)
- [Modrinth y CurseForge](#modrinth-y-curseforge)
- [Idiomas](#idiomas)
- [Documentación](#documentación)
- [Compilar desde el código](#compilar-desde-el-código)
- [Contribuir](#contribuir)
- [Licencia](#licencia)

## Características

| Área | Qué hace |
|---|---|
| **Creación** | Asistente con tipo de servidor, versión, Java, RAM, recolector de basura, premium/no premium, host y puerto. Descarga desde la fuente oficial con verificación de checksum y ejecuta los instaladores de Forge y NeoForge. |
| **Java automática** | Elige GraalVM, una Java del sistema, Temurin o Zulu según la versión de Minecraft, y la descarga si hace falta. Flags optimizados (Aikar/G1GC o ZGC generacional). |
| **Host** | playit.gg, Tailscale, ZeroTier, e4mc, IP propia (UPnP, detecta CGNAT) o solo LAN. Instala y conecta el servicio (o el mod) y muestra la IP para compartir. Ver [cómo entran tus amigos](#cómo-entran-tus-amigos). |
| **Consola** | Avisos en amarillo, errores y trazas en rojo, selección, copia y comandos. CPU, RAM y temperatura con gráficas de los últimos 3 minutos. |
| **Análisis de crashes** | Al caerse el servidor, resume en grande `CRASH SUSPECT:` con los mods sospechosos, la causa, la entidad o bloque y el jugador. El informe completo queda en `logs/` y el visor de logs los muestra por fecha. |
| **Mods, plugins y datapacks** | Activar y desactivar, añadir `.jar`, `.zip`, carpetas y modpacks (`.mrpack`, CurseForge) arrastrando, y descargar de **Modrinth** y **CurseForge** con sus propios filtros. |
| **Pack para clientes** | Detecta los mods de solo cliente, los quita del servidor y genera un `.zip` para los jugadores con [modSyncer](https://github.com/kemonogoat/modSyncer). |
| **Mundos** | Mundo activo, alternativos, copias de seguridad fechadas con restauración en un clic, importación, exportación y creación con semilla y tipos de mundo de los mods. |
| **Miembros** | Conectados con ping, whitelist, operadores, baneos e inventario de cualquier jugador desde la herramienta. |
| **Configs y ajustes** | Editor de `server.properties` y de las configuraciones de mods y plugins; ajustes comunes con controles. |

La lista completa, página por página, está en la [guía de uso](docs/guia-de-uso.md).

## Instalación

Descarga la última versión de [Releases](https://github.com/kemonogoat/mc-server-tool/releases/latest):

| Sistema | Archivo | Cómo se usa |
|---|---|---|
| Linux (cualquier distro) | `mc-server-tool-linux-x64.AppImage` | `chmod +x` y ábrelo. |
| Linux | `mc-server-tool-linux-x64.tar.gz` | Extrae y ejecuta `mc-server-tool`. |
| Windows 10/11 | `mc-server-tool-windows-x64.zip` | Extrae y ejecuta `mc-server-tool.exe`. |

No hace falta instalar Java: la herramienta descarga la que necesita cada servidor.

## Primeros pasos

1. Pulsa **Nuevo servidor**, elige el tipo y la versión, y pulsa **Crear servidor**.
2. Elige cómo entrarán tus amigos en **Host** (playit.gg si no sabes cuál ni te quieres complicar).
3. Pulsa **Encender** y copia la IP en la parte superior y pásasela a tus amigos.

Si ya tienes servidores en una carpeta, pulsa **Añadir** y elige su carpeta: la aplicación detecta el tipo y la versión.

## Cómo entran tus amigos

El **host** se elige al crear el servidor y se cambia en **Ajustes**. La aplicación instala lo necesario y muestra la dirección para compartir.

| Método | Quién instala algo | Conexión | Pros | Contras |
|---|---|---|---|---|
| **playit.gg** · el más fácil | Solo tú (la app instala el agente) | Normal | Nadie más instala nada; funciona con CGNAT. | El tráfico pasa por los servidores de playit: algo más de ping. |
| **Tailscale** · la mejor conexión | Todos | La mejor | Conexión directa entre equipos, estable y con poco ping. | Cada amigo instala Tailscale, inicia sesión y acepta tu invitación. |
| **ZeroTier** | Todos | Buena | Conexión directa, como Tailscale. | Cada amigo instala ZeroTier y lo autorizas en tu red; suele ir algo peor que Tailscale. |
| **e4mc** · ligero | Nadie (la app pone el mod en el servidor) | Normal | Un mod de código abierto: sin programas aparte; tus amigos entran con Minecraft normal. | Solo Fabric, Quilt, Forge y NeoForge; la dirección cambia en cada arranque; pensado para partidas cortas. |
| **IP propia** | Nadie | Directa | Sin intermediarios. | Depende del router (UPnP o abrir el puerto a mano), muestra tu IP pública y no funciona con CGNAT. |
| **Solo red local** | Nadie | Directa | Sin configuración. | Solo para equipos de tu misma red. |

**¿Y Essential?** El mod [Essential](https://essential.gg) comparte mundos de un jugador desde dentro del juego, como «Abrir en LAN», pero **no funciona en servidores dedicados** (en Modrinth figura como no compatible con servidor), así que no está en el selector. Para jugar un mundo propio con amigos sin servidor existe, aunque no es muy recomendable: trae mucho contenido extra y microtransacciones. e4mc es la alternativa ligera y de código abierto, y la app sí la instala en tu servidor.

Más detalles de cada método en [host y conexión](docs/host.md).

## Modrinth y CurseForge

El buscador de mods, modpacks, plugins y datapacks usa las API oficiales de las dos plataformas:

- **Modrinth** funciona sin configurar nada.
- **CurseForge** exige que cada usuario use su propia **clave de API**, gratuita. Este proyecto no incluye ninguna clave:
  1. Entra en [console.curseforge.com](https://console.curseforge.com) con una cuenta de CurseForge.
  2. En **API keys**, copia tu clave.
  3. Pégala en el buscador de la app cuando la pida, en la pestaña de CurseForge.

  La clave se guarda solo en tu equipo, en `settings.properties` ([archivos](docs/archivos.md)), y solo se envía a `api.curseforge.com`. Algunos autores de CurseForge no permiten descargas desde otras aplicaciones: en ese caso la app abre la página del archivo y lo recoge de tu carpeta de Descargas.

## Idiomas

La interfaz usa el idioma del sistema; si no está entre estos, sale en inglés.

| | Idioma | Código |
|---|---|---|
| 🇪🇸 | Español | `es` |
| 🇬🇧 | English | `en` |
| 🇧🇷 | Português | `pt` |
| 🇩🇪 | Deutsch | `de` |
| 🇷🇺 | Русский | `ru` |
| 🇨🇳 | 中文 | `zh` |
| 🇯🇵 | 日本語 | `ja` |

Para forzar uno: `MCST_LANG=en mc-server-tool`. Para añadir un idioma, mira [traducciones](docs/desarrollo.md#traducciones).

## Documentación

| Documento | Para quién | Contenido |
|---|---|---|
| [Guía de uso](docs/guia-de-uso.md) | Usuarios | Cada página y botón de la aplicación. |
| [Host y conexión](docs/host.md) | Usuarios | Cómo funciona cada método para que entren tus amigos. |
| [Solución de problemas](docs/solucion-de-problemas.md) | Usuarios | Crashes, puertos, Java, memoria y errores frecuentes. |
| [Archivos y formatos](docs/archivos.md) | Usuarios avanzados | Qué guarda la aplicación y dónde. |
| [Arquitectura](docs/arquitectura.md) | Desarrolladores | Módulos, hilos y flujo de datos. |
| [Desarrollo](docs/desarrollo.md) | Desarrolladores | Compilar, probar, traducir y publicar. |
| [Cambios](CHANGELOG.md) | Todos | Historial de versiones. |

## Compilar desde el código

```sh
git clone https://github.com/kemonogoat/mc-server-tool
cd mc-server-tool
cargo build --release
```

Necesita Rust estable. En Linux, además, las cabeceras de fontconfig y xkbcommon (`libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev` en Debian/Ubuntu). Detalles en [desarrollo](docs/desarrollo.md).

## Contribuir

El proyecto es de código abierto y las contribuciones son bienvenidas: errores, traducciones, nuevas funciones o documentación. Lee [CONTRIBUTING.md](CONTRIBUTING.md) para empezar; la [arquitectura](docs/arquitectura.md) explica cómo está organizado el código.

## Licencia

[Apache License 2.0](LICENSE). Minecraft es una marca de Mojang Studios; este proyecto no está afiliado a Mojang ni a Microsoft.
