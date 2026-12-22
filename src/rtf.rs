//! Editor de ReTerraForged con vista previa, desde fuera del juego.
//!
//! La vista previa no es una imitación: la dibuja el propio ReTerraForged. La app arranca el servidor
//! (con sus mismos mods) en un modo «solo vista previa»: un mod puente pequeño (`assets/rtf/mcst-bridge.jar`,
//! código en `bridge/`) espera antes de cargar ningún mundo, con los registros ya listos, y atiende por
//! 127.0.0.1 peticiones de mapas y de exportar el preset. Las páginas del editor salen de las del mod
//! (`assets/rtf/schema.json`, generado con `tools/rtf_schema.py`): mismos ajustes, límites y textos.
//!
//! Al crear el mundo se exporta el datapack del preset a `<mundo>/datapacks` (lo mismo que hace el mod
//! al pulsar «Hecho»), y se puede dejar pedida la pregeneración con Chunky para el primer arranque.

use crate::core::Loader;
use crate::i18n::{lang, tr};
use crate::trf;
use crate::util::*;
use crate::*;
use serde_json::{json, Map, Value};
use slint::{ComponentHandle, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const BRIDGE: &[u8] = include_bytes!("../assets/rtf/mcst-bridge.jar");
pub const BRIDGE_NAME: &str = "mcst-bridge.jar";
static SCHEMA_JSON: &str = include_str!("../assets/rtf/schema.json");
/// Lo que la app recuerda del editor de cada servidor (preset, valores, modo y zoom).
pub const STATE_FILE: &str = "mc-server-tool-rtf.json";
/// Pregeneración pendiente: se lanza con Chunky en cuanto el servidor termina de arrancar.
pub const PREGEN_FILE: &str = "mc-server-tool-pregen.txt";

/// Mods de biomas que se pueden sumar a ReTerraForged desde el editor: (nombre, proyecto de Modrinth, trozo del archivo).
const BIOME_MODS: [(&str, &str, &str); 3] =
    [("Terralith", "terralith", "terralith"), ("Biomes O' Plenty", "biomes-o-plenty", "biomesoplenty"), ("Regions Unexplored", "regions-unexplored", "regionsunexplored")];
/// Radios de pregeneración (bloques).
const PREGEN: [u32; 6] = [0, 1000, 2000, 3000, 5000, 10000];
/// RenderMode del mod, en su orden.
const MODES: [&str; 8] = ["BIOME_TYPE", "BIOMES", "TRANSITION_POINTS", "TEMPERATURE", "MOISTURE", "BIOME", "MACRO_NOISE", "TERRAIN_REGION"];
const MAP_PX: f32 = 512.0;

const LOG4J: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Configuration status="WARN">
  <Appenders><Console name="c" target="SYSTEM_OUT"><PatternLayout pattern="[%level] %msg%n"/></Console></Appenders>
  <Loggers><Root level="warn"><AppenderRef ref="c"/></Root></Loggers>
</Configuration>
"#;

fn mode_name(i: usize) -> &'static str {
    match i {
        0 => tr("Tipos de bioma"),
        1 => tr("Biomas"),
        2 => tr("Puntos de transición"),
        3 => tr("Temperatura"),
        4 => tr("Humedad"),
        5 => tr("Regiones de bioma"),
        6 => tr("Ruido macro"),
        _ => tr("Regiones de terreno"),
    }
}

// ───────────────────────────── esquema (las páginas del editor del mod) ─────────────────────────────

struct Item {
    t: String,
    path: String,
    min: f64,
    max: f64,
    key: String,
    en: String,
    values: Vec<String>,
    step: f64,
}

struct Page {
    key: String,
    items: Vec<Item>,
}

struct Schema {
    pages: Vec<Page>,
    enums: Vec<String>,
    text: HashMap<String, String>,
}

fn schema() -> &'static Schema {
    static S: OnceLock<Schema> = OnceLock::new();
    S.get_or_init(|| {
        let v: Value = serde_json::from_str(SCHEMA_JSON).unwrap_or(Value::Null);
        let pages = v["pages"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| Page {
                key: json_str(&p["key"]),
                items: p["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|i| Item {
                        t: json_str(&i["t"]),
                        path: json_str(&i["path"]),
                        min: i["min"].as_f64().unwrap_or(0.0),
                        max: i["max"].as_f64().unwrap_or(1.0),
                        key: json_str(&i["key"]),
                        en: json_str(&i["enum"]),
                        values: i["values"].as_array().into_iter().flatten().map(json_str).collect(),
                        step: i["step"].as_f64().unwrap_or(0.0),
                    })
                    .collect(),
            })
            .collect();
        let enums = v["enums"].as_array().into_iter().flatten().map(json_str).collect();
        // textos del idioma de la app sobre los ingleses
        let mut text = HashMap::new();
        for l in ["en", lang()] {
            if let Some(m) = v["lang"][l].as_object() {
                for (k, t) in m {
                    text.insert(k.clone(), json_str(t));
                }
            }
        }
        Schema { pages, enums, text }
    })
}

fn paths() -> Vec<String> {
    schema().pages.iter().flat_map(|p| p.items.iter()).filter(|i| !i.path.is_empty()).map(|i| i.path.clone()).collect()
}

/// Texto del mod en el idioma de la app (o en inglés).
fn text(key: &str) -> String {
    schema().text.get(key).cloned().unwrap_or_else(|| key.rsplit('.').next().unwrap_or(key).to_string())
}

fn text_opt(key: &str) -> Option<String> {
    schema().text.get(key).cloned()
}

/// Nombre de un valor de enum, como lo muestra el mod.
fn enum_label(cls: &str, v: &str) -> String {
    let simple = cls.rsplit(['.', '$']).next().unwrap_or(cls).to_lowercase();
    text_opt(&format!("reterraforged.gui.enum.{simple}.{}", v.to_lowercase())).unwrap_or_else(|| title(&v.replace('_', " ").to_lowercase()))
}

