//! Cómo entran los amigos: playit.gg, Tailscale, ZeroTier, e4mc, IP propia (UPnP) o solo LAN.
//! Instala lo que haga falta, conecta y deja la dirección para compartir en `status(dir).addr`.

use crate::i18n::tr;
use crate::trf;
use crate::util::*;
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Lan,
    Playit,
    ZeroTier,
    Tailscale,
    E4mc,
    Own,
}

/// En el orden del selector: el más fácil primero, luego el de mejor conexión.
pub const KINDS: [Kind; 6] = [Kind::Playit, Kind::Tailscale, Kind::ZeroTier, Kind::E4mc, Kind::Own, Kind::Lan];

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Lan => "lan",
            Kind::Playit => "playit",
            Kind::ZeroTier => "zerotier",
            Kind::Tailscale => "tailscale",
            Kind::E4mc => "e4mc",
            Kind::Own => "own",
        }
    }
    pub fn from_id(s: &str) -> Kind {
        KINDS.iter().copied().find(|k| k.id() == s).unwrap_or(Kind::Lan)
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Lan => tr("Solo red local"),
            Kind::Playit => "playit.gg",
            Kind::ZeroTier => "ZeroTier",
            Kind::Tailscale => "Tailscale",
            Kind::E4mc => "e4mc",
            Kind::Own => tr("IP propia (abrir puertos)"),
        }
    }
    /// Qué hace la app, qué hacen tus amigos, y pros y contras.
    pub fn help(self) -> &'static str {
        match self {
            Kind::Lan => tr("Solo entra quien esté en tu misma red. Comparte la IP de arriba."),
            Kind::Playit => tr("Solo tú instalas el agente de playit (lo hace la app); la primera vez acéptalo en playit.gg, vale como invitado. Tus amigos entran con la dirección sin instalar nada. Pros: lo más fácil y funciona con CGNAT. Contras: el tráfico pasa por playit, con algo más de ping."),
            Kind::ZeroTier => tr("La app instala ZeroTier. Crea una red en my.zerotier.com, pega su ID y marca «Auth» a cada equipo. Pros: conexión directa entre equipos. Contras: todos instalan ZeroTier y se unen a la red; suele ir algo peor que Tailscale."),
            Kind::Tailscale => tr("La app instala Tailscale y abre el inicio de sesión; invita a tus amigos en login.tailscale.com. Pros: la mejor conexión, directa y estable. Contras: todos instalan Tailscale e inician sesión."),
            Kind::E4mc => tr("La app instala el mod e4mc en el servidor si existe para tu versión (solo Fabric, Quilt, Forge y NeoForge). Tus amigos entran con la dirección sin instalar nada. Pros: ligero, de código abierto y sin programas aparte. Contras: la dirección cambia en cada arranque y está pensado para partidas cortas."),
            Kind::Own => tr("La app abre el puerto por UPnP; si el router no deja, ábrelo a mano (TCP). Pros: conexión directa sin intermediarios. Contras: depende del router, muestra tu IP pública y con CGNAT no funciona."),
        }
    }
    pub fn note(self) -> &'static str {
        match self {
            Kind::Lan => tr("solo tu red local"),
            Kind::Playit => tr("el más fácil · tus amigos no instalan nada"),
            Kind::ZeroTier => tr("red virtual · todos instalan ZeroTier"),
            Kind::Tailscale => tr("la mejor conexión · todos instalan Tailscale"),
            Kind::E4mc => tr("ligero · solo con mods · tus amigos no instalan nada"),
            Kind::Own => tr("tu IP pública · abre el puerto"),
        }
    }
}

#[derive(Clone, Default)]
pub struct Status {
    /// Dirección para compartir (vacía mientras se prepara).
    pub addr: String,
    /// Qué está pasando o qué tiene que hacer el usuario.
    pub note: String,
    /// Enlace que el usuario tiene que abrir (login, claim...).
    pub url: String,
    pub busy: bool,
}

static STATUS: Mutex<BTreeMap<PathBuf, Status>> = Mutex::new(BTreeMap::new());
static RUNNING: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
static PLAYITD: Mutex<Option<Child>> = Mutex::new(None);
static TAILSCALED: Mutex<Option<Child>> = Mutex::new(None);

pub fn status(dir: &Path) -> Status {
    STATUS.lock().unwrap().get(dir).cloned().unwrap_or_default()
}

