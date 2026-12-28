#![windows_subsystem = "windows"]
//! MC Server Tool: crea y maneja servidores de Minecraft. Interfaz Slint con renderizado por software.

mod browse;
mod core;
mod crash;
mod fallen;
mod host;
mod i18n;
mod icons;
mod mods;
mod nbt;
mod optimize;
mod pack;
mod pages;
mod presets;
mod rtf;
mod server;
mod tray;
mod util;
mod worldgen;

use crate::core::{Gc, JavaChoice, Loader, LOADERS};
use crate::server::State as SState;
use crate::util::*;
use crate::i18n::tr;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::any::Any;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

slint::include_modules!();

pub const LOGO: &[u8] = include_bytes!("../assets/logo.png");

// ───────────────────────────── estado ─────────────────────────────

pub struct St {
    pub settings: BTreeMap<String, String>,
    pub servers: Vec<PathBuf>,
    pub sel: Option<usize>,
    pub page: i32,
    pub last_ver: u64,
    pub last_prog: u64,
    pub srv_model: Rc<VecModel<SrvRow>>,
    pub dialog_cb: Option<Box<dyn FnOnce(i32, String)>>,
    pub menu_actions: Vec<Box<dyn Fn()>>,
    pub pg_done_cb: Option<Box<dyn FnOnce()>>,
    pub pg_running: bool,
    pub pg_model: Rc<VecModel<ConLine>>,
    pub wz: Wizard,
    pub p: pages::Pages,
}

#[derive(Default)]
pub struct Wizard {
    pub versions: Vec<String>,
    pub javas: Vec<JavaChoice>,
    pub icon: Option<PathBuf>,
    pub req: u64,
}

thread_local! {
    static ST: RefCell<Option<St>> = const { RefCell::new(None) };
    static UI: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
    static PENDING: RefCell<HashMap<u64, Box<dyn FnOnce(Box<dyn Any + Send>)>>> = RefCell::new(HashMap::new());
    static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

pub fn with<R>(f: impl FnOnce(&mut St) -> R) -> R {
    ST.with(|s| f(s.borrow_mut().as_mut().expect("estado")))
}

pub fn ui() -> AppWindow {
    UI.with(|u| u.borrow().as_ref().unwrap().upgrade().unwrap())
}

pub fn cur_dir() -> Option<PathBuf> {
    with(|s| s.sel.and_then(|i| s.servers.get(i).cloned()))
}

pub fn cur_server() -> Option<std::sync::Arc<server::Server>> {
    cur_dir().map(|d| server::of(&d))
}

/// Trabajo en otro hilo; `done` vuelve al hilo de la interfaz con el resultado.
pub fn bg<R: Send + 'static>(work: impl FnOnce() -> R + Send + 'static, done: impl FnOnce(R) + 'static) {
    let id = NEXT.with(|n| {
        let v = n.get();
        n.set(v + 1);
        v
    });
    PENDING.with(|p| p.borrow_mut().insert(id, Box::new(move |a: Box<dyn Any + Send>| done(*a.downcast::<R>().unwrap()))));
    std::thread::spawn(move || {
        let r = work();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(f) = PENDING.with(|p| p.borrow_mut().remove(&id)) {
                f(Box::new(r));
            }
        });
    });
}

pub fn later(ms: u64, f: impl FnOnce() + 'static) {
    slint::Timer::single_shot(std::time::Duration::from_millis(ms), f);
}

pub fn s(x: impl Into<SharedString>) -> SharedString {
    x.into()
}

pub fn strings(v: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(v.into_iter().map(SharedString::from).collect::<Vec<_>>()))
}

