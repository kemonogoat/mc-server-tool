# Host y conexión

El **host** decide cómo entran tus amigos al servidor. Se elige al crear el servidor y se cambia en **Ajustes → Red**. La aplicación instala y conecta lo que haga falta y pone la dirección para compartir junto al nombre del servidor, en la cabecera.

## Qué método elegir

El selector los muestra en este orden, cada uno con sus pros y contras:

| Método | Quién instala algo | Conexión | Router | CGNAT | Ideal para |
|---|---|---|---|---|---|
| **playit.gg** | Solo tú | Normal | No se toca | Funciona | Empezar sin complicarse: **el más fácil**. |
| **Tailscale** | Todos | La mejor | No se toca | Funciona | Grupos fijos que quieren **la mejor conexión**. |
| **ZeroTier** | Todos | Buena | No se toca | Funciona | Grupos que ya usan ZeroTier. |
| **e4mc** | Nadie | Normal | No se toca | Funciona | Servidores con mods y partidas cortas, sin programas aparte. |
| **IP propia** | Nadie | Directa | UPnP o a mano | No funciona | Conexiones con IP pública y router accesible. |
| **Solo red local** | Nadie | Directa | No se toca | — | Jugar en la misma casa o red. |

Si dudas, empieza con **playit.gg**; si tus amigos no tienen problema en instalar algo, **Tailscale** da la conexión más estable.

## playit.gg

**Pros:** nadie más instala nada; funciona con CGNAT y sin tocar el router.
**Contras:** el tráfico pasa por los servidores de playit, con algo más de ping que una conexión directa.

1. La aplicación descarga el agente de playit en tu equipo y lo arranca.
2. La primera vez abre el enlace para aceptar el agente en playit.gg; vale como invitado, sin crear cuenta.
3. La dirección pública (por ejemplo `nombre.gl.joinmc.link`) aparece en la cabecera.

Tus amigos solo pegan esa dirección en Minecraft.

## Tailscale

**Pros:** la mejor conexión: los equipos se conectan directamente, con poco ping y muy estable.
**Contras:** cada amigo instala Tailscale, inicia sesión y acepta tu invitación.

1. La aplicación instala Tailscale y abre el inicio de sesión.
2. Invita a tus amigos desde [login.tailscale.com](https://login.tailscale.com); ellos instalan Tailscale y aceptan.
3. La cabecera muestra tu IP de Tailscale (`100.x.y.z`).

## ZeroTier

**Pros:** conexión directa entre equipos, como Tailscale; tus amigos no necesitan cuenta.
**Contras:** cada amigo instala ZeroTier y tienes que autorizarlo en tu red; suele ir algo peor que Tailscale.

1. Crea una red en [my.zerotier.com](https://my.zerotier.com) y copia su **ID de red** (16 caracteres).
2. Pégalo en **ID de red**. La aplicación instala ZeroTier y se une a la red.
3. En my.zerotier.com marca **Auth** a tu equipo y al de cada amigo; ellos se unen con el mismo ID.
4. La cabecera muestra tu IP dentro de la red.

## e4mc

[e4mc](https://modrinth.com/mod/e4mc) es un mod de código abierto (MIT) que abre el servidor a Internet con un túnel, sin programas aparte.

**Pros:** ligero; nadie instala nada fuera del servidor y tus amigos entran con Minecraft normal; funciona con CGNAT.
**Contras:** solo en servidores Fabric, Quilt, Forge y NeoForge; la dirección cambia en cada arranque; el propio mod avisa de que está pensado para partidas cortas, no para servidores abiertos todo el día.

1. Al elegirlo, la aplicación busca en Modrinth la versión de e4mc para el loader y la versión de Minecraft del servidor, la descarga en `mods/` y comprueba su SHA-1. Si no existe para esa combinación, lo dice.
2. Al encender el servidor, e4mc pide una dirección y la escribe en la consola (`Domain assigned: …`); la aplicación la recoge y la muestra en la cabecera.
3. Al apagar, la dirección deja de valer; la siguiente vez será otra.

## IP propia

**Pros:** conexión directa, sin intermediarios.
**Contras:** depende del router, muestra tu IP pública y no funciona con CGNAT.

1. La aplicación pide al router que abra el puerto por **UPnP** (TCP).
2. Si el router no lo permite, ábrelo a mano en su configuración (reenvío de puertos al equipo, TCP, el puerto del servidor).
3. La cabecera muestra tu IP pública con el puerto.

La aplicación detecta **CGNAT**: si tu proveedor comparte tu IP pública con otros clientes, abrir puertos no sirve. Usa playit.gg, Tailscale o e4mc.

## Solo red local

No se instala nada. La cabecera muestra la IP de tu equipo en la red local; solo entran los equipos de esa misma red.

## ¿Y Essential?

[Essential](https://essential.gg) es un mod de cliente que permite compartir un **mundo de un jugador** con amigos desde dentro del juego. No sirve para este caso: **no funciona en servidores dedicados** (en Modrinth figura como no compatible con servidor), por eso no está en el selector. Además no es muy recomendable: trae mucho contenido extra que no todo el mundo quiere y tiene microtransacciones. Si buscas lo mismo pero ligero y para un servidor, usa **e4mc**.

## Comportamiento en segundo plano

- playit, Tailscale y ZeroTier siguen en marcha aunque cierres la aplicación, y se vuelven a conectar al abrirla.
- Si hace falta un paso tuyo (iniciar sesión, autorizar un equipo), la cabecera lo dice y ofrece **Abrir enlace**.
- Si la dirección no llega, la cabecera muestra *sin dirección (clic para reintentar)*.