fn title(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// «terralith:yosemite_cliffs» → «Yosemite cliffs (terralith)».
fn pretty_id(id: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let name = title(&path.replace(['_', '-'], " "));
    if ns == "minecraft" {
        name
    } else {
        format!("{name} ({ns})")
    }
}

// ───────────────────────────── qué servidores lo admiten ─────────────────────────────

fn mods_dir(dir: &Path) -> PathBuf {
    dir.join("mods")
}

fn squash(n: &str) -> String {
    n.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// Jar activo de ReTerraForged.
pub fn rtf_jar(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(mods_dir(dir)).ok()?.flatten().map(|e| e.path()).find(|p| {
        let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        n.ends_with(".jar") && squash(&n).contains("reterraforged")
    })
}

/// Por qué no se puede abrir el editor en este servidor (None: sí se puede).
pub fn unsupported(dir: &Path) -> Option<String> {
    let sv = crate::server::of(dir);
    let mc = sv.meta().get("mc").cloned().unwrap_or_default();
    if rtf_jar(dir).is_none() {
        return Some(tr("ReTerraForged no está instalado en este servidor.").into());
    }
    if sv.loader() != Loader::NeoForge || mc != "1.21.1" {
        return Some(trf!("El editor con vista previa funciona con NeoForge 1.21.1; este servidor es {} {}.", sv.loader().name(), mc));
    }
    None
}

/// (activo, desactivado) de un mod de biomas.
fn mod_state(dir: &Path, pat: &str) -> (bool, bool) {
    let mut on = false;
    let mut off = false;
    for e in fs::read_dir(mods_dir(dir)).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if !squash(&n).contains(pat) {
            continue;
        }
        if n.ends_with(".jar") {
            on = true;
        } else if n.ends_with(".jar.disabled") {
            off = true;
        }
    }
    (on, off)
}

// ───────────────────────────── el servidor de vista previa ─────────────────────────────

struct Session {
    child: Child,
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    tmp: PathBuf,
    jar: PathBuf,
}

impl Session {
    fn start(dir: &Path, tag: u64, status: &dyn Fn(String)) -> Res<Session> {
        let jar = mods_dir(dir).join(BRIDGE_NAME);
        fs::write(&jar, BRIDGE).ctx(tr("no pude preparar la vista previa"))?;
        let tmp = std::env::temp_dir().join(format!("mcst-rtf-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).ctx(tr("no pude preparar la vista previa"))?;
        let xml = tmp.join("log4j2.xml");
        let _ = fs::write(&xml, LOG4J);
        let eula = dir.join("eula.txt");
        if !fs::read_to_string(&eula).map(|t| t.contains("eula=true")).unwrap_or(false) {
            let _ = fs::write(&eula, "# Aceptada automáticamente por mc-server-tool: https://aka.ms/MinecraftEULA\neula=true\n");
        }
        let mut cmd = crate::core::start_command(dir);
        // las opciones de Java van antes de los argfiles (y -Xmx al final de las del usuario: gana la última)
        let at = cmd.iter().position(|a| a.starts_with('@') || a == "-jar").unwrap_or(1);
        let extra = vec![
            "-Xmx3G".to_string(),
            "-Dmcst.bridge.port=0".into(),
            format!("-Dlog4j2.configurationFile={}", xml.display()),
            format!("-Dlog4j.configurationFile={}", xml.display()),
        ];
        cmd.splice(at..at, extra);
        // puerto libre y un mundo de usar y tirar: no toca el del servidor aunque esté encendido
        cmd.extend(["--port".to_string(), "0".into(), "--universe".into(), tmp.join("universe").display().to_string()]);
        let mut c = Command::new(&cmd[0]);
        c.args(&cmd[1..]).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        let mut child = c.spawn().map_err(|e| trf!("No se pudo iniciar: {}", e))?;
        let tail: Arc<Mutex<VecDeque<String>>> = Default::default();
        let (ready_tx, ready_rx) = mpsc::channel::<String>();
        for out in [Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>, Box::new(child.stderr.take().unwrap())] {
            let tail = tail.clone();
            let tx = ready_tx.clone();
            std::thread::spawn(move || {
                for l in BufReader::new(out).split(b'\n').map_while(Result::ok) {
                    let l = String::from_utf8_lossy(&l).trim_end().to_string();
                    if l.starts_with("MCST-BRIDGE-READY") {
                        let _ = tx.send(l.clone());
                    }
                    let mut t = tail.lock().unwrap();
                    t.push_back(l);
                    if t.len() > 40 {
                        t.pop_front();
                    }
                }
            });
        }
        let started = Instant::now();
        let fail = |child: &mut Child, msg: String| -> String {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&jar);
            let _ = fs::remove_dir_all(&tmp);
            let t = tail.lock().unwrap();
            let last: Vec<&String> = t.iter().filter(|l| !l.trim().is_empty()).rev().take(12).collect::<Vec<_>>().into_iter().rev().collect();
            format!("{msg}\n\n{}", last.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"))
        };
        let line = loop {
            match ready_rx.recv_timeout(Duration::from_secs(1)) {
                Ok(l) => break l,
                Err(_) => {
                    if let Ok(Some(code)) = child.try_wait() {
                        return Err(fail(&mut child, trf!("El servidor de vista previa se cerró al arrancar (código {}).", code.code().unwrap_or(-1))));
                    }
                    let secs = started.elapsed().as_secs();
                    if secs > 300 {
                        return Err(fail(&mut child, tr("El servidor de vista previa no terminó de arrancar en 5 minutos.").into()));
                    }
                    status(trf!("Arrancando el servidor en modo vista previa… {} s", secs));
                }
            }
        };
        if line.contains("no-rtf") {
            return Err(fail(&mut child, tr("ReTerraForged no cargó en el servidor de vista previa.").into()));
        }
        let port: u16 = line.split_whitespace().nth(1).and_then(|p| p.parse().ok()).unwrap_or(0);
        let stream = match TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => s,
            Err(e) => return Err(fail(&mut child, trf!("No pude conectar con la vista previa: {}", e))),
        };
        let _ = stream.set_nodelay(true);
        let reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
        Ok(Session { child, stream, reader, tmp, jar })
    }

    fn call(&mut self, req: &Value) -> Res<(Value, Vec<u8>)> {
        let mut line = req.to_string();
        line.push('\n');
        self.stream.write_all(line.as_bytes()).map_err(|_| tr("la vista previa se cerró").to_string())?;
        let mut head = String::new();
        self.reader.read_line(&mut head).map_err(|e| e.to_string())?;
        if head.is_empty() {
            return err(tr("la vista previa se cerró"));
        }
        let h: Value = serde_json::from_str(&head).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        if let Some(n) = h["bytes"].as_u64() {
            bytes = vec![0u8; n as usize];
            self.reader.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        }
        if h["ok"] != true {
            let e = json_str(&h["error"]);
            return Err(e.lines().next().unwrap_or("?").to_string());
        }
        Ok((h, bytes))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.stream.write_all(b"{\"op\":\"quit\"}\n");
        for _ in 0..30 {
            if let Ok(Some(_)) = self.child.try_wait() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_file(&self.jar);
        let _ = fs::remove_dir_all(&self.tmp);
    }
}

enum Job {
    Call(Value, u64),
    Restart,
}

enum Ev {
    Status(String),
    Ready(Value),
    Reply(u64, Res<(Value, Vec<u8>)>),
    Failed(String),
}

fn post(gen: u64, ev: Ev) {
    let _ = slint::invoke_from_event_loop(move || on_event(gen, ev));
}

fn worker(dir: PathBuf, gen: u64, rx: mpsc::Receiver<Job>) {
    let mut tag = 0u64;
    let open = |tag: u64| -> Option<Session> {
        let st = |s: String| post(gen, Ev::Status(s));
        match Session::start(&dir, gen * 100 + tag, &st) {
            Ok(mut s) => {
                st(tr("Leyendo los presets…").into());
                match s.call(&json!({"op": "hello", "enums": schema().enums, "paths": paths()})) {
                    Ok((h, _)) => {
                        post(gen, Ev::Ready(h));
                        Some(s)
                    }
                    Err(e) => {
                        post(gen, Ev::Failed(e));
                        None
                    }
                }
            }
            Err(e) => {
                post(gen, Ev::Failed(e));
                None
            }
        }
    };
    let mut sess = open(tag);
    while let Ok(job) = rx.recv() {
        match job {
            Job::Call(req, id) => {
                let r = match sess.as_mut() {
                    Some(s) => s.call(&req),
                    None => err(tr("la vista previa no está en marcha")),
                };
                post(gen, Ev::Reply(id, r));
            }
            Job::Restart => {
                drop(sess.take());
                tag += 1;
                sess = open(tag);
            }
        }
    }
    // el editor se cerró: Drop de la sesión apaga el proceso y limpia
}

// ───────────────────────────── estado del editor ─────────────────────────────

#[derive(Clone)]
enum Ref {
    Item(usize, usize),
    Struct(String, u8),
    Name,
    Structures,
    Mod(usize),
    Pregen,
    C2me,
    None,
}

struct MapData {
    size: usize,
    zoom: i32,
    x: i32,
    z: i32,
    terrains: Vec<String>,
    biomes: Vec<String>,
    t_idx: Vec<u8>,
    b_idx: Vec<u16>,
    heights: Vec<i16>,
}

struct PresetInfo {
    id: String,
    name: String,
    values: Map<String, Value>,
}

struct Ed {
    dir: PathBuf,
    gen: u64,
    tx: mpsc::Sender<Job>,
    ready: bool,
    presets: Vec<PresetInfo>,
    base: String,
    values: Map<String, Value>,
    base_values: Map<String, Value>,
    enums: HashMap<String, Vec<String>>,
    structures: Vec<(String, i64, i64, i64)>,
    tab: usize,
    rows: Rc<VecModel<RtfRow>>,
    refs: Vec<Ref>,
    query: String,
    mode: usize,
    zoom: i32,
    cx: i32,
    cz: i32,
    seed: i64,
    name: String,
    gen_structures: bool,
    pregen: usize,
    c2me: bool,
    map: Option<MapData>,
    rendering: bool,
    pending: bool,
    calls: HashMap<u64, Box<dyn FnOnce(Res<(Value, Vec<u8>)>)>>,
    next_call: u64,
}

thread_local! {
    static ED: RefCell<Option<Ed>> = const { RefCell::new(None) };
    static GEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn ed<R>(f: impl FnOnce(&mut Ed) -> R) -> Option<R> {
    ED.with(|e| e.borrow_mut().as_mut().map(f))
}

fn g() -> Rtf<'static> {
    // una sola copia de la ventana, que vive lo que el programa
    thread_local! {
        static W: &'static AppWindow = Box::leak(Box::new(ui()));
    }
    W.with(|w| {
        let w: &'static AppWindow = w;
        w.global::<Rtf>()
    })
}

fn random_seed() -> i64 {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1) as u64;
    let mut x = n ^ 0x9E37_79B9_7F4A_7C15 ^ (std::process::id() as u64) << 17;
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    (x as i64) >> 16
}

/// Como WorldOptions.parseSeed: número tal cual; texto, su hashCode de Java.
fn parse_seed(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<i64>() {
        return Some(n);
    }
    let mut h: i32 = 0;
    for c in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(c as i32);
    }
    Some(h as i64)
}

fn blocks_per_px(zoom_value: i32) -> i32 {
    (1.5 * (101.0 - zoom_value as f32)).round().max(1.0) as i32
}

// ───────────────────────────── abrir y cerrar ─────────────────────────────

pub fn init() {
    let r = g();
    r.on_cancel(close);
    r.on_create(create);
    r.on_tab_changed(|i| {
        ed(|e| {
            e.tab = i.max(0) as usize;
            e.query.clear();
        });
        build_rows();
    });
    r.on_search(|q| {
        ed(|e| e.query = q.trim().to_string());
        build_rows();
    });
    r.on_preset_changed(|i| {
        ed(|e| {
            if let Some(p) = e.presets.get(i as usize) {
                e.base = p.id.clone();
                e.values = p.values.clone();
                e.base_values = p.values.clone();
            }
        });
        build_rows();
        render();
    });
    r.on_set(set_value);
    r.on_pick(pick);
    r.on_toggle(toggle);
    r.on_reroll(|i| {
        let v = (random_seed() as i32) as f32;
        set_value(i, v);
    });
    r.on_text(|i, t| {
        if let Some(Ref::Name) = ed(|e| e.refs.get(i as usize).cloned()).flatten() {
            ed(|e| e.name = t.to_string());
        }
    });
    r.on_reset(reset);
    r.on_hover_row(|i| {
        let d = ed(|e| row_desc(e, i as usize)).unwrap_or_default();
        g().set_desc(s(if d.is_empty() { tr("Pasa el ratón por un ajuste para ver qué hace.").to_string() } else { d }));
    });
    r.on_mode_changed(|i| {
        ed(|e| e.mode = i.max(0) as usize);
        render();
    });
    r.on_seed_edited(|t| {
        let n = parse_seed(&t);
        if let Some(n) = n {
            ed(|e| e.seed = n);
            render();
        }
    });
    r.on_seed_dice(|| {
        let n = random_seed();
        ed(|e| e.seed = n);
        g().set_seed(s(n.to_string()));
        render();
    });
    r.on_zoom_changed(|z| {
        ed(|e| e.zoom = z.clamp(1, 100));
        render();
    });
    r.on_wheel(|d| {
        let z = ed(|e| {
            let step = ((100 - e.zoom) / 10).max(1);
            e.zoom = (e.zoom + if d > 0.0 { step } else { -step }).clamp(1, 100);
            e.zoom
        });
        if let Some(z) = z {
            g().set_zoom(z);
            render();
        }
    });
    r.on_pan(|dx, dy| {
        ed(|e| {
            let size = e.map.as_ref().map(|m| m.size).unwrap_or(256) as f32;
            let bpp = e.map.as_ref().map(|m| m.zoom).unwrap_or(blocks_per_px(e.zoom)) as f32 * size / MAP_PX;
            e.cx -= (dx * bpp).round() as i32;
            e.cz -= (dy * bpp).round() as i32;
        });
        render();
    });
    r.on_hover(|x, y| {
        let l = ed(|e| legend(e, x, y)).flatten();
        if let Some(l) = l {
            g().set_legend(s(l));
        }
    });
    r.on_map_click(|x, y| {
        let c = ed(|e| point(e, x, y)).flatten();
        if let Some((bx, bz, _)) = c {
            copy_clipboard(&format!("{bx} {bz}"));
            g().set_status(s(trf!("Coordenadas copiadas: {} {}", bx, bz)));
        }
    });
}

/// Abre el editor para el servidor elegido (desde «Mundo nuevo»).
pub fn open() {
    let Some(dir) = cur_dir() else { return };
    if let Some(why) = unsupported(&dir) {
        error(&why);
        return;
    }
    close_session();
    let gen = GEN.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    // lo que se dejó la última vez en este servidor
    let saved: Value = fs::read_to_string(dir.join(STATE_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let mut name = "world2".to_string();
    let mut i = 3;
    while dir.join(&name).exists() {
        name = format!("world{i}");
        i += 1;
    }
    let (tx, rx) = mpsc::channel();
    let seed = random_seed();
    let e = Ed {
        dir: dir.clone(),
        gen,
        tx,
        ready: false,
        presets: Vec::new(),
        base: saved["base"].as_str().unwrap_or("default").to_string(),
        values: saved["values"].as_object().cloned().unwrap_or_default(),
        base_values: Map::new(),
        enums: HashMap::new(),
        structures: Vec::new(),
        tab: 0,
        rows: Rc::new(VecModel::default()),
        refs: Vec::new(),
        query: String::new(),
        mode: saved["mode"].as_u64().unwrap_or(0).min(MODES.len() as u64 - 1) as usize,
        zoom: saved["zoom"].as_i64().unwrap_or(68).clamp(1, 100) as i32,
        cx: 0,
        cz: 0,
        seed,
        name,
        gen_structures: true,
        pregen: saved["pregen"].as_u64().unwrap_or(0).min(PREGEN.len() as u64 - 1) as usize,
        c2me: saved["c2me"].as_bool().unwrap_or(false),
        map: None,
        rendering: false,
        pending: false,
        calls: HashMap::new(),
        next_call: 1,
    };
    let r = g();
    r.set_title(s(crate::server::of(&dir).name()));
    r.set_presets(strings(vec![tr("Cargando…").to_string()]));
    r.set_preset(0);
    r.set_query(s(""));
    r.set_tab(0);
    r.set_desc(s(tr("Pasa el ratón por un ajuste para ver qué hace.")));
    r.set_has_map(false);
    r.set_map_msg(s(tr("Arrancando el servidor en modo vista previa…\nLa primera vez tarda unos 30-60 s: carga los mismos mods que tu servidor.")));
    r.set_modes(strings((0..MODES.len()).map(|i| mode_name(i).to_string())));
    r.set_mode(e.mode as i32);
    r.set_zoom(e.zoom);
    r.set_seed(s(seed.to_string()));
    r.set_legend(s(""));
    r.set_area(s(""));
    r.set_ox(0.0);
    r.set_oy(0.0);
    r.set_ready(false);
    r.set_busy(true);
    r.set_can_create(false);
    r.set_status(s(tr("Arrancando el servidor en modo vista previa…")));
    let mut tabs = vec![tr("Mundo nuevo").to_string()];
    tabs.extend(schema().pages.iter().map(|p| text(&p.key)));
    r.set_tabs(strings(tabs));
    r.set_rows(ModelRc::from(e.rows.clone()));
    ED.with(|x| *x.borrow_mut() = Some(e));
    build_rows();
    ui().set_nw_open(false);
    r.set_open(true);
    std::thread::spawn(move || worker(dir, gen, rx));
}

fn save_state(e: &Ed) {
    let v = json!({"base": e.base, "values": e.values, "mode": e.mode, "zoom": e.zoom, "pregen": e.pregen, "c2me": e.c2me});
    let _ = fs::write(e.dir.join(STATE_FILE), serde_json::to_string_pretty(&v).unwrap_or_default());
}

fn close_session() {
    if let Some(e) = ED.with(|x| x.borrow_mut().take()) {
        if e.ready {
            save_state(&e);
        }
        // al soltar el canal, el hilo termina y la sesión se apaga y limpia sola
        drop(e);
    }
}

pub fn close() {
    close_session();
    g().set_open(false);
}

// ───────────────────────────── eventos del servidor de vista previa ─────────────────────────────

fn on_event(gen: u64, ev: Ev) {
    if ed(|e| e.gen).unwrap_or(0) != gen {
        return;
    }
    let r = g();
    match ev {
        Ev::Status(t) => {
            r.set_status(s(t.clone()));
            if !r.get_has_map() {
                r.set_map_msg(s(t));
            }
        }
        Ev::Failed(msg) => {
            ed(|e| {
                e.ready = false;
                e.rendering = false;
            });
            r.set_busy(false);
            r.set_ready(false);
            r.set_can_create(false);
            r.set_status(s(tr("La vista previa no arrancó")));
            r.set_map_msg(s(trf!("La vista previa no arrancó:\n{}", msg.lines().next().unwrap_or(""))));
            error(&trf!("La vista previa de ReTerraForged no arrancó.\n\n{}", msg));
        }
        Ev::Ready(h) => {
            ed(|e| ready(e, &h));
            let (names, idx) = ed(|e| (e.presets.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), e.presets.iter().position(|p| p.id == e.base).unwrap_or(0))).unwrap();
            r.set_presets(strings(names));
            r.set_preset(idx as i32);
            r.set_ready(true);
            r.set_can_create(true);
            r.set_status(s(trf!("ReTerraForged {} listo", json_str(&h["rtf"]))));
            // pruebas: MCST_RTF_TAB=<n> abre esa página, MCST_RTF_MODE=<n> ese modo de mapa
            if let Some(t) = std::env::var("MCST_RTF_TAB").ok().and_then(|t| t.parse::<usize>().ok()) {
                ed(|e| e.tab = t);
                r.set_tab(t as i32);
            }
            if let Some(m) = std::env::var("MCST_RTF_MODE").ok().and_then(|t| t.parse::<usize>().ok()) {
                ed(|e| e.mode = m.min(MODES.len() - 1));
                r.set_mode(m as i32);
            }
            build_rows();
            render();
            // pruebas: MCST_RTF_MOD=<n> activa ese mod de biomas (0 Terralith) una vez arrancada la vista previa
            if let Some(k) = std::env::var("MCST_RTF_MOD").ok().and_then(|t| t.parse::<usize>().ok()) {
                std::env::remove_var("MCST_RTF_MOD");
                if k < BIOME_MODS.len() {
                    toggle_mod(k, 0);
                }
            }
        }
        Ev::Reply(id, res) => {
            if let Some(cb) = ed(|e| e.calls.remove(&id)).flatten() {
                cb(res);
            }
        }
    }
}

fn ready(e: &mut Ed, h: &Value) {
    e.ready = true;
    e.presets = h["presets"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| PresetInfo { id: json_str(&p["id"]), name: text(&json_str(&p["name"])), values: p["values"].as_object().cloned().unwrap_or_default() })
        .collect();
    if let Some(m) = h["enums"].as_object() {
        for (cls, vals) in m {
            e.enums.insert(cls.clone(), vals.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default());
        }
    }
    e.structures = h["structures"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| (json_str(&s["id"]), s["spacing"].as_i64().unwrap_or(0), s["separation"].as_i64().unwrap_or(0), s["salt"].as_i64().unwrap_or(0)))
        .collect();
    if !e.presets.iter().any(|p| p.id == e.base) {
        e.base = "default".into();
    }
    let base = e.presets.iter().find(|p| p.id == e.base).map(|p| p.values.clone()).unwrap_or_default();
    // valores guardados encima de los del preset (lo que falte, del preset)
    for (k, v) in &base {
        if !e.values.contains_key(k) {
            e.values.insert(k.clone(), v.clone());
        }
    }
    e.base_values = base;
}

fn call(req: Value, cb: impl FnOnce(Res<(Value, Vec<u8>)>) + 'static) {
    ed(|e| {
        let id = e.next_call;
        e.next_call += 1;
        e.calls.insert(id, Box::new(cb));
        let _ = e.tx.send(Job::Call(req, id));
    });
}

// ───────────────────────────── vista previa ─────────────────────────────

fn render() {
    let req = ed(|e| {
        if !e.ready {
            return None;
        }
        if e.rendering {
            e.pending = true;
            return None;
        }
        e.rendering = true;
        e.pending = false;
        Some(json!({
            "op": "render", "base": e.base, "values": e.values, "seed": e.seed,
            "mode": MODES[e.mode], "x": e.cx, "z": e.cz, "zoom": blocks_per_px(e.zoom),
        }))
    })
    .flatten();
    let Some(req) = req else { return };
    let r = g();
    r.set_busy(true);
    r.set_status(s(tr("Dibujando…")));
    call(req, |res| {
        let again = ed(|e| {
            e.rendering = false;
            e.pending
        })
        .unwrap_or(false);
        let r = g();
        r.set_busy(again);
        match res {
            Ok((h, bytes)) => show_map(&h, bytes),
            Err(msg) => {
                r.set_status(s(trf!("Error al dibujar: {}", msg)));
            }
        }
        if again {
            render();
        }
    });
}

fn show_map(h: &Value, bytes: Vec<u8>) {
    let n = h["size"].as_u64().unwrap_or(0) as usize;
    if n == 0 || bytes.len() < n * n * 9 {
        return;
    }
    let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&bytes[..n * n * 4], n as u32, n as u32);
    let r = g();
    r.set_map(slint::Image::from_rgba8(buf));
    r.set_has_map(true);
    r.set_map_msg(s(""));
    r.set_ox(0.0);
    r.set_oy(0.0);
    let zoom = h["zoom"].as_i64().unwrap_or(1) as i32;
    let side = zoom as usize * n;
    r.set_area(s(trf!("{} × {} bloques", side, side)));
    let m = MapData {
        size: n,
        zoom,
        x: h["x"].as_i64().unwrap_or(0) as i32,
        z: h["z"].as_i64().unwrap_or(0) as i32,
        terrains: h["terrains"].as_array().into_iter().flatten().map(json_str).collect(),
        biomes: h["biomes"].as_array().into_iter().flatten().map(json_str).collect(),
        t_idx: bytes[n * n * 4..n * n * 5].to_vec(),
        b_idx: bytes[n * n * 5..n * n * 7].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(),
        heights: bytes[n * n * 7..n * n * 9].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect(),
    };
    ed(|e| e.map = Some(m));
    let land = h["land"].as_f64().unwrap_or(0.0) * 100.0;
    let mountains = h["mountains"].as_f64().unwrap_or(0.0) * 100.0;
    r.set_status(s(trf!("Listo en {} ms · tierra {}% · montañas {}% de la tierra", h["ms"].as_i64().unwrap_or(0), land.round(), mountains.round())));
}

/// Bloque bajo el ratón: (x, z, índice en el mapa).
fn point(e: &Ed, x: f32, y: f32) -> Option<(i32, i32, usize)> {
    let m = e.map.as_ref()?;
    if !(0.0..MAP_PX).contains(&x) || !(0.0..MAP_PX).contains(&y) {
        return None;
    }
    let ix = ((x / MAP_PX) * m.size as f32) as usize;
    let iz = ((y / MAP_PX) * m.size as f32) as usize;
    let (ix, iz) = (ix.min(m.size - 1), iz.min(m.size - 1));
    let bx = m.x + (ix as i32 - m.size as i32 / 2) * m.zoom;
    let bz = m.z + (iz as i32 - m.size as i32 / 2) * m.zoom;
    Some((bx, bz, iz * m.size + ix))
}

fn legend(e: &Ed, x: f32, y: f32) -> Option<String> {
    let (bx, bz, i) = point(e, x, y)?;
    let m = e.map.as_ref()?;
    let terrain = m.terrains.get(m.t_idx[i] as usize).map(|t| pretty_id(t)).unwrap_or_default();
    let biome = m.biomes.get(m.b_idx[i] as usize).map(|b| pretty_id(b)).unwrap_or_default();
    Some(trf!("Terreno: {}\nBioma:   {}\nX {}  Z {}  ·  altura {}", terrain, biome, bx, bz, m.heights[i]))
}

// ───────────────────────────── filas de ajustes ─────────────────────────────

fn row(kind: i32, label: String) -> RtfRow {
    RtfRow { kind, label: s(label), enabled: true, ..Default::default() }
}

fn num_text(v: f64, int: bool) -> String {
    if int {
        format!("{}", v.round() as i64)
    } else if v.abs() >= 100.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    }
}

fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(Value::Number(x)), Some(Value::Number(y))) => (x.as_f64().unwrap_or(0.0) - y.as_f64().unwrap_or(0.0)).abs() < 1e-4,
        (x, y) => x == y,
    }
}

fn item_row(e: &Ed, it: &Item, label: String) -> RtfRow {
    let cur = e.values.get(&it.path);
    let changed = !same(cur, e.base_values.get(&it.path));
    let mut r = row(0, label);
    r.changed = changed;
    r.desc = s(text_opt(&format!("{}.tooltip", it.key)).unwrap_or_default());
    match it.t.as_str() {
        "int" | "float" => {
            let v = cur.and_then(|v| v.as_f64()).unwrap_or(it.min);
            r.kind = 1;
            r.value = v as f32;
            r.min = it.min as f32;
            r.max = it.max.max(v) as f32;
            r.step = if it.t == "int" { it.step.max(1.0) as f32 } else { 0.0 };
            r.text = s(num_text(v, it.t == "int"));
        }
        "bool" => {
            let v = cur.and_then(|v| v.as_bool()).unwrap_or(false);
            r.kind = 2;
            r.value = if v { 1.0 } else { 0.0 };
            r.text = s(text(if v { "reterraforged.gui.button.true" } else { "reterraforged.gui.button.false" }));
        }
        "enum" => {
            let vals = enum_values(e, it);
            let v = cur.and_then(|v| v.as_str()).unwrap_or("");
            r.kind = 3;
            r.options = strings(vals.iter().map(|x| enum_label(&it.en, x)));
            r.index = vals.iter().position(|x| x == v).map(|p| p as i32).unwrap_or(-1);
        }
        "seed" => {
            r.kind = 4;
            r.text = s(cur.and_then(|v| v.as_i64()).unwrap_or(0).to_string());
        }
        _ => {}
    }
    r
}

