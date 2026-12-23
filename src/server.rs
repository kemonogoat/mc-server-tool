//! Un servidor en marcha: proceso, consola (anillo de 5000 líneas), jugadores conectados, CPU/RAM y ping.

use crate::i18n::tr;
use crate::trf;
use crate::core::{self, Loader};
use crate::util::*;
use regex::Regex;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Off,
    Starting,
    Online,
    Stopping,
}

pub const MAX_LINES: usize = 5000;

/// Sube cada vez que cambia algo de cualquier servidor; la interfaz lo mira con un temporizador.
pub static VERSION: AtomicU64 = AtomicU64::new(1);
pub fn bump() {
    VERSION.fetch_add(1, Ordering::Relaxed);
}

#[derive(Clone)]
pub struct Online {
    pub name: String,
    pub ip: String,
    pub since: u128,
    pub ping: i32,
}

pub struct Inner {
    pub state: State,
    pub lines: VecDeque<String>,
    /// Cuántas líneas se han emitido en total (para saber qué es nuevo).
    pub emitted: u64,
    pub online: HashMap<String, Online>,
    pub cpu: i64,
    pub rss: i64,
    pub max_heap: i64,
    pub restart_pending: bool,
    /// Lleva 60 s apagándose: preguntar si forzar.
    pub ask_force: bool,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    pid: u32,
    waiters: Vec<(Regex, mpsc::Sender<String>)>,
    last_cpu: Option<(u64, Instant)>,
    gen: u64,
    /// Uso de CPU (%) y RAM (bytes) cada 5 s, para las gráficas del cintillo.
    pub cpu_hist: VecDeque<i64>,
    /// Temperatura de la CPU (°C) o -1 si no se puede leer.
    pub temp: i64,
    pub ram_hist: VecDeque<i64>,
    /// Ticks por segundo y ms por tick (None: aún no se sabe o esta versión no lo dice).
    pub tps: Option<(f64, f64)>,
    /// Se preguntaron los TPS: hasta entonces su respuesta no sale en la consola.
    tps_quiet: Option<Instant>,
    /// El servidor no conoce el comando: no volver a preguntar.
    tps_off: bool,
    started: Option<std::time::SystemTime>,
}

/// Muestras que guardan las gráficas (5 s cada una: 3 minutos).
pub const HIST: usize = 36;

pub struct Server {
    pub dir: PathBuf,
    pub inner: Mutex<Inner>,
}

static ALL: Mutex<Vec<Arc<Server>>> = Mutex::new(Vec::new());

pub fn of(dir: &Path) -> Arc<Server> {
    let mut all = ALL.lock().unwrap();
    if let Some(s) = all.iter().find(|s| s.dir == dir) {
        return s.clone();
    }
    let s = Arc::new(Server {
        dir: dir.to_path_buf(),
        inner: Mutex::new(Inner {
            state: State::Off,
            lines: VecDeque::new(),
            emitted: 0,
            online: HashMap::new(),
            cpu: -1,
            rss: -1,
            max_heap: 0,
            restart_pending: false,
            ask_force: false,
            child: None,
            stdin: None,
            pid: 0,
            waiters: Vec::new(),
            last_cpu: None,
            gen: 0,
            cpu_hist: VecDeque::new(),
            tps: None,
            tps_quiet: None,
            tps_off: false,
            temp: -1,
            ram_hist: VecDeque::new(),
            started: None,
        }),
    });
    all.push(s.clone());
    s
}

pub fn any_running() -> Vec<Arc<Server>> {
    ALL.lock().unwrap().iter().filter(|s| s.state() != State::Off).cloned().collect()
}

struct Re {
    join: Regex,
    left: Regex,
    login: Regex,
    list: Regex,
    ping: Regex,
    ansi: Regex,
    time: Regex,
}

fn re() -> &'static Re {
    static R: OnceLock<Re> = OnceLock::new();
    R.get_or_init(|| Re {
        join: Regex::new(r": ([A-Za-z0-9_.]{1,16}) joined the game").unwrap(),
        left: Regex::new(r": ([A-Za-z0-9_.]{1,16}) left the game").unwrap(),
        login: Regex::new(r": ([A-Za-z0-9_.]{1,16})\[/?([^\]]*?)(?::\d+)?\] logged in with entity id").unwrap(),
        list: Regex::new(r"There are \d+ of a max of \d+ players online:(.*)$").unwrap(),
        ping: Regex::new(r": ([A-Za-z0-9_.]{1,16})'s ping is (\d+)ms").unwrap(),
        ansi: Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap(),
        time: Regex::new(r"(?i)(?:time|tiempo)[=<]\s*([0-9]+(?:[.,][0-9]+)?)\s*ms").unwrap(),
    })
}

