# Solución de problemas

## El servidor se cae al arrancar o jugando

Mira la última línea de la consola: **CRASH SUSPECT** nombra los mods sospechosos y, debajo, la causa, la entidad o bloque y el jugador. Ver [análisis de crashes](guia-de-uso.md#análisis-de-crashes).

| Lo que dice | Qué hacer |
|---|---|
| Un mod en CRASH SUSPECT | Desactívalo en **Mods** y vuelve a encender. Si el servidor arranca, actualiza ese mod o avisa a su autor con el informe de `logs/`. |
| *Dependencia: …* | Falta un mod que otro necesita, o su versión no vale. Descárgalo desde **Descargar…**. |
| *Se quedó sin memoria* | Sube la RAM en **Ajustes** o quita mods pesados. |
| *El puerto ya está en uso* | Otro servidor o programa usa ese puerto. Apágalo o cambia el puerto en **Ajustes**. |
| *ningún mod identificado* | El fallo no apunta a un mod. Abre el informe completo con **Abrir logs**. |

Los mods de solo cliente (Sodium, Iris, OptiFine, minimapas…) son una causa frecuente. Usa **Desactivar N de cliente** en la página de mods.

## Fallen Cities no se instala

| Lo que dice | Qué hacer |
|---|---|
| *su repositorio de GitHub es privado* | Pide acceso a su autor e inicia sesión con `gh auth login`, o deja su `.jar` en tu carpeta de Descargas. |
| *necesita NeoForge … y este servidor tiene …* | El NeoForge del servidor es antiguo. Crea un servidor nuevo con la app: instala el último. |
| *necesita «create» …* o *no es compatible con «…»* | Un mod que ya tenías no encaja. Actualízalo o desactívalo en **Mods** y vuelve a crear el mundo. |

## Mis amigos no pueden entrar

1. Comprueba que el servidor está **encendido** y que copias la IP de la cabecera, no otra.
2. Con **playit.gg**, acepta el agente la primera vez (la cabecera lo pide).
3. Con **Tailscale** o **ZeroTier**, tus amigos tienen que estar en tu red (invitados o autorizados con **Auth**).
4. Con **e4mc**, la dirección cambia en cada arranque: copia la nueva de la cabecera después de encender.
5. Con **IP propia**, si UPnP falla abre el puerto a mano. Con CGNAT no funciona: cambia a playit.gg.
6. En servidores **no premium**, los jugadores con launcher no oficial deben usar la misma versión del juego.

Detalles de cada método en [host y conexión](host.md).

## Me aparecen entradas de Java en el menú de aplicaciones

No las crea MC Server Tool: las Java que descarga se descomprimen en su carpeta `runtimes/` y no se instalan en el sistema. Las entradas como «OpenJDK Java», «JConsole» o «JShell» vienen de paquetes de Java instalados con el gestor de paquetes de tu distro (por ejemplo `jdk21-openjdk`). La única entrada que crea la app es la suya, «MC Server Tool».

## «No se pudo iniciar» o falta Java

La aplicación elige y descarga la Java de cada servidor. Si una Java del sistema falla, elige otra en **Ajustes → Java**; las descargadas están en la carpeta `runtimes/` de la aplicación ([archivos](archivos.md)).

## Un apagado no termina

Si el servidor no se apaga en 60 segundos, la aplicación pregunta si forzarlo. Forzar puede perder lo que no se guardó: usa antes **Guardar mundo** si puedes.

## El buscador de CurseForge no muestra nada

CurseForge exige una clave de API propia y gratuita; el proyecto no incluye ninguna. Créala en [console.curseforge.com](https://console.curseforge.com) → *API keys* y pégala cuando el buscador la pida. Si dice *la clave de CurseForge no es válida*, genera otra y vuelve a pegarla. La clave solo se guarda en tu equipo.

## La interfaz sale en otro idioma

La aplicación usa el idioma del sistema. Para forzar uno, arráncala con `MCST_LANG`:

```sh
MCST_LANG=es mc-server-tool   # es, en, pt, de, ru, zh, ja
```

## Consumo de memoria

La aplicación usa unos 30 MB de RAM, de los que solo unos 8 MB son exclusivamente suyos; el resto son librerías y fuentes compartidas con el sistema. El AppImage añade un pequeño proceso extra (unos 3 MB): el `.tar.gz` no lo tiene.

## Informar de un error

Abre un issue en [GitHub](https://github.com/kemonogoat/mc-server-tool/issues) con:

- la versión de la aplicación y el sistema operativo;
- qué hiciste y qué esperabas;
- si es un crash del servidor, el archivo `logs/mcst-crash-*.txt`.
