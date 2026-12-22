//! Utilidades: .properties, red, archivos comprimidos, rutas, portapapeles y el registro de progreso.

use crate::i18n::tr;
use crate::trf;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

pub type Res<T> = Result<T, String>;

pub fn err<T>(s: impl Into<String>) -> Res<T> {
    Err(s.into())
}

pub trait Ctx<T> {
    fn ctx(self, what: &str) -> Res<T>;
}

impl<T, E: std::fmt::Display> Ctx<T> for Result<T, E> {
    fn ctx(self, what: &str) -> Res<T> {
        self.map_err(|e| format!("{what}: {e}"))
    }
}

pub const WIN: bool = cfg!(windows);
pub const MAC: bool = cfg!(target_os = "macos");
pub const JAVA_EXE: &str = if WIN { "java.exe" } else { "java" };
pub const UA: &str = concat!("mc-server-tool/", env!("CARGO_PKG_VERSION"), " (Minecraft server manager)");

// ───────────────────────────── progreso ─────────────────────────────

/// Lo que va contando una tarea larga (crear servidor, descargar Java...). La ventana de progreso lo lee.
#[derive(Default)]
pub struct Prog {
    pub lines: Vec<String>,
    pub label: String,
    pub done: u64,
    pub total: i64,
    pub version: u64,
}

pub static PROG: Mutex<Prog> = Mutex::new(Prog { lines: Vec::new(), label: String::new(), done: 0, total: 0, version: 0 });

pub fn log(s: impl Into<String>) {
    let mut p = PROG.lock().unwrap();
    p.lines.push(s.into());
    p.version += 1;
}

pub fn progress(label: &str, done: u64, total: i64) {
    let mut p = PROG.lock().unwrap();
    p.label = label.to_string();
    p.done = done;
    p.total = total;
    p.version += 1;
}

// ───────────────────────────── .properties ─────────────────────────────

/// Lee un .properties al estilo Java (escapes \: \= \\ \uXXXX, líneas continuadas).
pub fn read_props(file: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(text) = fs::read_to_string(file) else { return out };
    let mut logical = String::new();
    for raw in text.lines() {
        let line = if logical.is_empty() { raw.trim_start() } else { raw.trim_start() };
        if logical.is_empty() && (line.starts_with('#') || line.starts_with('!') || line.is_empty()) {
            continue;
        }
        // continuación: número impar de \ al final
        let trailing = line.chars().rev().take_while(|c| *c == '\\').count();
        if trailing % 2 == 1 {
            logical.push_str(&line[..line.len() - 1]);
            continue;
        }
        logical.push_str(line);
        let l = std::mem::take(&mut logical);
        let (k, v) = split_prop(&l);
        out.insert(unescape(&k), unescape(&v));
    }
    out
}

fn split_prop(l: &str) -> (String, String) {
    let mut key = String::new();
    let mut chars = l.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            key.push(c);
            if let Some(n) = chars.next() {
                key.push(n);
            }
            continue;
        }
        if c == '=' || c == ':' || c.is_whitespace() {
            let rest: String = chars.collect();
            let rest = rest.trim_start();
            let rest = if c.is_whitespace() { rest.strip_prefix(['=', ':']).unwrap_or(rest).trim_start() } else { rest };
            return (key, rest.to_string());
        }
        key.push(c);
    }
    (key, String::new())
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\x0c'),
            Some('u') => {
                let hex: String = it.by_ref().take(4).collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

fn escape(s: &str, key: bool) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '=' | ':' | '#' | '!' => {
                out.push('\\');
                out.push(c)
            }
            ' ' if key || i == 0 => out.push_str("\\ "),
            _ => out.push(c),
        }
    }
    out
}

pub fn write_props(file: &Path, map: &BTreeMap<String, String>, comment: &str) -> Res<()> {
    let mut s = format!("#{comment}\n");
    for (k, v) in map {
        s.push_str(&escape(k, true));
        s.push('=');
        s.push_str(&escape(v, false));
        s.push('\n');
    }
    fs::write(file, s).ctx(tr("no pude guardar"))
}