pub fn rgb(c: u32) -> slint::Color {
    slint::Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

// ───────────────────────────── diálogos y menús ─────────────────────────────

pub fn dialog(title: &str, text: &str, buttons: &[&str], danger: i32, input: Option<&str>, cb: impl FnOnce(i32, String) + 'static) {
    let u = ui();
    u.set_dlg_title(s(title));
    u.set_dlg_text(s(text));
    u.set_dlg_buttons(strings(buttons.iter().map(|b| b.to_string())));
    u.set_dlg_danger(danger);
    u.set_dlg_input(input.is_some());
    u.set_dlg_value(s(input.unwrap_or("")));
    with(|st| st.dialog_cb = Some(Box::new(cb)));
    u.set_dlg_open(true);
}

pub fn info(text: &str) {
    dialog(tr("Aviso"), text, &[tr("Vale")], -1, None, |_, _| {});
}

pub fn error(text: &str) {
    dialog("Error", text, &[tr("Vale")], -1, None, |_, _| {});
}

pub fn confirm(text: &str, yes: &str, cb: impl FnOnce() + 'static) {
    dialog(tr("Confirmar"), text, &[yes, tr("Cancelar")], 0, None, move |r, _| {
        if r == 0 {
            cb()
        }
    });
}

pub fn ask(title: &str, text: &str, def: &str, cb: impl FnOnce(String) + 'static) {
    dialog(title, text, &[tr("Aceptar"), tr("Cancelar")], -1, Some(def), move |r, v| {
        if r == 0 {
            cb(v)
        }
    });
}

pub type Action = (&'static str, &'static str, bool, Box<dyn Fn()>);

pub fn act(text: &'static str, glyph: &'static str, f: impl Fn() + 'static) -> Action {
    (text, glyph, false, Box::new(f))
}

pub fn danger(text: &'static str, glyph: &'static str, f: impl Fn() + 'static) -> Action {
    (text, glyph, true, Box::new(f))
}

/// Abre el menú contextual donde Slint dejó menu-x/menu-y.
pub fn menu(items: Vec<Action>) {
    let mut rows = Vec::new();
    let mut acts = Vec::new();
    for (t, g, d, f) in items {
        rows.push(MenuItem { text: s(t), glyph: s(g), danger: d });
        acts.push(f);
    }
    with(|st| st.menu_actions = acts);
    let u = ui();
    u.set_menu_items(ModelRc::new(VecModel::from(rows)));
    u.invoke_open_menu();
}

/// Selector de archivos en otro hilo (no congela la ventana).
pub enum Pick {
    File(&'static str, &'static [&'static str]),
    Files(&'static str, &'static [&'static str]),
    Folder,
    Save(String),
}

pub fn pick(title: &str, kind: Pick, cb: impl FnOnce(Vec<PathBuf>) + 'static) {
    let title = title.to_string();
    let start = cur_dir().unwrap_or_else(home);
    bg(
        move || {
            let d = rfd::FileDialog::new().set_title(&title).set_directory(&start);
            match kind {
                Pick::File(n, ext) => d.add_filter(n, ext).pick_file().map(|p| vec![p]).unwrap_or_default(),
                Pick::Files(n, ext) => d.add_filter(n, ext).pick_files().unwrap_or_default(),
                Pick::Folder => d.pick_folder().map(|p| vec![p]).unwrap_or_default(),
                Pick::Save(name) => d.set_file_name(&name).save_file().map(|p| vec![p]).unwrap_or_default(),
            }
        },
        move |v: Vec<PathBuf>| {
            if !v.is_empty() {
                cb(v)
            }
        },
    );
}

// ───────────────────────────── progreso ─────────────────────────────

/// Tarea larga con la ventana de progreso. `work` devuelve el mensaje final.
/// Mensaje con el que terminó bien la última tarea (para mostrar un resumen).
pub static LAST_MSG: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn last_msg() -> String {
    LAST_MSG.lock().unwrap().clone()
}

pub fn task(title: &str, work: impl FnOnce() -> Res<String> + Send + 'static, done: impl FnOnce(bool) + 'static) {
    {
        let mut p = PROG.lock().unwrap();
        p.lines.clear();
        p.label.clear();
        p.done = 0;
        p.total = 0;
        p.version += 1;
    }
    let u = ui();
    u.set_pg_title(s(title));
    u.set_pg_done(false);
    u.set_pg_failed(false);
    u.set_pg_label(s(tr("Trabajando…")));
    u.set_pg_value(-1.0);
    with(|st| {
        st.pg_model.set_vec(Vec::new());
        st.pg_running = true;
    });
    u.set_pg_open(true);
    bg(work, move |r: Res<String>| {
        with(|st| st.pg_running = false);
        poll_progress();
        trim_memory();
        let u = ui();
        u.set_pg_done(true);
        let ok = r.is_ok();
        match r {
            Ok(m) => {
                *LAST_MSG.lock().unwrap() = m;
                // terminó bien: se cierra sola
                u.set_pg_open(false);
                done(true);
                return;
            }
            Err(e) => {
                u.set_pg_failed(true);
                u.set_pg_label(s(format!("✖ {e}")));
            }
        }
        with(|st| st.pg_done_cb = Some(Box::new(move || done(ok))));
    });
}

fn poll_progress() {
    let (lines, label, frac, ver) = {
        let p = PROG.lock().unwrap();
        let frac = if p.total > 0 { p.done as f32 / p.total as f32 } else { -1.0 };
        let label = if p.label.is_empty() {
            String::new()
        } else if p.total > 0 {
            format!("{}  ·  {} / {}", p.label, fmt_bytes(p.done as i64), fmt_bytes(p.total))
        } else if p.done > 0 {
            format!("{}  ·  {}", p.label, fmt_bytes(p.done as i64))
        } else {
            p.label.clone()
        };
        (p.lines.clone(), label, frac, p.version)
    };
    let changed = with(|st| {
        if st.last_prog == ver {
            return false;
        }
        st.last_prog = ver;
        true
    });
    if !changed {
        return;
    }
    let u = ui();
    let model = with(|st| st.pg_model.clone());
    for l in lines.iter().skip(model.row_count()) {
        let color = if l.starts_with('✔') {
            rgb(0x86cf5a)
        } else if l.starts_with("Aviso") || l.starts_with('(') {
            rgb(0xd9a33a)
        } else {
            rgb(0xb0b0b0)
        };
        model.push(ConLine { text: s(l.as_str()), color, selected: false, big: false });
    }
    u.set_pg_y(-((model.row_count() as f32 * 17.0 - 200.0).max(0.0)));
    if with(|st| st.pg_running) {
        if !label.is_empty() {
            u.set_pg_label(s(label));
        }
        u.set_pg_value(frac);
    }
}

// ───────────────────────────── ajustes de la app ─────────────────────────────

fn settings_file() -> PathBuf {
    app_dir().join("settings.properties")
}

pub fn save_settings() {
    let (mut m, servers, sel) = with(|st| (st.settings.clone(), st.servers.clone(), st.sel));
    m.insert("servers".into(), servers.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"));
    if let Some(i) = sel {
        m.insert("selected".into(), servers[i].display().to_string());
    }
    let _ = std::fs::create_dir_all(app_dir());
    let _ = write_props(&settings_file(), &m, "mc-server-tool");
}

pub fn location() -> PathBuf {
    with(|st| st.settings.get("location").cloned())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let docs = home().join("Documents");
            if docs.is_dir() {
                docs.join("mcservers")
            } else {
                home().join("mcservers")
            }
        })
}

fn migrate_old_app_dir() {
    let new = app_dir();
    if new.exists() {
        return;
    }
    let old = new.with_file_name("serversetup");
    if old.is_dir() {
        let _ = std::fs::rename(&old, &new);
    }
}

// ───────────────────────────── lista de servidores ─────────────────────────────

fn state_int(st: SState) -> i32 {
    match st {
        SState::Off => 0,
        SState::Starting => 1,
        SState::Online => 2,
        SState::Stopping => 3,
    }
}

fn server_sub(sv: &server::Server) -> String {
    let g = sv.inner.lock().unwrap();
    match g.state {
        SState::Off => tr("Apagado").into(),
        SState::Starting => tr("Arrancando…").into(),
        SState::Stopping => tr("Apagando…").into(),
        SState::Online => {
            let n = g.online.len();
            if n == 0 {
                tr("Encendido").into()
            } else {
                if n == 1 { tr("Encendido · 1 jugador").to_string() } else { trf!("Encendido · {} jugadores", n) }
            }
        }
    }
}

fn server_row(dir: &Path) -> SrvRow {
    let sv = server::of(dir);
    let name = sv.name();
    let (c, ini) = icons::generated(&name);
    let icon = icons::server_icon(dir, 60);
    SrvRow {
        name: s(name),
        has_icon: icon.is_some(),
        icon: icon.map(slint::Image::from_rgba8).unwrap_or_default(),
        color: rgb(c),
        initials: s(ini),
        state: state_int(sv.state()),
        sub: s(server_sub(&sv)),
    }
}

pub fn reload_servers() {
    let dirs = with(|st| st.servers.clone());
    let rows: Vec<SrvRow> = dirs.iter().map(|d| server_row(d)).collect();
    with(|st| st.srv_model.set_vec(rows));
    let u = ui();
    u.set_selected(with(|st| st.sel.map(|i| i as i32).unwrap_or(-1)));
}

pub fn refresh_server_row(i: usize) {
    let Some(d) = with(|st| st.servers.get(i).cloned()) else { return };
    let row = server_row(&d);
    with(|st| st.srv_model.set_row_data(i, row));
}

pub fn add_server(dir: PathBuf, select: bool) {
    let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
    let idx = with(|st| {
        if let Some(i) = st.servers.iter().position(|p| *p == dir) {
            return i;
        }
        st.servers.push(dir.clone());
        st.servers.len() - 1
    });
    reload_servers();
    save_settings();
    if select {
        select_server(idx as i32);
    }
}

pub fn select_server(i: i32) {
    let u = ui();
    u.set_renaming(-1);
    let i = if i < 0 { None } else { Some(i as usize) };
    let changed = with(|st| {
        let c = st.sel != i;
        st.sel = i;
        c
    });
    u.set_selected(i.map(|x| x as i32).unwrap_or(-1));
    let Some(dir) = cur_dir() else { return };
    let sv = server::of(&dir);
    if !dir.join(icons::SERVER_ICON).exists() && !dir.join("server-icon.png").exists() {
        icons::write_generated(&dir, &sv.name());
    }
    let loader = sv.loader();
    // Mods siempre visible: en vanilla se pasa a Fabric al añadir mods de servidor
    let has_mods = true;
    let plugins = matches!(loader, Loader::Paper | Loader::Purpur) || (!loader.modded() && loader != Loader::Calcite && dir.join("plugins").is_dir());
    u.set_has_mods(has_mods);
    u.set_mods_title(s(if plugins { "Plugins" } else { "Mods" }));
    if changed {
        save_settings();
    }
    let mut page = with(|st| st.page);
    if page == 1 && !has_mods {
        page = 0;
    }
    update_header();
    pages::show(page, true);
}

pub fn update_header() {
    let Some(sv) = cur_server() else { return };
    let u = ui();
    let name = sv.name();
    let (c, ini) = icons::generated(&name);
    let icon = icons::server_icon(&sv.dir, 68);
    u.set_s_name(s(&name));
    u.set_s_summary(s(sv.summary()));
    u.set_s_has_icon(icon.is_some());
    u.set_s_icon(icon.map(slint::Image::from_rgba8).unwrap_or_default());
    u.set_s_color(rgb(c));
    u.set_s_initials(s(ini));
    let d = sv.dir.clone();
    if host::status(&d).addr.is_empty() && !host::status(&d).busy && (host::kind_of(&d) == host::Kind::Lan || sv.running()) {
        host::ensure(d);
    }
    update_host();
    update_stats();
}

/// IP para compartir y avisos del método de host del servidor elegido.
pub fn update_host() {
    let Some(d) = cur_dir() else { return };
    let u = ui();
    let k = host::kind_of(&d);
    let st = host::status(&d);
    let addr = if st.addr.is_empty() && !st.busy && k != host::Kind::Lan { String::new() } else { st.addr.clone() };
    u.set_s_host(s(if k == host::Kind::Lan { tr("IP local").to_string() } else { k.name().split(" (").next().unwrap_or("").to_string() }));
    u.set_s_addr(s(if addr.is_empty() && st.note.is_empty() && !st.busy && k != host::Kind::Lan { tr("se conecta al encender").to_string() } else { addr }));
    u.set_s_host_note(s(st.note));
    u.set_s_host_url(s(st.url));
    u.set_s_local(s(if host::port_of(&d) == DEFAULT_PORT as u16 { String::new() } else { host::with_port("localhost", host::port_of(&d)) }));
    u.set_s_host_busy(st.busy);
}

/// Línea y relleno de una gráfica pequeña (caja de 100×30; lo último a la derecha).
fn spark(v: &[i64], max: i64) -> (String, String) {
    if v.len() < 2 || max <= 0 {
        return ("M0 30 L100 30".into(), "M0 30 L100 30 Z".into());
    }
    let step = 100.0 / (server::HIST - 1) as f64;
    let x0 = 100.0 - step * (v.len() - 1) as f64;
    let pts: Vec<(f64, f64)> = v.iter().enumerate().map(|(i, &y)| (x0 + step * i as f64, 29.0 - 27.0 * (y as f64 / max as f64).clamp(0.0, 1.0))).collect();
    let mut line = format!("M{:.1} {:.1}", pts[0].0, pts[0].1);
    for p in &pts[1..] {
        line.push_str(&format!(" L{:.1} {:.1}", p.0, p.1));
    }
    let fill = format!("{line} L100 30 L{:.1} 30 Z", x0);
    (line, fill)
}

fn update_stats() {
    let Some(sv) = cur_server() else { return };
    let u = ui();
    let g = sv.inner.lock().unwrap();
    u.set_s_state(state_int(g.state));
    let on = g.state != SState::Off && g.cpu >= 0;
    u.set_s_stats_on(on);
    if on {
        u.set_s_cpu(s(format!("{}%", g.cpu)));
        u.set_s_temp(s(if g.temp > 0 { format!("{}°C", g.temp) } else { String::new() }));
        u.set_s_ram(s(fmt_bytes(g.rss.max(0))));
        u.set_s_ram_max(s(if g.max_heap > 0 { format!("/ {}", fmt_bytes(g.max_heap)) } else { String::new() }));
        u.set_s_tps(s(g.tps.map(|t| format!("{:.1}", t.0)).unwrap_or_default()));
        u.set_s_mspt(s(g.tps.filter(|t| t.1 > 0.0).map(|t| format!("{:.0} ms", t.1.ceil())).unwrap_or_default()));
        u.set_s_tps_level(g.tps.map(|t| if t.0 >= 18.0 { 0 } else if t.0 >= 12.0 { 1 } else { 2 }).unwrap_or(0));
        let cpu: Vec<i64> = g.cpu_hist.iter().copied().collect();
        let ram: Vec<i64> = g.ram_hist.iter().copied().collect();
        let (l, f) = spark(&cpu, 100);
        u.set_s_cpu_line(s(l));
        u.set_s_cpu_fill(s(f));
        let top = (g.max_heap.max(ram.iter().copied().max().unwrap_or(0)) as f64 * 1.05) as i64;
        let (l, f) = spark(&ram, top);
        u.set_s_ram_line(s(l));
        u.set_s_ram_fill(s(f));
    }
    let stats = if g.state == SState::Online {
        if g.online.len() == 1 { tr("1 conectado").to_string() } else { trf!("{} conectados", g.online.len()) }
    } else {
        String::new()
    };
    u.set_s_stats(s(stats));
}

fn server_menu(i: usize) {
    let Some(dir) = with(|st| st.servers.get(i).cloned()) else { return };
    let sv = server::of(&dir);
    let running = sv.running();
    let d1 = dir.clone();
    let d2 = dir.clone();
    let d3 = dir.clone();
    let mut items = vec![
        act(if running { tr("Apagar") } else { tr("Encender") }, "power", move || {
            select_server(i as i32);
            power();
        }),
        act(tr("Reiniciar"), "restart", move || {
            let sv = server::of(&d1);
            if let Err(e) = sv.restart() {
                error(&e)
            }
        }),
        act(tr("Cambiar icono…"), "image", move || change_icon(i)),
        act(tr("Renombrar"), "edit", move || {
            let u = ui();
            u.set_rename_text(u.get_servers().row_data(i).map(|r| r.name).unwrap_or_default());
            u.set_renaming(i as i32);
        }),
        act(tr("Abrir ruta"), "folder", move || open_path(&d2)),
        act(tr("Copiar servidor"), "copy", move || duplicate(&d3)),
    ];
    items.push(danger(tr("Borrar…"), "trash", move || remove_server(i)));
    menu(items);
}

fn change_icon(i: usize) {
    pick(tr("Icono del servidor"), Pick::File(tr("Imágenes"), &["png", "jpg", "jpeg", "gif", "bmp", "ico", "webp"]), move |v| set_icon_from(i, &v[0]));
}

/// Icono de la lista y server-icon.png de Minecraft desde una imagen (también al soltarla sobre el servidor).
pub fn set_icon_from(i: usize, img: &Path) {
    let Some(dir) = with(|st| st.servers.get(i).cloned()) else { return };
    match icons::set_server_icon(&dir, img) {
        Ok(()) => {
            refresh_server_row(i);
            update_header();
        }
        Err(e) => error(&trf!("No pude usar esa imagen: {}", e)),
    }
}

fn rename_server(i: usize, name: String) {
    ui().set_renaming(-1);
    let name = name.trim().to_string();
    let Some(dir) = with(|st| st.servers.get(i).cloned()) else { return };
    if name.is_empty() {
        return;
    }
    let mut m = core::load_meta(&dir);
    m.insert("name".into(), name);
    if let Err(e) = core::save_meta(&dir, &m) {
        error(&e);
    }
    if icons::icon_is_generated(&dir) {
        icons::write_generated(&dir, &name_for_icon(&dir));
    }
    refresh_server_row(i);
    if with(|st| st.sel) == Some(i) {
        update_header();
    }
}

fn name_for_icon(dir: &Path) -> String {
    core::load_meta(dir).get("name").cloned().unwrap_or_default()
}

fn duplicate(dir: &Path) {
    let sv = server::of(dir);
    let name = trf!("{} (copia)", sv.name());
    let base = dir.parent().map(Path::to_path_buf).unwrap_or_else(location);
    let mut target = base.join(safe_name(&name));
    let mut n = 2;
    while target.exists() {
        target = base.join(safe_name(&format!("{name} {n}")));
        n += 1;
    }
    // siempre el normal: quien quiera tener los dos encendidos lo cambia en Ajustes
    let port = DEFAULT_PORT;
    let src = dir.to_path_buf();
    let t2 = target.clone();
    task(
        &trf!("Copiando {}", sv.name()),
        move || {
            log(trf!("Copiando a {}", t2.display()));
            progress(tr("Copiando archivos"), 0, -1);
            copy_tree(&src, &t2)?;
            let _ = delete_tree(&t2.join("logs"));
            let _ = delete_tree(&t2.join("crash-reports"));
            let mut m = core::load_meta(&t2);
            m.insert("name".into(), name.clone());
            core::save_meta(&t2, &m)?;
            set_props(&t2.join("server.properties"), &[("server-port", port.to_string())])?;
            let java = core::java_exe_of(&t2, &m);
            core::write_scripts(&t2, &java, &core::Launch::of(&m))?;
            Ok(trf!("Copia lista: «{}» en el puerto {}", name, port))
        },
        move |ok| {
            if ok {
                add_server(target, true)
            }
        },
    );
}

fn remove_server(i: usize) {
    let Some(dir) = with(|st| st.servers.get(i).cloned()) else { return };
    let sv = server::of(&dir);
    if sv.running() {
        error(tr("Apaga el servidor antes de quitarlo."));
        return;
    }
    dialog(
        tr("Borrar servidor"),
        &trf!("¿Qué hago con «{}»?\n{}", sv.name(), dir.display()),
        &[tr("Solo quitar de la lista"), tr("Borrar sus archivos"), tr("Cancelar")],
        1,
        None,
        move |r, _| {
            if r != 0 && r != 1 {
                return;
            }
            if r == 1 {
                if let Err(e) = delete_tree(&dir) {
                    error(&trf!("No pude borrar la carpeta: {}", e));
                    return;
                }
            }
            with(|st| {
                st.servers.retain(|p| *p != dir);
                st.sel = None;
            });
            reload_servers();
            save_settings();
            ui().set_selected(-1);
        },
    );
}

fn add_folder() {
    pick(tr("Carpeta de un servidor"), Pick::Folder, |v| {
        let dir = v[0].clone();
        if core::is_server(&dir) {
            add_server(dir, true);
            return;
        }
        if !dir.join("server.properties").exists() && !std::fs::read_dir(&dir).map(|r| r.flatten().any(|e| e.file_name().to_string_lossy().ends_with(".jar"))).unwrap_or(false) {
            error(tr("Esa carpeta no parece un servidor de Minecraft (no tiene server.properties ni ningún .jar)."));
            return;
        }
        confirm(
            &trf!("«{}» no lo creó mc-server-tool. ¿Añadirlo igual? Revisa luego Java y RAM en Ajustes.", dir.display()),
            tr("Añadir"),
            move || match adopt(&dir) {
                Ok(()) => add_server(dir, true),
                Err(e) => error(&e),
            },
        );
    });
}

/// Datos mínimos para manejar un servidor hecho a mano.
fn adopt(dir: &Path) -> Res<()> {
    let mut m = BTreeMap::new();
    m.insert("name".into(), dir.file_name().unwrap_or_default().to_string_lossy().to_string());
    let libs = dir.join("libraries");
    let loader = if libs.join("net/neoforged").is_dir() {
        Loader::NeoForge
    } else if libs.join("net/minecraftforge").is_dir() {
        Loader::Forge
    } else if dir.join("quilt-server-launch.jar").is_file() {
        Loader::Quilt
    } else if dir.join(".fabric").is_dir() {
        Loader::Fabric
    } else if dir.join("plugins").is_dir() {
        Loader::Paper
    } else {
        Loader::Vanilla
    };
    m.insert("loader".into(), loader.id().into());
    m.insert("mc".into(), "?".into());
    m.insert("java".into(), String::new());
    m.insert("javaMajor".into(), "?".into());
    m.insert("premium".into(), get_prop(&dir.join("server.properties"), "online-mode", "true"));
    let mut args = (None, None);
    let mut stack = vec![libs];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
                match e.file_name().to_string_lossy().as_ref() {
                    "unix_args.txt" => args.0 = Some(rel),
                    "win_args.txt" => args.1 = Some(rel),
                    _ => {}
                }
            }
        }
    }
    if let (Some(u), Some(w)) = args {
        m.insert("unixArgs".into(), u);
        m.insert("winArgs".into(), w);
    } else {
        let jars: Vec<String> = std::fs::read_dir(dir).ctx(tr("no pude leer la carpeta"))?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".jar") && !n.contains("installer")).collect();
        let jar = jars.iter().find(|j| *j == "server.jar").or(jars.first()).cloned().ok_or(tr("no encontré el .jar del servidor"))?;
        m.insert("jar".into(), jar);
    }
    if !dir.join("jvm-flags.txt").exists() {
        std::fs::write(dir.join("jvm-flags.txt"), "-Xms2G\n-Xmx2G\n").ctx("jvm-flags.txt")?;
    }
    core::save_meta(dir, &m)
}

