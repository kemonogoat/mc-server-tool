//! Segundo plano: al cerrar la ventana la app sigue viva con un icono en la bandeja del sistema.
//!
//! En Windows, macOS y los escritorios con StatusNotifierItem lo pone Slint. Los gestores de ventanas sencillos
//! (dwm, i3…) solo tienen la bandeja clásica de X11, que Slint no usa: ahí el icono se incrusta desde aquí.
//! Abrir la app otra vez no arranca una segunda: enseña la que ya está (así nunca se queda inalcanzable).

use crate::i18n::tr;
use crate::util::*;
use crate::*;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

// solo se guardan para que el icono siga puesto: al soltarlos desaparece
#[allow(dead_code)]
enum Icon {
    Native(Tray),
    #[cfg(target_os = "linux")]
    Classic(x11::Classic),
    /// Sin bandeja: se vuelve abriendo la app otra vez.
    Nothing,
}

thread_local! {
    static ICON: RefCell<Option<Icon>> = const { RefCell::new(None) };
}

/// Clic en la X. La primera vez explica dónde se queda; después se esconde sin preguntar.
pub fn close() {
    if with(|s| s.settings.contains_key("trayNotice")) {
        hide();
        return;
    }
    let text = if has_tray() {
        tr("La aplicación seguirá funcionando en segundo plano, con los servidores que tengas encendidos. La encontrarás en la bandeja del sistema: haz clic en su icono para volver a abrirla, o clic derecho para salir del todo.")
    } else {
        tr("La aplicación seguirá funcionando en segundo plano, con los servidores que tengas encendidos. Tu escritorio no tiene bandeja del sistema: para volver a verla, abre MC Server Tool otra vez.")
    };
    dialog(tr("Seguir en segundo plano"), text, &[tr("Entendido"), tr("Salir del todo"), tr("Cancelar")], -1, None, |r, _| match r {
        0 => {
            with(|s| s.settings.insert("trayNotice".into(), "true".into()));
            save_settings();
            hide();
        }
        1 => quit(),
        _ => {}
    });
}

fn has_tray() -> bool {
    #[cfg(target_os = "linux")]
    return x11::sni() || x11::owner_exists();
    #[cfg(not(target_os = "linux"))]
    true
}

fn hide() {
    let icon = make_icon();
    ICON.with(|i| *i.borrow_mut() = Some(icon));
    let _ = ui().hide();
    trim_memory();
}

fn make_icon() -> Icon {
    #[cfg(target_os = "linux")]
    if !x11::sni() {
        return x11::Classic::new().map(Icon::Classic).unwrap_or(Icon::Nothing);
    }
    let Ok(t) = Tray::new() else { return Icon::Nothing };
    if let Some(px) = crate::mods::icon_from_bytes(LOGO, 48) {
        t.set_pic(slint::Image::from_rgba8(px));
    }
    t.on_open(show);
    t.on_quit(quit);
    let _ = t.show();
    Icon::Native(t)
}

/// Vuelve a enseñar la ventana y quita el icono.
pub fn show() {
    let was = ICON.with(|i| i.borrow_mut().take());
    let u = ui();
    let _ = u.show();
    if was.is_some() {
        u.window().set_maximized(true);
    }
    // soltarlo desde su propio clic lo destruiría en mitad de la llamada
    later(50, move || drop(was));
    use slint::winit_030::WinitWindowAccessor;
    u.window().with_winit_window(|w| {
        w.set_minimized(false);
        w.focus_window();
    });
}

/// Salir del todo; con servidores encendidos, antes pregunta y los apaga.
pub fn quit() {
    let running = server::any_running();
    if running.is_empty() {
        let _ = slint::quit_event_loop();
        return;
    }
    show();
    crate::ask_stop_all(running);
}

/// El clic derecho en la bandeja clásica no tiene menú: pregunta en la ventana.
#[cfg(target_os = "linux")]
fn ask_quit() {
    if !server::any_running().is_empty() {
        return quit();
    }
    show();
    dialog(tr("Salir del todo"), tr("¿Cerrar MC Server Tool por completo?"), &[tr("Salir del todo"), tr("Cancelar")], -1, None, |r, _| {
        if r == 0 {
            quit();
        }
    });
}