/// server.properties tal cual (Minecraft no escapa casi nada): leer una clave.
pub fn get_prop(file: &Path, key: &str, def: &str) -> String {
    if let Ok(text) = fs::read_to_string(file) {
        for line in text.lines() {
            if line.starts_with('#') {
                continue;
            }
            if let Some(eq) = line.find('=') {
                if eq > 0 && line[..eq].trim() == key {
                    return line[eq + 1..].trim().to_string();
                }
            }
        }
    }
    def.to_string()
}

/// Cambia claves de server.properties conservando el resto del archivo.
pub fn set_props(file: &Path, values: &[(&str, String)]) -> Res<()> {
    let text = fs::read_to_string(file).unwrap_or_default();
    let mut left: Vec<(&str, String)> = values.to_vec();
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    for line in lines.iter_mut() {
        if line.starts_with('#') {
            continue;
        }
        if let Some(eq) = line.find('=') {
            let k = line[..eq].trim().to_string();
            if let Some(pos) = left.iter().position(|(kk, _)| *kk == k) {
                let (kk, v) = left.remove(pos);
                *line = format!("{kk}={v}");
            }
        }
    }
    for (k, v) in left {
        lines.push(format!("{k}={v}"));
    }
    let mut s = lines.join("\n");
    s.push('\n');
    fs::write(file, s).ctx(tr("no pude guardar server.properties"))
}

// ───────────────────────────── versiones y formatos ─────────────────────────────

pub fn cmp_ver(a: &str, b: &str) -> std::cmp::Ordering {
    let x: Vec<u64> = a.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse().unwrap_or(0)).collect();
    let y: Vec<u64> = b.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse().unwrap_or(0)).collect();
    for (p, q) in x.iter().zip(y.iter()) {
        if p != q {
            return p.cmp(q);
        }
    }
    x.len().cmp(&y.len())
}

pub fn fmt_bytes(b: i64) -> String {
    if b < 0 {
        return "?".into();
    }
    let f = b as f64;
    if b >= 1 << 30 {
        format!("{:.1} GB", f / (1u64 << 30) as f64)
    } else if b >= 1 << 20 {
        format!("{:.0} MB", f / (1u64 << 20) as f64)
    } else {
        format!("{:.0} KB", f / 1024.0)
    }
}

pub fn ago(ms: u128) -> String {
    let s = ms / 1000;
    if s < 60 {
        tr("hace un momento").into()
    } else if s < 3600 {
        trf!("hace {} min", s / 60)
    } else if s < 86400 {
        trf!("hace {} h", s / 3600)
    } else {
        trf!("hace {} días", s / 86400)
    }
}

pub fn now_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

pub fn mtime(p: &Path) -> i64 {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn fmt_date(ms: i64, fmt: &str) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_millis_opt(ms) {
        chrono::LocalResult::Single(d) => d.format(fmt).to_string(),
        _ => String::new(),
    }
}

/// UUID "OfflinePlayer:<nombre>" (versión 3, MD5), el que usan los servidores no premium.
pub fn offline_uuid(name: &str) -> String {
    use md5::{Digest, Md5};
    let mut h: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
    h[6] = (h[6] & 0x0f) | 0x30;
    h[8] = (h[8] & 0x3f) | 0x80;
    uuid_str(&h)
}

pub fn uuid_str(b: &[u8]) -> String {
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

// ───────────────────────────── red ─────────────────────────────

/// Un solo cliente para toda la app: reutiliza conexiones (sin repetir el saludo TLS) y la configuración de certificados.
fn agent() -> ureq::Agent {
    static A: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    A.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_body(Some(Duration::from_secs(600)))
            .max_idle_connections_per_host(8)
            .user_agent(UA)
            .build()
            .into()
    })
    .clone()
}

pub fn get_string(url: &str) -> Res<String> {
    let mut r = agent().get(url).call().map_err(|e| format!("{e} ({url})"))?;
    r.body_mut().with_config().limit(64 << 20).read_to_string().ctx(tr("respuesta no válida"))
}

