# Host y conexión

El **host** decide cómo entran tus amigos al servidor. Se elige al crear el servidor y se cambia en **Ajustes → Red**. La aplicación instala y conecta lo que haga falta y pone la dirección para compartir junto al nombre del servidor, en la cabecera.

## Qué método elegir

| Método | Tus amigos instalan | Router | Funciona con CGNAT | Recomendado para |
|---|---|---|---|---|
| **playit.gg** | Nada | No se toca | Sí | Casi todo el mundo. |
| **Tailscale** | Tailscale | No se toca | Sí | Grupos pequeños de confianza. |
| **ZeroTier** | ZeroTier | No se toca | Sí | Grupos que ya usan ZeroTier. |
| **IP propia** | Nada | UPnP o a mano | No | Conexión con IP pública y router accesible. |
| **Solo red local** | Nada | No se toca | — | Jugar en la misma casa o red. |

Si dudas, usa **playit.gg**.

## playit.gg

1. La aplicación descarga el agente de playit y lo arranca.
2. La primera vez abre el enlace para aceptar el agente en playit.gg; vale como invitado, sin crear cuenta.
3. La dirección pública (por ejemplo `nombre.gl.joinmc.link`) aparece en la cabecera.

Tus amigos solo pegan esa dirección en Minecraft.

## Tailscale

1. La aplicación instala Tailscale y abre el inicio de sesión.
2. Invita a tus amigos desde [login.tailscale.com](https://login.tailscale.com); ellos instalan Tailscale y aceptan.
3. La cabecera muestra tu IP de Tailscale (`100.x.y.z`).

## ZeroTier

1. Crea una red en [my.zerotier.com](https://my.zerotier.com) y copia su **ID de red** (16 caracteres).
2. Pégalo en **ID de red**. La aplicación instala ZeroTier y se une a la red.
3. En my.zerotier.com marca **Auth** a tu equipo y al de cada amigo; ellos se unen con el mismo ID.
4. La cabecera muestra tu IP dentro de la red.

## IP propia

1. La aplicación pide al router que abra el puerto por **UPnP** (TCP).
2. Si el router no lo permite, ábrelo a mano en su configuración (reenvío de puertos al equipo, TCP, el puerto del servidor).
3. La cabecera muestra tu IP pública con el puerto.

La aplicación detecta **CGNAT**: si tu proveedor comparte tu IP pública con otros clientes, abrir puertos no sirve. Usa playit.gg.

## Solo red local

No se instala nada. La cabecera muestra la IP de tu equipo en la red local; solo entran los equipos de esa misma red.

## Comportamiento en segundo plano

- El servicio elegido sigue en marcha aunque cierres la aplicación, y se vuelve a conectar al abrirla.
- Si hace falta un paso tuyo (iniciar sesión, autorizar un equipo), la cabecera lo dice y ofrece **Abrir enlace**.
- Si la dirección no llega, la cabecera muestra *sin dirección (clic para reintentar)*.
