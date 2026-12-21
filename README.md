<p align="center">
  <img src="assets/icon.png" width="96" alt="MC Server Tool">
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
- [Idiomas](#idiomas)
- [Documentación](#documentación)
- [Compilar desde el código](#compilar-desde-el-código)
- [Licencia](#licencia)

## Características

| Área | Qué hace |
|---|---|
| **Creación** | Asistente con tipo de servidor, versión, Java, RAM, recolector de basura, premium/no premium, host y puerto. Descarga desde la fuente oficial con verificación de checksum y ejecuta los instaladores de Forge y NeoForge. |
| **Java automática** | Elige GraalVM, una Java del sistema, Temurin o Zulu según la versión de Minecraft, y la descarga si hace falta. Flags optimizados (Aikar/G1GC o ZGC generacional). |
| **Host** | playit.gg, Tailscale, ZeroTier, IP propia (UPnP, detecta CGNAT) o solo LAN. Instala y conecta el servicio y muestra la IP para compartir. |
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

## Idiomas

**español, inglés, portugués, alemán, ruso, chino y japonés**. Para forzar uno: `MCST_LANG=en mc-server-tool`.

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

## Licencia

[Apache License 2.0](LICENSE). Minecraft es una marca de Mojang Studios; este proyecto no está afiliado a Mojang ni a Microsoft.