// ───────────────────────────── una sola app abierta ─────────────────────────────

fn instance_file() -> std::path::PathBuf {
    app_dir().join("instance")
}

/// Ya hay una abierta: le pide que se enseñe. `true` si contestó.
pub fn wake_other() -> bool {
    let Ok(t) = std::fs::read_to_string(instance_file()) else { return false };
    let Some((port, token)) = t.trim().split_once(' ') else { return false };
    let Ok(port) = port.parse::<u16>() else { return false };
    ask(port, token).unwrap_or(false)
}

fn ask(port: u16, token: &str) -> std::io::Result<bool> {
    let mut c = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500))?;
    c.set_read_timeout(Some(Duration::from_secs(2)))?;
    c.write_all(token.as_bytes())?;
    let mut b = [0u8; 2];
    c.read_exact(&mut b)?;
    Ok(&b == b"ok")
}

/// Escucha a las que se abran después. Solo en este equipo, y con una clave que está en la carpeta del usuario.
pub fn listen() {
    let Ok(l) = TcpListener::bind(("127.0.0.1", 0)) else { return };
    let Ok(port) = l.local_addr().map(|a| a.port()) else { return };
    let mut h = std::collections::hash_map::RandomState::new();
    let mut token = String::new();
    for i in 0..2u64 {
        token.push_str(&format!("{:016x}", std::hash::BuildHasher::hash_one(&h, i)));
        h = std::collections::hash_map::RandomState::new();
    }
    let _ = std::fs::create_dir_all(app_dir());
    if std::fs::write(instance_file(), format!("{port} {token}")).is_err() {
        return;
    }
    std::thread::spawn(move || serve(l, &token, || {
        let _ = slint::invoke_from_event_loop(show);
    }));
}

fn serve(l: TcpListener, token: &str, wake: impl Fn()) {
    for mut c in l.incoming().flatten() {
        let _ = c.set_read_timeout(Some(Duration::from_secs(1)));
        let mut b = vec![0u8; token.len()];
        if c.read_exact(&mut b).is_ok() && b == token.as_bytes() {
            let _ = c.write_all(b"ok");
            wake();
        }
    }
}

#[cfg(target_os = "linux")]
mod x11 {
    //! La bandeja clásica: https://specifications.freedesktop.org/systemtray-spec/

    use std::sync::Arc;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::*;
    use x11rb::protocol::Event;
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    type Res<T> = Result<T, Box<dyn std::error::Error>>;