fn enum_values(e: &Ed, it: &Item) -> Vec<String> {
    if !it.values.is_empty() {
        it.values.clone()
    } else {
        e.enums.get(&it.en).cloned().unwrap_or_default()
    }
}

fn structure_rows(e: &Ed, rows: &mut Vec<RtfRow>, refs: &mut Vec<Ref>) {
    let cur = e.values.get("structures").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    let base = e.base_values.get("structures").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    for (id, spacing, separation, salt) in &e.structures {
        let def = json!({"spacing": spacing, "separation": separation, "salt": salt, "disabled": false});
        let c = cur.get(id).cloned().unwrap_or_else(|| def.clone());
        let b = base.get(id).cloned().unwrap_or(def);
        rows.push(row(0, pretty_id(id)));
        refs.push(Ref::None);
        let max = 1000f64.max(c["spacing"].as_f64().unwrap_or(0.0));
        for (k, f, key) in [(0u8, "spacing", "reterraforged.gui.slider.spacing"), (1, "separation", "reterraforged.gui.slider.separation")] {
            let v = c[f].as_f64().unwrap_or(0.0);
            let mut r = row(1, text(key));
            r.value = v as f32;
            r.min = 0.0;
            r.max = max as f32;
            r.step = 1.0;
            r.text = s(num_text(v, true));
            r.changed = !same(c.get(f), b.get(f));
            r.desc = s(text_opt(&format!("{key}.tooltip")).unwrap_or_default());
            rows.push(r);
            refs.push(Ref::Struct(id.clone(), k));
        }
        let mut r = row(4, text("reterraforged.gui.button.salt"));
        r.text = s(c["salt"].as_i64().unwrap_or(0).to_string());
        r.changed = !same(c.get("salt"), b.get("salt"));
        rows.push(r);
        refs.push(Ref::Struct(id.clone(), 2));
        let on = !c["disabled"].as_bool().unwrap_or(false);
        let mut r = row(2, text("reterraforged.gui.button.generates"));
        r.value = if on { 1.0 } else { 0.0 };
        r.text = s(text(if on { "reterraforged.gui.button.true" } else { "reterraforged.gui.button.false" }));
        r.changed = !same(c.get("disabled"), b.get("disabled"));
        rows.push(r);
        refs.push(Ref::Struct(id.clone(), 3));
    }
}