fn set(dir: &Path, f: impl FnOnce(&mut Status)) {
    f(STATUS.lock().unwrap().entry(dir.to_path_buf()).or_default());
    crate::server::bump();
}

fn note(dir: &Path, n: impl Into<String>, url: &str) {
    let n = n.into();
    set(dir, |s| {
        s.note = n;
        s.url = url.to_string();
    });
}

pub fn kind_of(dir: &Path) -> Kind {
    Kind::from_id(crate::core::load_meta(dir).get("host").map(String::as_str).unwrap_or("lan"))
}

pub fn port_of(dir: &Path) -> u16 {
    get_prop(&dir.join("server.properties"), "server-port", "25565").trim().parse().unwrap_or(25565)
}

pub fn with_port(ip: &str, port: u16) -> String {
    if port == 25565 {
        ip.to_string()
    } else {
        format!("{ip}:{port}")
    }
}

pub fn lan_ip() -> String {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("8.8.8.8:80")?;
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into())
}

/// Prepara el método de este servidor en segundo plano (si no se está preparando ya).
pub fn ensure(dir: PathBuf) {
    let kind = kind_of(&dir);
    let port = port_of(&dir);
    if kind == Kind::Lan {
        set(&dir, |s| {
            *s = Status { addr: with_port(&lan_ip(), port), note: String::new(), url: String::new(), busy: false };
        });
        return;
    }
    {
        let mut r = RUNNING.lock().unwrap();
        if !r.get_or_insert_with(HashSet::new).insert(dir.clone()) {
            return;
        }
    }
    set(&dir, |s| {
        s.busy = true;
        s.addr.clear();
        s.note = trf!("Preparando {}…", kind.name());
        s.url.clear();
    });
    std::thread::spawn(move || {
        let net = crate::core::load_meta(&dir).get("zerotierNet").cloned().unwrap_or_default();
        let r = match kind {
            Kind::Playit => playit(&dir, port),
            Kind::Tailscale => tailscale(&dir, port),
            Kind::ZeroTier => zerotier(&dir, port, &net),
            Kind::Own => own(&dir, port),
            Kind::E4mc => e4mc(&dir),
            Kind::Lan => Ok(String::new()),
        };
        match r {
            Ok(a) => set(&dir, |s| {
                s.addr = a;
                s.busy = false;
                if kind != Kind::Own && kind != Kind::E4mc {
                    s.note.clear();
                    s.url.clear();
                }
            }),
            Err(e) => set(&dir, |s| {
                s.busy = false;
                s.note = e;
            }),
        }
        RUNNING.lock().unwrap().get_or_insert_with(HashSet::new).remove(&dir);
    });
}

/// Los agentes siguen en segundo plano aunque se cierre la app (la próxima vez se reutilizan).
fn detach(c: &mut Command) -> &mut Command {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c
}

/// ¿Hay un agente escuchando en ese socket (arrancado en otra sesión de la app)?
fn sock_alive(p: &Path) -> bool {
    #[cfg(unix)]
    {
        p.exists() && std::os::unix::net::UnixStream::connect(p).is_ok()
    }
    #[cfg(not(unix))]
    {
        let _ = p;
        false
    }
}

/// Al abrir la app: conectar el host de cada servidor que tenga uno configurado.
pub fn start_all(dirs: &[PathBuf]) {
    for d in dirs {
        if kind_of(d) != Kind::Lan {
            ensure(d.clone());
        }
    }
}

fn hosts_dir() -> PathBuf {
    let d = app_dir().join("hosts");
    let _ = fs::create_dir_all(&d);
    d
}

pub fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.stdin(Stdio::null())
}

pub fn output(prog: &Path, args: &[&str]) -> Option<String> {
    let o = quiet(&mut Command::new(prog)).args(args).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn alive(m: &Mutex<Option<Child>>) -> bool {
    let mut g = m.lock().unwrap();
    match g.as_mut() {
        Some(c) => matches!(c.try_wait(), Ok(None)),
        None => false,
    }
}

fn chmod_x(p: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o755));
    }
    #[cfg(not(unix))]
    let _ = p;
}

fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    }
}

// ───────────────────────────── playit.gg ─────────────────────────────

const PLAYIT_API: &str = "https://api.playit.gg";