pub fn power() {
    let Some(sv) = cur_server() else { return };
    if sv.state() == SState::Off {
        host::ensure(sv.dir.clone());
    }
    match sv.power() {
        Ok(true) => {
            let sv2 = sv.clone();
            confirm(tr("El servidor se está apagando. ¿Forzar el cierre ya?\n(Se puede perder lo último que no se guardó.)"), tr("Forzar cierre"), move || sv2.force_kill());
        }
        Ok(false) => {}
        Err(e) => error(&e),
    }
    update_stats();
}

// ───────────────────────────── asistente ─────────────────────────────


/// "4", "4.5" o "4,5" GB → MB (mínimo 0.5 GB, máximo la RAM del equipo).
pub fn parse_ram(t: &str) -> Option<i32> {
    let gb: f32 = t.trim().trim_end_matches(|c: char| c.is_alphabetic() || c == ' ').replace(',', ".").parse().ok()?;
    let mb = (gb * 1024.0).round() as i32;
    let total = total_ram_mb() as i32;
    (mb >= 512 && (total == 0 || mb <= total)).then_some(mb)
}

pub fn parse_port(t: &str) -> Option<i32> {
    t.trim().parse::<i32>().ok().filter(|p| (1..=65535).contains(p))
}

pub fn ram_gb(mb: i32) -> String {
    format!("{:.1}", mb as f32 / 1024.0)
}