/// GET que devuelve el código HTTP sin fallar (para 404/204).
pub fn get_status(url: &str) -> Res<(u16, String)> {
    let a: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .user_agent(UA)
        .build()
        .into();
    let mut r = a.get(url).call().map_err(|e| e.to_string())?;
    let code = r.status().as_u16();
    let body = r.body_mut().read_to_string().unwrap_or_default();
    Ok((code, body))
}

pub fn head_ok(url: &str) -> bool {
    let a: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .user_agent(UA)
        .build()
        .into();
    a.head(url).call().map(|r| r.status().as_u16() == 200).unwrap_or(false)
}

/// POST con cuerpo JSON (y cabecera Authorization opcional); devuelve el JSON de respuesta aunque sea un error HTTP.
pub fn post_json(url: &str, body: &serde_json::Value, auth: Option<&str>) -> Res<serde_json::Value> {
    let a: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(UA)
        .build()
        .into();
    let mut req = a.post(url).header("Content-Type", "application/json");
    if let Some(h) = auth {
        req = req.header("Authorization", h);
    }
    let mut r = req.send(body.to_string().as_bytes()).map_err(|e| format!("{e} ({url})"))?;
    let t = r.body_mut().read_to_string().unwrap_or_default();
    serde_json::from_str(&t).map_err(|_| trf!("respuesta rara de {}: {}", url, t.chars().take(200).collect::<String>()))
}

/// GET JSON con cabeceras (p. ej. x-api-key de CurseForge).
pub fn get_json_h(url: &str, headers: &[(&str, &str)]) -> Res<serde_json::Value> {
    let mut req = agent().get(url);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut r = req.call().map_err(|e| format!("{e}"))?;
    let t = r.body_mut().with_config().limit(64 << 20).read_to_string().ctx(tr("respuesta no válida"))?;
    serde_json::from_str(&t).ctx(tr("respuesta no válida"))
}

/// Respuesta de la API de GitHub.
pub enum Gh {
    Body(Vec<u8>),
    /// La dirección final de un archivo: ya va firmada y se descarga sin token.
    Moved(String),
}

/// GET a la API de GitHub con el token del usuario, si lo hay. El token solo sale hacia api.github.com:
/// las redirecciones no se siguen aquí y los errores llevan solo el código HTTP.
pub fn github(url: &str, accept: &str, token: Option<&str>) -> Res<Gh> {
    const API: &str = "https://api.github.com/";
    let mut url = url.to_string();
    for _ in 0..4 {
        if !url.starts_with(API) {
            return Ok(Gh::Moved(url));
        }
        let mut req = agent().get(&url).config().max_redirects(0).http_status_as_error(false).build().header("Accept", accept);
        if let Some(t) = token {
            req = req.header("Authorization", format!("Bearer {t}"));
        }
        let mut r = req.call().map_err(|e| e.to_string())?;
        match r.status().as_u16() {
            200 => return r.body_mut().with_config().limit(256 << 20).read_to_vec().map(Gh::Body).ctx(tr("respuesta no válida")),
            // también redirige dentro de la API si el repositorio cambió de nombre
            300..=399 => url = r.headers().get("location").and_then(|l| l.to_str().ok()).filter(|l| l.starts_with("https://")).ok_or(tr("respuesta no válida"))?.to_string(),
            n => return err(format!("HTTP {n}")),
        }
    }
    err(tr("respuesta no válida"))
}

pub fn get_bytes(url: &str, max: u64) -> Res<Vec<u8>> {
    let mut r = agent().get(url).call().map_err(|e| e.to_string())?;
    r.body_mut().with_config().limit(max).read_to_vec().ctx(tr("respuesta no válida"))
}

pub fn get_json(url: &str) -> Res<serde_json::Value> {
    serde_json::from_str(&get_string(url)?).ctx(tr("JSON no válido"))
}