impl Server {
    pub fn state(&self) -> State {
        self.inner.lock().unwrap().state
    }
    pub fn running(&self) -> bool {
        self.state() != State::Off
    }
    pub fn meta(&self) -> std::collections::BTreeMap<String, String> {
        core::load_meta(&self.dir)
    }
    pub fn name(&self) -> String {
        self.meta().get("name").cloned().unwrap_or_else(|| self.dir.file_name().unwrap_or_default().to_string_lossy().to_string())
    }
    pub fn loader(&self) -> Loader {
        Loader::from_id(self.meta().get("loader").map(String::as_str).unwrap_or("VANILLA"))
    }
    pub fn premium(&self) -> bool {
        get_prop(&self.dir.join("server.properties"), "online-mode", "true") == "true"
    }
    pub fn port(&self) -> String {
        get_prop(&self.dir.join("server.properties"), "server-port", "25565")
    }
    pub fn summary(&self) -> String {
        let m = self.meta();
        let java = if m.contains_key("exe") { tr("sin Java").to_string() } else { format!("Java {}", m.get("javaMajor").map(String::as_str).unwrap_or("?")) };
        format!(
            "{} {}  ·  {}  ·  {}",
            self.loader().name(),
            m.get("mc").map(String::as_str).unwrap_or("?"),
            java,
            if self.premium() { "Premium" } else { tr("No premium") }
        )
    }

    pub fn emit(&self, line: String) {
        let mut g = self.inner.lock().unwrap();
        Self::emit_locked(&mut g, line);
    }

    fn emit_locked(g: &mut Inner, line: String) {
        g.waiters.retain(|(re, tx)| {
            if re.is_match(&line) {
                let _ = tx.send(line.clone());
                false
            } else {
                true
            }
        });
        g.lines.push_back(line);
        while g.lines.len() > MAX_LINES {
            g.lines.pop_front();
        }
        g.emitted += 1;
        bump();
    }

    pub fn clear_console(&self) {
        self.inner.lock().unwrap().lines.clear();
        bump();
    }

    /// El botón único. Devuelve true si hay que preguntar si forzar el cierre.
    pub fn power(self: &Arc<Self>) -> Res<bool> {
        match self.state() {
            State::Off => self.start().map(|_| false),
            State::Starting => {
                self.cancel();
                Ok(false)
            }
            State::Online => {
                self.stop();
                Ok(false)
            }
            State::Stopping => Ok(true),
        }
    }

    pub fn force_kill(&self) {
        let mut g = self.inner.lock().unwrap();
        g.ask_force = false;
        if let Some(c) = g.child.as_mut() {
            let _ = c.kill();
        }
    }

    /// Todos usan el puerto normal salvo que se cambie: si está ocupado, decir por quién en vez de dejar que falle al arrancar.
    fn check_port(&self) -> Res<()> {
        let port = crate::host::port_of(&self.dir);
        if std::net::TcpListener::bind(("0.0.0.0", port)).is_ok() {
            return Ok(());
        }
        let other = any_running().into_iter().find(|s| s.dir != self.dir && crate::host::port_of(&s.dir) == port);
        err(match other {
            Some(s) => trf!("«{}» ya está encendido en el puerto {}. Apágalo antes, o cambia el puerto de uno de los dos en Ajustes.", s.name(), port),
            None => trf!("Otro programa está usando el puerto {}. Ciérralo, o cambia el puerto en Ajustes.", port),
        })
    }