pub fn port_choices(current: Option<i32>) -> Vec<i32> {
    let used: Vec<i32> = with(|st| st.servers.clone()).iter().map(|d| server::of(d).port().parse().unwrap_or(0)).filter(|p| Some(*p) != current).collect();
    let mut v = Vec::new();
    if let Some(c) = current {
        v.push(c);
    }
    let mut p = 25565;
    while v.len() < 12 && p < 25700 {
        if !used.contains(&p) && !v.contains(&p) && std::net::TcpListener::bind(("0.0.0.0", p as u16)).is_ok() {
            v.push(p);
        }
        p += 1;
    }
    v
}

pub fn java_label(j: &JavaChoice) -> String {
    format!("{}{}", j.title(), if j.recommended { tr("  ·  recomendado") } else { "" })
}

pub const DEFAULT_PORT: i32 = 25565;

fn open_wizard() {
    let u = ui();
    let port = DEFAULT_PORT;
    u.set_wz_name(s(""));
    u.set_wz_motd(s(""));
    u.set_wz_location(s(location().display().to_string()));
    u.set_wz_loaders(strings(LOADERS.iter().map(|l| l.name().to_string())));
    u.set_wz_loader_notes(strings(LOADERS.iter().map(|l| l.note().to_string())));
    u.set_wz_loader(-1);
    u.set_wz_java_on(true);
    u.set_wz_versions(strings(Vec::new()));
    u.set_wz_version_notes(strings(Vec::new()));
    u.set_wz_version(-1);
    u.set_wz_versions_note(s(tr("Elige el tipo primero")));
    u.set_wz_javas(strings(Vec::new()));
    u.set_wz_java_notes(strings(Vec::new()));
    u.set_wz_java(-1);
    u.set_wz_java_note(s(""));
    u.set_wz_premium(true);
    u.set_wz_ram(s(""));
    u.set_wz_gc(-1);
    u.set_wz_host(-1);
    u.set_wz_ztnet(s(""));
    u.set_wz_port(s(port.to_string()));
    u.set_wz_has_icon(false);
    u.set_wz_error(s(""));
    wz_name_edited("");
    with(|st| {
        st.wz.icon = None;
        st.wz.versions.clear();
        st.wz.javas.clear();
        st.wz.req += 1;
    });
    u.set_wz_open(true);
}