fn general_rows(e: &Ed, rows: &mut Vec<RtfRow>, refs: &mut Vec<Ref>) {
    let mut push = |r: RtfRow, f: Ref| {
        rows.push(r);
        refs.push(f);
    };
    push(row(0, tr("Mundo").into()), Ref::None);
    let mut r = row(5, tr("Nombre de la carpeta").into());
    r.text = s(e.name.clone());
    r.desc = s(tr("La carpeta del mundo dentro del servidor. El mundo actual no se borra: sigue en la lista."));
    push(r, Ref::Name);
    let mut r = row(2, tr("Generar estructuras").into());
    r.value = if e.gen_structures { 1.0 } else { 0.0 };
    r.text = s(if e.gen_structures { tr("Sí") } else { tr("No") });
    r.desc = s(tr("Aldeas, templos, minas… (generate-structures en server.properties)."));
    push(r, Ref::Structures);
    push(row(0, tr("Mods de biomas").into()), Ref::None);
    for (k, (name, _, pat)) in BIOME_MODS.iter().enumerate() {
        let (on, _) = mod_state(&e.dir, pat);
        let mut r = row(2, name.to_string());
        r.value = if on { 1.0 } else { 0.0 };
        r.text = s(if on { tr("instalado") } else { tr("no") });
        r.desc = s(match k {
            0 => tr("Terralith: casi 100 biomas nuevos hechos con bloques de vanilla. Con ReTerraForged, la vista previa «Biomas» ya enseña los de Terralith."),
            1 => tr("Biomes O' Plenty: más de 50 biomas (con TerraBlender). Entran en el mundo, pero la vista previa «Biomas» solo enseña la tabla del mundo normal, igual que dentro del juego."),
            _ => tr("Regions Unexplored: unos 80 biomas (con TerraBlender). Igual que BOP: salen en el mundo, no en la vista previa «Biomas»."),
        });
        push(r, Ref::Mod(k));
    }
    push(
        row(
            6,
            tr("Al marcar uno se descarga de Modrinth a la carpeta mods (con lo que necesite) y la vista previa se reinicia para cargarlo; al desmarcarlo se desactiva. El relieve, los ríos y los continentes siguen siendo de ReTerraForged.")
                .into(),
        ),
        Ref::None,
    );
    push(row(0, tr("Pregenerar el terreno").into()), Ref::None);
    let mut r = row(3, tr("Radio").into());
    r.options = strings(PREGEN.iter().map(|b| if *b == 0 { tr("No pregenerar").to_string() } else { trf!("{} bloques ({} chunks)", b, (2 * b / 16 + 1).pow(2)) }));
    r.index = e.pregen as i32;
    r.desc = s(tr("Con Chunky: al encender el servidor genera todos los chunks dentro de ese radio desde el spawn, antes de que entre nadie. Así nadie nota tirones al explorar. Se puede pausar con «chunky pause» y sigue sola tras reiniciar."));
    push(r, Ref::Pregen);
    let mut r = row(2, tr("Acelerar con C2ME").into());
    r.value = if e.c2me { 1.0 } else { 0.0 };
    r.text = s(if e.c2me { tr("Sí") } else { tr("No") });
    r.desc = s(tr("C2ME reparte la generación de chunks entre todos los núcleos del procesador. ReTerraForged es compatible desde su versión 0.0.23."));
    push(r, Ref::C2me);
    push(
        row(6, tr("Consejo: pregenera con el servidor vacío. Con 3000 bloques de radio son unos 140 000 chunks; en un procesador de 8 núcleos tarda del orden de una hora.").into()),
        Ref::None,
    );
}