    pub fn start(self: &Arc<Self>) -> Res<()> {
        if self.running() {
            return Ok(());
        }
        self.check_port()?;
        crate::worldgen::before_start(&self.dir);
        let cmd = core::start_command(&self.dir);
        std::fs::write(self.dir.join("eula.txt"), "# Aceptada automáticamente por mc-server-tool: https://aka.ms/MinecraftEULA\neula=true\n").ctx(tr("no pude preparar el arranque"))?;
        let max_heap = core::read_flags(&self.dir)
            .iter()
            .filter_map(|f| f.strip_prefix("-Xmx"))
            .map(|v| {
                let v = v.to_uppercase();
                let n: i64 = v.trim_end_matches(['G', 'M', 'K']).parse().unwrap_or(0);
                if v.ends_with('G') {
                    n << 30
                } else if v.ends_with('M') {
                    n << 20
                } else {
                    n
                }
            })
            .last()
            .unwrap_or(0);
        {
            let mut g = self.inner.lock().unwrap();
            g.lines.clear();
        }
        crate::host::e4mc_reset(&self.dir);
        self.emit(trf!("[mc-server-tool] Encendiendo {}...", self.name()));
        let mut c = Command::new(&cmd[0]);
        c.args(&cmd[1..]).current_dir(&self.dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000); // sin ventana de consola
        }
        let mut child = match c.spawn() {
            Ok(ch) => ch,
            Err(e) => {
                self.emit(trf!("[mc-server-tool] No se pudo iniciar: {}", e));
                return err(trf!("No se pudo iniciar: {}", e));
            }
        };
        let out = child.stdout.take().unwrap();
        let errs = child.stderr.take().unwrap();
        let gen;
        {
            let mut g = self.inner.lock().unwrap();
            g.stdin = child.stdin.take();
            g.pid = child.id();
            g.child = Some(child);
            g.restart_pending = false;
            g.ask_force = false;
            g.cpu = -1;
            g.rss = -1;
            g.last_cpu = None;
            g.online.clear();
            g.max_heap = max_heap;
            g.state = State::Starting;
            g.cpu_hist.clear();
            g.ram_hist.clear();
            g.tps = None;
            g.tps_quiet = None;
            g.tps_off = false;
            g.started = Some(std::time::SystemTime::now() - Duration::from_secs(2));
            g.gen += 1;
            gen = g.gen;
        }
        bump();
        let me = self.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(errs).split(b'\n').map_while(Result::ok) {
                me.line(&String::from_utf8_lossy(&l));
            }
        });
        let me = self.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(out).split(b'\n').map_while(Result::ok) {
                me.line(&String::from_utf8_lossy(&l));
            }
            // terminó la salida: esperar el proceso
            let code = {
                let ch = me.inner.lock().unwrap().child.take();
                ch.map(|mut c| c.wait().ok().and_then(|s| s.code()).unwrap_or(-1)).unwrap_or(-1)
            };
            let restart = {
                let mut g = me.inner.lock().unwrap();
                g.stdin = None;
                g.online.clear();
                g.state = State::Off;
                g.ask_force = false;
                g.cpu = -1;
                g.rss = -1;
                std::mem::take(&mut g.restart_pending)
            };
            me.emit(if code == 0 || code == 143 || code == 130 {
                tr("[mc-server-tool] Servidor apagado.").into()
            } else {
                trf!("[mc-server-tool] El servidor se cerró con código {}.", code)
            });
            crate::host::e4mc_reset(&me.dir);
            // ¿crash? resumen al grano al final de la consola y el informe entero en logs/
            let (since, console) = {
                let g = me.inner.lock().unwrap();
                (g.started.unwrap_or(std::time::UNIX_EPOCH), g.lines.iter().cloned().collect::<Vec<_>>())
            };
            if crate::crash::looks_crashed(&me.dir, since, code, &console) {
                for l in crate::crash::analyze(&me.dir, since, &console).lines {
                    me.emit(l);
                }
            }
            if restart {
                if let Err(e) = me.start() {
                    me.emit(format!("[mc-server-tool] {e}"));
                }
            }
        });
        // estadísticas cada 5 s (las gráficas) y ping cada 6 s, mientras siga este proceso
        let me = self.clone();
        let tps_cmd = tps_command(self.loader(), &self.meta().get("mc").cloned().unwrap_or_default());
        std::thread::spawn(move || {
            let mut n = 0u32;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                if me.inner.lock().unwrap().gen != gen || !me.running() {
                    break;
                }
                n += 1;
                if n == 1 || n % 5 == 0 {
                    me.sample();
                }
                if n % 6 == 0 && me.state() == State::Online {
                    me.ping_all();
                }
                if n % 10 == 0 && me.state() == State::Online {
                    if let Some(cmd) = tps_cmd {
                        me.ask_tps(cmd);
                    }
                }
            }
        });
        Ok(())
    }

    fn line(&self, raw: &str) {
        let l = re().ansi.replace_all(raw.trim_end_matches('\r'), "").to_string();
        if self.tps_reply(&l) {
            return;
        }
        self.parse(&l);
        self.emit(l);
    }

    fn ask_tps(&self, cmd: &str) {
        {
            let mut g = self.inner.lock().unwrap();
            // si aún no contestó a la anterior, va muy atascado: no amontonar
            if g.tps_off || g.tps_quiet.is_some_and(|t| t > Instant::now()) {
                return;
            }
            g.tps_quiet = Some(Instant::now() + Duration::from_secs(30));
        }
        self.send(cmd, false);
    }

    /// `true` si la línea es la respuesta a nuestra pregunta por los TPS (no se enseña).
    fn tps_reply(&self, line: &str) -> bool {
        let mut g = self.inner.lock().unwrap();
        if g.tps_quiet.is_none_or(|t| t < Instant::now()) {
            return false;
        }
        let r = match read_tps(line) {
            Tps::Other => return false,
            r => r,
        };
        match r {
            Tps::Value(tps, ms) => g.tps = Some((tps, ms)),
            Tps::Unknown => g.tps_off = true,
            _ => {}
        }
        if matches!(r, Tps::End) || r.last(line) {
            g.tps_quiet = None;
        }
        true
    }

    fn parse(&self, line: &str) {
        let r = re();
        if let Some(d) = line.split("Domain assigned: ").nth(1) {
            crate::host::e4mc_domain(&self.dir, d.trim());
        }
        let mut ping_now = false;
        {
            let mut g = self.inner.lock().unwrap();
            if g.state == State::Starting && line.contains("Done (") {
                g.state = State::Online;
                drop(g);
                self.send("list", false);
                // pregeneración pedida al crear un mundo (Chunky)
                crate::worldgen::on_online(self, &self.dir);
                let dir = self.dir.clone();
                let _ = slint::invoke_from_event_loop(move || crate::pages::world_ready(&dir));
                g = self.inner.lock().unwrap();
            }
            let new = |n: &str| Online { name: n.to_string(), ip: String::new(), since: now_ms(), ping: -1 };
            if let Some(c) = r.login.captures(line) {
                let o = g.online.entry(c[1].to_string()).or_insert_with(|| new(&c[1]));
                o.ip = c[2].replace('/', "");
            } else if let Some(c) = r.join.captures(line) {
                g.online.entry(c[1].to_string()).or_insert_with(|| new(&c[1]));
                ping_now = true;
            } else if let Some(c) = r.left.captures(line) {
                g.online.remove(&c[1]);
            } else if let Some(c) = r.list.captures(line) {
                let names: Vec<String> = c[1].split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                g.online.retain(|k, _| names.contains(k));
                for n in names {
                    g.online.entry(n.clone()).or_insert_with(|| new(&n));
                }
            } else if let Some(c) = r.ping.captures(line) {
                if let Some(o) = g.online.get_mut(&c[1]) {
                    o.ping = c[2].parse().unwrap_or(-1);
                }
            }
        }
        if ping_now {
            let me = of(&self.dir);
            std::thread::spawn(move || me.ping_all());
        }
    }

    pub fn stop(self: &Arc<Self>) {
        if !self.running() {
            return;
        }
        self.send("stop", true);
        let gen = {
            let mut g = self.inner.lock().unwrap();
            g.state = State::Stopping;
            g.gen
        };
        bump();
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(60));
            let mut g = me.inner.lock().unwrap();
            if g.gen == gen && g.state == State::Stopping {
                g.ask_force = true;
                bump();
            }
        });
    }

    /// Mientras arranca: lo para (SIGTERM, Minecraft guarda al recibirlo) y si en 15 s sigue vivo, lo mata.
    pub fn cancel(self: &Arc<Self>) {
        let (pid, gen) = {
            let mut g = self.inner.lock().unwrap();
            if g.child.is_none() {
                return;
            }
            g.restart_pending = false;
            g.state = State::Stopping;
            (g.pid, g.gen)
        };
        self.emit(tr("[mc-server-tool] Cancelando el arranque...").into());
        terminate(pid);
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(15));
            let mut g = me.inner.lock().unwrap();
            if g.gen == gen {
                if let Some(c) = g.child.as_mut() {
                    let _ = c.kill();
                }
            }
        });
    }

    pub fn restart(self: &Arc<Self>) -> Res<()> {
        match self.state() {
            State::Off => self.start(),
            State::Starting => {
                self.cancel();
                self.inner.lock().unwrap().restart_pending = true;
                self.emit(tr("[mc-server-tool] Reiniciando...").into());
                Ok(())
            }
            _ => {
                self.inner.lock().unwrap().restart_pending = true;
                self.emit(tr("[mc-server-tool] Reiniciando...").into());
                self.stop();
                Ok(())
            }
        }
    }

    pub fn send(&self, cmd: &str, echo: bool) {
        if echo {
            // lo escribe el usuario: su respuesta sí se enseña
            self.inner.lock().unwrap().tps_quiet = None;
            self.emit(format!("> {cmd}"));
        }
        let mut g = self.inner.lock().unwrap();
        let res = g.stdin.as_mut().map(|s| s.write_all(format!("{cmd}\n").as_bytes()).and_then(|_| s.flush()));
        if let Some(Err(e)) = res {
            Self::emit_locked(&mut g, trf!("[mc-server-tool] No se pudo enviar el comando: {}", e));
        }
    }

    /// Envía un comando y espera la primera línea de la consola que encaje (None si pasa el tiempo).
    pub fn request(&self, cmd: &str, pattern: &Regex, timeout_ms: u64) -> Option<String> {
        let (tx, rx) = mpsc::channel();
        self.inner.lock().unwrap().waiters.push((pattern.clone(), tx));
        self.send(cmd, false);
        let r = rx.recv_timeout(Duration::from_millis(timeout_ms)).ok();
        r
    }

    /// Espera a que se apague (hasta `secs`), y si no, lo mata.
    pub fn wait_stopped(&self, secs: u64) {
        let t = Instant::now();
        while self.running() && t.elapsed() < Duration::from_secs(secs) {
            std::thread::sleep(Duration::from_millis(200));
        }
        if self.running() {
            self.force_kill();
        }
    }

    fn sample(&self) {
        let pid = self.inner.lock().unwrap().pid;
        let rss = rss_bytes(pid);
        let cpu = cpu_ticks(pid);
        let temp = crate::util::cpu_temp().unwrap_or(-1);
        let mut g = self.inner.lock().unwrap();
        g.temp = temp;
        g.rss = rss;
        if let Some(c) = cpu {
            let now = Instant::now();
            if let Some((lc, lt)) = g.last_cpu {
                let wall = now.duration_since(lt).as_secs_f64();
                let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
                if wall > 0.0 {
                    g.cpu = ((c.saturating_sub(lc)) as f64 / 1e9 * 100.0 / (wall * cores)).round() as i64;
                }
            }
            g.last_cpu = Some((c, now));
        }
        if g.cpu >= 0 {
            let (c, r) = (g.cpu, g.rss.max(0));
            g.cpu_hist.push_back(c);
            g.ram_hist.push_back(r);
            while g.cpu_hist.len() > HIST {
                g.cpu_hist.pop_front();
            }
            while g.ram_hist.len() > HIST {
                g.ram_hist.pop_front();
            }
        }
        bump();
    }

    /// Purpur tiene /ping; en el resto se mide el ping de red a la IP del jugador.
    fn ping_all(&self) {
        let purpur = self.loader() == Loader::Purpur;
        let list: Vec<(String, String)> = self.inner.lock().unwrap().online.values().map(|o| (o.name.clone(), o.ip.clone())).collect();
        for (name, ip) in list {
            if purpur {
                self.send(&format!("ping {name}"), false);
                continue;
            }
            if ip.is_empty() {
                continue;
            }
            let p = if ip.starts_with("127.") || ip == "0:0:0:0:0:0:0:1" || ip == "::1" || ip.eq_ignore_ascii_case("local") { 0 } else { icmp(&ip) };
            if let Some(o) = self.inner.lock().unwrap().online.get_mut(&name) {
                o.ping = p;
            }
        }
        bump();
    }
}