fn wz_loader() -> Option<Loader> {
    let i = ui().get_wz_loader();
    (i >= 0).then(|| LOADERS.get(i as usize).copied()).flatten()
}

fn wz_name_edited(t: &str) {
    let u = ui();
    let (c, ini) = icons::generated(if t.is_empty() { "?" } else { t });
    u.set_wz_color(rgb(c));
    u.set_wz_initials(s(ini));
    wz_check();
}

fn wz_check() {
    let u = ui();
    let java = wz_loader().is_none_or(|l| l.java());
    let ok = !u.get_wz_name().trim().is_empty()
        && wz_loader().is_some()
        && u.get_wz_version() >= 0
        && with(|st| !st.wz.versions.is_empty())
        && (!java || (u.get_wz_java() >= 0 && with(|st| !st.wz.javas.is_empty())));
    u.set_wz_ready(ok);
}

fn wz_loader_changed(_i: i32) {
    let Some(loader) = wz_loader() else { return };
    let req = with(|st| {
        st.wz.req += 1;
        st.wz.versions.clear();
        st.wz.javas.clear();
        st.wz.req
    });
    let u = ui();
    u.set_wz_java_on(loader.java());
    u.set_wz_versions(strings(Vec::new()));
    u.set_wz_version_notes(strings(Vec::new()));
    u.set_wz_version(-1);
    u.set_wz_versions_note(s(tr("Cargando versiones…")));
    u.set_wz_javas(strings(Vec::new()));
    u.set_wz_java_notes(strings(Vec::new()));
    u.set_wz_java(-1);
    u.set_wz_java_note(s(""));
    wz_check();
    bg(
        move || loader.versions(),
        move |r: Res<Vec<String>>| {
            if with(|st| st.wz.req) != req {
                return;
            }
            let u = ui();
            match r {
                Ok(v) if !v.is_empty() => {
                    let notes: Vec<String> = v.iter().enumerate().map(|(i, _)| if i == 0 { tr("la más reciente").into() } else { String::new() }).collect();
                    u.set_wz_versions(strings(v.clone()));
                    u.set_wz_version_notes(strings(notes));
                    u.set_wz_versions_note(s(tr("Clic para desplegar")));
                    with(|st| st.wz.versions = v);
                }
                Ok(_) => u.set_wz_versions_note(s(tr("No hay versiones"))),
                Err(e) => u.set_wz_versions_note(s(trf!("Sin conexión: {}", e))),
            }
            wz_check();
        },
    );
}

fn java_note(j: &JavaChoice) -> String {
    let mut v = Vec::new();
    if j.recommended {
        v.push(tr("recomendado").to_string());
    }
    v.push(match j.download {
        Some(_) => trf!("se descarga · {}", j.detail()),
        None => trf!("instalado · {}", j.detail()),
    });
    v.join(" · ")
}