pub fn download(url: &str, dest: &Path, label: &str) -> Res<()> {
    log(trf!("Descargando {}...", label));
    let r = agent().get(url).call().map_err(|e| trf!("no pude descargar {}: {}", label, e))?;
    let total: i64 = r.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(-1);
    let part = dest.with_file_name(format!("{}.part", dest.file_name().unwrap().to_string_lossy()));
    let mut out = io::BufWriter::new(fs::File::create(&part).ctx(tr("no pude crear el archivo"))?);
    let mut body = r.into_body();
    let mut reader = body.with_config().limit(u64::MAX).reader();
    let mut buf = vec![0u8; 1 << 16];
    let (mut done, mut last) = (0u64, std::time::Instant::now());
    loop {
        let n = reader.read(&mut buf).ctx(tr("descarga interrumpida"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).ctx(tr("no pude escribir"))?;
        done += n as u64;
        if last.elapsed() > Duration::from_millis(100) {
            last = std::time::Instant::now();
            progress(label, done, total);
        }
    }
    progress(label, done, total);
    out.flush().ctx(tr("no pude escribir"))?;
    drop(out);
    fs::rename(&part, dest).ctx(tr("no pude mover la descarga"))
}

pub fn verify(file: &Path, algo: &str, expected: &str) -> Res<()> {
    use sha1::Digest;
    let data = fs::read(file).ctx(tr("no pude leer"))?;
    let got: String = if algo == "SHA-1" {
        sha1::Sha1::digest(&data).iter().map(|b| format!("{b:02x}")).collect()
    } else {
        sha2::Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect()
    };
    if !got.eq_ignore_ascii_case(expected) {
        let _ = fs::remove_file(file);
        return err(trf!("el archivo descargado está corrupto ({} no coincide)", algo));
    }
    Ok(())
}

// ───────────────────────────── archivos ─────────────────────────────

pub fn unzip(zip: &Path, dest: &Path) -> Res<()> {
    let f = fs::File::open(zip).ctx(tr("no pude abrir el zip"))?;
    let mut a = zip::ZipArchive::new(io::BufReader::new(f)).ctx(tr("zip no válido"))?;
    for i in 0..a.len() {
        let mut e = a.by_index(i).ctx(tr("zip dañado"))?;
        let Some(rel) = e.enclosed_name() else { return err(trf!("ruta no válida en el zip: {}", format!("{:?}", e.name()))) };
        let out = dest.join(rel);
        if e.is_dir() {
            fs::create_dir_all(&out).ctx(tr("no pude crear carpeta"))?;
        } else {
            if let Some(p) = out.parent() {
                fs::create_dir_all(p).ctx(tr("no pude crear carpeta"))?;
            }
            let mut w = fs::File::create(&out).ctx(tr("no pude escribir"))?;
            io::copy(&mut e, &mut w).ctx(tr("no pude descomprimir"))?;
            #[cfg(unix)]
            if let Some(mode) = e.unix_mode() {
                use std::os::unix::fs::PermissionsExt;
                if mode & 0o111 != 0 {
                    let _ = fs::set_permissions(&out, fs::Permissions::from_mode(0o755));
                }
            }
        }
    }
    Ok(())
}

pub fn untar_gz(archive: &Path, dest: &Path) -> Res<()> {
    let f = fs::File::open(archive).ctx(tr("no pude abrir el archivo"))?;
    let mut t = tar::Archive::new(flate2::read::GzDecoder::new(io::BufReader::new(f)));
    t.set_preserve_permissions(true);
    t.unpack(dest).ctx(tr("no pude descomprimir"))
}

/// Comprime carpetas en un zip; las rutas quedan relativas a `base`.
pub fn zip_dirs(base: &Path, dirs: &[PathBuf], out: &Path) -> Res<()> {
    let f = fs::File::create(out).ctx(tr("no pude crear el zip"))?;
    let mut z = zip::ZipWriter::new(io::BufWriter::new(f));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
    let mut stack: Vec<PathBuf> = dirs.to_vec();
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            if p.file_name().is_some_and(|n| n == "session.lock") {
                continue;
            }
            let rel = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            let Ok(mut src) = fs::File::open(&p) else { continue }; // en uso: se salta
            z.start_file(rel, opts).ctx(tr("no pude escribir el zip"))?;
            io::copy(&mut src, &mut z).ctx(tr("no pude escribir el zip"))?;
        }
    }
    z.finish().ctx(tr("no pude cerrar el zip"))?;
    Ok(())
}