/// Con qué se preguntan los TPS. Antes de la 1.20.3, Vanilla y Fabric no los dicen.
fn tps_command(loader: Loader, mc: &str) -> Option<&'static str> {
    match loader {
        Loader::Calcite => None,
        _ if cmp_ver(mc, "1.20.3").is_ge() => Some("tick query"),
        Loader::Paper | Loader::Purpur => Some("tps"),
        Loader::Forge | Loader::NeoForge => Some("forge tps"),
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
enum Tps {
    /// No tiene que ver.
    Other,
    /// Parte de la respuesta, sin el dato.
    Part,
    Value(f64, f64),
    /// Última línea de la respuesta.
    End,
    /// El servidor no conoce el comando.
    Unknown,
}

impl Tps {
    /// Con esa línea termina la respuesta (`tick query` sigue con los percentiles).
    fn last(&self, line: &str) -> bool {
        matches!(self, Tps::Value(..)) && !line.contains("Average time per tick")
    }
}

fn read_tps(line: &str) -> Tps {
    static R: OnceLock<[Regex; 4]> = OnceLock::new();
    let [avg, forge, paper, part] = R.get_or_init(|| {
        [
            Regex::new(r"Average time per tick: ([0-9.]+) ?ms").unwrap(),
            Regex::new(r"Overall ?: (?:Mean tick time: ([0-9.]+) ms\. Mean TPS: ([0-9.]+)|([0-9.]+) TPS \(([0-9.]+) ms/tick\))").unwrap(),
            Regex::new(r"TPS from last 1m, 5m, 15m: \*?([0-9.]+)").unwrap(),
            Regex::new(r"The game is (?:running|sprinting|frozen)|Target tick rate: |(?:Mean tick time: .* Mean TPS: )|: [0-9.]+ TPS \([0-9.]+ ms/tick\)").unwrap(),
        ]
    });
    let num = |s: &str| s.trim_end_matches('.').parse::<f64>().unwrap_or(0.0);
    if let Some(c) = avg.captures(line) {
        let ms = num(&c[1]);
        return Tps::Value(if ms > 50.0 { 1000.0 / ms } else { 20.0 }, ms);
    }
    if let Some(c) = forge.captures(line) {
        let g = |i: usize| c.get(i).map(|m| num(m.as_str()));
        return Tps::Value(g(2).or(g(3)).unwrap_or(0.0).min(20.0), g(1).or(g(4)).unwrap_or(0.0));
    }
    if let Some(c) = paper.captures(line) {
        return Tps::Value(num(&c[1]).min(20.0), 0.0);
    }
    if line.contains("Percentiles: P50") {
        return Tps::End;
    }
    if line.contains("tick query<--[HERE]") || line.contains("forge tps<--[HERE]") {
        return Tps::Unknown;
    }
    if part.is_match(line) || line.contains("Unknown or incomplete command") {
        return Tps::Part;
    }
    Tps::Other
}

fn icmp(ip: &str) -> i32 {
    let mut c = Command::new("ping");
    if WIN {
        c.args(["-n", "1", "-w", "1500", ip]);
    } else {
        c.args(["-c", "1", "-W", "2", ip]);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let Ok(o) = c.output() else { return -1 };
    let s = String::from_utf8_lossy(&o.stdout);
    re().time.captures(&s).and_then(|m| m[1].replace(',', ".").parse::<f32>().ok()).map(|f| f.round() as i32).unwrap_or(-1)
}

fn terminate(pid: u32) {
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as i32, libc::SIGTERM);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill").args(["/PID", &pid.to_string()]).creation_flags(0x0800_0000).status();
    }
}