fn wz_version_changed(i: i32) {
    wz_check();
    if !wz_loader().is_some_and(|l| l.java()) {
        return;
    }
    let Some(mc) = with(|st| st.wz.versions.get(i as usize).cloned()) else { return };
    let req = with(|st| {
        st.wz.req += 1;
        st.wz.req
    });
    let u = ui();
    u.set_wz_javas(strings(Vec::new()));
    u.set_wz_java_notes(strings(Vec::new()));
    u.set_wz_java(-1);
    u.set_wz_java_note(s(tr("Buscando Java…")));
    wz_check();
    bg(
        move || {
            let need = core::required_java(&mc);
            let opts = core::java_options(need);
            let note = core::java_advice(&mc, need, opts.first());
            (opts, note)
        },
        move |(opts, note): (Vec<JavaChoice>, String)| {
            if with(|st| st.wz.req) != req {
                return;
            }
            let u = ui();
            u.set_wz_javas(strings(opts.iter().map(|j| j.title())));
            u.set_wz_java_notes(strings(opts.iter().map(java_note)));
            u.set_wz_java(-1);
            u.set_wz_java_note(s(note));
            with(|st| st.wz.javas = opts);
            wz_check();
        },
    );
}

fn wz_create() {
    let u = ui();
    let name = u.get_wz_name().trim().to_string();
    let loc = PathBuf::from(u.get_wz_location().trim());
    let dir = loc.join(safe_name(&name));
    let Some(loader) = wz_loader() else {
        u.set_wz_error(s(tr("Elige el tipo de servidor.")));
        return;
    };
    if safe_name(&name).is_empty() {
        u.set_wz_error(s(tr("Ponle un nombre.")));
        return;
    }
    if dir.exists() && !is_empty_dir(&dir) {
        u.set_wz_error(s(trf!("Ya existe la carpeta {}", dir.display())));
        return;
    }
    let ram_mb = if loader.java() {
        match parse_ram(&u.get_wz_ram()) {
            Some(r) => r,
            None => {
                u.set_wz_error(s(tr("Escribe la RAM en GB, por ejemplo 4.0 o 4.5.")));
                return;
            }
        }
    } else {
        0
    };
    if loader.java() && u.get_wz_gc() < 0 {
        u.set_wz_error(s(tr("Elige el recolector.")));
        return;
    }
    let Some(host) = usize::try_from(u.get_wz_host()).ok().and_then(|i| host::KINDS.get(i).copied()) else {
        u.set_wz_error(s(tr("Elige cómo van a entrar (Host).")));
        return;
    };
    let ztnet = u.get_wz_ztnet().trim().to_string();
    if host == host::Kind::ZeroTier && ztnet.len() != 16 {
        u.set_wz_error(s(tr("Pega el ID de red de ZeroTier (16 caracteres). Créala gratis en my.zerotier.com.")));
        return;
    }
    let Some(port) = parse_port(&u.get_wz_port()) else {
        u.set_wz_error(s(tr("Puerto no válido (1-65535).")));
        return;
    };
    let java = if loader.java() {
        match with(|st| st.wz.javas.get(u.get_wz_java() as usize).cloned()) {
            Some(j) => Some(j),
            None => {
                u.set_wz_error(s(tr("Elige la versión de Java.")));
                return;
            }
        }
    } else {
        None
    };
    let Some(mc) = with(|st| st.wz.versions.get(u.get_wz_version() as usize).cloned()) else { return };
    let plan = core::Plan {
        name: name.clone(),
        dir: dir.clone(),
        loader,
        mc,
        java,
        ram_mb,
        gc: if u.get_wz_gc() == 1 { Gc::Zgc } else { Gc::Aikar },
        premium: u.get_wz_premium(),
        icon: with(|st| st.wz.icon.clone()),
        port,
        motd: u.get_wz_motd().to_string(),
        host: host.id().into(),
        zerotier_net: ztnet,
    };
    with(|st| {
        st.settings.insert("location".into(), loc.display().to_string());
    });
    u.set_wz_open(false);
    task(
        &trf!("Creando «{}»", name),
        move || core::create(plan).map(|d| trf!("Servidor listo en {}", d.display())),
        move |ok| {
            if ok {
                host::ensure(dir.clone());
                add_server(dir, true);
            } else if is_empty_dir(&dir) {
                let _ = std::fs::remove_dir(&dir);
            }
        },
    );
}

pub fn wz_set_icon(p: &Path) -> bool {
    let Some(px) = std::fs::read(p).ok().and_then(|b| mods::icon_from_bytes(&b, 96)) else { return false };
    let u = ui();
    u.set_wz_icon(slint::Image::from_rgba8(px));
    u.set_wz_has_icon(true);
    with(|st| st.wz.icon = Some(p.to_path_buf()));
    true
}

// ───────────────────────────── acceso directo ─────────────────────────────

fn install_shortcut() {
    #[cfg(target_os = "linux")]
    {
        // dentro de un AppImage, current_exe es la carpeta temporal montada: la ruta real está en $APPIMAGE
        let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file());
        let Some(exe) = appimage.clone().or_else(|| std::env::current_exe().ok()) else { return };
        if exe.to_string_lossy().contains("/target/") || exe.to_string_lossy().contains("/.mount_") {
            return; // compilación de desarrollo o AppImage sin ruta
        }
        let (label, file) = if appimage.is_some() { ("AppImage", "mc-server-tool-appimage.desktop") } else { ("binario", "mc-server-tool.desktop") };
        // logo.png: los menús guardan miniaturas por ruta y con icon.png seguían enseñando el icono viejo.
        // icon.png se mantiene al día por los accesos que aún lo usan (de solo lectura, o de la otra versión instalada)
        let icon = app_dir().join("logo.png");
        let _ = std::fs::create_dir_all(app_dir());
        let png: &[u8] = include_bytes!("../assets/logo.png");
        for f in [&icon, &app_dir().join("icon.png")] {
            if std::fs::read(f).ok().as_deref() != Some(png) {
                let _ = std::fs::write(f, png);
            }
        }
        let apps = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share")).join("applications");
        let _ = std::fs::create_dir_all(&apps);
        let desk = format!(
            "[Desktop Entry]\nType=Application\nName=MC Server Tool ({label})\nComment=Crear y manejar servidores de Minecraft\nExec=\"{}\"\nIcon={}\nTerminal=false\nCategories=Game;Utility;\nStartupWMClass=mc-server-tool\n",
            exe.display(),
            icon.display()
        );
        let f = apps.join(file);
        if std::fs::read_to_string(&f).ok().as_deref() != Some(desk.as_str()) {
            let _ = std::fs::write(f, desk);
        }
        let _ = std::fs::remove_file(apps.join("serversetup.desktop"));
    }
}

// ───────────────────────────── arranque ─────────────────────────────

