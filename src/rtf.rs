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
use crate::presets;
use crate::util::*;
use crate::worldgen::{self, mods_dir, squash, Draft, Kind, Shape};
use crate::*;
use serde_json::{json, Map, Value};
use slint::{ComponentHandle, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const BRIDGE: &[u8] = include_bytes!("../assets/rtf/mcst-bridge.jar");
pub const BRIDGE_NAME: &str = "mcst-bridge.jar";
static SCHEMA_JSON: &str = include_str!("../assets/rtf/schema.json");
/// Lo que la app recuerda del editor de cada servidor (preset, valores, modo y zoom).
pub const STATE_FILE: &str = "mc-server-tool-rtf.json";
const REPO: &str = "Vladeezyy/reterraforged";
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

/// Jar activo de ReTerraForged.
pub fn rtf_jar(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(mods_dir(dir)).ok()?.flatten().map(|e| e.path()).find(|p| {
        let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        n.ends_with(".jar") && squash(&n).contains("reterraforged")
    })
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
    fn start(dir: &Path, gen: u64, tag: u64, status: &dyn Fn(String)) -> Res<Session> {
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
            // sin reservar de golpe la RAM del servidor: solo la que use el mapa
            "-Xms128M".to_string(),
            "-Xmx3G".into(),
            "-XX:-AlwaysPreTouch".into(),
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
                    if l.trim_start().starts_with("at ") {
                        continue; // la traza de Java taparía la causa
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
            match ready_rx.recv_timeout(Duration::from_millis(500)) {
                Ok(l) => break l,
                Err(_) => {
                    // el editor se cerró mientras arrancaba: fuera ya, sin esperar a que termine
                    if ALIVE.load(Ordering::SeqCst) != gen {
                        return Err(fail(&mut child, String::new()));
                    }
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

/// Editor abierto ahora mismo (0: ninguno). Un arranque que no sea el suyo se cancela.
static ALIVE: AtomicU64 = AtomicU64::new(0);
/// Hilos de vista previa que siguen con un proceso de Java.
static WORKERS: AtomicUsize = AtomicUsize::new(0);

/// La app se cierra: apaga la vista previa y espera a que el proceso termine.
pub fn shutdown() {
    close_session();
    for _ in 0..60 {
        if WORKERS.load(Ordering::SeqCst) == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn worker(dir: PathBuf, gen: u64, rx: mpsc::Receiver<Job>) {
    session_loop(dir, gen, rx);
    // la sesión ya se apagó y limpió
    WORKERS.fetch_sub(1, Ordering::SeqCst);
    trim_memory();
}

fn session_loop(dir: PathBuf, gen: u64, rx: mpsc::Receiver<Job>) {
    let mut tag = 0u64;
    let open = |tag: u64| -> Option<Session> {
        let st = |s: String| post(gen, Ev::Status(s));
        match Session::start(&dir, gen, gen * 100 + tag, &st) {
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
    Mod(&'static str),
    Pregen,
    Shape,
    Spacing,
    Cave(usize),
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
    rgba: Vec<u8>,
}

struct PresetInfo {
    id: String,
    name: String,
    values: Map<String, Value>,
    /// Con la que se guardó (solo los propios).
    seed: Option<String>,
}

struct Ed {
    dir: PathBuf,
    kind: Kind,
    /// Con mapa: ReTerraForged en NeoForge 1.21.1. Los demás solo tienen la página «Mundo nuevo».
    preview: bool,
    /// Mundo guardado que se está cambiando.
    orig: Option<String>,
    /// Versión de ReTerraForged elegida (para bajar su preset cuando no hay vista previa).
    release: Option<Release>,
    want: BTreeSet<String>,
    /// Mods con versión para este servidor (None: todavía preguntando).
    avail: Option<HashSet<String>>,
    gpu_block: Option<&'static str>,
    /// La Java 25 que hará falta para ese módulo (None: el servidor ya la usa).
    gpu_java: Option<crate::core::Provider>,
    spacing: f64,
    spawn: Option<(i32, i32)>,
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
    pregen: u32,
    shape: Shape,
    /// Opciones de cuevas de Fallen Cities: [menos cuevas, cavernas de cristal].
    caves: [bool; 2],
    /// Punto de aparición que propone el mapa si no se elige otro.
    auto_spawn: Option<(i32, i32)>,
    seed_text: String,
    /// Las anteriores, para volver atrás.
    seeds: Vec<String>,
    /// Se está escribiendo una a mano: la anterior ya está en `seeds`.
    typing_seed: bool,
    /// Lo último escrito en STATE_FILE.
    kept: String,
    /// Ya es un mundo guardado: no queda nada a medias.
    done: bool,
    /// Descargando o cambiando mods.
    installing: bool,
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
    r.on_create(save_world);
    r.on_tab_changed(|i| {
        ed(|e| {
            e.tab = i.max(0) as usize;
            e.query.clear();
        });
        g().set_scroll(0.0);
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
                // los propios vuelven con su semilla
                if let Some(seed) = p.seed.clone().filter(|t| *t != e.seed_text) {
                    remember_seed(e);
                    put_seed(e, seed);
                }
            }
        });
        show_seed();
        g().set_preset_mine(ed(|e| e.base.starts_with(presets::MINE)).unwrap_or(false));
        build_rows();
        render();
    });
    r.on_preset_save(save_preset);
    r.on_preset_delete(delete_preset);
    r.on_set(set_value);
    r.on_pick(pick);
    r.on_toggle(toggle);
    r.on_reroll(|i| {
        let v = (random_seed() as i32) as f32;
        set_value(i, v);
    });
    r.on_text(|i, t| {
        match ed(|e| e.refs.get(i as usize).cloned()).flatten() {
            Some(Ref::Name) => {
                ed(|e| e.name = t.to_string());
            }
            Some(Ref::Pregen) => {
                let n = t.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse::<u64>().unwrap_or(0);
                set_zone(n.min(worldgen::MAX_RADIUS as u64) as u32, None);
            }
            _ => {}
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
        ed(|e| {
            if !e.typing_seed {
                remember_seed(e);
                e.typing_seed = true;
            }
            e.seed_text = t.trim().to_string();
        });
        g().set_seed_can_back(true);
        if let Some(n) = n {
            ed(|e| e.seed = n);
            render();
        }
    });
    r.on_seed_dice(|| {
        ed(|e| {
            remember_seed(e);
            put_seed(e, random_seed().to_string());
        });
        show_seed();
        render();
    });
    r.on_seed_back(|| {
        ed(|e| {
            if let Some(t) = e.seeds.pop() {
                put_seed(e, t);
            }
        });
        show_seed();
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
    r.on_map_menu(map_menu);
    r.on_link(|i| {
        if let Some((Ref::Mod(m), dir)) = ed(|e| e.refs.get(i as usize).cloned().map(|f| (f, e.dir.clone()))).flatten() {
            open_url(&worldgen::page(m, crate::server::of(&dir).loader()));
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

/// Abre el editor de ReTerraForged para el servidor elegido (pruebas: MCST_OPEN=rtf).
pub fn open() {
    open_with(Kind::Rtf, None, None);
}

/// Vuelve a abrir un mundo guardado sin generar.
pub fn configure(world: &str) {
    let Some(dir) = cur_dir() else { return };
    if let Some(d) = Draft::load(&dir, world) {
        open_with(d.kind, Some((world.to_string(), d.seed.clone(), d.structures)), Some(d));
    }
}

/// Con el nombre, la semilla y las estructuras de «Mundo nuevo», o con un mundo guardado.
fn open_with(kind: Kind, from: Option<(String, String, bool)>, draft: Option<Draft>) {
    let Some(dir) = cur_dir() else { return };
    let preview = kind == Kind::Rtf && offered(&dir) == 1;
    if preview && rtf_jar(&dir).is_none() {
        // el mundo se guardó y luego se quitó el mod
        if worldgen::rename_mod(&dir, "reterraforged", true).is_err() || rtf_jar(&dir).is_none() {
            error(tr("ReTerraForged no está instalado en este servidor."));
            return;
        }
    }
    close_session();
    let gen = GEN.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    let orig = draft.as_ref().and(from.as_ref()).map(|f| f.0.clone());
    // lo que se dejó a medias en este servidor; si no hay nada, el mundo guardado tal cual
    let half = read_states(&dir).remove(&state_key(kind, orig.as_deref()));
    let saved: Value = half.clone().or(draft.as_ref().map(|d| d.editor.clone())).unwrap_or(Value::Null);
    let mut name = "world2".to_string();
    let mut i = 3;
    while dir.join(&name).exists() {
        name = format!("world{i}");
        i += 1;
    }
    let (tx, rx) = mpsc::channel();
    let suggested = name.clone();
    let (mut name, mut seed_text, mut gen_structures) = from.unwrap_or((name, String::new(), true));
    let mut want = draft.as_ref().map(|d| d.mods.clone()).unwrap_or_else(|| worldgen::installed(&dir));
    let mut spacing = draft.as_ref().map(|d| d.spacing).unwrap_or(1.0);
    let mut spawn = draft.as_ref().and_then(|d| d.spawn);
    let (mut pregen, mut shape) = draft.as_ref().map(|d| (d.pregen, d.shape)).unwrap_or((0, Shape::Square));
    let mut caves = draft.as_ref().map(|d| d.caves).unwrap_or_default();
    if let Some(h) = half.as_ref().filter(|h| h["name"].is_string()) {
        // lo que se acabe de escribir en «Nuevo mundo» manda sobre lo que quedó a medias
        let old = json_str(&h["name"]);
        if orig.is_some() || (name == suggested && !dir.join(&old).exists()) {
            name = old;
        }
        if orig.is_some() || seed_text.is_empty() {
            seed_text = json_str(&h["seed"]);
        }
        gen_structures = h["structures"].as_bool().unwrap_or(gen_structures);
        want = h["mods"].as_array().into_iter().flatten().map(json_str).collect();
        spacing = h["spacing"].as_f64().unwrap_or(spacing).clamp(0.25, 4.0);
        spawn = h["spawn"][0].as_i64().zip(h["spawn"][1].as_i64()).map(|(x, z)| (x as i32, z as i32));
        (pregen, shape) = worldgen::read_pregen(h);
        caves = worldgen::read_caves(h);
    }
    worldgen::migrate(&mut want);
    if orig.is_none() {
        worldgen::add_manual(&dir, &mut want);
    }
    let seed = parse_seed(&seed_text).unwrap_or_else(random_seed);
    let seed_text = if seed_text.is_empty() { seed.to_string() } else { seed_text };
    let e = Ed {
        dir: dir.clone(),
        kind,
        preview,
        orig,
        release: RELEASE.with(|r| r.borrow_mut().take()),
        want,
        avail: None,
        gpu_block: worldgen::gpu_block(),
        gpu_java: worldgen::gpu_java(&dir),
        spacing,
        spawn,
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
        cx: saved["x"].as_i64().unwrap_or(0) as i32,
        cz: saved["z"].as_i64().unwrap_or(0) as i32,
        seed,
        name,
        gen_structures,
        pregen,
        shape,
        caves,
        auto_spawn: None,
        seed_text: seed_text.clone(),
        seeds: Vec::new(),
        typing_seed: false,
        kept: String::new(),
        done: false,
        installing: false,
        map: None,
        rendering: false,
        pending: false,
        calls: HashMap::new(),
        next_call: 1,
    };
    let r = g();
    let sv = crate::server::of(&dir);
    r.set_title(s(sv.name()));
    r.set_engine(s(if kind == Kind::Epic { "Epic Terrain" } else { "ReTerraForged" }));
    r.set_preview(preview);
    r.set_has_spawn(false);
    r.set_presets(strings(vec![tr("Cargando…").to_string()]));
    r.set_preset(0);
    r.set_query(s(""));
    r.set_tab(0);
    r.set_scroll(0.0);
    r.set_desc(s(tr("Pasa el ratón por un ajuste para ver qué hace.")));
    r.set_has_map(false);
    r.set_map_msg(s(tr("Arrancando el servidor en modo vista previa…\nLa primera vez tarda unos 30-60 s: carga los mismos mods que tu servidor.")));
    r.set_modes(strings((0..MODES.len()).map(|i| mode_name(i).to_string())));
    r.set_mode(e.mode as i32);
    r.set_zoom(e.zoom);
    r.set_seed(s(seed_text));
    r.set_seed_can_back(false);
    r.set_legend(s(""));
    r.set_area(s(""));
    r.set_ox(0.0);
    r.set_oy(0.0);
    r.set_ready(false);
    r.set_busy(true);
    r.set_can_create(false);
    r.set_status(s(tr("Arrancando el servidor en modo vista previa…")));
    let mut tabs = vec![tr("Mundo nuevo").to_string()];
    if preview {
        tabs.extend(schema().pages.iter().map(|p| text(&p.key)));
    }
    r.set_tabs(strings(tabs));
    r.set_rows(ModelRc::from(e.rows.clone()));
    ED.with(|x| *x.borrow_mut() = Some(e));
    // cada pocos segundos, por si la app se cierra de golpe
    KEEP.with(|t| {
        t.start(slint::TimerMode::Repeated, Duration::from_secs(4), || {
            ed(save_state);
        })
    });
    build_rows();
    ui().set_nw_open(false);
    r.set_open(true);
    // qué mods tienen versión para este servidor
    let (mc, loader) = (sv.meta().get("mc").cloned().unwrap_or_default(), sv.loader());
    bg(
        move || worldgen::available(&mc, loader).unwrap_or_else(|_| worldgen::maybe_available(&mc, loader)),
        move |list: HashSet<String>| {
            if ed(|e| e.gen) != Some(gen) {
                return;
            }
            ed(|e| {
                // de fábrica, uno sin versión no puede quedarse marcado
                e.want.retain(|w| list.contains(w));
                e.avail = Some(list);
            });
            if ed(|e| e.tab == 0 && e.query.is_empty()).unwrap_or(false) {
                build_rows();
            }
            // pruebas: MCST_RTF_HOVER=<slug> baja hasta ese mod y enseña su descripción
            if let Some(m) = std::env::var("MCST_RTF_HOVER").ok().and_then(|m| worldgen::get(&m)) {
                if let Some(i) = ed(|e| e.refs.iter().position(|f| matches!(f, Ref::Mod(s) if *s == m.slug))).flatten() {
                    g().set_desc(s((m.desc)()));
                    slint::Timer::single_shot(Duration::from_secs(2), move || g().set_scroll(-28.0 * i.saturating_sub(6) as f32));
                }
            }
        },
    );
    if !preview {
        r.set_busy(false);
        r.set_can_create(true);
        r.set_status(s(""));
        return;
    }
    ALIVE.store(gen, Ordering::SeqCst);
    WORKERS.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || worker(dir, gen, rx));
}

fn editor_state(e: &Ed) -> Value {
    json!({"base": e.base, "values": e.values, "mode": e.mode, "zoom": e.zoom, "x": e.cx, "z": e.cz})
}

/// Un mundo a medias por servidor y tipo, y uno por cada mundo guardado que se esté cambiando.
fn state_key(kind: Kind, orig: Option<&str>) -> String {
    match (orig, kind) {
        (Some(w), _) => format!("world:{w}"),
        (None, Kind::Rtf) => "new".into(),
        (None, Kind::Epic) => "epic".into(),
    }
}

fn read_states(dir: &Path) -> Map<String, Value> {
    let v: Value = fs::read_to_string(dir.join(STATE_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    if v.get("base").is_some() {
        // hasta la 4.10 solo guardaba los ajustes del terreno del último
        return Map::from_iter([("new".to_string(), v)]);
    }
    v.as_object().cloned().unwrap_or_default()
}

/// Guarda lo que hay a medias (solo si cambió), o lo olvida si ya es un mundo guardado.
fn save_state(e: &mut Ed) {
    let mut v = editor_state(e);
    let more = json!({
        "name": e.name, "seed": e.seed_text, "structures": e.gen_structures, "mods": e.want, "spacing": e.spacing,
        "spawn": e.spawn.map(|(x, z)| json!([x, z])), "pregen": e.pregen, "shape": e.shape.id(), "caves": e.caves,
    });
    if let (Some(v), Value::Object(more)) = (v.as_object_mut(), more) {
        v.extend(more);
    }
    let text = v.to_string();
    if !e.done && text == e.kept {
        return;
    }
    let mut all = read_states(&e.dir);
    // los de mundos que ya no están
    all.retain(|k, _| k.strip_prefix("world:").is_none_or(|w| worldgen::is_draft(&e.dir, w)));
    let key = state_key(e.kind, e.orig.as_deref());
    if e.done {
        all.remove(&key);
    } else {
        all.insert(key, v);
    }
    let f = e.dir.join(STATE_FILE);
    let tmp = f.with_extension("tmp");
    if fs::write(&tmp, serde_json::to_string_pretty(&all).unwrap_or_default()).and_then(|_| fs::rename(&tmp, &f)).is_ok() {
        e.kept = text;
    }
}

fn close_session() {
    ALIVE.store(0, Ordering::SeqCst);
    KEEP.with(|t| t.stop());
    if let Some(mut e) = ED.with(|x| x.borrow_mut().take()) {
        save_state(&mut e);
        // al soltar el canal, el hilo termina y la sesión se apaga y limpia sola
        drop(e);
    }
}

pub fn close() {
    close_session();
    let r = g();
    r.set_open(false);
    // soltar el mapa y las filas: la ventana vive lo que el programa
    r.set_has_map(false);
    r.set_map(slint::Image::default());
    r.set_rows(ModelRc::default());
    trim_memory();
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
            show_presets();
            r.set_ready(true);
            r.set_can_create(true);
            r.set_status(s(trf!("ReTerraForged {} listo", json_str(&h["rtf"]))));
            // pruebas: MCST_RTF_TAB=<n> abre esa página, MCST_RTF_MODE=<n> ese modo de mapa
            if let Some(t) = std::env::var("MCST_RTF_TAB").ok().and_then(|t| t.parse::<usize>().ok()) {
                ed(|e| e.tab = t);
                r.set_tab(t as i32);
            }
            if let Some(y) = std::env::var("MCST_RTF_SCROLL").ok().and_then(|t| t.parse::<f32>().ok()) {
                slint::Timer::single_shot(Duration::from_secs(4), move || g().set_scroll(-y));
            }
            if let Some(m) = std::env::var("MCST_RTF_MODE").ok().and_then(|t| t.parse::<usize>().ok()) {
                ed(|e| e.mode = m.min(MODES.len() - 1));
                r.set_mode(m as i32);
            }
            build_rows();
            render();
            // pruebas: MCST_RTF_MOD=<slug,slug> marca esos mods una vez arrancada la vista previa; MCST_RTF_SAVE guarda el mundo
            if let Ok(list) = std::env::var("MCST_RTF_MOD") {
                std::env::remove_var("MCST_RTF_MOD");
                ed(|e| {
                    for m in list.split(',').filter(|m| worldgen::get(m).is_some()) {
                        if !e.want.contains(m) {
                            worldgen::flip(&mut e.want, m);
                        }
                    }
                });
                apply_preview();
            } else if let Ok(name) = std::env::var("MCST_RTF_PRESET") {
                std::env::remove_var("MCST_RTF_PRESET");
                store_preset(&name);
            } else if std::env::var("MCST_RTF_SAVE").is_ok() {
                std::env::remove_var("MCST_RTF_SAVE");
                save_world();
            } else {
                // los mods de biomas del mundo pueden no estar activos: los cambió otro mundo
                apply_preview();
            }
        }
        Ev::Reply(id, res) => {
            if let Some(cb) = ed(|e| e.calls.remove(&id)).flatten() {
                cb(res);
            }
        }
    }
}

const SEEDS_KEPT: usize = 50;

fn remember_seed(e: &mut Ed) {
    e.typing_seed = false;
    if e.seed_text.is_empty() || e.seeds.last() == Some(&e.seed_text) {
        return;
    }
    e.seeds.push(e.seed_text.clone());
    if e.seeds.len() > SEEDS_KEPT {
        e.seeds.remove(0);
    }
}

fn put_seed(e: &mut Ed, text: String) {
    if let Some(n) = parse_seed(&text) {
        e.seed = n;
    }
    e.seed_text = text;
    e.typing_seed = false;
}

fn show_seed() {
    if let Some((t, back)) = ed(|e| (e.seed_text.clone(), !e.seeds.is_empty())) {
        g().set_seed(s(t));
        g().set_seed_can_back(back);
    }
}

/// Uno guardado por el usuario: los ajustes que esta versión del mod conozca, sobre los de «Predeterminado».
fn my_preset(def: &Map<String, Value>, saved: presets::Mine) -> PresetInfo {
    let mut values = def.clone();
    values.extend(saved.values.into_iter().filter(|(k, _)| def.contains_key(k)));
    PresetInfo { id: format!("{}{}", presets::MINE, saved.name), name: trf!("Mío · {}", saved.name), values, seed: saved.seed }
}

/// Lista de presets y el elegido, en el selector.
fn show_presets() {
    let Some((names, idx, mine)) = ed(|e| {
        let idx = e.presets.iter().position(|p| p.id == e.base).unwrap_or(0);
        (e.presets.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), idx, e.base.starts_with(presets::MINE))
    }) else {
        return;
    };
    let r = g();
    r.set_presets(strings(names));
    r.set_preset(idx as i32);
    r.set_preset_mine(mine);
}

/// «Guardar preset»: los ajustes del terreno tal como están, con el nombre que elija el usuario.
fn save_preset() {
    let Some(current) = ed(|e| e.base.strip_prefix(presets::MINE).unwrap_or("").to_string()) else { return };
    let def = current.clone();
    ask(tr("Guardar preset"), tr("Nombre del preset. Guarda los ajustes del terreno y la semilla, y te sale en todos tus servidores."), &def, move |name| {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        if name != current && presets::mine().iter().any(|p| p.name == name) {
            let n = name.clone();
            confirm(&trf!("Ya tienes un preset llamado «{}». ¿Cambiarlo por este?", name), tr("Cambiarlo"), move || store_preset(&n));
        } else {
            store_preset(&name);
        }
    });
}

fn store_preset(name: &str) {
    let res = ed(|e| -> Res<()> {
        presets::set_mine(name, Some((&e.values, &e.seed_text)))?;
        let id = format!("{}{name}", presets::MINE);
        let p = PresetInfo { id: id.clone(), name: trf!("Mío · {}", name), values: e.values.clone(), seed: Some(e.seed_text.clone()) };
        match e.presets.iter().position(|p| p.id == id) {
            Some(i) => e.presets[i] = p,
            None => {
                let at = e.presets.iter().take_while(|p| p.id.starts_with(presets::MINE)).count();
                e.presets.insert(at, p);
            }
        }
        e.base = id;
        e.base_values = e.values.clone();
        Ok(())
    });
    match res {
        Some(Err(e)) => error(&e),
        Some(Ok(())) => {
            show_presets();
            build_rows();
            g().set_status(s(trf!("Preset «{}» guardado", name)));
        }
        None => {}
    }
}

/// Borra el preset propio elegido; los ajustes puestos se quedan como están.
fn delete_preset() {
    let Some(name) = ed(|e| e.base.strip_prefix(presets::MINE).map(|n| n.to_string())).flatten() else { return };
    confirm(&trf!("¿Borrar tu preset «{}»?", name), tr("Borrar"), move || {
        if let Err(e) = presets::set_mine(&name, None) {
            error(&e);
            return;
        }
        ed(|e| {
            let id = format!("{}{name}", presets::MINE);
            e.presets.retain(|p| p.id != id);
            e.base = "default".into();
            e.base_values = e.presets.iter().find(|p| p.id == "default").map(|p| p.values.clone()).unwrap_or_default();
        });
        show_presets();
        build_rows();
    });
}

fn ready(e: &mut Ed, h: &Value) {
    e.ready = true;
    e.presets = h["presets"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| PresetInfo { id: json_str(&p["id"]), name: text(&json_str(&p["name"])), values: p["values"].as_object().cloned().unwrap_or_default(), seed: None })
        .collect();
    if let Some(def) = e.presets.iter().find(|p| p.id == "default").map(|p| p.values.clone()) {
        // los propios, detrás de los modernos del mod y delante de los antiguos de TerraForged
        let at = e.presets.iter().position(|p| p.id == "beautiful").unwrap_or(e.presets.len());
        let own = presets::ALL.iter().map(|o| {
            let mut values = def.clone();
            // una versión vieja del mod puede no tener todos los ajustes
            values.extend(o.values().filter(|(k, _)| def.contains_key(*k)).map(|(k, v)| (k.to_string(), v)));
            PresetInfo { id: o.id.into(), name: (o.name)().into(), values, seed: None }
        });
        e.presets.splice(at..at, own);
        let mine: Vec<PresetInfo> = presets::mine().into_iter().map(|p| my_preset(&def, p)).collect();
        e.presets.splice(0..0, mine);
    }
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

/// El preset del mod del que parte (los propios salen de «default»).
fn base_of(id: &str) -> &str {
    if id.starts_with(presets::PREFIX) || id.starts_with(presets::MINE) {
        "default"
    } else {
        id
    }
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
            "op": "render", "base": base_of(&e.base), "values": e.values, "seed": e.seed,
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
    let r = g();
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
        rgba: bytes[..n * n * 4].to_vec(),
    };
    let auto = h["spawn"][0].as_i64().zip(h["spawn"][1].as_i64()).map(|(x, z)| (x as i32, z as i32));
    let moved = ed(|e| {
        e.map = Some(m);
        std::mem::replace(&mut e.auto_spawn, auto) != auto && e.spawn.is_none() && e.pregen > 0
    });
    paint_map();
    if moved == Some(true) {
        refresh_general();
    }
    // pruebas: MCST_RTF_MENU fija un punto de aparición y abre el menú del mapa
    if std::env::var("MCST_RTF_MENU").is_ok() {
        std::env::remove_var("MCST_RTF_MENU");
        set_spawn(ed(|e| point(e, 380.0, 330.0).map(|p| (p.0, p.1))).flatten());
        g().set_menu_x(1000.0);
        g().set_menu_y(300.0);
        map_menu(170.0, 200.0);
    }
    let land = h["land"].as_f64().unwrap_or(0.0) * 100.0;
    let mountains = h["mountains"].as_f64().unwrap_or(0.0) * 100.0;
    r.set_status(s(trf!("Listo en {} ms · tierra {}% · montañas {}% de la tierra", h["ms"].as_i64().unwrap_or(0), land.round(), mountains.round())));
}

/// Dónde se aparece: lo elegido o, si se va a pregenerar, lo que propone el mapa (así la zona dibujada es la de verdad).
fn spawn_of(e: &Ed) -> Option<(i32, i32)> {
    e.spawn.or(if e.pregen > 0 { e.auto_spawn } else { None })
}

/// Radio y forma de la pregeneración.
fn set_zone(radius: u32, shape: Option<Shape>) {
    let far = ed(|e| {
        let first = e.pregen == 0 && radius > 0;
        e.pregen = radius;
        e.shape = shape.unwrap_or(e.shape);
        // la primera vez, que la zona no quede fuera del mapa
        let (m, (x, z)) = (e.map.as_ref()?, spawn_of(e)?);
        let half = m.size as i32 / 2 * m.zoom;
        if first && (x - m.x).abs().max((z - m.z).abs()) as i64 + radius as i64 > half as i64 {
            (e.cx, e.cz) = (x, z);
            return Some(());
        }
        None
    })
    .flatten();
    refresh_general();
    paint_map();
    if far.is_some() {
        render();
    }
}

/// El mapa con la zona que se pregenerará en rojo, a escala.
fn paint_map() {
    let img = ed(|e| {
        let m = e.map.as_ref()?;
        let mut px = m.rgba.clone();
        if let Some((sx, sz)) = spawn_of(e).filter(|_| e.pregen > 0) {
            let half = m.size as i32 / 2;
            let inside = |ix: i32, iz: i32| {
                let (x, z) = (m.x as i64 + ((ix - half) as i64) * m.zoom as i64, m.z as i64 + ((iz - half) as i64) * m.zoom as i64);
                e.shape.contains((x - sx as i64) as f64, (z - sz as i64) as f64, e.pregen as f64)
            };
            for iz in 0..m.size as i32 {
                for ix in 0..m.size as i32 {
                    if !inside(ix, iz) {
                        continue;
                    }
                    let edge = !inside(ix - 1, iz) || !inside(ix + 1, iz) || !inside(ix, iz - 1) || !inside(ix, iz + 1);
                    let k = if edge { 0.75 } else { 0.14 };
                    let i = (iz as usize * m.size + ix as usize) * 4;
                    for (c, red) in [235.0, 30.0, 30.0].into_iter().enumerate() {
                        px[i + c] = (px[i + c] as f32 * (1.0 - k) + red * k) as u8;
                    }
                }
            }
        }
        Some(slint::Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&px, m.size as u32, m.size as u32)))
    })
    .flatten();
    if let Some(img) = img {
        g().set_map(img);
    }
    show_spawn();
}

/// Marca del punto de aparición sobre el mapa.
fn show_spawn() {
    let at = ed(|e| {
        let (m, (x, z)) = (e.map.as_ref()?, spawn_of(e)?);
        let px = |v: i32, c: i32| ((v - c) as f32 / m.zoom as f32 + m.size as f32 / 2.0) * MAP_PX / m.size as f32;
        Some((px(x, m.x), px(z, m.z)))
    })
    .flatten();
    let r = g();
    r.set_has_spawn(at.is_some());
    if let Some((x, y)) = at {
        r.set_spawn_x(x);
        r.set_spawn_y(y);
    }
}

fn set_spawn(at: Option<(i32, i32)>) {
    ed(|e| e.spawn = at);
    paint_map();
    refresh_general();
}

/// Clic derecho en el mapa.
fn map_menu(x: f32, y: f32) {
    let Some((bx, bz, _)) = ed(|e| point(e, x, y)).flatten() else { return };
    // elegir otro punto sustituye al anterior
    let items = vec![act(tr("Aparecer aquí"), "world", move || set_spawn(Some((bx, bz))))];
    let (u, r) = (ui(), g());
    u.set_menu_x(r.get_menu_x());
    u.set_menu_y(r.get_menu_y());
    menu(items);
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

/// 16129 → «16 129», igual en todos los idiomas.
fn thousands(n: u64) -> String {
    let t = n.to_string();
    let mut out = String::new();
    for (i, c) in t.chars().enumerate() {
        if i > 0 && (t.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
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
    let mut r = row(1, tr("Separación universal de estructuras").into());
    r.value = e.spacing as f32;
    (r.min, r.max, r.step) = (0.25, 4.0, 0.05);
    r.text = s(format!("×{:.2}", e.spacing));
    r.changed = (e.spacing - 1.0).abs() > 0.001;
    r.desc = s(tr("Afecta a todas por igual, también a las de los mods: ×1 es lo normal, ×2 las separa el doble y ×0.50 pone el doble de juntas. Clic derecho: volver a ×1."));
    push(r, Ref::Spacing);
    push(row(0, tr("Mods complementarios").into()), Ref::None);
    let Some(avail) = &e.avail else {
        push(row(6, tr("Buscando mods para tu versión…").into()), Ref::None);
        return;
    };
    for m in worldgen::MODS.iter().filter(|m| avail.contains(m.slug) && (e.kind == Kind::Rtf || m.epic)) {
        let blocked = if m.slug == "c2me-ocl" { e.gpu_block } else { None };
        let (want, have) = (e.want.contains(m.slug) && blocked.is_none(), worldgen::active(m, &e.dir));
        let mut r = row(2, m.name.to_string());
        r.value = if want { 1.0 } else { 0.0 };
        r.enabled = blocked.is_none();
        r.link = true;
        let java = e.gpu_java.filter(|_| m.slug == "c2me-ocl" && blocked.is_none()).map(|p| p.label());
        r.text = s(match (blocked, want, have) {
            (None, true, _) if java.is_some() => trf!("se instala al crear el mundo, con {} 25", java.unwrap_or_default()),
            (None, false, false) if java.is_some() => trf!("también instala {} 25", java.unwrap_or_default()),
            (b, w, h) => match (b, w, h) {
            (Some(why), ..) => why,
            (_, true, true) => tr("instalado"),
            (_, true, false) => tr("se instala al crear el mundo"),
            (_, false, true) => tr("se quita al crear el mundo"),
            _ => "",
            }
            .to_string(),
        });
        r.desc = s((m.desc)());
        push(r, Ref::Mod(m.slug));
    }
    push(
        row(
            6,
            if e.preview {
                tr("Los de biomas de la superficie se instalan al momento y reinician el mapa para que los veas. Con cualquiera de Stardust Labs, tus jugadores reciben por modSyncer su resource pack Sparkles, opcional.")
            } else {
                tr("Se instalan al crear el mundo. Con cualquiera de Stardust Labs, tus jugadores reciben por modSyncer su resource pack Sparkles, opcional.")
            }
            .into(),
        ),
        Ref::None,
    );
    if !e.preview && e.want.contains(crate::fallen::SLUG) {
        push(row(0, tr("Cuevas").into()), Ref::None);
        for i in 0..2 {
            push(cave_row(e, i), Ref::Cave(i));
        }
    }
    push(row(0, tr("Pregenerar el terreno").into()), Ref::None);
    let mut r = row(7, tr("Radio").into());
    r.text = s(if e.pregen > 0 { e.pregen.to_string() } else { String::new() });
    r.note = s(if e.pregen > 0 { trf!("bloques  ({} chunks)", thousands(e.shape.chunks(e.pregen))) } else { tr("bloques  (vacío: no pregenerar)").into() });
    r.desc = s(tr("Con Chunky: al encender el servidor genera todos los chunks de esa zona, antes de que entre nadie. Así nadie nota tirones al explorar. Se puede pausar con «chunky pause» y sigue sola tras reiniciar."));
    push(r, Ref::Pregen);
    let mut r = row(3, tr("Forma del radio").into());
    r.options = strings(Shape::ALL.iter().map(|f| f.name().to_string()));
    r.index = e.shape as i32;
    r.desc = s(tr("La zona sale en rojo en el mapa, a escala. Con el mismo radio, el círculo tiene un 21 % menos de chunks que el cuadrado y el rombo, la mitad."));
    push(r, Ref::Shape);
    push(
        row(6, tr("Consejo: pregenera con el servidor vacío. Con 3000 bloques de radio son unos 140 000 chunks; en un procesador de 8 núcleos tarda del orden de una hora.").into()),
        Ref::None,
    );
    if e.preview {
        let l = match spawn_of(e) {
            Some((x, z)) if e.spawn.is_none() => trf!("Punto de aparición: X {}  Z {} (automático). Clic derecho en el mapa para elegir otro.", x, z),
            Some((x, z)) => trf!("Punto de aparición: X {}  Z {}. La pregeneración se centra ahí.", x, z),
            None => tr("Clic derecho en el mapa para elegir dónde aparecen los jugadores; la pregeneración se centra ahí.").into(),
        };
        push(row(6, l), Ref::None);
    }
}

/// Los dos interruptores de Fallen Cities: menos cuevas y cavernas de cristal.
fn cave_row(e: &Ed, i: usize) -> RtfRow {
    let (label, desc) = [
        (tr("Menos cuevas"), tr("Fallen Cities: el subsuelo queda casi macizo, con muy pocas entradas y unas pocas cuevas largas y profundas, pero estrechas. Las menas siguen saliendo. Se puede combinar con las cavernas de cristal.")),
        (tr("Cavernas de cristal gigantes"), tr("Fallen Cities: cavernas enormes bajo tierra, con lagos de lava, cristales gigantes de amatista y cuarzo y vetas de menas. Se puede combinar con «Menos cuevas».")),
    ][i];
    let on = e.caves[i];
    let mut r = row(2, label.into());
    r.value = if on { 1.0 } else { 0.0 };
    r.text = s(if on { tr("Sí") } else { tr("No") });
    r.changed = on;
    r.desc = s(desc);
    r
}

/// La página «Cuevas» de ReTerraForged.
const CAVES_PAGE: &str = "reterraforged.gui.tab.caves";

/// Las filas de la página abierta (o de lo buscado) y a qué corresponde cada una.
fn page_rows(e: &Ed) -> (Vec<RtfRow>, Vec<Ref>) {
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
        if e.want.contains(crate::fallen::SLUG) {
            for i in 0..2 {
                let r = cave_row(e, i);
                if r.label.to_lowercase().contains(&q) || tr("Cuevas").to_lowercase().contains(&q) {
                    rows.insert(i.min(rows.len()), r);
                    refs.insert(i.min(refs.len()), Ref::Cave(i));
                }
            }
        }
        if rows.is_empty() {
            rows.push(row(6, tr("Ningún ajuste coincide.").into()));
            refs.push(Ref::None);
        }
    } else if e.tab == 0 {
        general_rows(e, &mut rows, &mut refs);
    } else if let Some(p) = sc.pages.get(e.tab - 1) {
        // las de Fallen Cities, las primeras
        if p.key == CAVES_PAGE && e.want.contains(crate::fallen::SLUG) {
            rows.push(row(0, "Fallen Cities".into()));
            refs.push(Ref::None);
            for i in 0..2 {
                rows.push(cave_row(e, i));
                refs.push(Ref::Cave(i));
            }
        }
        if !e.ready {
            rows.push(row(6, tr("Cargando los ajustes del preset…").into()));
            refs.push(Ref::None);
        }
        for (ii, it) in p.items.iter().enumerate().filter(|_| e.ready) {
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
    (rows, refs)
}

fn build_rows() {
    let marks = ed(|e| {
        let (rows, refs) = page_rows(e);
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
        v.push(changed || (p.key == CAVES_PAGE && e.caves != [false; 2] && e.want.contains(crate::fallen::SLUG)));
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
            Ref::Cave(k) => cave_row(e, k),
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
            Ref::Spacing => {
                e.spacing = ((v as f64 / 0.05).round() * 0.05).clamp(0.25, 4.0);
                Some(false)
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
    if let Some(Ref::Shape) = ed(|e| e.refs.get(i).cloned()).flatten() {
        let r = ed(|e| e.pregen).unwrap_or(0);
        set_zone(r, Shape::ALL.get(idx.max(0) as usize).copied());
        return;
    }
    let redraw = ed(|e| {
        let f = e.refs.get(i).cloned()?;
        match f {
            Ref::Item(pi, ii) => {
                let it = &schema().pages[pi].items[ii];
                let v = enum_values(e, it).get(idx as usize).cloned()?;
                e.values.insert(it.path.clone(), json!(v));
                Some(true)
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
        Ref::Cave(k) => {
            ed(|e| e.caves[k] = !e.caves[k]);
            refresh_row(i);
        }
        Ref::Mod(m) => {
            if ed(|e| e.installing).unwrap_or(true) {
                g().set_status(s(tr("Espera: todavía se están instalando los mods.")));
                return;
            }
            if m == "c2me-ocl" && ed(|e| e.gpu_block.is_some()).unwrap_or(true) {
                return;
            }
            let flip = move || {
                ed(|e| worldgen::flip(&mut e.want, m));
                refresh_general();
                apply_preview();
            };
            match ed(|e| e.gpu_java.filter(|_| m == "c2me-ocl" && !e.want.contains(m))).flatten() {
                Some(p) => {
                    let text = trf!("C2ME OpenCL necesita Java 25. Al crear el mundo se instalará {} 25 y este servidor pasará a usarla. Tu Java actual no se borra.", p.label());
                    dialog("C2ME OpenCL", &text, &[tr("Activar"), tr("Cancelar")], -1, None, move |b, _| {
                        if b == 0 {
                            flip();
                        }
                    });
                }
                None => flip(),
            }
        }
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
            Ref::Spacing => {
                e.spacing = 1.0;
                Some(false)
            }
            Ref::Cave(k) => {
                e.caves[k] = false;
                Some(false)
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

/// Los mods que cambian el mapa se ponen o quitan ya, y la vista previa se reinicia para cargarlos.
fn apply_preview() {
    let Some((dir, gen, want, preview)) = ed(|e| (e.dir.clone(), e.gen, e.want.clone(), e.preview)) else { return };
    if !preview || worldgen::MODS.iter().all(|m| !m.preview || worldgen::active(m, &dir) == want.contains(m.slug)) {
        return;
    }
    let r = g();
    ed(|e| e.installing = true);
    r.set_busy(true);
    r.set_can_create(false);
    r.set_status(s(tr("Instalando y activando mods…")));
    bg(
        move || worldgen::apply(&dir, &want, |m| m.preview),
        move |bad: Vec<String>| {
            // si el editor se cerró o se abrió otro mientras tanto, no hay nada que reiniciar
            if ed(|e| e.gen) == Some(gen) {
                ed(|e| {
                    e.installing = false;
                    e.ready = false;
                    e.rendering = false;
                    e.pending = false;
                    // lo que estuviera dibujando ya no vale
                    e.calls.clear();
                    let dir = e.dir.clone();
                    e.want.retain(|w| worldgen::get(w).is_none_or(|m| !m.preview || worldgen::active(m, &dir)));
                    let _ = e.tx.send(Job::Restart);
                });
                let r = g();
                r.set_ready(false);
                r.set_busy(true);
                let m = tr("Mods cambiados. Reiniciando la vista previa para cargarlos…");
                r.set_status(s(m));
                r.set_map_msg(s(m));
                refresh_general();
            }
            if !bad.is_empty() {
                error(&trf!("No pude instalar los mods: {}", bad.join("\n")));
            }
        },
    );
}

/// Pone al día la página «Mundo nuevo» sin mover el scroll.
fn refresh_general() {
    if ed(|e| e.tab == 0 && e.query.is_empty()).unwrap_or(false) {
        // con Epic Terrain, la sección de cuevas aparece y desaparece con Fallen Cities
        let grew = ed(|e| {
            let (mut rows, mut refs) = (Vec::new(), Vec::new());
            general_rows(e, &mut rows, &mut refs);
            rows.len() != e.refs.len()
        });
        if grew.unwrap_or(false) {
            build_rows();
            return;
        }
        for i in 0..ed(|e| e.refs.len()).unwrap_or(0) {
            refresh_row(i);
        }
    }
}

// ───────────────────────────── ReTerraForged en «Mundo nuevo» ─────────────────────────────

/// Valor con el que sale en la lista de tipos de mundo (no es un level-type).
pub const WORLD_TYPE: &str = "mcst:reterraforged";
pub const EPIC_TYPE: &str = "mcst:epicterrain";

#[derive(Clone)]
struct Asset {
    name: String,
    url: String,
    sha256: String,
}

/// Una versión publicada: el jar para este servidor y el datapack con el preset por defecto.
#[derive(Clone)]
struct Release {
    ver: String,
    jar: Asset,
    preset: Option<Asset>,
}

thread_local! {
    /// Versiones que ofrece el diálogo (None: la que ya está instalada, sin conexión para comprobar más).
    static OFFER: RefCell<Vec<Option<Release>>> = const { RefCell::new(Vec::new()) };
    static KEEP: slint::Timer = slint::Timer::default();
    /// La elegida, de camino al editor.
    static RELEASE: RefCell<Option<Release>> = const { RefCell::new(None) };
}

/// 1: con editor y vista previa; 2: solo con el preset por defecto; 0: no hay ReTerraForged para este servidor.
pub fn offered(dir: &Path) -> i32 {
    let sv = crate::server::of(dir);
    let mc = sv.meta().get("mc").cloned().unwrap_or_default();
    match sv.loader() {
        Loader::NeoForge if mc == "1.21.1" => 1,
        Loader::NeoForge | Loader::Fabric if cmp_ver(&mc, "1.21.1").is_ge() => 2,
        _ => 0,
    }
}

/// Epic Terrain es un datapack, pero necesita un mod que arregla los lagos: solo con loader de mods.
pub fn epic_offered(dir: &Path) -> bool {
    let sv = crate::server::of(dir);
    let mc = sv.meta().get("mc").cloned().unwrap_or_default();
    matches!(sv.loader(), Loader::NeoForge | Loader::Fabric) && cmp_ver(&mc, "1.20").is_ge() && cmp_ver(&mc, "1.21.8").is_le()
}

/// Todas las versiones del repositorio para ese loader y Minecraft, la más nueva primero.
fn releases(mc: &str, loader: &str) -> Res<Vec<Release>> {
    static ALL: Mutex<Vec<(String, Vec<Asset>)>> = Mutex::new(Vec::new());
    let mut all = ALL.lock().unwrap();
    if all.is_empty() {
        let mut got = Vec::new();
        for page in 1..=10 {
            let v = get_json(&format!("https://api.github.com/repos/{REPO}/releases?per_page=100&page={page}"))?;
            let a = v.as_array().cloned().unwrap_or_default();
            for r in &a {
                let assets = r["assets"].as_array().into_iter().flatten();
                got.push((
                    json_str(&r["tag_name"]),
                    assets
                        .map(|x| Asset {
                            name: json_str(&x["name"]),
                            url: json_str(&x["browser_download_url"]),
                            sha256: json_str(&x["digest"]).trim_start_matches("sha256:").to_string(),
                        })
                        .collect(),
                ));
            }
            if a.len() < 100 {
                break;
            }
        }
        *all = got;
    }
    let mut out: Vec<Release> = all
        .iter()
        .filter_map(|(tag, assets)| {
            let ver = tag.strip_prefix('v').unwrap_or(tag).strip_suffix(&format!("-{mc}"))?;
            let jar = assets.iter().find(|a| a.name.ends_with(&format!("-{loader}-{mc}.jar")))?;
            let preset = assets.iter().find(|a| a.name.starts_with("reterraforged-preset") && a.name.ends_with(".zip"));
            Some(Release { ver: ver.to_string(), jar: jar.clone(), preset: preset.cloned() })
        })
        .collect();
    out.sort_by(|a, b| cmp_ver(&b.ver, &a.ver));
    Ok(out)
}

/// Prepara la lista de versiones del diálogo «Mundo nuevo».
pub fn load_versions(dir: PathBuf) {
    OFFER.with(|o| o.borrow_mut().clear());
    let u = ui();
    u.set_nw_rtf_vers(strings(vec![tr("Buscando versiones…").to_string()]));
    u.set_nw_rtf_ver(0);
    let sv = crate::server::of(&dir);
    let (mc, loader) = (sv.meta().get("mc").cloned().unwrap_or_default(), sv.loader().id().to_lowercase());
    let asked = dir.clone();
    bg(
        move || releases(&mc, &loader),
        move |res: Res<Vec<Release>>| {
            if cur_dir().as_ref() != Some(&asked) {
                return;
            }
            let have = rtf_jar(&asked).map(|p| crate::pack::plain_name(&p));
            let mut offer: Vec<(String, Option<Release>)> = Vec::new();
            let mut pick = 0;
            let u = ui();
            match res {
                Ok(v) => {
                    for (i, r) in v.into_iter().enumerate() {
                        let mut l = r.ver.clone();
                        if i == 0 {
                            l = format!("{l}  ·  {}", tr("la más nueva"));
                        }
                        if have.as_deref() == Some(r.jar.name.as_str()) {
                            l = format!("{l}  ·  {}", tr("instalada"));
                            pick = i;
                        }
                        offer.push((l, Some(r)));
                    }
                }
                Err(e) => {
                    if have.is_none() {
                        u.set_nw_rtf_note(s(trf!("No pude consultar las versiones en GitHub: {}", e)));
                    }
                }
            }
            if offer.is_empty() {
                match have {
                    Some(n) => offer.push((n, None)),
                    None => {
                        u.set_nw_rtf_vers(strings(vec![tr("Ninguna para este servidor").to_string()]));
                        return;
                    }
                }
            }
            u.set_nw_rtf_vers(strings(offer.iter().map(|o| o.0.clone())));
            u.set_nw_rtf_ver(pick as i32);
            OFFER.with(|o| *o.borrow_mut() = offer.into_iter().map(|o| o.1).collect());
            // pruebas: MCST_RTF_NEW=<n> pulsa «Crear» con la versión n de la lista
            if let Some(n) = std::env::var("MCST_RTF_NEW").ok().and_then(|n| n.parse().ok()) {
                std::env::remove_var("MCST_RTF_NEW");
                u.set_nw_rtf_ver(n);
                from_dialog(asked, u.get_nw_name().to_string(), Kind::Rtf);
            }
        },
    );
}

fn fetch(a: &Asset, to: &Path) -> Res<()> {
    download(&a.url, to, &a.name)?;
    if !a.sha256.is_empty() {
        verify(to, "SHA-256", &a.sha256)?;
    }
    Ok(())
}

/// Deja instalada justo esa versión (quita las otras) y lo que necesite.
fn install_release(dir: &Path, rel: &Release) -> Res<()> {
    let mods = mods_dir(dir);
    let sv = crate::server::of(dir);
    let to = mods.join(&rel.jar.name);
    if !to.exists() {
        if sv.running() {
            return err(tr("Apaga el servidor antes de instalar o cambiar ReTerraForged."));
        }
        let tmp = dir.join(".mcst-downloads");
        fs::create_dir_all(&tmp).ctx(tr("no pude crear la carpeta"))?;
        let f = tmp.join(&rel.jar.name);
        fetch(&rel.jar, &f)?;
        let rep = crate::pack::import(dir, vec![f.clone()], false)?;
        let _ = fs::remove_file(&f);
        if let Some(e) = rep.failed.first() {
            return Err(e.clone());
        }
        worldgen::rename_mod(dir, "reterraforged", true)?;
        crate::pack::record_source(&mods, &rel.jar.name, &rel.jar.url);
    }
    for e in fs::read_dir(&mods).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n != rel.jar.name && worldgen::is_mod(&n, "reterraforged") && (n.ends_with(".jar") || n.ends_with(".jar.disabled")) {
            fs::remove_file(e.path()).map_err(|e| format!("{n}: {e}"))?;
        }
    }
    if sv.loader() == Loader::Fabric {
        let mc = sv.meta().get("mc").cloned().unwrap_or_default();
        worldgen::install_modrinth(dir, &mc, &["fabric-api"])?;
    }
    Ok(())
}

/// «Configurar» en «Mundo nuevo»: instala la versión elegida de ReTerraForged y abre el editor. Epic Terrain lo abre sin más.
pub fn from_dialog(dir: PathBuf, name: String, kind: Kind) {
    let u = ui();
    let from = (name, u.get_nw_seed().trim().to_string(), u.get_nw_structures());
    if kind == Kind::Epic {
        u.set_nw_open(false);
        open_with(kind, Some(from), None);
        return;
    }
    let Some(rel) = OFFER.with(|o| o.borrow().get(u.get_nw_rtf_ver().max(0) as usize).cloned()) else {
        error(tr("Todavía no hay ninguna versión de ReTerraForged que instalar."));
        return;
    };
    if offered(&dir) != 1 && rel.as_ref().is_none_or(|r| r.preset.is_none()) {
        error(tr("No encuentro el preset de esta versión: hace falta conexión con GitHub."));
        return;
    }
    u.set_nw_open(false);
    let rel2 = rel.clone();
    task(
        tr("Instalando ReTerraForged"),
        move || {
            if let Some(rel) = rel {
                install_release(&dir, &rel)?;
            }
            Ok(String::new())
        },
        move |ok| {
            if ok {
                RELEASE.with(|r| *r.borrow_mut() = rel2);
                open_with(kind, Some(from), None);
            }
        },
    );
}

// ───────────────────────────── guardar el mundo ─────────────────────────────

/// Los ajustes por estructura del preset, con el multiplicador general encima (las demás lo reciben por datapack).
fn export_values(e: &Ed) -> Map<String, Value> {
    let mut v = e.values.clone();
    if let Some(all) = v.get_mut("structures").and_then(|s| s.as_object_mut()) {
        for st in all.values_mut() {
            if let (Some(a), Some(b)) = (st["spacing"].as_i64(), st["separation"].as_i64()) {
                let (sp, se) = worldgen::scale(a, b, e.spacing);
                st["spacing"] = json!(sp);
                st["separation"] = json!(se);
            }
        }
    }
    v
}

/// «Guardar mundo»: deja el mundo preparado en la lista de Mundos. Se genera después, desde allí.
fn save_world() {
    let Some((dir, name, ready, preview, orig)) = ed(|e| (e.dir.clone(), safe_name(&e.name), e.ready, e.preview, e.orig.clone())) else { return };
    if preview && !ready {
        error(tr("Espera a que arranque la vista previa: es la que exporta el preset."));
        return;
    }
    if name.is_empty() {
        error(tr("Escribe el nombre de la carpeta del mundo."));
        return;
    }
    let to = dir.join(&name);
    if orig.as_deref() != Some(name.as_str()) && to.exists() {
        error(&trf!("Ya hay un mundo llamado «{}».", name));
        return;
    }
    // cambiar el nombre de uno guardado mueve su carpeta
    if let Some(o) = orig.filter(|o| *o != name && worldgen::is_draft(&dir, o)) {
        if let Err(e) = fs::rename(dir.join(o), &to) {
            error(&e.to_string());
            return;
        }
        ed(|e| e.orig = Some(name.clone()));
    }
    let r = g();
    r.set_busy(true);
    r.set_can_create(false);
    r.set_status(s(tr("Guardando el mundo…")));
    if preview {
        let req = ed(|e| {
            let out = e.dir.join(&name).join("datapacks").join("reterraforged-preset-1.zip");
            json!({"op": "export", "base": base_of(&e.base), "values": export_values(e), "name": preset_name(e), "out": out.display().to_string()})
        });
        call(req.unwrap(), move |res| match res {
            Ok(_) => saved(&name),
            Err(e) => not_saved(&trf!("No pude exportar el preset: {}", e)),
        });
        return;
    }
    let preset = ed(|e| e.release.as_ref().and_then(|r| r.preset.clone())).flatten();
    bg(
        move || -> Res<()> {
            let Some(p) = preset else { return Ok(()) };
            let to = to.join("datapacks");
            fs::create_dir_all(&to).ctx(tr("no pude crear la carpeta"))?;
            fetch(&p, &to.join(&p.name))
        },
        move |res: Res<()>| match res {
            Ok(()) => saved(&name),
            Err(e) => not_saved(&e),
        },
    );
}

fn preset_name(e: &Ed) -> String {
    if e.kind == Kind::Epic {
        return "Epic Terrain".into();
    }
    e.presets.iter().find(|p| p.id == e.base).map(|p| p.name.clone()).unwrap_or_else(|| "ReTerraForged".into())
}

fn not_saved(msg: &str) {
    g().set_busy(false);
    g().set_can_create(true);
    g().set_status(s(""));
    error(msg);
}

fn saved(name: &str) {
    let res = ed(|e| -> Res<()> {
        let seed_text = e.seed_text.clone();
        let d = Draft {
            kind: e.kind,
            seed: if seed_text.is_empty() { e.seed.to_string() } else { seed_text },
            structures: e.gen_structures,
            mods: e.want.clone(),
            spacing: e.spacing,
            pregen: e.pregen,
            shape: e.shape,
            spawn: spawn_of(e),
            preset_name: preset_name(e),
            caves: e.caves,
            editor: editor_state(e),
        };
        d.save(&e.dir, name)?;
        e.done = true;
        Ok(())
    });
    if let Some(Err(e)) = res {
        not_saved(&e);
        return;
    }
    close();
    crate::pages::load_worlds();
    crate::pages::pick_world(name);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(preview: bool, want: &[&str]) -> Ed {
        Ed {
            dir: std::env::temp_dir(),
            kind: Kind::Rtf,
            preview,
            orig: None,
            release: None,
            want: want.iter().map(|w| w.to_string()).collect(),
            avail: Some(want.iter().map(|w| w.to_string()).collect()),
            gpu_block: None,
            gpu_java: None,
            spacing: 1.0,
            spawn: None,
            gen: 0,
            tx: mpsc::channel().0,
            ready: false,
            presets: Vec::new(),
            base: String::new(),
            values: Map::new(),
            base_values: Map::new(),
            enums: HashMap::new(),
            structures: Vec::new(),
            tab: 0,
            rows: Rc::new(VecModel::default()),
            refs: Vec::new(),
            query: String::new(),
            mode: 0,
            zoom: 1,
            cx: 0,
            cz: 0,
            seed: 0,
            name: String::new(),
            gen_structures: true,
            pregen: 0,
            shape: Shape::Square,
            caves: [true, false],
            auto_spawn: None,
            seed_text: String::new(),
            seeds: Vec::new(),
            typing_seed: false,
            kept: String::new(),
            done: false,
            installing: false,
            map: None,
            rendering: false,
            pending: false,
            calls: HashMap::new(),
            next_call: 1,
        }
    }

    #[test]
    fn cave_switches_only_with_fallen_cities() {
        let caves = |e: &Ed| page_rows(e).1.iter().filter(|r| matches!(r, Ref::Cave(_))).count();
        let page = 1 + schema().pages.iter().position(|p| p.key == CAVES_PAGE).expect("ReTerraForged ya no tiene página de cuevas");
        for (want, n) in [(&["terralith"][..], 0), (&["terralith", crate::fallen::SLUG][..], 2)] {
            // sin mapa, en «Mundo nuevo»; con mapa, en la página de cuevas de ReTerraForged
            assert_eq!(caves(&editor(false, want)), n);
            let mut e = editor(true, want);
            assert_eq!(caves(&e), 0);
            assert_eq!(tab_marks(&e)[page], n > 0);
            e.tab = page;
            assert_eq!(caves(&e), n);
            e.query = "cristal".into();
            assert_eq!(caves(&e), n.min(1));
        }
    }

    /// Consulta GitHub: `cargo test release_list -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn release_list() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        for (mc, l) in [("1.21.1", "neoforge"), ("1.21.1", "fabric"), ("1.21.10", "fabric"), ("26.4", "neoforge")] {
            let v = releases(mc, l).unwrap();
            println!("{mc} {l}: {} versiones, {} … {}", v.len(), v[0].ver, v[v.len() - 1].ver);
            assert!(v.iter().all(|r| r.preset.is_some() && r.jar.name.contains(l)));
        }
    }
}