fn playit_call(path: &str, body: serde_json::Value, secret: Option<&str>) -> Res<serde_json::Value> {
    let auth = secret.map(|s| format!("Agent-Key {}", s.trim()));
    let r = post_json(&format!("{PLAYIT_API}{path}"), &body, auth.as_deref())?;
    match r["status"].as_str() {
        Some("success") => Ok(r["data"].clone()),
        _ => err(format!("playit.gg: {}", if r["data"].is_null() { r.to_string() } else { r["data"].to_string() })),
    }
}

fn playit_claim(dir: &Path) -> Res<String> {
    use sha2::Digest;
    let seed = format!("{}{}{:?}", now_ms(), std::process::id(), dir);
    let code: String = sha2::Sha256::digest(seed.as_bytes()).iter().take(5).map(|b| format!("{b:02x}")).collect();
    let url = format!("https://playit.gg/claim/{code}");
    note(dir, tr("playit.gg: abre el enlace, entra (vale como invitado) y acepta el agente «mc-server-tool». Se abrió en tu navegador."), &url);
    open_url(&url);
    let t = Instant::now();
    loop {
        if t.elapsed() > Duration::from_secs(15 * 60) {
            return err(tr("playit.gg: no se aceptó el agente a tiempo. Vuelve a elegir playit.gg para reintentar."));
        }
        let r = playit_call("/claim/setup", json!({"code": code, "agent_type": "self-managed", "version": format!("mc-server-tool {}", env!("CARGO_PKG_VERSION"))}), None);
        match r.as_ref().ok().and_then(|v| v.as_str()) {
            Some("UserAccepted") => break,
            Some("UserRejected") => return err(tr("playit.gg: rechazaste el agente.")),
            _ => std::thread::sleep(Duration::from_secs(2)),
        }
    }
    for _ in 0..60 {
        if let Ok(v) = playit_call("/claim/exchange", json!({"code": code}), None) {
            let k = json_str(&v["secret_key"]);
            if !k.is_empty() {
                return Ok(k);
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    err(tr("playit.gg: no pude obtener la clave del agente."))
}

fn playitd_bin() -> Res<PathBuf> {
    let d = hosts_dir();
    let bin = d.join(if WIN { "playitd.exe" } else { "playitd" });
    if bin.is_file() {
        return Ok(bin);
    }
    let rel = get_json("https://api.github.com/repos/playit-cloud/playit-agent/releases/latest")?;
    let want: &[&str] = if WIN {
        &["playit-windows-x86_64-signed.exe", "playit-windows-x86_64.exe"]
    } else if cfg!(target_arch = "aarch64") {
        &["playit-linux-aarch64"]
    } else {
        &["playit-linux-amd64"]
    };
    let assets = rel["assets"].as_array().cloned().unwrap_or_default();
    let url = want
        .iter()
        .find_map(|w| assets.iter().find(|a| a["name"] == *w).map(|a| json_str(&a["browser_download_url"])))
        .ok_or(tr("playit.gg no publica el agente para este sistema"))?;
    download(&url, &bin, tr("agente de playit.gg"))?;
    chmod_x(&bin);
    Ok(bin)
}

fn start_playitd(secret: &str) -> Res<()> {
    if alive(&PLAYITD) || sock_alive(&hosts_dir().join("playitd.sock")) {
        return Ok(());
    }
    let bin = playitd_bin()?;
    let d = hosts_dir();
    let mut c = Command::new(&bin);
    c.args(["--secret", secret.trim(), "-l"]).arg(d.join("playitd.log"));
    if !WIN {
        c.arg("--socket-path").arg(d.join("playitd.sock"));
    }
    let child = detach(quiet(&mut c)).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ctx(tr("no pude iniciar el agente de playit.gg"))?;
    *PLAYITD.lock().unwrap() = Some(child);
    Ok(())
}

fn playit(dir: &Path, port: u16) -> Res<String> {
    let sf = hosts_dir().join("playit-secret.txt");
    let mut secret = fs::read_to_string(&sf).unwrap_or_default().trim().to_string();
    // clave vieja o revocada: reclamar otra vez
    if !secret.is_empty() && playit_call("/agents/rundata", json!({}), Some(&secret)).is_err() {
        secret.clear();
    }
    if secret.is_empty() {
        secret = playit_claim(dir)?;
        fs::write(&sf, &secret).ctx(tr("no pude guardar la clave de playit.gg"))?;
    }
    note(dir, tr("playit.gg: conectando el agente…"), "");
    start_playitd(&secret)?;
    let find = |rd: &serde_json::Value| -> Option<String> {
        rd["tunnels"].as_array()?.iter().find(|t| t["local_port"].as_u64() == Some(port as u64) && t["tunnel_type"].as_str().is_none_or(|x| x == "minecraft-java")).map(|t| {
            let custom = json_str(&t["custom_domain"]);
            if custom.is_empty() {
                json_str(&t["assigned_domain"])
            } else {
                custom
            }
        })
    };
    let rd = playit_call("/agents/rundata", json!({}), Some(&secret))?;
    if let Some(a) = find(&rd).filter(|a| !a.is_empty()) {
        return Ok(a);
    }
    let agent = json_str(&rd["agent_id"]);
    let created = playit_call(
        "/tunnels/create",
        json!({
            "name": format!("mc-server-tool {port}"),
            "tunnel_type": "minecraft-java",
            "port_type": "tcp",
            "port_count": 1,
            "origin": {"type": "agent", "data": {"agent_id": agent, "local_ip": "127.0.0.1", "local_port": port}},
            "enabled": true,
            "alloc": null,
            "firewall_id": null,
            "proxy_protocol": null
        }),
        Some(&secret),
    );
    if let Err(e) = created {
        note(
            dir,
            trf!("playit.gg no dejó crear el túnel solo ({}). Entra en playit.gg → Tunnels → Add tunnel → «Minecraft Java», local 127.0.0.1:{}, y elige este agente. La dirección aparecerá aquí sola.", e, port),
            "https://playit.gg/account/tunnels",
        );
    } else {
        note(dir, tr("playit.gg: creando el túnel…"), "");
    }
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(15 * 60) {
        std::thread::sleep(Duration::from_secs(3));
        if let Ok(rd) = playit_call("/agents/rundata", json!({}), Some(&secret)) {
            if let Some(a) = find(&rd).filter(|a| !a.is_empty()) {
                return Ok(a);
            }
        }
    }
    err(tr("playit.gg: el túnel no apareció. Revisa playit.gg → Tunnels."))
}

// ───────────────────────────── Tailscale ─────────────────────────────

fn tailscale(dir: &Path, _port: u16) -> Res<String> {
    let port = port_of(dir);
    // ya instalado y con sesión en el sistema
    for exe in system_tailscale() {
        if let Some(ip) = output(&exe, &["ip", "-4"]).and_then(|o| o.lines().next().map(String::from)).filter(|l| !l.is_empty()) {
            return Ok(with_port(&ip, port));
        }
    }
    let (cli, sock): (PathBuf, Option<PathBuf>) = if WIN {
        let exe = PathBuf::from(r"C:\Program Files\Tailscale\tailscale.exe");
        if !exe.is_file() {
            let msi = hosts_dir().join("tailscale.msi");
            download("https://pkgs.tailscale.com/stable/tailscale-setup-latest-amd64.msi", &msi, "Tailscale")?;
            note(dir, tr("Tailscale: acepta el aviso de Windows para instalarlo."), "");
            let st = quiet(&mut Command::new("msiexec")).args(["/i"]).arg(&msi).args(["/passive", "/norestart"]).status().ctx(tr("no pude abrir el instalador"))?;
            if !st.success() || !exe.is_file() {
                return err(tr("Tailscale no se instaló. Instálalo desde tailscale.com/download y vuelve a elegirlo."));
            }
        }
        (exe, None)
    } else {
        let d = hosts_dir().join("tailscale");
        let _ = fs::create_dir_all(&d);
        let (cli, daemon) = (d.join("tailscale"), d.join("tailscaled"));
        // el nuestro solo si ya se usaba antes o si no hay otro
        if !daemon.is_file() {
            if let Some(r) = system_login(dir, port) {
                return r;
            }
        }
        if !cli.is_file() || !daemon.is_file() {
            let j = get_json("https://pkgs.tailscale.com/stable/?mode=json")?;
            let file = json_str(&j["Tarballs"][arch()]);
            if file.is_empty() {
                return err(tr("Tailscale no tiene descarga para este sistema"));
            }
            let tgz = d.join("tailscale.tgz");
            download(&format!("https://pkgs.tailscale.com/stable/{file}"), &tgz, "Tailscale")?;
            let tmp = d.join("x");
            let _ = delete_tree(&tmp);
            untar_gz(&tgz, &tmp)?;
            for e in walkdir(&tmp) {
                match e.file_name().and_then(|n| n.to_str()) {
                    Some("tailscale") => fs::rename(&e, &cli).ctx("tailscale")?,
                    Some("tailscaled") => fs::rename(&e, &daemon).ctx("tailscaled")?,
                    _ => {}
                }
            }
            let _ = delete_tree(&tmp);
            let _ = fs::remove_file(&tgz);
            chmod_x(&cli);
            chmod_x(&daemon);
        }
        let sock = d.join("tailscaled.sock");
        if !alive(&TAILSCALED) && !sock_alive(&sock) {
            let _ = fs::remove_file(&sock);
            let child = detach(quiet(&mut Command::new(&daemon)))
                .arg("--tun=userspace-networking")
                .arg(format!("--statedir={}", d.join("state").display()))
                .arg(format!("--socket={}", sock.display()))
                .arg("--port=0")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ctx(tr("no pude iniciar tailscaled"))?;
            *TAILSCALED.lock().unwrap() = Some(child);
            for _ in 0..50 {
                if sock.exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        (cli, Some(sock))
    };
    let base: Vec<String> = sock.map(|s| vec![format!("--socket={}", s.display())]).unwrap_or_default();
    let ip = |cli: &Path| {
        let mut a: Vec<&str> = base.iter().map(String::as_str).collect();
        a.extend(["ip", "-4"]);
        output(cli, &a).and_then(|o| o.lines().next().map(String::from)).filter(|l| !l.is_empty())
    };
    if let Some(i) = ip(&cli) {
        return Ok(with_port(&i, port));
    }
    note(dir, tr("Tailscale: iniciando sesión…"), "");
    let mut c = Command::new(&cli);
    c.args(&base).args(["up", "--hostname=mc-server-tool", "--accept-dns=false", "--timeout=15m"]);
    let i = login(dir, c)?.then(|| ip(&cli)).flatten();
    i.map(|i| with_port(&i, port)).ok_or_else(|| tr("Tailscale: no se completó el inicio de sesión. Vuelve a elegir Tailscale para reintentar.").to_string())
}

fn system_tailscale() -> [PathBuf; 2] {
    [PathBuf::from("tailscale"), PathBuf::from(r"C:\Program Files\Tailscale\tailscale.exe")]
}

/// Tailscale instalado en el sistema pero apagado o sin sesión: se enciende ese, en vez de crear otro equipo en la red.
/// En Linux hace falta la contraseña de administrador. `None`: no está instalado.
fn system_login(dir: &Path, port: u16) -> Option<Res<String>> {
    let cli = PathBuf::from("tailscale");
    if WIN || output(&cli, &["version"]).is_none() {
        return None;
    }
    note(dir, tr("Tailscale ya está instalado, pero apagado o sin sesión: acepta la contraseña de administrador para conectarlo."), "");
    let mut c = Command::new("pkexec");
    c.args(["sh", "-c", "command -v systemctl >/dev/null && systemctl enable --now tailscaled; exec tailscale up --timeout=15m"]);
    let ok = login(dir, c);
    let ip = output(&cli, &["ip", "-4"]).and_then(|o| o.lines().next().map(String::from)).filter(|l| !l.is_empty());
    Some(match (ok, ip) {
        (Ok(true), Some(i)) => Ok(with_port(&i, port)),
        _ => err(tr("Tailscale está instalado pero no se pudo conectar. Ejecuta «sudo tailscale up» en una terminal y vuelve a elegirlo.")),
    })
}

/// Lanza `tailscale up`, abre el enlace de inicio de sesión si lo pide y espera. `true` si terminó bien.
fn login(dir: &Path, mut c: Command) -> Res<bool> {
    let mut child = quiet(&mut c).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ctx(tr("no pude ejecutar tailscale"))?;
    let streams: Vec<Box<dyn std::io::Read + Send>> = vec![Box::new(child.stdout.take().unwrap()), Box::new(child.stderr.take().unwrap())];
    for s in streams {
        let d = dir.to_path_buf();
        std::thread::spawn(move || {
            for l in BufReader::new(s).lines().map_while(Result::ok) {
                if let Some(u) = l.split_whitespace().find(|w| w.starts_with("https://login.tailscale.com/")) {
                    note(&d, tr("Tailscale: inicia sesión en el enlace (se abrió en tu navegador). Luego invita a tus amigos desde login.tailscale.com → Users, o comparte esta máquina (Machines → Share)."), u);
                    open_url(u);
                }
            }
        });
    }
    Ok(child.wait().is_ok_and(|s| s.success()))
}

fn walkdir(d: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut st = vec![d.to_path_buf()];
    while let Some(x) = st.pop() {
        for e in fs::read_dir(&x).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                st.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out
}

// ───────────────────────────── ZeroTier ─────────────────────────────

fn zt_cli() -> (PathBuf, Vec<&'static str>) {
    if WIN {
        (PathBuf::from(r"C:\ProgramData\ZeroTier\One\zerotier-one_x64.exe"), vec!["-q"])
    } else {
        (PathBuf::from("zerotier-cli"), vec![])
    }
}

fn zt_ip(net: &str) -> Option<Option<String>> {
    let (cli, pre) = zt_cli();
    let mut a = pre.clone();
    a.extend(["-j", "listnetworks"]);
    let j: serde_json::Value = serde_json::from_str(&output(&cli, &a)?).ok()?;
    let n = j.as_array()?.iter().find(|n| json_str(&n["nwid"]).eq_ignore_ascii_case(net))?;
    Some(n["assignedAddresses"].as_array().and_then(|v| v.iter().map(json_str).find(|a| a.contains('.'))).map(|a| a.split('/').next().unwrap_or("").to_string()))
}

fn zerotier(dir: &Path, port: u16, net: &str) -> Res<String> {
    let net = net.trim();
    if net.len() != 16 || !net.chars().all(|c| c.is_ascii_hexdigit()) {
        note(dir, tr("ZeroTier: crea una red gratis en my.zerotier.com, copia su ID (16 caracteres) y pégalo en Ajustes → ID de red."), "https://my.zerotier.com");
        return err(tr("ZeroTier: falta el ID de red (Ajustes). Créala gratis en my.zerotier.com."));
    }
    if zt_ip(net).is_none() {
        note(dir, tr("ZeroTier: instalando y uniéndose a la red (acepta la contraseña de administrador)…"), "");
        if WIN {
            let (exe, _) = zt_cli();
            if !exe.is_file() {
                let msi = hosts_dir().join("zerotier.msi");
                download("https://download.zerotier.com/dist/ZeroTier%20One.msi", &msi, "ZeroTier")?;
                quiet(&mut Command::new("msiexec")).arg("/i").arg(&msi).args(["/passive", "/norestart"]).status().ctx(tr("no pude abrir el instalador"))?;
            }
            let home = home();
            let script = format!(
                "& '{}' -q join {net}; Copy-Item 'C:\\ProgramData\\ZeroTier\\One\\authtoken.secret' '{}\\.zeroTierOneAuthToken' -Force",
                exe.display(),
                home.display()
            );
            quiet(&mut Command::new("powershell"))
                .args(["-NoProfile", "-Command", &format!("Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile','-Command',\"{}\"", script.replace('"', "`\""))])
                .status()
                .ctx(tr("no pude pedir permisos de administrador"))?;
        } else {
            let user = std::env::var("USER").unwrap_or_default();
            let home = home();
            let script = format!(
                "set -e\nif ! command -v zerotier-cli >/dev/null 2>&1; then\n  if command -v pacman >/dev/null 2>&1; then pacman -S --noconfirm --needed zerotier-one; else curl -s https://install.zerotier.com | bash; fi\nfi\nsystemctl enable --now zerotier-one\nfor i in 1 2 3 4 5 6 7 8 9 10; do [ -f /var/lib/zerotier-one/authtoken.secret ] && break; sleep 1; done\nzerotier-cli join {net}\ncp /var/lib/zerotier-one/authtoken.secret '{h}/.zeroTierOneAuthToken'\nchown '{user}' '{h}/.zeroTierOneAuthToken'\nchmod 600 '{h}/.zeroTierOneAuthToken'\n",
                h = home.display()
            );
            let st = Command::new("pkexec").args(["sh", "-c", &script]).stdin(Stdio::null()).status().ctx(tr("no pude pedir permisos (pkexec)"))?;
            if !st.success() {
                return err(tr("ZeroTier: la instalación se canceló o falló. Instálalo con tu gestor de paquetes (zerotier-one) y vuelve a elegirlo."));
            }
        }
    }
    note(dir, tr("ZeroTier: en my.zerotier.com → tu red → Members, marca «Auth» en este equipo (y luego en el de cada amigo). Tus amigos instalan ZeroTier y se unen con el mismo ID de red."), "https://my.zerotier.com");
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(20 * 60) {
        if let Some(Some(ip)) = zt_ip(net) {
            if !ip.is_empty() {
                return Ok(with_port(&ip, port));
            }
        }
        std::thread::sleep(Duration::from_secs(3));
    }
    err(tr("ZeroTier: este equipo no fue autorizado en la red a tiempo."))
}

// ───────────────────────────── IP propia ─────────────────────────────

fn upnp(port: u16, lan: &str) -> Option<String> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.set_read_timeout(Some(Duration::from_millis(700))).ok()?;
    let msg = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n";
    sock.send_to(msg.as_bytes(), "239.255.255.250:1900").ok()?;
    let mut buf = [0u8; 2048];
    let t = Instant::now();
    let mut locations = Vec::new();
    while t.elapsed() < Duration::from_secs(3) {
        if let Ok((n, _)) = sock.recv_from(&mut buf) {
            let r = String::from_utf8_lossy(&buf[..n]).to_string();
            if let Some(l) = r.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("location")).map(|(_, v)| v.trim().to_string())) {
                if !locations.contains(&l) {
                    locations.push(l);
                }
            }
        }
    }
    for loc in locations {
        let Ok(xml) = get_string(&loc) else { continue };
        let base = loc.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
        for svc in ["urn:schemas-upnp-org:service:WANIPConnection:2", "urn:schemas-upnp-org:service:WANIPConnection:1", "urn:schemas-upnp-org:service:WANPPPConnection:1"] {
            let Some(i) = xml.find(svc) else { continue };
            let rest = &xml[i..];
            let Some(a) = rest.find("<controlURL>") else { continue };
            let Some(b) = rest[a..].find("</controlURL>") else { continue };
            let ctl = rest[a + 12..a + b].trim();
            let url = if ctl.starts_with("http") { ctl.to_string() } else { format!("{base}/{}", ctl.trim_start_matches('/')) };
            let soap = |action: &str, args: &str| {
                let body = format!("<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{svc}\">{args}</u:{action}></s:Body></s:Envelope>");
                let sa = format!("\"{svc}#{action}\"");
                post_raw(&url, &[("Content-Type", "text/xml; charset=\"utf-8\""), ("SOAPAction", &sa)], &body)
            };
            let add = soap(
                "AddPortMapping",
                &format!("<NewRemoteHost></NewRemoteHost><NewExternalPort>{port}</NewExternalPort><NewProtocol>TCP</NewProtocol><NewInternalPort>{port}</NewInternalPort><NewInternalClient>{lan}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>mc-server-tool</NewPortMappingDescription><NewLeaseDuration>0</NewLeaseDuration>"),
            );
            if !matches!(add, Ok((200, _))) {
                continue;
            }
            let ext = soap("GetExternalIPAddress", "").ok().and_then(|(_, t)| {
                let a = t.find("<NewExternalIPAddress>")? + 22;
                let b = t[a..].find('<')?;
                Some(t[a..a + b].trim().to_string())
            });
            return Some(ext.unwrap_or_default());
        }
    }
    None
}

fn private_ip(ip: &str) -> bool {
    let Ok(a) = ip.parse::<std::net::Ipv4Addr>() else { return false };
    let o = a.octets();
    a.is_private() || (o[0] == 100 && (64..128).contains(&o[1]))
}

fn own(dir: &Path, port: u16) -> Res<String> {
    let lan = lan_ip();
    note(dir, tr("IP propia: intentando abrir el puerto en el router (UPnP)…"), "");
    let mapped = upnp(port, &lan);
    let public = get_string("https://api.ipify.org").map(|s| s.trim().to_string()).unwrap_or_default();
    if public.is_empty() {
        return err(tr("No pude averiguar tu IP pública (¿sin internet?)."));
    }
    let manual = trf!("Abre el puerto a mano: entra al router (normalmente http://192.168.1.1 o http://192.168.0.1), busca «Reenvío de puertos / Port forwarding» y añade TCP {} → {}:{}. Tu IP pública puede cambiar al reiniciar el router.", port, lan, port);
    match mapped {
        Some(ext) if !ext.is_empty() && private_ip(&ext) => {
            note(dir, trf!("Tu proveedor usa CGNAT (el router tiene la IP {}): abrir puertos no sirve. Usa playit.gg.", ext), "");
        }
        Some(_) => note(dir, trf!("Puerto {} abierto solo con UPnP. Si tus amigos no entran, revisa el firewall del equipo.", port), ""),
        None => note(dir, manual, ""),
    }
    Ok(with_port(&public, port))
}

// ───────────────────────────── e4mc ─────────────────────────────

/// Instala el mod e4mc en el servidor si hace falta. La dirección la da el propio mod al arrancar
/// («Domain assigned: …» en la consola) y cambia en cada arranque.
fn e4mc(dir: &Path) -> Res<String> {
    let meta = crate::core::load_meta(dir);
    let loader = crate::core::Loader::from_id(meta.get("loader").map(String::as_str).unwrap_or("VANILLA"));
    if !loader.modded() {
        return Err(tr("e4mc es un mod: solo funciona con Fabric, Quilt, Forge o NeoForge.").into());
    }
    let mods = dir.join("mods");
    let has = fs::read_dir(&mods).into_iter().flatten().flatten().any(|e| {
        let n = e.file_name().to_string_lossy().to_lowercase();
        n.starts_with("e4mc") && n.ends_with(".jar")
    });
    if !has {
        let mc = meta.get("mc").cloned().unwrap_or_default();
        let l = loader.name().to_lowercase();
        let loaders = if l == "quilt" { r#"["quilt","fabric"]"#.to_string() } else { format!(r#"["{l}"]"#) };
        let url = format!(
            "https://api.modrinth.com/v2/project/e4mc/version?loaders={}&game_versions={}",
            enc(&loaders),
            enc(&format!(r#"["{mc}"]"#))
        );
        let vs = get_json(&url)?;
        let arr = vs.as_array().cloned().unwrap_or_default();
        let v = arr.iter().find(|v| v["version_type"] == "release").or(arr.first()).ok_or_else(|| trf!("e4mc no está disponible para {} {}.", loader.name(), mc))?;
        let files = v["files"].as_array().cloned().unwrap_or_default();
        let f = files.iter().find(|f| f["primary"] == true).or(files.first()).ok_or_else(|| tr("la versión no tiene archivos").to_string())?;
        fs::create_dir_all(&mods).map_err(|e| e.to_string())?;
        let dest = mods.join(json_str(&f["filename"]));
        download(&json_str(&f["url"]), &dest, "e4mc")?;
        let sha = json_str(&f["hashes"]["sha1"]);
        if !sha.is_empty() {
            verify(&dest, "SHA-1", &sha)?;
        }
    }
    let addr = status(dir).addr;
    if addr.is_empty() {
        note(dir, tr("La dirección de e4mc aparece al encender el servidor y cambia en cada arranque."), "");
    }
    Ok(addr)
}

/// La consola del servidor dio la dirección de e4mc.
pub fn e4mc_domain(dir: &Path, domain: &str) {
    if kind_of(dir) == Kind::E4mc {
        set(dir, |s| {
            s.addr = domain.to_string();
            s.note.clear();
            s.url.clear();
        });
    }
}

/// El servidor se apagó o va a arrancar: la dirección de e4mc ya no vale.
pub fn e4mc_reset(dir: &Path) {
    if kind_of(dir) == Kind::E4mc {
        set(dir, |s| {
            s.addr.clear();
            s.note = tr("La dirección de e4mc aparece al encender el servidor y cambia en cada arranque.").into();
        });
    }
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    /// Necesita red: `cargo test e4mc -- --ignored`.
    #[test]
    #[ignore]
    fn e4mc_installs_mod() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let d = std::env::temp_dir().join(format!("mcst-e4mc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("mc-server-tool.properties"), "loader=FABRIC\nmc=1.21.1\nhost=e4mc\n").unwrap();
        assert_eq!(super::e4mc(&d).unwrap(), "");
        let jar = std::fs::read_dir(d.join("mods")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).find(|n| n.starts_with("e4mc"));
        println!("instalado: {jar:?}");
        assert!(jar.is_some());
        super::e4mc_domain(&d, "ejemplo.e4mc.link");
        assert_eq!(super::status(&d).addr, "ejemplo.e4mc.link");
        std::fs::write(d.join("mc-server-tool.properties"), "loader=PAPER\nmc=1.21.1\nhost=e4mc\n").unwrap();
        assert!(super::e4mc(&d).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