fn build_rows() {
    let marks = ed(|e| {
        let mut rows = Vec::new();
        let mut refs = Vec::new();
        let sc = schema();
        let q = e.query.to_lowercase();
        if !q.is_empty() {
            for (pi, p) in sc.pages.iter().enumerate() {
                let page = text(&p.key);
                let mut section = String::new();
                for (ii, it) in p.items.iter().enumerate() {
                    if it.t == "label" {
                        section = text(&it.key);
                        continue;
                    }
                    if it.path.is_empty() {
                        continue;
                    }
                    let name = text(&it.key);
                    if name.to_lowercase().contains(&q) || section.to_lowercase().contains(&q) {
                        let label = if section.is_empty() { format!("{page} » {name}") } else { format!("{page} » {section} » {name}") };
                        if e.ready {
                            rows.push(item_row(e, it, label));
                            refs.push(Ref::Item(pi, ii));
                        }
                    }
                }
            }
            if rows.is_empty() {
                rows.push(row(6, tr("Ningún ajuste coincide.").into()));
                refs.push(Ref::None);
            }
        } else if e.tab == 0 {
            general_rows(e, &mut rows, &mut refs);
        } else if !e.ready {
            rows.push(row(6, tr("Cargando los ajustes del preset…").into()));
            refs.push(Ref::None);
        } else if let Some(p) = sc.pages.get(e.tab - 1) {
            for (ii, it) in p.items.iter().enumerate() {
                match it.t.as_str() {
                    "label" => {
                        rows.push(row(0, text(&it.key)));
                        refs.push(Ref::None);
                    }
                    "structures" => structure_rows(e, &mut rows, &mut refs),
                    _ => {
                        rows.push(item_row(e, it, text(&it.key)));
                        refs.push(Ref::Item(e.tab - 1, ii));
                    }
                }
            }
        }
        e.rows.set_vec(rows);
        e.refs = refs;
        tab_marks(e)
    });
    if let Some(m) = marks {
        g().set_tab_marks(ModelRc::new(VecModel::from(m)));
    }
}

fn tab_marks(e: &Ed) -> Vec<bool> {
    let mut v = vec![false];
    for p in &schema().pages {
        let changed = p.items.iter().any(|it| match it.t.as_str() {
            "structures" => !same(e.values.get("structures"), e.base_values.get("structures")) && e.values.get("structures").map(|s| s.as_object().map(|o| !o.is_empty()).unwrap_or(false)).unwrap_or(false),
            _ => !it.path.is_empty() && !same(e.values.get(&it.path), e.base_values.get(&it.path)),
        });
        v.push(changed);
    }
    v
}

fn row_desc(e: &Ed, i: usize) -> String {
    e.rows.row_data(i).map(|r| r.desc.to_string()).filter(|d| !d.is_empty()).unwrap_or_default()
}

/// Rehace una fila tras cambiar su valor (sin reconstruir la lista: no salta el scroll).
fn refresh_row(i: usize) {
    let marks = ed(|e| {
        let Some(f) = e.refs.get(i).cloned() else { return None };
        let old = e.rows.row_data(i)?;
        let new = match f {
            Ref::Item(pi, ii) => {
                let it = &schema().pages[pi].items[ii];
                let mut r = item_row(e, it, String::new());
                r.label = old.label.clone();
                r
            }
            Ref::Struct(..) => {
                // las de estructuras se rehacen todas (son pocas filas por conjunto)
                let mut rows = Vec::new();
                let mut refs = Vec::new();
                structure_rows(e, &mut rows, &mut refs);
                let start = e.refs.iter().position(|r| matches!(r, Ref::Struct(..))).unwrap_or(0).saturating_sub(1);
                rows.get(i - start).cloned()?
            }
            _ => {
                let mut rows = Vec::new();
                let mut refs = Vec::new();
                general_rows(e, &mut rows, &mut refs);
                rows.get(i).cloned()?
            }
        };
        e.rows.set_row_data(i, new);
        Some(tab_marks(e))
    })
    .flatten();
    if let Some(m) = marks {
        g().set_tab_marks(ModelRc::new(VecModel::from(m)));
    }
}