pub fn delete_tree(p: &Path) -> Res<()> {
    match fs::symlink_metadata(p) {
        Err(_) => Ok(()),
        Ok(m) if m.is_dir() => fs::remove_dir_all(p).ctx(tr("no pude borrar")),
        Ok(_) => fs::remove_file(p).ctx(tr("no pude borrar")),
    }
}

pub fn copy_tree(from: &Path, to: &Path) -> Res<()> {
    if from.is_file() {
        if let Some(p) = to.parent() {
            fs::create_dir_all(p).ctx(tr("no pude crear carpeta"))?;
        }
        fs::copy(from, to).ctx(tr("no pude copiar"))?;
        return Ok(());
    }
    fs::create_dir_all(to).ctx(tr("no pude crear carpeta"))?;
    for e in fs::read_dir(from).ctx(tr("no pude leer la carpeta"))?.flatten() {
        copy_tree(&e.path(), &to.join(e.file_name()))?;
    }
    Ok(())
}

/// Copia una carpeta sin tocar lo que ya exista en el destino. Devuelve cuántos archivos nuevos hay.
pub fn copy_missing(from: &Path, to: &Path) -> Res<usize> {
    let mut n = 0;
    fs::create_dir_all(to).ctx(tr("no pude crear carpeta"))?;
    for e in fs::read_dir(from).ctx(tr("no pude leer la carpeta"))?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            n += copy_missing(&src, &dst)?;
        } else if !dst.exists() {
            fs::copy(&src, &dst).ctx(tr("no pude copiar"))?;
            n += 1;
        }
    }
    Ok(n)
}

pub fn folder_size(p: &Path) -> i64 {
    let Ok(m) = fs::symlink_metadata(p) else { return 0 };
    if !m.is_dir() {
        return m.len() as i64;
    }
    fs::read_dir(p).map(|rd| rd.flatten().map(|e| folder_size(&e.path())).sum()).unwrap_or(0)
}

pub fn is_empty_dir(p: &Path) -> bool {
    fs::read_dir(p).map(|mut r| r.next().is_none()).unwrap_or(true)
}

pub fn safe_name(s: &str) -> String {
    let t: String = s.trim().chars().filter(|c| !"<>:\"/\\|?*".contains(*c)).collect();
    t.trim_end_matches(['.', ' ']).to_string()
}

// ───────────────────────────── sistema ─────────────────────────────

pub fn home() -> PathBuf {
    std::env::var_os(if WIN { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

pub fn app_dir() -> PathBuf {
    if WIN {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home).join("mc-server-tool")
    } else if MAC {
        home().join("Library/Application Support/mc-server-tool")
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share")).join("mc-server-tool")
    }
}

pub fn open_path(p: &Path) {
    let _ = fs::create_dir_all(if p.extension().is_some() && !p.is_dir() { p.parent().unwrap_or(p) } else { p });
    let prog = if WIN { "explorer" } else if MAC { "open" } else { "xdg-open" };
    let _ = std::process::Command::new(prog).arg(p).spawn();
}

pub fn open_url(url: &str) {
    let mut c = if WIN {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", url]);
        c
    } else {
        let mut c = std::process::Command::new(if MAC { "open" } else { "xdg-open" });
        c.arg(url);
        c
    };
    let _ = c.spawn();
}

/// POST con cuerpo y cabeceras propias (SOAP de UPnP).
pub fn post_raw(url: &str, headers: &[(&str, &str)], body: &str) -> Res<(u16, String)> {
    let a: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .http_status_as_error(false)
        .user_agent(UA)
        .build()
        .into();
    let mut req = a.post(url);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut r = req.send(body.as_bytes()).map_err(|e| e.to_string())?;
    Ok((r.status().as_u16(), r.body_mut().read_to_string().unwrap_or_default()))
}

pub fn copy_clipboard(text: &str) {
    use std::process::{Command, Stdio};
    let cmds: &[&[&str]] = if WIN {
        &[&["clip"]]
    } else if MAC {
        &[&["pbcopy"]]
    } else {
        &[&["wl-copy"], &["xclip", "-selection", "clipboard"], &["xsel", "-b", "-i"]]
    };
    for c in cmds {
        if let Ok(mut ch) = Command::new(c[0]).args(&c[1..]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            if let Some(mut i) = ch.stdin.take() {
                let _ = i.write_all(text.as_bytes());
            }
            let _ = ch.wait();
            return;
        }
    }
}

pub fn total_ram_mb() -> i64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(s) = fs::read_to_string("/proc/meminfo") {
            for l in s.lines() {
                if let Some(v) = l.strip_prefix("MemTotal:") {
                    return v.trim().trim_end_matches("kB").trim().parse::<i64>().unwrap_or(0) / 1024;
                }
            }
        }
        0
    }
    #[cfg(windows)]
    {
        let Ok(mut s) = sysinfo::System::new() else { return 0 };
        s.refresh_memory();
        (s.total_memory() / (1024 * 1024)) as i64
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        0
    }
}