#[cfg(target_os = "linux")]
fn rss_bytes(pid: u32) -> i64 {
    std::fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).map(|l| l.chars().filter(|c| c.is_ascii_digit()).collect::<String>()))
        .and_then(|d| d.parse::<i64>().ok())
        .map(|k| k * 1024)
        .unwrap_or(-1)
}

/// Tiempo de CPU acumulado en nanosegundos.
#[cfg(target_os = "linux")]
fn cpu_ticks(pid: u32) -> Option<u64> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &s[s.rfind(')')? + 2..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    let ticks: u64 = f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?;
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64;
    Some(ticks * 1_000_000_000 / hz)
}

#[cfg(windows)]
fn sys() -> &'static Mutex<sysinfo::System> {
    static S: OnceLock<Mutex<sysinfo::System>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(sysinfo::System::new().expect("sysinfo")))
}

#[cfg(windows)]
fn rss_bytes(pid: u32) -> i64 {
    let mut s = sys().lock().unwrap();
    let p = sysinfo::Pid::from_u32(pid);
    s.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[p]), true);
    s.process(p).map(|x| x.memory() as i64).unwrap_or(-1)
}

#[cfg(windows)]
fn cpu_ticks(pid: u32) -> Option<u64> {
    let s = sys().lock().unwrap();
    s.process(sysinfo::Pid::from_u32(pid)).map(|x| x.accumulated_cpu_time() * 1_000_000)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn rss_bytes(pid: u32) -> i64 {
    Command::new("ps").args(["-o", "rss=", "-p", &pid.to_string()]).output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<i64>().ok()).map(|k| k * 1024).unwrap_or(-1)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn cpu_ticks(_pid: u32) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_los_tps() {
        assert_eq!(read_tps("[12:00:00] [Server thread/INFO]: The game is running normally"), Tps::Part);
        assert_eq!(read_tps("Average time per tick: 0.8ms (Target: 50.0ms)"), Tps::Value(20.0, 0.8));
        assert_eq!(read_tps("Average time per tick: 100.0ms (Target: 50.0ms)"), Tps::Value(10.0, 100.0));
        assert_eq!(read_tps("[x]: Percentiles: P50: 0.7ms P95: 1.2ms P99: 2.0ms, sample: 100"), Tps::End);
        assert_eq!(read_tps("[x]: Dim minecraft:overworld (minecraft:overworld): Mean tick time: 0.4 ms. Mean TPS: 20.000"), Tps::Part);
        assert_eq!(read_tps("[x]: Overall: Mean tick time: 80.000 ms. Mean TPS: 12.500"), Tps::Value(12.5, 80.0));
        assert_eq!(read_tps("[x]: Overall: 20.000 TPS (0.512 ms/tick)"), Tps::Value(20.0, 0.512));
        assert_eq!(read_tps("[x]: TPS from last 1m, 5m, 15m: *20.0, 19.9, 20.0"), Tps::Value(20.0, 0.0));
        assert_eq!(read_tps("[x]: <pepe> hola"), Tps::Other);
        assert_eq!(tps_command(Loader::Fabric, "1.20.1"), None);
        assert_eq!(tps_command(Loader::NeoForge, "1.21.1"), Some("tick query"));
        assert_eq!(tps_command(Loader::Forge, "1.20.1"), Some("forge tps"));
    }
    #[test]
    fn captures_stderr() {
        let d = std::env::temp_dir().join("mcst-test-srv");
        let _ = std::fs::create_dir_all(&d);
        std::fs::write(d.join("mc-server-tool.properties"), "name=t\njava=/usr/bin/sh\njar=x.jar\n").unwrap();
        std::fs::write(d.join("jvm-flags.txt"), "-c\necho hola-out; echo hola-err >&2; exit 1\n").unwrap();
        let s = super::of(&d);
        s.start().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        let g = s.inner.lock().unwrap();
        for l in &g.lines {
            println!("LINE {l}");
        }
    }
}