fn tick() {
    if ui().get_pg_open() {
        poll_progress();
    }
    let v = server::VERSION.load(std::sync::atomic::Ordering::Relaxed);
    if with(|st| std::mem::replace(&mut st.last_ver, v)) == v {
        return;
    }
    // filas de la lista: solo estado y subtítulo
    let (model, dirs) = with(|st| (st.srv_model.clone(), st.servers.clone()));
    for (i, d) in dirs.iter().enumerate() {
        let sv = server::of(d);
        let st = state_int(sv.state());
        let sub = s(server_sub(&sv));
        if let Some(mut r) = model.row_data(i) {
            if r.state != st || r.sub != sub {
                r.state = st;
                r.sub = sub;
                model.set_row_data(i, r);
            }
        }
        let ask = std::mem::take(&mut sv.inner.lock().unwrap().ask_force);
        if ask {
            let sv2 = sv.clone();
            confirm(&trf!("«{}» no se ha apagado tras 60 s. ¿Forzar el cierre?", sv.name()), tr("Forzar cierre"), move || sv2.force_kill());
        }
    }
    update_host();
    update_stats();
    pages::tick();
}

/// Sin Xft.dpi, winit calcula la escala con el tamaño físico del monitor (p. ej. 1.01) y queda una
/// columna sin pintar a la derecha. Se usa Xft.dpi si existe; si no, escala 1.
fn x11_scale() {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WINIT_X11_SCALE_FACTOR").is_some() || std::env::var_os("DISPLAY").is_none() {
            return;
        }
        let dpi = std::process::Command::new("xrdb")
            .arg("-query")
            .output()
            .ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().find_map(|l| l.strip_prefix("Xft.dpi:").and_then(|v| v.trim().parse::<f32>().ok())));
        let scale = dpi.map(|d| ((d / 96.0) * 4.0).round() / 4.0).filter(|s| *s >= 1.0).unwrap_or(1.0);
        // todavía no hay hilos: es seguro cambiar el entorno
        std::env::set_var("WINIT_X11_SCALE_FACTOR", scale.to_string());
    }
}

#[allow(deprecated)]
/// Salir con servidores encendidos: los apaga guardando el mundo, si se acepta.
pub fn ask_stop_all(running: Vec<std::sync::Arc<server::Server>>) {
    dialog(
        tr("Servidores encendidos"),
        &trf!("Hay {} servidor(es) encendido(s). Si cierras se apagarán (guardando el mundo).", running.len()),
        &[tr("Apagar y salir"), tr("Cancelar")],
        -1,
        None,
        move |r, _| {
            if r != 0 {
                return;
            }
            task(
                tr("Apagando servidores"),
                move || {
                    for sv in &running {
                        log(trf!("Apagando {}…", sv.name()));
                        if sv.state() == SState::Starting {
                            sv.cancel();
                        } else {
                            sv.stop();
                        }
                    }
                    for sv in &running {
                        sv.wait_stopped(90);
                    }
                    Ok(tr("Todo apagado").into())
                },
                |_| {
                    let _ = slint::quit_event_loop();
                },
            );
        },
    );
}