/// Primer puerto libre desde 25565 que no esté en `used`.
pub fn free_port(used: &[i32]) -> i32 {
    for p in 25565..25665 {
        if used.contains(&p) {
            continue;
        }
        if std::net::TcpListener::bind(("0.0.0.0", p as u16)).is_ok() {
            return p;
        }
    }
    25565
}

pub fn json_str(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        o => o.to_string(),
    }
}

// ───────────────────────────── memoria ─────────────────────────────

#[cfg(all(target_os = "linux", target_env = "gnu"))]
extern "C" {
    fn mallopt(param: libc::c_int, value: libc::c_int) -> libc::c_int;
    fn malloc_trim(pad: libc::size_t) -> libc::c_int;
}

/// glibc da a cada hilo su propia zona de memoria (hasta 8 por núcleo) y casi nunca la devuelve:
/// con dos basta para una app de escritorio y se ahorran varios MB.
pub fn limit_arenas() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        const M_ARENA_MAX: libc::c_int = -8;
        mallopt(M_ARENA_MAX, 2);
    }
}

/// Devuelve al sistema la memoria que ya no se usa (tras una tarea grande o al cerrar el buscador).
pub fn trim_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        malloc_trim(0);
    }
}

/// Temperatura de la CPU en °C (Linux: hwmon de AMD/Intel, si no thermal_zone). En otros sistemas, None.
pub fn cpu_temp() -> Option<i64> {
    #[cfg(target_os = "linux")]
    {
        let read = |p: &std::path::Path| std::fs::read_to_string(p).ok()?.trim().parse::<i64>().ok().map(|m| m / 1000);
        for e in std::fs::read_dir("/sys/class/hwmon").ok()?.flatten() {
            let d = e.path();
            let name = std::fs::read_to_string(d.join("name")).unwrap_or_default();
            if matches!(name.trim(), "k10temp" | "zenpower" | "coretemp" | "cpu_thermal" | "k8temp") {
                // coretemp: «Package id 0»; k10temp: Tctl (temp1)
                for i in 1..=10 {
                    let label = std::fs::read_to_string(d.join(format!("temp{i}_label"))).unwrap_or_default();
                    if label.starts_with("Package") || label.starts_with("Tctl") || label.starts_with("Tdie") {
                        if let Some(t) = read(&d.join(format!("temp{i}_input"))) {
                            return Some(t);
                        }
                    }
                }
                if let Some(t) = read(&d.join("temp1_input")) {
                    return Some(t);
                }
            }
        }
        for e in std::fs::read_dir("/sys/class/thermal").ok()?.flatten() {
            let d = e.path();
            let ty = std::fs::read_to_string(d.join("type")).unwrap_or_default();
            if ty.contains("x86_pkg") || ty.contains("cpu") || ty.contains("soc") {
                if let Some(t) = read(&d.join("temp")) {
                    return Some(t);
                }
            }
        }
        None
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}