fn struct_entry<'a>(e: &'a mut Ed, id: &str) -> &'a mut Map<String, Value> {
    let def = e.structures.iter().find(|s| s.0 == id).map(|s| json!({"spacing": s.1, "separation": s.2, "salt": s.3, "disabled": false})).unwrap_or(json!({}));
    let base = e.base_values.get("structures").and_then(|s| s.get(id)).cloned().unwrap_or(def);
    let all = e.values.entry("structures").or_insert_with(|| json!({}));
    if !all.is_object() {
        *all = json!({});
    }
    let m = all.as_object_mut().unwrap();
    m.entry(id.to_string()).or_insert(base).as_object_mut().unwrap()
}

fn set_value(i: i32, v: f32) {
    let i = i as usize;
    let changed = ed(|e| {
        let f = e.refs.get(i).cloned()?;
        match f {
            Ref::Item(pi, ii) => {
                let it = &schema().pages[pi].items[ii];
                let v = v as f64;
                let nv = match it.t.as_str() {
                    "int" => {
                        let step = it.step.max(1.0);
                        let x = ((v / step).round() * step).clamp(it.min, it.max.max(v.min(it.max)));
                        json!(x as i64)
                    }
                    "float" => json!(((v.clamp(it.min, it.max) * 1000.0).round() / 1000.0)),
                    "seed" => json!(v as i64),
                    _ => return None,
                };
                if same(e.values.get(&it.path), Some(&nv)) {
                    return None;
                }
                e.values.insert(it.path.clone(), nv);
                Some(true)
            }
            Ref::Struct(id, k) => {
                let m = struct_entry(e, &id);
                match k {
                    0 => m.insert("spacing".into(), json!(v.round() as i64)),
                    1 => m.insert("separation".into(), json!(v.round() as i64)),
                    2 => m.insert("salt".into(), json!(v as i64)),
                    _ => None,
                };
                // la separación tiene que ser menor que el espaciado
                let sp = m["spacing"].as_i64().unwrap_or(1);
                if m["separation"].as_i64().unwrap_or(0) >= sp {
                    m.insert("separation".into(), json!((sp - 1).max(0)));
                }
                Some(false)
            }
            _ => None,
        }
    })
    .flatten();
    if let Some(redraw) = changed {
        refresh_row(i);
        if redraw {
            render();
        }
    }
}

fn pick(i: i32, idx: i32) {
    let i = i as usize;
    let redraw = ed(|e| {
        let f = e.refs.get(i).cloned()?;
        match f {
            Ref::Item(pi, ii) => {
                let it = &schema().pages[pi].items[ii];
                let v = enum_values(e, it).get(idx as usize).cloned()?;
                e.values.insert(it.path.clone(), json!(v));
                Some(true)
            }
            Ref::Pregen => {
                e.pregen = (idx.max(0) as usize).min(PREGEN.len() - 1);
                Some(false)
            }
            _ => None,
        }
    })
    .flatten();
    if let Some(redraw) = redraw {
        refresh_row(i);
        if redraw {
            render();
        }
    }
}

fn toggle(i: i32) {
    let i = i as usize;
    let Some(f) = ed(|e| e.refs.get(i).cloned()).flatten() else { return };
    match f {
        Ref::Item(pi, ii) => {
            let it = &schema().pages[pi].items[ii];
            ed(|e| {
                let v = e.values.get(&it.path).and_then(|v| v.as_bool()).unwrap_or(false);
                e.values.insert(it.path.clone(), json!(!v));
            });
            refresh_row(i);
            render();
        }
        Ref::Struct(id, 3) => {
            ed(|e| {
                let m = struct_entry(e, &id);
                let d = m["disabled"].as_bool().unwrap_or(false);
                m.insert("disabled".into(), json!(!d));
            });
            refresh_row(i);
        }
        Ref::Structures => {
            ed(|e| e.gen_structures = !e.gen_structures);
            refresh_row(i);
        }
        Ref::C2me => {
            ed(|e| e.c2me = !e.c2me);
            refresh_row(i);
        }
        Ref::Mod(k) => toggle_mod(k, i),
        _ => {}
    }
}

fn reset(i: i32) {
    let i = i as usize;
    let redraw = ed(|e| {
        let f = e.refs.get(i).cloned()?;
        match f {
            Ref::Item(pi, ii) => {
                let it = &schema().pages[pi].items[ii];
                match e.base_values.get(&it.path).cloned() {
                    Some(v) => e.values.insert(it.path.clone(), v),
                    None => e.values.remove(&it.path),
                };
                Some(true)
            }
            Ref::Struct(id, _) => {
                let base = e.base_values.get("structures").and_then(|s| s.get(&id)).cloned();
                if let Some(all) = e.values.get_mut("structures").and_then(|s| s.as_object_mut()) {
                    match base {
                        Some(b) => all.insert(id.clone(), b),
                        None => all.remove(&id),
                    };
                }
                Some(false)
            }
            _ => None,
        }
    })
    .flatten();
    if let Some(redraw) = redraw {
        refresh_row(i);
        if redraw {
            render();
        }
    }
}

// ───────────────────────────── mods de biomas ─────────────────────────────

