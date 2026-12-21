# Contribuir

Gracias por querer mejorar MC Server Tool. Cualquier ayuda cuenta: informar de errores, traducir, mejorar la documentación o programar.

## Antes de empezar

- **Errores:** abre un [issue](https://github.com/kemonogoat/mc-server-tool/issues) con la versión, el sistema operativo, los pasos para reproducirlo y, si es un crash de servidor, el archivo `logs/mcst-crash-*.txt`.
- **Funciones nuevas:** abre antes un issue para comentarlo, sobre todo si es un cambio grande.
- **Traducciones:** no hace falta saber Rust; todo está en `i18n/strings.tsv` (ver abajo).

## Preparar el entorno

1. Instala Rust estable con [rustup](https://rustup.rs) y, en Linux, las cabeceras de fontconfig y xkbcommon ([desarrollo](docs/desarrollo.md#requisitos)).
2. Clona y compila:

   ```sh
   git clone https://github.com/kemonogoat/mc-server-tool
   cd mc-server-tool
   cargo build
   ```

3. Prueba sin tocar tus ajustes reales usando otra carpeta de datos:

   ```sh
   XDG_DATA_HOME=/tmp/mcst-pruebas cargo run
   ```

La [arquitectura](docs/arquitectura.md) explica qué hace cada módulo, y [desarrollo](docs/desarrollo.md) cómo probar, incluido un servidor falso para la consola y los crashes.

## Normas del código

- La interfaz nunca se bloquea: el trabajo lento (red, disco, procesos) va en `bg(work, done)` o en un hilo.
- Todo texto visible se marca para traducir: `@tr("…")` en Slint, `tr("…")` o `trf!("… {}", x)` en Rust. El texto original va en español.
- No se traducen comandos del servidor, contenido de archivos, cabeceras HTTP ni nombres propios.
- La compilación no debe dar avisos: `cargo build` y `cargo test` limpios.
- Sigue el estilo del archivo que tocas y comenta el porqué cuando no sea evidente, no el historial de cambios.

## Traducir

1. Abre `i18n/strings.tsv`: una fila por texto, columnas separadas por tabulador (`es en pt de ru zh ja`).
2. Traduce o corrige la columna de tu idioma. Mantén los huecos `{}` y los `\n` del original.
3. Comprueba la tabla:

   ```sh
   python3 tools/i18n_check.py
   ```

4. Mira el resultado con `MCST_LANG=<código> cargo run`.

Para añadir un idioma nuevo, sigue [añadir un idioma](docs/desarrollo.md#añadir-un-idioma).

## Enviar cambios

1. Haz un fork y crea una rama desde `main`.
2. Comprueba que `cargo build`, `cargo test` y `python3 tools/i18n_check.py` pasan.
3. Abre un pull request explicando qué cambia y por qué. Si toca la interfaz, añade una captura.

Al contribuir aceptas que tu aportación se publique bajo la [licencia Apache 2.0](LICENSE) del proyecto.