    /// El escritorio tiene quien muestre los iconos modernos (los que pone Slint).
    pub fn sni() -> bool {
        let ask = || -> zbus::Result<bool> {
            let c = zbus::blocking::Connection::session()?;
            let r = c.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "NameHasOwner", &"org.kde.StatusNotifierWatcher")?;
            r.body().deserialize()
        };
        ask().unwrap_or(false)
    }

    fn owner(c: &RustConnection, screen: usize) -> Res<Window> {
        let sel = c.intern_atom(false, format!("_NET_SYSTEM_TRAY_S{screen}").as_bytes())?.reply()?.atom;
        match c.get_selection_owner(sel)?.reply()?.owner {
            0 => Err("sin bandeja".into()),
            w => Ok(w),
        }
    }

    pub fn owner_exists() -> bool {
        x11rb::connect(None).is_ok_and(|(c, n)| owner(&c, n).is_ok())
    }

    pub struct Classic {
        c: Arc<RustConnection>,
        win: Window,
    }

    impl Classic {
        pub fn new() -> Option<Classic> {
            dock().ok()
        }
    }

    impl Drop for Classic {
        fn drop(&mut self) {
            // el hilo termina al ver destruida su ventana
            let _ = self.c.destroy_window(self.win);
            let _ = self.c.flush();
        }
    }

    fn dock() -> Res<Classic> {
        let (c, n) = x11rb::connect(None)?;
        let tray = owner(&c, n)?;
        let screen = &c.setup().roots[n];
        let win = c.generate_id()?;
        let mut aux = CreateWindowAux::new().event_mask(EventMask::EXPOSURE | EventMask::STRUCTURE_NOTIFY | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE);
        // sin pedir también la pulsación, el gestor de ventanas se queda con el clic entero
        // el fondo de la barra, si la bandeja usa los mismos colores que la pantalla
        aux = if c.get_geometry(tray)?.reply()?.depth == screen.root_depth { aux.background_pixmap(u32::from(BackPixmap::PARENT_RELATIVE)) } else { aux.background_pixel(screen.black_pixel) };
        c.create_window(x11rb::COPY_DEPTH_FROM_PARENT, win, screen.root, 0, 0, 22, 22, 0, WindowClass::INPUT_OUTPUT, screen.root_visual, &aux)?;
        let atom = |s: &str| -> Res<Atom> { Ok(c.intern_atom(false, s.as_bytes())?.reply()?.atom) };
        let info = atom("_XEMBED_INFO")?;
        c.change_property32(PropMode::REPLACE, win, info, info, &[0, 1])?;
        c.change_property8(PropMode::REPLACE, win, atom("_NET_WM_NAME")?, atom("UTF8_STRING")?, b"MC Server Tool")?;
        c.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, b"MC Server Tool")?;
        c.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"mc-server-tool-tray\0mc-server-tool-tray\0")?;
        let m = ClientMessageEvent::new(32, tray, atom("_NET_SYSTEM_TRAY_OPCODE")?, [x11rb::CURRENT_TIME, 0, win, 0, 0]);
        c.send_event(false, tray, EventMask::NO_EVENT, m)?.check()?;
        let gc = c.generate_id()?;
        c.create_gc(gc, win, &CreateGCAux::new())?;
        c.flush()?;
        let c = Arc::new(c);
        let c2 = c.clone();
        std::thread::spawn(move || {
            let mut size = (22, 22);
            while let Ok(e) = c2.wait_for_event() {
                match e {
                    Event::ConfigureNotify(e) if e.window == win => size = (e.width, e.height),
                    Event::Expose(e) if e.count == 0 => {
                        let _ = draw(&c2, win, gc, size);
                    }
                    Event::ButtonRelease(e) => {
                        let _ = slint::invoke_from_event_loop(if e.detail == 3 { super::ask_quit } else { super::show });
                    }
                    Event::DestroyNotify(e) if e.window == win => break,
                    _ => {}
                }
            }
        });
        Ok(Classic { c, win })
    }

    fn draw(c: &RustConnection, win: Window, gc: Gcontext, (w, h): (u16, u16)) -> Res<()> {
        let side = w.min(h).max(1);
        let icon = crate::mods::icon_from_bytes(crate::LOGO, side as u32).ok_or("logo")?;
        let (x, y) = (((w - side) / 2) as i16, ((h - side) / 2) as i16);
        c.clear_area(false, win, 0, 0, 0, 0)?;
        // lo que hay debajo, para respetar la transparencia
        let under = c.get_image(ImageFormat::Z_PIXMAP, win, x, y, side, side, !0)?.reply()?;
        let mut px = under.data;
        if px.len() != side as usize * side as usize * 4 {
            return Err("profundidad de color no admitida".into());
        }
        for (d, s) in px.chunks_exact_mut(4).zip(icon.as_bytes().chunks_exact(4)) {
            let a = s[3] as u32;
            for (i, v) in [s[2], s[1], s[0]].into_iter().enumerate() {
                d[i] = ((v as u32 * a + d[i] as u32 * (255 - a)) / 255) as u8;
            }
        }
        c.put_image(ImageFormat::Z_PIXMAP, win, gc, side, side, x, y, 0, under.depth, &px)?;
        c.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segunda_app_despierta_a_la_primera() {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || serve(l, "clave", move || tx.send(()).unwrap()));
        assert!(!ask(port, "otra!").unwrap_or(false));
        assert!(ask(port, "clave").unwrap());
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok());
        assert!(rx.try_recv().is_err());
    }
}