fn urlenc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Descarga de Modrinth (NeoForge 1.21.1) estos proyectos y sus dependencias obligatorias que falten.
pub fn install_modrinth(dir: &Path, mc: &str, projects: &[&str]) -> Res<Vec<String>> {
    let mods = mods_dir(dir);
    let mut have = crate::pack::installed_projects(&mods);
    let tmp = dir.join(".mcst-downloads");
    let _ = fs::create_dir_all(&tmp);
    let mut queue: Vec<String> = projects.iter().map(|p| p.to_string()).collect();
    let mut seen = std::collections::HashSet::new();
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    while let Some(p) = queue.pop() {
        if !seen.insert(p.clone()) {
            continue;
        }
        let url = format!(
            "https://api.modrinth.com/v2/project/{p}/version?loaders={}&game_versions={}",
            urlenc(r#"["neoforge"]"#),
            urlenc(&format!(r#"["{mc}"]"#))
        );
        let vs = get_json(&url)?;
        let arr = vs.as_array().cloned().unwrap_or_default();
        let v = arr.iter().find(|v| v["version_type"] == "release").or(arr.first()).ok_or(trf!("{} no tiene versión para NeoForge {}", p, mc))?;
        let pid = json_str(&v["project_id"]);
        if have.contains(&pid) {
            continue;
        }
        have.insert(pid);
        let fl = v["files"].as_array().cloned().unwrap_or_default();
        let f = fl.iter().find(|f| f["primary"] == true).or(fl.first()).ok_or(tr("la versión no tiene archivos"))?;
        let (furl, name) = (json_str(&f["url"]), json_str(&f["filename"]));
        let to = tmp.join(&name);
        download(&furl, &to, &name)?;
        files.push((to, furl));
        for d in v["dependencies"].as_array().into_iter().flatten() {
            if d["dependency_type"] == "required" {
                let id = json_str(&d["project_id"]);
                if !id.is_empty() {
                    queue.push(id);
                }
            }
        }
    }
    let names: Vec<String> = files.iter().map(|(p, _)| crate::pack::plain_name(p)).collect();
    if !files.is_empty() {
        crate::pack::import(dir, files.iter().map(|f| f.0.clone()).collect(), false)?;
        for (p, url) in &files {
            crate::pack::record_source(&mods, &crate::pack::plain_name(p), url);
            let _ = fs::remove_file(p);
        }
    }
    Ok(names)
}

fn toggle_mod(k: usize, row_i: usize) {
    let Some(dir) = ed(|e| e.dir.clone()) else { return };
    let (name, slug, pat) = BIOME_MODS[k];
    let (on, off) = mod_state(&dir, pat);
    let restart = move |msg: String| {
        ed(|e| {
            e.ready = false;
            e.rendering = false;
            e.pending = false;
            let _ = e.tx.send(Job::Restart);
        });
        let r = g();
        r.set_ready(false);
        r.set_can_create(false);
        r.set_busy(true);
        r.set_status(s(msg.clone()));
        r.set_map_msg(s(msg));
        refresh_row(row_i);
    };
    if on || off {
        // activar/desactivar lo que ya hay
        for e in fs::read_dir(mods_dir(&dir)).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            let low = n.to_lowercase();
            if !squash(&low).contains(pat) {
                continue;
            }
            if on && low.ends_with(".jar") {
                let _ = fs::rename(e.path(), e.path().with_file_name(format!("{n}.disabled")));
            } else if !on && low.ends_with(".jar.disabled") {
                let _ = fs::rename(e.path(), e.path().with_file_name(n.trim_end_matches(".disabled")));
            }
        }
        restart(if on { trf!("{} desactivado. Reiniciando la vista previa…", name) } else { trf!("{} activado. Reiniciando la vista previa…", name) });
        return;
    }
    let r = g();
    r.set_busy(true);
    r.set_status(s(trf!("Descargando {} de Modrinth…", name)));
    let mc = crate::server::of(&dir).meta().get("mc").cloned().unwrap_or_default();
    bg(
        move || install_modrinth(&dir, &mc, &[slug]),
        move |res: Res<Vec<String>>| match res {
            Ok(names) => restart(trf!("Instalado: {}. Reiniciando la vista previa para cargarlo…", if names.is_empty() { name.to_string() } else { names.join(", ") })),
            Err(e) => {
                g().set_busy(false);
                g().set_status(s(""));
                error(&trf!("No pude instalar {}: {}", name, e));
            }
        },
    );
}

// ───────────────────────────── crear el mundo ─────────────────────────────

fn create() {
    let Some((dir, name, ready)) = ed(|e| (e.dir.clone(), safe_name(&e.name), e.ready)) else { return };
    if !ready {
        error(tr("Espera a que arranque la vista previa: es la que exporta el preset."));
        return;
    }
    if name.is_empty() {
        error(tr("Escribe el nombre de la carpeta del mundo."));
        return;
    }
    if dir.join(&name).join("level.dat").exists() {
        error(&trf!("Ya hay un mundo llamado «{}».", name));
        return;
    }
    let (req, seed_text, structures, radius, c2me, preset_name) = ed(|e| {
        let preset_name = e.presets.iter().find(|p| p.id == e.base).map(|p| p.name.clone()).unwrap_or_else(|| "ReTerraForged".into());
        let out = e.dir.join(&name).join("datapacks").join("reterraforged-preset-1.zip");
        (
            json!({"op": "export", "base": e.base, "values": e.values, "name": preset_name, "out": out.display().to_string()}),
            g().get_seed().trim().to_string(),
            e.gen_structures,
            PREGEN[e.pregen],
            e.c2me,
            preset_name,
        )
    })
    .unwrap();
    let r = g();
    r.set_busy(true);
    r.set_can_create(false);
    r.set_status(s(tr("Exportando el preset al mundo…")));
    let seed = if seed_text.is_empty() { ed(|e| e.seed.to_string()).unwrap_or_default() } else { seed_text };
    call(req, move |res| {
        if let Err(e) = res {
            g().set_busy(false);
            g().set_can_create(true);
            error(&trf!("No pude exportar el preset: {}", e));
            return;
        }
        let sv = crate::server::of(&dir);
        let props = set_props(
            &dir.join("server.properties"),
            &[
                ("level-name", name.clone()),
                ("level-seed", seed.clone()),
                ("level-type", "minecraft:normal".into()),
                ("generate-structures", structures.to_string()),
            ],
        );
        if let Err(e) = props {
            error(&e);
            return;
        }
        ed(|e| save_state(e));
        close();
        crate::pages::load_worlds();
        let done = trf!("Listo: «{}» es el mundo activo, con ReTerraForged ({}) y la semilla {}.", name, preset_name, seed);
        if radius == 0 {
            info(&format!("{} {}", done, if sv.running() { tr("Reinicia el servidor para generarlo.") } else { tr("Se genera al encender el servidor.") }));
            return;
        }
        let mc = sv.meta().get("mc").cloned().unwrap_or_default();
        let dir2 = dir.clone();
        task(
            tr("Preparando la pregeneración"),
            move || {
                let mut want = vec!["chunky"];
                if c2me {
                    want.push("c2me-neoforge");
                }
                let got = install_modrinth(&dir2, &mc, &want)?;
                fs::write(dir2.join(PREGEN_FILE), format!("{radius}\n")).ctx(tr("no pude guardar la pregeneración"))?;
                Ok(if got.is_empty() { String::new() } else { trf!("Instalado: {}", got.join(", ")) })
            },
            move |ok| {
                if !ok {
                    return;
                }
                let running = crate::server::of(&dir).running();
                let q = trf!(
                    "{}\n\nAl terminar de arrancar, Chunky pregenerará {} bloques de radio alrededor del spawn (lo verás avanzar en la consola).",
                    done,
                    radius
                );
                let yes = if running { tr("Reiniciar ahora") } else { tr("Encender ahora") };
                dialog(tr("Mundo creado"), &q, &[yes, tr("Más tarde")], -1, None, move |b, _| {
                    if b == 0 {
                        let sv = crate::server::of(&dir);
                        let r = if sv.running() { sv.restart() } else { sv.start() };
                        if let Err(e) = r {
                            error(&e);
                        }
                    }
                });
            },
        );
    });
}

/// El servidor terminó de arrancar: si hay una pregeneración pedida, se lanza con Chunky.
pub fn on_online(sv: &crate::server::Server, dir: &Path) {
    let f = dir.join(PREGEN_FILE);
    let Ok(t) = fs::read_to_string(&f) else { return };
    let _ = fs::remove_file(&f);
    let radius: u32 = t.trim().parse().unwrap_or(0);
    if radius == 0 {
        return;
    }
    sv.emit(trf!("[mc-server-tool] Pregenerando {} bloques de radio con Chunky…", radius));
    for c in ["chunky world minecraft:overworld".to_string(), "chunky shape square".into(), "chunky spawn".into(), format!("chunky radius {radius}"), "chunky quiet 15".into(), "chunky start".into()] {
        sv.send(&c, true);
    }
}