#[cfg(test)]
mod live {
    #[test]
    #[ignore]
    fn create_start_stop() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let d = std::path::PathBuf::from(std::env::var("MCST_LIVE").unwrap());
        if !d.join("mc-server-tool.properties").exists() {
            let java = crate::core::find_javas().into_iter().find(|j| j.major == 21).expect("java 21");
            crate::core::create(crate::core::Plan {
                name: "Prueba".into(), dir: d.clone(), loader: crate::core::Loader::Vanilla, mc: "1.21.1".into(),
                java: Some(java), ram_mb: 1024, gc: crate::core::Gc::Aikar, premium: false, icon: None, port: 25599,
                motd: String::new(), host: String::new(), zerotier_net: String::new(),
            }).unwrap();
        }
        let s = super::of(&d);
        s.start().unwrap();
        let t = std::time::Instant::now();
        while s.state() != super::State::Online && t.elapsed().as_secs() < 120 && s.running() {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        println!("STATE {:?} tras {} s", s.state(), t.elapsed().as_secs());
        std::thread::sleep(std::time::Duration::from_secs(5));
        { let g = s.inner.lock().unwrap(); println!("CPU {} RSS {}", g.cpu, crate::util::fmt_bytes(g.rss)); }
        s.stop();
        println!("STATE {:?}", s.state());
        s.wait_stopped(60);
        let g = s.inner.lock().unwrap();
        println!("FINAL {:?} ultima: {:?}", g.state, g.lines.back());
    }
}