fn main() {
    limit_arenas();
    let _ = rustls::crypto::ring::default_provider().install_default();
    migrate_old_app_dir();
    // ya abierta (quizá en la bandeja): se enseña esa
    if tray::wake_other() {
        return;
    }
    tray::listen();
    let _ = slint::set_xdg_app_id("mc-server-tool");
    x11_scale();
    let ui_ = AppWindow::new().expect(tr("no pude abrir la ventana"));
    // la interfaz y el código en el mismo idioma (español es el texto original)
    let _ = slint::select_bundled_translation(if i18n::lang() == "es" { "" } else { i18n::lang() });
    // etiquetas de los formularios: algunos idiomas son más largos
    let (lw, lw2) = match i18n::lang() {
        "en" => (100.0, 112.0),
        "pt" => (100.0, 80.0),
        "de" => (112.0, 118.0),
        "ru" => (122.0, 112.0),
        "zh" => (72.0, 72.0),
        "ja" => (86.0, 72.0),
        _ => (86.0, 72.0),
    };
    ui_.global::<T>().set_lw(lw);
    ui_.global::<T>().set_lw2(lw2);
    UI.with(|u| *u.borrow_mut() = Some(ui_.as_weak()));
    ui_.global::<T>().set_mono(s(if WIN { "Consolas" } else if MAC { "Menlo" } else { "DejaVu Sans Mono" }));

    let settings = read_props(&settings_file());
    let mut servers: Vec<PathBuf> = settings.get("servers").map(|v| v.lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect()).unwrap_or_default();
    servers.retain(|d| core::is_server(d));
    let srv_model = Rc::new(VecModel::default());
    let pg_model = Rc::new(VecModel::default());
    ui_.set_servers(ModelRc::from(srv_model.clone()));
    ui_.set_pg_lines(ModelRc::from(pg_model.clone()));
    let selected = settings.get("selected").cloned();
    ST.with(|s| {
        *s.borrow_mut() = Some(St {
            settings,
            servers,
            sel: None,
            page: 0,
            last_ver: 0,
            last_prog: 0,
            srv_model,
            dialog_cb: None,
            menu_actions: Vec::new(),
            pg_done_cb: None,
            pg_running: false,
            pg_model,
            wz: Wizard::default(),
            p: pages::Pages::default(),
        })
    });
    // servidores que estén en la carpeta por defecto y no estén en la lista
    if let Ok(rd) = std::fs::read_dir(location()) {
        let found: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| core::is_server(p)).collect();
        with(|st| {
            for f in found {
                let f = std::fs::canonicalize(&f).unwrap_or(f);
                if !st.servers.contains(&f) {
                    st.servers.push(f);
                }
            }
        });
    }
    pages::init(&ui_);
    reload_servers();
    host::start_all(&with(|st| st.servers.clone()));
    if let Some(sel) = selected {
        if let Some(i) = with(|st| st.servers.iter().position(|p| p.display().to_string() == sel)) {
            select_server(i as i32);
        }
    }
    install_shortcut();
    // el jar del puente de vista previa solo está mientras el editor de ReTerraForged está abierto
    let mut retired = Vec::new();
    for d in with(|st| st.servers.clone()) {
        let _ = std::fs::remove_file(d.join("mods").join(rtf::BRIDGE_NAME));
        let moved = worldgen::retire(&d);
        if !moved.is_empty() {
            retired.push(worldgen::retired_msg(&server::of(&d).name(), &moved));
        }
    }
    if !retired.is_empty() {
        info(&retired.join("\n\n"));
    }
    if let Some(p) = std::env::var("MCST_PAGE").ok().and_then(|p| p.parse().ok()) {
        pages::show(p, false);
    }
    match std::env::var("MCST_OPEN").as_deref() {
        Ok("wizard") => open_wizard(),
        Ok("world") => ui().invoke_world_new(),
        Ok("power") => power(),
        Ok("browse") => browse::open(),
        Ok("optimize") => pages::files_optimize(),
        Ok("rtf") => rtf::open(),
        Ok("draft") => rtf::configure(&std::env::var("MCST_WORLD").unwrap_or_default()),
        Ok("generate") => worldgen::generate(std::env::var("MCST_WORLD").unwrap_or_default()),
        _ => {}
    }

    // ── callbacks ──
    ui_.on_select_server(|i| select_server(i));
    ui_.on_add_folder(add_folder);
    ui_.on_open_location(|| open_path(&location()));
    ui_.on_new_server(open_wizard);
    ui_.on_rename_done(|i, t| rename_server(i as usize, t.to_string()));
    ui_.on_server_menu(|i| server_menu(i as usize));
    ui_.on_power(power);
    ui_.on_restart(|| {
        if let Some(sv) = cur_server() {
            if let Err(e) = sv.restart() {
                error(&e)
            }
        }
    });
    ui_.on_open_dir(|| {
        if let Some(d) = cur_dir() {
            open_path(&d)
        }
    });
    ui_.on_menu_chosen(|i| {
        let acts = with(|st| std::mem::take(&mut st.menu_actions));
        if let Some(f) = acts.get(i as usize) {
            f();
        }
    });
    ui_.on_dlg_result(|i, v| {
        ui().set_dlg_open(false);
        if let Some(cb) = with(|st| st.dialog_cb.take()) {
            cb(i, v.to_string());
        }
    });
    ui_.on_pg_close(|| {
        ui().set_pg_open(false);
        if let Some(cb) = with(|st| st.pg_done_cb.take()) {
            cb();
        }
    });
    ui_.on_wz_loader_changed(wz_loader_changed);
    ui_.on_wz_version_changed(wz_version_changed);
    ui_.on_wz_name_edited(|t| wz_name_edited(&t));
    ui_.on_wz_pick_location(|| {
        pick(tr("Carpeta donde crear el servidor"), Pick::Folder, |v| ui().set_wz_location(s(v[0].display().to_string())));
    });
    ui_.on_wz_pick_icon(|| {
        pick(tr("Icono del servidor"), Pick::File(tr("Imágenes"), &["png", "jpg", "jpeg", "gif", "bmp", "ico", "webp"]), |v| {
            if !wz_set_icon(&v[0]) {
                error(tr("Formato de imagen no soportado."));
            }
        });
    });
    ui_.on_wz_create(wz_create);
    ui_.on_wz_java_changed(|_| wz_check());
    ui_.on_st_pick_icon(|| {
        if let Some(i) = with(|st| st.sel) {
            change_icon(i);
        }
    });
    ui_.on_wz_icon_menu(|| {
        menu(vec![
            act(tr("Reemplazar…"), "image", || ui().invoke_wz_pick_icon()),
            danger(tr("Quitar (letras por defecto)"), "trash", || {
                let u = ui();
                u.set_wz_has_icon(false);
                with(|st| st.wz.icon = None);
            }),
        ]);
    });
    ui_.on_files_browse(browse::open);
    ui_.on_br_search(browse::search);
    ui_.on_br_tab_changed(browse::tab_changed);
    ui_.on_br_toggle(browse::toggle);
    ui_.on_br_more(browse::more);
    ui_.on_br_view_changed(browse::view_changed);
    ui_.on_br_closed(browse::closed);
    ui_.on_br_filter_toggled(browse::filter_toggled);
    ui_.on_br_menu(browse::row_menu);
    ui_.on_br_confirm(browse::confirm);
    ui_.on_br_save_key(|k| browse::save_key(k.to_string()));
    ui_.set_hosts(strings(host::KINDS.iter().map(|k| k.name().to_string())));
    ui_.set_host_notes(strings(host::KINDS.iter().map(|k| k.note().to_string())));
    ui_.set_host_helps(strings(host::KINDS.iter().map(|k| k.help().to_string())));
    ui_.on_copy_addr(|| {
        let a = ui().get_s_addr().to_string();
        if !a.is_empty() && !a.contains(' ') {
            copy_clipboard(&a);
        }
    });
    ui_.on_copy_local(|| copy_clipboard(&ui().get_s_local()));
    ui_.on_open_host_url(|| open_url(&ui().get_s_host_url()));
    ui_.on_retry_host(|| {
        if let Some(d) = cur_dir() {
            host::ensure(d);
        }
    });

    // archivos soltados en la ventana
    {
        use slint::winit_030::{winit, EventResult, WinitWindowAccessor};
        ui_.window().on_winit_window_event(|_w, ev| {
            if let winit::event::WindowEvent::DroppedFile(p) = ev {
                pages::dropped(p.clone());
            }
            EventResult::Propagate
        });
    }

    // la X la deja en segundo plano
    ui_.window().on_close_requested(|| {
        tray::close();
        slint::CloseRequestResponse::KeepWindowShown
    });

    // siempre maximizada
    ui_.window().set_maximized(true);
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(150), tick);
    // pruebas: MCST_SNAP=<archivo.png> guarda una captura de la ventana cada 2 s (aunque esté tapada)
    if let Ok(path) = std::env::var("MCST_SNAP") {
        let t = Box::leak(Box::new(slint::Timer::default()));
        t.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(2), move || {
            if let Ok(buf) = ui().window().take_snapshot() {
                let _ = image::save_buffer(&path, buf.as_bytes(), buf.width(), buf.height(), image::ExtendedColorType::Rgba8);
            }
        });
    }
    // pruebas: MCST_CLICK=<x>,<y>[,editor|<n>][;…] pulsa esos puntos, uno por segundo desde los 4 s; con «editor», antes abre
    // encima el editor de ReTerraForged vacío; con un número, gira la rueda esos píxeles en vez de pulsar
    for (n, v) in std::env::var("MCST_CLICK").unwrap_or_default().split(';').map(String::from).enumerate() {
        slint::Timer::single_shot(std::time::Duration::from_secs(4 + n as u64), move || {
            use slint::platform::{PointerEventButton, WindowEvent};
            let p: Vec<&str> = v.split(',').collect();
            let (Some(x), Some(y)) = (p.first().and_then(|n| n.parse().ok()), p.get(1).and_then(|n| n.parse().ok())) else { return };
            if p.get(2) == Some(&"editor") {
                ui().global::<Rtf>().set_open(true);
            }
            let wheel: Option<f32> = p.get(2).and_then(|n| n.parse().ok());
            later(300, move || {
                let position = slint::LogicalPosition::new(x, y);
                let u = ui();
                let w = u.window();
                w.dispatch_event(WindowEvent::PointerMoved { position });
                if let Some(delta_y) = wheel {
                    w.dispatch_event(WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y });
                    return;
                }
                w.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
                w.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
            });
        });
    }
    ui_.show().and_then(|_| slint::run_event_loop_until_quit()).expect(tr("error en la ventana"));
    rtf::shutdown();
    save_settings();
}
