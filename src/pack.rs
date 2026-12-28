//! Mods y clientes: de qué lado es cada mod (Modrinth + metadatos), importar modpacks/zips/carpetas,
//! el pack para clientes (sin los mods de servidor) y modSyncer.

use crate::i18n::tr;
use crate::trf;
use crate::core::Loader;
use crate::mods;
use crate::util::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MODSYNCER: &[u8] = include_bytes!("../assets/modsyncer.jar");
pub const MODSYNCER_NAME: &str = "modsyncer-2.0.0.jar";
/// Lado decidido por nosotros o por el modpack (nombre de archivo → client/server/both).
const SIDES_FILE: &str = ".mcst-sides.txt";
/// De dónde se descargó cada mod (nombre → URL), para que modSyncer baje de la fuente y no del servidor.
const SOURCES_FILE: &str = ".mcst-sources.txt";

pub fn record_source(mods: &Path, name: &str, url: &str) {
    let f = mods.join(SOURCES_FILE);
    let mut m: BTreeMap<String, String> = fs::read_to_string(&f).unwrap_or_default().lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).collect();
    m.insert(name.to_string(), url.to_string());
    let _ = fs::write(f, m.iter().map(|(a, b)| format!("{a}\t{b}\n")).collect::<String>());
}

fn sources(mods: &Path) -> BTreeMap<String, String> {
    fs::read_to_string(mods.join(SOURCES_FILE)).unwrap_or_default().lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// Proyectos de Modrinth de los jars que ya hay (para no volver a bajar dependencias).
pub fn installed_projects(mods_dir: &Path) -> HashSet<String> {
    let hashes: Vec<String> = jars_in(mods_dir).iter().map(|(p, _)| sha1_of(p)).collect();
    modrinth(&hashes).into_values().map(|m| m.project).filter(|p| !p.is_empty()).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Both,
    /// Solo cliente: en el servidor va desactivado, pero entra en el pack para clientes.
    Client,
    /// Solo servidor: no entra en el pack para clientes.
    Server,
}

impl Side {
    fn id(self) -> &'static str {
        match self {
            Side::Both => "both",
            Side::Client => "client",
            Side::Server => "server",
        }
    }
    fn from_id(s: &str) -> Option<Side> {
        match s {
            "both" => Some(Side::Both),
            "client" => Some(Side::Client),
            "server" => Some(Side::Server),
            _ => None,
        }
    }
}

/// Nombre sin ".disabled".
pub fn plain_name(p: &Path) -> String {
    let n = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    n.strip_suffix(".disabled").map(String::from).unwrap_or(n)
}

fn read_sides(mods: &Path) -> BTreeMap<String, Side> {
    fs::read_to_string(mods.join(SIDES_FILE))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter_map(|(n, s)| Side::from_id(s.trim()).map(|s| (n.to_string(), s)))
        .collect()
}

fn write_sides(mods: &Path, m: &BTreeMap<String, Side>) {
    let t: String = m.iter().map(|(n, s)| format!("{n}\t{}\n", s.id())).collect();
    let _ = fs::write(mods.join(SIDES_FILE), t);
}


/// Estos jars son solo del servidor: no entran en el pack para clientes.
pub fn mark_server(mods: &Path, names: &[String]) {
    let mut m = read_sides(mods);
    m.extend(names.iter().map(|n| (n.clone(), Side::Server)));
    write_sides(mods, &m);
}

// ───────────────────────────── sha1 y Modrinth ─────────────────────────────

/// «ruta|fecha|tamaño» → SHA-1. Se guarda entre sesiones: un servidor con muchos mods no se vuelve a leer entero
/// cada vez que se abre la app. `true`: hay alguno sin guardar.
static SHA: Mutex<Option<(HashMap<String, String>, bool)>> = Mutex::new(None);

fn sha_file() -> PathBuf {
    app_dir().join("sha1.tsv")
}

fn read_shas(t: &str) -> HashMap<String, String> {
    t.lines().filter_map(|l| l.split_once('\t')).filter(|(h, _)| h.len() == 40).map(|(h, k)| (k.to_string(), h.to_string())).collect()
}

/// Los de archivos que siguen ahí: los demás no se guardan.
fn write_shas(m: &HashMap<String, String>) -> String {
    m.iter().filter(|(k, _)| k.rsplitn(3, '|').nth(2).is_some_and(|p| Path::new(p).exists())).map(|(k, h)| format!("{h}\t{k}\n")).collect()
}

fn save_shas() {
    let mut g = SHA.lock().unwrap();
    if let Some((m, dirty)) = g.as_mut().filter(|g| g.1) {
        let _ = fs::create_dir_all(app_dir());
        *dirty = fs::write(sha_file(), write_shas(m)).is_err();
    }
}

pub fn sha1_of(p: &Path) -> String {
    let md = fs::metadata(p).ok();
    let key = format!("{}|{}|{}", p.display(), mtime(p), md.map(|m| m.len()).unwrap_or(0));
    let load = || (read_shas(&fs::read_to_string(sha_file()).unwrap_or_default()), false);
    if let Some(h) = SHA.lock().unwrap().get_or_insert_with(load).0.get(&key) {
        return h.clone();
    }
    use sha1::Digest;
    let mut h = sha1::Sha1::new();
    let Ok(mut f) = fs::File::open(p) else { return String::new() };
    let mut buf = vec![0u8; 1 << 16];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => h.update(&buf[..n]),
            Err(_) => return String::new(),
        }
    }
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if let Some(g) = SHA.lock().unwrap().as_mut() {
        g.0.insert(key, hex.clone());
        g.1 = true;
    }
    hex
}

/// `f` de cada archivo, en varios hilos a la vez y en el mismo orden.
fn parallel<R: Send>(files: &[PathBuf], f: impl Fn(&Path) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8).min(files.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = Mutex::new(Vec::with_capacity(files.len()));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(p) = files.get(i) else { break };
                let r = f(p);
                done.lock().unwrap().push((i, r));
            });
        }
    });
    let mut v = done.into_inner().unwrap();
    v.sort_by_key(|r| r.0);
    v.into_iter().map(|r| r.1).collect()
}

/// Calcula el SHA-1 y lee los datos de esos mods: quedan en las cachés.
fn warm(files: &[PathBuf]) {
    parallel(files, |p| {
        sha1_of(p);
        mods::read(p);
    });
    save_shas();
}

/// Lo que Modrinth sabe de un archivo (todo vacío si no lo conoce).
#[derive(Clone, Default)]
pub struct Mr {
    pub client: String,
    pub server: String,
    pub project: String,
    pub url: String,
}

/// sha1 → datos de Modrinth.
static MR: Mutex<Option<HashMap<String, Mr>>> = Mutex::new(None);

fn mr_file() -> PathBuf {
    app_dir().join("modrinth-sides.json")
}

fn mr_load() {
    let mut g = MR.lock().unwrap();
    if g.is_none() {
        let raw: HashMap<String, Vec<String>> = fs::read_to_string(mr_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let m: HashMap<String, Mr> = raw
            .into_iter()
            .filter(|(_, v)| v.len() == 4)
            .map(|(k, v)| (k, Mr { client: v[0].clone(), server: v[1].clone(), project: v[2].clone(), url: v[3].clone() }))
            .collect();
        *g = Some(m);
    }
}

fn modrinth(hashes: &[String]) -> HashMap<String, Mr> {
    mr_load();
    let missing: Vec<String> = {
        let g = MR.lock().unwrap();
        let m = g.as_ref().unwrap();
        hashes.iter().filter(|h| !h.is_empty() && !m.contains_key(*h)).cloned().collect()
    };
    if !missing.is_empty() {
        let mut found: HashMap<String, Mr> = missing.iter().map(|h| (h.clone(), Mr::default())).collect();
        for chunk in missing.chunks(400) {
            let Ok(v) = post_json("https://api.modrinth.com/v2/version_files", &serde_json::json!({"hashes": chunk, "algorithm": "sha1"}), None) else {
                // sin conexión: no guardar negativos
                return lookup(hashes);
            };
            let mut proj_of: HashMap<String, String> = HashMap::new();
            let mut url_of: HashMap<String, String> = HashMap::new();
            if let Some(o) = v.as_object() {
                for (h, ver) in o {
                    proj_of.insert(h.clone(), json_str(&ver["project_id"]));
                    let f = ver["files"].as_array().and_then(|fs| fs.iter().find(|f| json_str(&f["hashes"]["sha1"]) == *h)).map(|f| json_str(&f["url"])).unwrap_or_default();
                    url_of.insert(h.clone(), f);
                }
            }
            let ids: Vec<String> = proj_of.values().cloned().collect::<HashSet<_>>().into_iter().collect();
            let mut sides: HashMap<String, (String, String)> = HashMap::new();
            for ic in ids.chunks(100) {
                let url = format!("https://api.modrinth.com/v2/projects?ids={}", urlencode(&serde_json::to_string(ic).unwrap_or_default()));
                if let Ok(arr) = get_json(&url) {
                    for p in arr.as_array().into_iter().flatten() {
                        sides.insert(json_str(&p["id"]), (json_str(&p["client_side"]), json_str(&p["server_side"])));
                    }
                }
            }
            for (h, pid) in proj_of {
                let (c, sv) = sides.get(&pid).cloned().unwrap_or_default();
                let url = url_of.get(&h).cloned().unwrap_or_default();
                found.insert(h, Mr { client: c, server: sv, project: pid, url });
            }
        }
        let mut g = MR.lock().unwrap();
        let m = g.as_mut().unwrap();
        m.extend(found);
        let raw: HashMap<&String, [&String; 4]> = m.iter().map(|(k, v)| (k, [&v.client, &v.server, &v.project, &v.url])).collect();
        if let Ok(t) = serde_json::to_string(&raw) {
            let _ = fs::write(mr_file(), t);
        }
    }
    lookup(hashes)
}

fn lookup(hashes: &[String]) -> HashMap<String, Mr> {
    let g = MR.lock().unwrap();
    let m = g.as_ref().unwrap();
    hashes.iter().filter_map(|h| m.get(h).map(|v| (h.clone(), v.clone()))).collect()
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Lado de cada jar y por qué. Orden: decisión guardada > Modrinth > metadatos del mod > listas conocidas.
pub fn classify(mods_dir: &Path, files: &[PathBuf]) -> Vec<(Side, String)> {
    let saved = read_sides(mods_dir);
    warm(files);
    let hashes: Vec<String> = files.iter().map(|p| sha1_of(p)).collect();
    let mr = modrinth(&hashes);
    let mut out: Vec<(Side, String)> = files
        .iter()
        .zip(hashes.iter())
        .map(|(p, h)| {
            if plain_name(p).starts_with("modsyncer-") {
                return (Side::Both, String::new());
            }
            if let Some(s) = saved.get(&plain_name(p)) {
                return (*s, tr("marcado en el modpack o por ti").into());
            }
            if let Some(Mr { client: c, server: s, .. }) = mr.get(h).filter(|m| !m.client.is_empty() || !m.server.is_empty()) {
                if s == "unsupported" {
                    return (Side::Client, tr("Modrinth: solo cliente").into());
                }
                if c == "unsupported" {
                    return (Side::Server, tr("Modrinth: solo servidor").into());
                }
                if c == "optional" && s == "required" {
                    return (Side::Server, tr("Modrinth: el cliente no lo necesita").into());
                }
                // «opcional» en el servidor suele querer decir que ahí no hace nada
                if c == "required" && s == "optional" && mods::is_known_client(&mods::read(p).modid) {
                    return (Side::Client, tr("solo gráficos, sonido o interfaz").into());
                }
                return (Side::Both, String::new());
            }
            let i = mods::read(p);
            if let Some(r) = i.client {
                return (Side::Client, r);
            }
            if let Some(r) = i.server {
                return (Side::Server, r);
            }
            (Side::Both, String::new())
        })
        .collect();
    // si un mod que llevan los jugadores necesita otro, también lo llevan: Modrinth da Create por opcional en el cliente
    let info: Vec<mods::ModInfo> = files.iter().map(|p| mods::read(p)).collect();
    while let Some(i) = (0..out.len()).find(|&i| {
        out[i].0 == Side::Server && !info[i].modid.is_empty() && (0..out.len()).any(|j| out[j].0 == Side::Both && info[j].needs.iter().any(|n| !n.clash && n.modid == info[i].modid))
    }) {
        out[i] = (Side::Both, String::new());
    }
    // y una librería que el servidor no exige y solo piden mods de cliente se va con ellos (Creative Core con AmbientSounds)
    let optional: Vec<bool> = hashes.iter().map(|h| mr.get(h).is_some_and(|m| m.client == "required" && m.server == "optional")).collect();
    while let Some(i) = (0..out.len()).find(|&i| {
        let wants = |j: usize| j != i && info[j].needs.iter().any(|n| !n.clash && n.modid == info[i].modid);
        out[i].0 == Side::Both
            && optional[i]
            && !info[i].modid.is_empty()
            && !saved.contains_key(&plain_name(&files[i]))
            && (0..out.len()).any(|j| wants(j) && out[j].0 == Side::Client)
            && !(0..out.len()).any(|j| wants(j) && out[j].0 != Side::Client)
    }) {
        out[i] = (Side::Client, tr("solo lo usan mods de cliente").into());
    }
    out
}

fn jars_in(dir: &Path) -> Vec<(PathBuf, bool)> {
    let mut v: Vec<(PathBuf, bool)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter_map(|p| {
            let n = p.file_name()?.to_string_lossy().to_string();
            if n.ends_with(".jar") {
                Some((p, true))
            } else if n.ends_with(".jar.disabled") {
                Some((p, false))
            } else {
                None
            }
        })
        .collect();
    v.sort();
    v
}

// ───────────────────────────── pack para clientes ─────────────────────────────

pub struct ClientPack {
    /// (archivo en el servidor, nombre en el cliente, modid, obligatorio)
    pub mods: Vec<(PathBuf, String, String, bool)>,
    pub client_only_active: Vec<PathBuf>,
}

/// Lo que necesita un cliente: mods activos que no son de servidor + los de cliente desactivados en el servidor.
pub fn client_pack(dir: &Path) -> ClientPack {
    let md = dir.join("mods");
    let jars = jars_in(&md);
    let paths: Vec<PathBuf> = jars.iter().map(|j| j.0.clone()).collect();
    let sides = classify(&md, &paths);
    let mut mods = Vec::new();
    let mut client_only_active = Vec::new();
    for ((p, on), (side, _)) in jars.iter().zip(sides) {
        let take = match (on, side) {
            (true, Side::Server) => false,
            (true, Side::Client) => {
                client_only_active.push(p.clone());
                true
            }
            (true, Side::Both) => true,
            (false, Side::Client) => true,
            (false, _) => false,
        };
        if take {
            // los de solo cliente (minimapas, shaders, cosméticos) son opcionales en modSyncer
            mods.push((p.clone(), plain_name(p), mods::read(p).modid, side != Side::Client));
        }
    }
    ClientPack { mods, client_only_active }
}

/// Archivo en el servidor, nombre en el cliente, modid, obligatorio.
type PackMod = (PathBuf, String, String, bool);

/// Trozo del nombre de los jars que dependen de la gráfica y de su driver: en el equipo de otro pueden impedir que el
/// juego arranque. (El id de C2ME OpenCL va en un jar interior que no se lee.)
const GPU_JAR: &str = "accel-opencl";

/// Los mods de la instancia completa: los del pack y también los activos que un cliente no necesita para entrar pero
/// puede cargar (terreno, estructuras, rendimiento), para que la instancia sirva además para jugar solo.
pub fn instance_mods(dir: &Path) -> Vec<PackMod> {
    let md = dir.join("mods");
    let mut mods = client_pack(dir).mods;
    let rest: Vec<PathBuf> = jars_in(&md).into_iter().filter(|(p, on)| *on && !mods.iter().any(|m| m.0 == *p)).map(|j| j.0).collect();
    let hashes: Vec<String> = rest.iter().map(|p| sha1_of(p)).collect();
    let mr = modrinth(&hashes);
    let saved = read_sides(&md);
    for (p, h) in rest.into_iter().zip(hashes) {
        let i = mods::read(&p);
        let name = plain_name(&p);
        // lo marcado como solo de servidor se respeta
        let dedicated = match mr.get(&h).filter(|m| !m.client.is_empty()) {
            Some(m) => m.client == "unsupported",
            None => i.server.is_some(),
        };
        if !dedicated && saved.get(&name) != Some(&Side::Server) && !name.to_lowercase().contains(GPU_JAR) {
            mods.push((p, name, i.modid, false));
        }
    }
    mods
}

/// modSyncer es universal: va en cualquier servidor con mods (Forge, NeoForge, Fabric, Quilt) y en su pack para clientes.
pub fn modsyncer_fits(dir: &Path) -> bool {
    crate::server::of(dir).loader().modded()
}

pub fn ensure_modsyncer(dir: &Path) {
    if !modsyncer_fits(dir) {
        return;
    }
    let md = dir.join("mods");
    let _ = fs::create_dir_all(&md);
    for (p, _) in jars_in(&md) {
        let n = plain_name(&p);
        if n.starts_with("modsyncer-") && n != MODSYNCER_NAME {
            let _ = fs::remove_file(&p);
        }
    }
    let target = md.join(MODSYNCER_NAME);
    if !target.exists() && !md.join(format!("{MODSYNCER_NAME}.disabled")).exists() {
        let _ = fs::write(target, MODSYNCER);
    }
}

/// modsyncer/manifest.txt: lo que el mod del servidor ofrece a los clientes.
pub fn write_manifest(dir: &Path, pack: &ClientPack) {
    if !modsyncer_fits(dir) {
        return;
    }
    let ms = dir.join("modsyncer");
    let _ = fs::create_dir_all(ms.join("resourcepacks"));
    let mut t = String::from("# Escrito por mc-server-tool: kind, sha1, tamaño, nombre, modid, ruta, url de origen, obligatorio\n");
    let src = sources(&dir.join("mods"));
    let hashes: Vec<String> = pack.mods.iter().map(|(p, _, _, _)| sha1_of(p)).collect();
    let mr = modrinth(&hashes);
    for ((p, name, modid, req), h) in pack.mods.iter().zip(&hashes) {
        let rel = p.strip_prefix(dir).unwrap_or(p).to_string_lossy().replace('\\', "/");
        let size = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let url = src.get(name).cloned().filter(|u| u.starts_with("https://")).or_else(|| mr.get(h).map(|m| m.url.clone())).unwrap_or_default();
        t.push_str(&format!("mod\t{h}\t{size}\t{name}\t{modid}\t{rel}\t{url}\t{}\n", if *req { 1 } else { 0 }));
    }
    for e in fs::read_dir(ms.join("resourcepacks")).into_iter().flatten().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if !name.ends_with(".zip") {
            continue;
        }
        let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        t.push_str(&format!("resourcepack\t{}\t{size}\t{name}\t\tmodsyncer/resourcepacks/{name}\t\t0\n", sha1_of(&p)));
    }
    let f = ms.join("manifest.txt");
    if fs::read_to_string(&f).ok().as_deref() != Some(t.as_str()) {
        let _ = fs::write(f, t);
    }
}

/// Zip para clientes: mods/ (+ resourcepacks y lo que el modpack trae solo para clientes).
pub fn export_client_pack(dir: &Path, name: &str) -> Res<PathBuf> {
    let out = pack_dir(dir)?.join(format!("{}-clientes.zip", safe_name(name)));
    write_pack(dir, &client_pack(dir).mods, &out, "", &[], &HashSet::new())?;
    Ok(out)
}

/// Argumentos de Java para jugar, válidos con cualquier cantidad de RAM y de Java 8 en adelante. Son los de G1 que usa el
/// launcher oficial, con pausas cortas, más unos pocos que evitan tirones. La RAM no va: la decide cada jugador.
pub const CLIENT_JVM: &str = "-XX:+IgnoreUnrecognizedVMOptions -XX:+UnlockExperimentalVMOptions -XX:+UseG1GC -XX:MaxGCPauseMillis=50 -XX:G1NewSizePercent=20 -XX:G1ReservePercent=20 -XX:G1HeapRegionSize=16M -XX:+ParallelRefProcEnabled -XX:+ExplicitGCInvokesConcurrent -XX:+PerfDisableSharedMem -XX:+UseStringDeduplication";

/// Instancia completa (versión de Minecraft, loader y mods), en un archivo por launcher porque cada uno abre el suyo.
/// El .mrpack (Modrinth) apunta a los mods que están en Modrinth, así el launcher los baja de allí y no avisa de que son
/// desconocidos; los .zip (Prism y CurseForge) los llevan todos dentro. Solo el de Prism admite argumentos de Java: para
/// los demás van en un .txt.
pub fn export_instance(dir: &Path, name: &str) -> Res<Vec<PathBuf>> {
    let meta = crate::core::load_meta(dir);
    let mc = meta.get("mc").cloned().ok_or(tr("no sé la versión de Minecraft de este servidor"))?;
    let loader = Loader::from_id(meta.get("loader").map(String::as_str).unwrap_or("VANILLA"));
    let ver = if loader.modded() { Some(loader_version(dir, loader, &mc).ok_or(tr("no encuentro la versión del loader de este servidor"))?) } else { None };
    let mods = instance_mods(dir);
    let (files, linked) = modrinth_files(&mods);
    let [mr_head, cf_head] = instance_heads(name, &mc, loader, ver.as_deref(), files);
    let base = pack_dir(dir)?;
    let mr = base.join(format!("{}.mrpack", safe_name(name)));
    let cf = base.join(format!("{}-curseforge.zip", safe_name(name)));
    let prism = base.join(format!("{}-prism.zip", safe_name(name)));
    let java = base.join(format!("{}-java.txt", safe_name(name)));
    write_pack(dir, &mods, &prism, "minecraft/", &prism_heads(name, &mc, loader, ver.as_deref()), &HashSet::new())?;
    write_pack(dir, &mods, &mr, "overrides/", &[mr_head], &linked)?;
    write_pack(dir, &mods, &cf, "overrides/", &[cf_head], &HashSet::new())?;
    fs::write(&java, format!("Java {}\n\n{CLIENT_JVM}\n", crate::core::required_java(&mc))).ctx(tr("no pude crear client-pack"))?;
    Ok(vec![prism, mr, cf, java])
}

/// Instancia de Prism/MultiMC. El launcher elige y descarga el Java que pide esa versión de Minecraft: una ruta fija no
/// valdría en otro equipo. Tampoco se toca la RAM.
fn prism_heads(name: &str, mc: &str, loader: Loader, ver: Option<&str>) -> [(&'static str, String); 2] {
    let mut parts = vec![serde_json::json!({ "uid": "net.minecraft", "version": mc, "important": true })];
    if let Some(v) = ver {
        let uid = match loader {
            Loader::NeoForge => "net.neoforged",
            Loader::Forge => "net.minecraftforge",
            Loader::Quilt => "org.quiltmc.quilt-loader",
            _ => "net.fabricmc.fabric-loader",
        };
        if matches!(loader, Loader::Fabric | Loader::Quilt) {
            parts.push(serde_json::json!({ "uid": "net.fabricmc.intermediary", "version": mc, "dependencyOnly": true }));
        }
        parts.push(serde_json::json!({ "uid": uid, "version": v }));
    }
    let one_line: String = name.chars().filter(|c| !c.is_control()).collect();
    // en este formato, unas comillas o una barra sin escapar cortan el valor
    let quoted = one_line.replace('\\', "\\\\").replace('"', "\\\"");
    let cfg = format!("[General]\nConfigVersion=1.2\nInstanceType=OneSix\niconKey=default\nname=\"{quoted}\"\nOverrideJavaArgs=true\nJvmArgs=\"{CLIENT_JVM}\"\n");
    let pack = serde_json::json!({ "formatVersion": 1, "components": parts });
    [("instance.cfg", cfg), ("mmc-pack.json", serde_json::to_string_pretty(&pack).unwrap_or_default())]
}

/// Los mods del pack que Modrinth conoce, como los pide su índice, y sus nombres.
fn modrinth_files(mods: &[PackMod]) -> (Vec<serde_json::Value>, HashSet<String>) {
    let hashes: Vec<String> = mods.iter().map(|m| sha1_of(&m.0)).collect();
    let known = modrinth(&hashes);
    let (mut files, mut names) = (Vec::new(), HashSet::new());
    let there: Vec<_> = mods
        .iter()
        .zip(&hashes)
        .filter_map(|(m, h)| Some((m, h, known.get(h).map(|k| &k.url).filter(|u| u.starts_with("https://cdn.modrinth.com/"))?)))
        .collect();
    let sha512 = parallel(&there.iter().map(|t| t.0 .0.clone()).collect::<Vec<_>>(), sha512_of);
    for (((p, n, _, _), h, url), sha512) in there.into_iter().zip(sha512) {
        let (Some(sha512), Ok(md)) = (sha512, fs::metadata(p)) else { continue };
        if names.insert(n.clone()) {
            files.push(serde_json::json!({ "path": format!("mods/{n}"), "hashes": { "sha1": h, "sha512": sha512 }, "downloads": [url], "fileSize": md.len() }));
        }
    }
    (files, names)
}

fn sha512_of(p: &Path) -> Option<String> {
    use sha2::Digest;
    let mut h = sha2::Sha512::new();
    let mut f = fs::File::open(p).ok()?;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        match f.read(&mut buf).ok()? {
            0 => break,
            n => h.update(&buf[..n]),
        }
    }
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Los dos índices: el de Modrinth, con lo que se descarga, y el de CurseForge, que lo lleva todo dentro.
fn instance_heads(name: &str, mc: &str, loader: Loader, ver: Option<&str>, files: Vec<serde_json::Value>) -> [(&'static str, String); 2] {
    let version = chrono::Local::now().format("%Y.%m.%d").to_string();
    let mut deps = serde_json::json!({ "minecraft": mc });
    let mut loaders = Vec::new();
    if let Some(v) = ver {
        let (mr, cf) = match loader {
            Loader::NeoForge => ("neoforge", "neoforge"),
            Loader::Forge => ("forge", "forge"),
            Loader::Quilt => ("quilt-loader", "quilt"),
            _ => ("fabric-loader", "fabric"),
        };
        deps[mr] = v.into();
        loaders.push(serde_json::json!({ "id": format!("{cf}-{v}"), "primary": true }));
    }
    let mr = serde_json::json!({ "formatVersion": 1, "game": "minecraft", "versionId": version, "name": name, "files": files, "dependencies": deps });
    let cf = serde_json::json!({
        "minecraft": { "version": mc, "modLoaders": loaders }, "manifestType": "minecraftModpack", "manifestVersion": 1,
        "name": name, "version": version, "author": "", "files": [], "overrides": "overrides",
    });
    let text = |v| serde_json::to_string_pretty(&v).unwrap_or_default();
    [("modrinth.index.json", text(mr)), ("manifest.json", text(cf))]
}

/// Versión del loader instalado en el servidor, sin la de Minecraft delante.
pub fn loader_version(dir: &Path, loader: Loader, mc: &str) -> Option<String> {
    let folders = |p: &str| {
        let mut v: Vec<String> = fs::read_dir(dir.join(p)).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().to_string()).collect();
        v.sort_by(|a, b| cmp_ver(b, a));
        v.into_iter().next()
    };
    let meta = crate::core::load_meta(dir);
    // la que de verdad se arranca, por si quedan carpetas de versiones viejas
    let started = |k: &str| {
        let args = meta.get("unixArgs").or(meta.get("winArgs"))?.replace('\\', "/");
        Some(args.split(k).nth(1)?.split('/').next()?.to_string())
    };
    let bare = |v: String| v.strip_prefix(&format!("{mc}-")).map(String::from).unwrap_or(v);
    match loader {
        Loader::NeoForge => started("net/neoforged/neoforge/").or_else(|| started("net/neoforged/forge/")).or_else(|| folders("libraries/net/neoforged/neoforge")).map(bare),
        Loader::Forge => started("net/minecraftforge/forge/").or_else(|| meta.get("jar").and_then(|j| forge_jar(j, mc))).or_else(|| folders("libraries/net/minecraftforge/forge")).map(bare),
        Loader::Quilt => folders("libraries/org/quiltmc/quilt-loader"),
        Loader::Fabric => fabric_jar(&dir.join(meta.get("jar").map(String::as_str).unwrap_or("server.jar"))).or_else(|| folders("libraries/net/fabricmc/fabric-loader")),
        _ => None,
    }
}

/// `forge-1.16.5-36.2.39.jar` → `36.2.39` (los Forge que se arrancan con -jar).
fn forge_jar(jar: &str, mc: &str) -> Option<String> {
    let v = jar.strip_prefix("forge-")?.strip_suffix(".jar")?.strip_prefix(mc)?.strip_prefix('-')?;
    Some(v.trim_end_matches("-universal").to_string())
}

/// El lanzador de Fabric lleva apuntada su versión.
fn fabric_jar(jar: &Path) -> Option<String> {
    let mut z = zip::ZipArchive::new(fs::File::open(jar).ok()?).ok()?;
    let mut t = String::new();
    z.by_name("install.properties").ok()?.read_to_string(&mut t).ok()?;
    t.lines().find_map(|l| l.strip_prefix("fabric-loader-version=")).map(|v| v.trim().to_string())
}

fn pack_dir(dir: &Path) -> Res<PathBuf> {
    let d = dir.join("client-pack");
    fs::create_dir_all(&d).ctx(tr("no pude crear client-pack"))?;
    Ok(d)
}

/// Escribe el pack: `heads` en la raíz y lo demás bajo `prefix`, sin los mods de `linked` (se descargan aparte).
fn write_pack(dir: &Path, mods: &[PackMod], out: &Path, prefix: &str, heads: &[(&str, String)], linked: &HashSet<String>) -> Res<()> {
    let tmp = out.with_extension("part");
    let f = fs::File::create(&tmp).ctx(tr("no pude crear el zip"))?;
    let mut z = zip::ZipWriter::new(io::BufWriter::new(f));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
    let deflate = stored.compression_method(zip::CompressionMethod::Deflated);
    for (n, text) in heads {
        z.start_file(*n, deflate).ctx("zip")?;
        z.write_all(text.as_bytes()).ctx("zip")?;
    }
    let mut names = HashSet::new();
    let total = mods.len() as i64;
    for (i, (p, n, _, _)) in mods.iter().enumerate() {
        progress(tr("Empaquetando mods"), i as u64, total);
        if !names.insert(n.clone()) || linked.contains(n) {
            continue;
        }
        z.start_file(format!("{prefix}mods/{n}"), stored).ctx("zip")?;
        io::copy(&mut fs::File::open(p).ctx(tr("no pude leer un mod"))?, &mut z).ctx("zip")?;
    }
    if modsyncer_fits(dir) && names.insert(MODSYNCER_NAME.to_string()) {
        z.start_file(format!("{prefix}mods/{MODSYNCER_NAME}"), stored).ctx("zip")?;
        z.write_all(MODSYNCER).ctx("zip")?;
    }
    for (base, sub) in [(dir.join("modsyncer").join("resourcepacks"), "resourcepacks/"), (dir.join("modsyncer").join("client-overrides"), "")] {
        let mut st = vec![base.clone()];
        while let Some(d) = st.pop() {
            for e in fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    st.push(p);
                    continue;
                }
                let rel = format!("{sub}{}", p.strip_prefix(&base).unwrap_or(&p).to_string_lossy().replace('\\', "/"));
                if rel.starts_with("mods/") && names.contains(rel.trim_start_matches("mods/")) {
                    continue;
                }
                z.start_file(format!("{prefix}{rel}"), deflate).ctx("zip")?;
                io::copy(&mut fs::File::open(&p).ctx(tr("no pude leer"))?, &mut z).ctx("zip")?;
            }
        }
    }
    z.finish().ctx(tr("no pude cerrar el zip"))?;
    fs::rename(&tmp, out).ctx(tr("no pude crear el zip"))
}

// ───────────────────────────── importar ─────────────────────────────

#[derive(Default)]
pub struct Report {
    pub added: Vec<String>,
    pub client: Vec<String>,
    pub extra: Vec<String>,
    pub failed: Vec<String>,
    pub warn: Vec<String>,
}

impl Report {
    pub fn text(&self, plugins: bool) -> String {
        let n = self.added.len();
        let mut v = vec![match (plugins, n == 1) {
            (true, true) => tr("Añadido 1 plugin.").to_string(),
            (true, false) => trf!("Añadidos {} plugins.", n),
            (false, true) => tr("Añadido 1 mod.").to_string(),
            (false, false) => trf!("Añadidos {} mods.", n),
        }];
        if !self.client.is_empty() {
            v.push(trf!("{} de cliente quedaron desactivados en el servidor (siguen en el pack para clientes): {}.", self.client.len(), short_list(&self.client)));
        }
        if !self.extra.is_empty() {
            v.push(trf!("También: {}.", self.extra.join(", ")));
        }
        for w in &self.warn {
            v.push(w.clone());
        }
        if !self.failed.is_empty() {
            v.push(trf!("No se pudieron añadir {}: {}", self.failed.len(), short_list(&self.failed)));
        }
        v.join("\n\n")
    }
}

fn short_list(v: &[String]) -> String {
    if v.len() <= 6 {
        v.join(", ")
    } else {
        trf!("{} y {} más", v[..6].join(", "), v.len() - 6)
    }
}

const CONFIG_DIRS: [&str; 6] = ["config", "defaultconfigs", "kubejs", "scripts", "global_packs", "datapacks"];

/// Añade jars, zips (con mods dentro o modpacks .mrpack/CurseForge) y carpetas. Los mods de cliente quedan desactivados.
pub fn import(dir: &Path, inputs: Vec<PathBuf>, plugins: bool) -> Res<Report> {
    let dest = dir.join(if plugins { "plugins" } else { "mods" });
    fs::create_dir_all(&dest).ctx(tr("no pude crear la carpeta"))?;
    let mut rep = Report::default();
    let mut new_jars: Vec<PathBuf> = Vec::new();
    let mut sides: BTreeMap<String, Side> = BTreeMap::new();
    for inp in inputs {
        let name = inp.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let low = name.to_lowercase();
        let r = if inp.is_dir() {
            import_dir(dir, &dest, &inp, &mut new_jars, &mut rep)
        } else if low.ends_with(".jar") {
            copy_jar(&inp, &dest, &mut new_jars, &mut rep)
        } else if low.ends_with(".zip") || low.ends_with(".mrpack") {
            import_zip(dir, &dest, &inp, &mut new_jars, &mut sides, &mut rep, plugins)
        } else {
            rep.failed.push(trf!("{} (no es .jar, .zip ni carpeta)", name));
            Ok(())
        };
        if let Err(e) = r {
            rep.failed.push(trf!("{} ({})", name, e));
        }
    }
    if !plugins && !new_jars.is_empty() {
        let mut saved = read_sides(&dest);
        saved.extend(sides);
        write_sides(&dest, &saved);
        progress(tr("Detectando mods de cliente"), 0, -1);
        let cls = classify(&dest, &new_jars);
        for (p, (side, _)) in new_jars.iter().zip(cls) {
            if side == Side::Client && p.extension().is_some_and(|x| x == "jar") {
                let off = p.with_file_name(format!("{}.disabled", plain_name(p)));
                let _ = fs::remove_file(&off);
                if fs::rename(p, &off).is_ok() {
                    rep.client.push(mods::read(&off).name);
                }
            }
        }
        ensure_modsyncer(dir);
        write_manifest(dir, &client_pack(dir));
    }
    Ok(rep)
}

fn copy_jar(src: &Path, dest: &Path, new: &mut Vec<PathBuf>, rep: &mut Report) -> Res<()> {
    let n = plain_name(src);
    let to = dest.join(&n);
    let _ = fs::remove_file(dest.join(format!("{n}.disabled")));
    fs::copy(src, &to).ctx(tr("no pude copiar"))?;
    rep.added.push(n);
    new.push(to);
    Ok(())
}

fn import_dir(dir: &Path, dest: &Path, src: &Path, new: &mut Vec<PathBuf>, rep: &mut Report) -> Res<()> {
    // carpeta de un modpack/servidor: mods/ + configs
    let mods = src.join("mods");
    let root = if mods.is_dir() { Some(src) } else { None };
    let scan = if mods.is_dir() { mods } else { src.to_path_buf() };
    let mut st = vec![(scan, 0)];
    while let Some((d, depth)) = st.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            let n = e.file_name().to_string_lossy().to_lowercase();
            if p.is_dir() && depth < 2 && root.is_none() {
                st.push((p, depth + 1));
            } else if n.ends_with(".jar") {
                copy_jar(&p, dest, new, rep)?;
            }
        }
    }
    if let Some(r) = root {
        for c in CONFIG_DIRS {
            let from = r.join(c);
            if from.is_dir() && c != "datapacks" {
                copy_tree(&from, &dir.join(c))?;
                rep.extra.push(format!("{c}/"));
            }
        }
    }
    Ok(())
}

fn zip_text(z: &mut zip::ZipArchive<io::BufReader<fs::File>>, name: &str) -> Option<String> {
    let mut e = z.by_name(name).ok()?;
    let mut s = String::new();
    e.read_to_string(&mut s).ok()?;
    Some(s)
}

/// Extrae del zip lo que cuelga de `prefix` dentro de `to` (sin salirse de la carpeta).
fn extract_prefix(z: &mut zip::ZipArchive<io::BufReader<fs::File>>, prefix: &str, to: &Path, skip_mods: bool) -> Res<usize> {
    let mut n = 0;
    for i in 0..z.len() {
        let mut e = z.by_index(i).ctx(tr("zip dañado"))?;
        let Some(name) = e.enclosed_name() else { continue };
        let name = name.to_string_lossy().replace('\\', "/");
        let Some(rel) = name.strip_prefix(prefix) else { continue };
        if rel.is_empty() || e.is_dir() || (skip_mods && rel.starts_with("mods/")) {
            continue;
        }
        let out = to.join(rel);
        if let Some(p) = out.parent() {
            fs::create_dir_all(p).ctx(tr("no pude crear carpeta"))?;
        }
        let mut w = fs::File::create(&out).ctx(tr("no pude escribir"))?;
        io::copy(&mut e, &mut w).ctx(tr("no pude descomprimir"))?;
        n += 1;
    }
    Ok(n)
}

#[allow(clippy::too_many_arguments)]
fn import_zip(dir: &Path, dest: &Path, src: &Path, new: &mut Vec<PathBuf>, sides: &mut BTreeMap<String, Side>, rep: &mut Report, plugins: bool) -> Res<()> {
    let f = fs::File::open(src).ctx(tr("no pude abrir el zip"))?;
    let mut z = zip::ZipArchive::new(io::BufReader::new(f)).ctx(tr("zip no válido"))?;
    let mc = crate::core::load_meta(dir).get("mc").cloned().unwrap_or_default();
    // Modrinth (.mrpack)
    if let Some(t) = zip_text(&mut z, "modrinth.index.json") {
        let j: serde_json::Value = serde_json::from_str(&t).ctx(tr("modrinth.index.json no válido"))?;
        let pack_mc = json_str(&j["dependencies"]["minecraft"]);
        if !pack_mc.is_empty() && !mc.is_empty() && pack_mc != mc {
            rep.warn.push(trf!("Ojo: el modpack es para Minecraft {} y el servidor es {}.", pack_mc, mc));
        }
        let files = j["files"].as_array().cloned().unwrap_or_default();
        let total = files.len() as i64;
        for (i, fobj) in files.iter().enumerate() {
            let path = json_str(&fobj["path"]).replace('\\', "/");
            let fname = path.rsplit('/').next().unwrap_or("").to_string();
            if fname.is_empty() || path.contains("..") {
                continue;
            }
            let client_env = json_str(&fobj["env"]["client"]);
            let server_env = json_str(&fobj["env"]["server"]);
            let url = fobj["downloads"].as_array().and_then(|a| a.first()).map(json_str).unwrap_or_default();
            progress(&trf!("Modpack: {}", fname), i as u64, total);
            let target = if path.starts_with("mods/") && fname.ends_with(".jar") {
                dest.join(&fname)
            } else {
                // resourcepacks, shaderpacks...: solo para clientes
                dir.join("modsyncer").join("client-overrides").join(&path)
            };
            if let Some(p) = target.parent() {
                let _ = fs::create_dir_all(p);
            }
            match download(&url, &target, &fname) {
                Ok(()) => {
                    let want = json_str(&fobj["hashes"]["sha1"]);
                    if !want.is_empty() && sha1_of(&target) != want.to_lowercase() {
                        let _ = fs::remove_file(&target);
                        rep.failed.push(trf!("{} (descarga corrupta)", fname));
                        continue;
                    }
                    if target.starts_with(dest) {
                        record_source(dest, &fname, &url);
                        if server_env == "unsupported" {
                            sides.insert(fname.clone(), Side::Client);
                        } else if client_env == "unsupported" {
                            sides.insert(fname.clone(), Side::Server);
                        }
                        rep.added.push(fname);
                        new.push(target);
                    }
                }
                Err(e) => rep.failed.push(trf!("{} ({})", fname, e)),
            }
        }
        let mut n = extract_prefix(&mut z, "overrides/", dir, false)?;
        n += extract_prefix(&mut z, "server-overrides/", dir, false)?;
        extract_prefix(&mut z, "client-overrides/", &dir.join("modsyncer").join("client-overrides"), false)?;
        collect_new_jars(dest, new, rep);
        if n > 0 {
            rep.extra.push(trf!("{} archivos de configuración del modpack", n));
        }
        return Ok(());
    }
    // CurseForge (manifest.json + overrides)
    if let Some(t) = zip_text(&mut z, "manifest.json") {
        let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
        if j["files"].is_array() && j["minecraft"].is_object() {
            let pack_mc = json_str(&j["minecraft"]["version"]);
            if !pack_mc.is_empty() && !mc.is_empty() && pack_mc != mc {
                rep.warn.push(trf!("Ojo: el modpack es para Minecraft {} y el servidor es {}.", pack_mc, mc));
            }
            let files = j["files"].as_array().cloned().unwrap_or_default();
            let total = files.len() as i64;
            for (i, fobj) in files.iter().enumerate() {
                let (p, fid) = (fobj["projectID"].as_i64().unwrap_or(0), fobj["fileID"].as_i64().unwrap_or(0));
                progress(tr("Modpack de CurseForge"), i as u64, total);
                match download_named(&format!("https://www.curseforge.com/api/v1/mods/{p}/files/{fid}/download"), dest) {
                    Ok(path) => {
                        rep.added.push(plain_name(&path));
                        new.push(path);
                    }
                    Err(e) => rep.failed.push(trf!("proyecto {} ({})", p, e)),
                }
            }
            let ov = json_str(&j["overrides"]);
            let ov = if ov.is_empty() { "overrides".to_string() } else { ov };
            let n = extract_prefix(&mut z, &format!("{ov}/"), dir, false)?;
            collect_new_jars(dest, new, rep);
            if n > 0 {
                rep.extra.push(trf!("{} archivos de configuración del modpack", n));
            }
            return Ok(());
        }
    }
    // zip normal: todos los .jar a la carpeta y las carpetas de configuración (en la raíz o dentro de una carpeta)
    let names: Vec<String> = z.file_names().filter_map(|r| r.ok()).map(|s| s.to_string()).collect();
    let top: Option<String> = {
        let firsts: HashSet<&str> = names.iter().filter_map(|n| n.split('/').next()).collect();
        if firsts.len() == 1 && names.iter().all(|n| n.contains('/')) {
            firsts.into_iter().next().map(|s| format!("{s}/"))
        } else {
            None
        }
    };
    let mut jars = 0;
    for i in 0..z.len() {
        let mut e = z.by_index(i).ctx(tr("zip dañado"))?;
        let Some(en) = e.enclosed_name() else { continue };
        let n = en.to_string_lossy().replace('\\', "/");
        if e.is_dir() || !n.to_lowercase().ends_with(".jar") {
            continue;
        }
        let fname = n.rsplit('/').next().unwrap_or("").to_string();
        if fname.is_empty() {
            continue;
        }
        let to = dest.join(&fname);
        let mut w = fs::File::create(&to).ctx(tr("no pude escribir"))?;
        io::copy(&mut e, &mut w).ctx(tr("no pude descomprimir"))?;
        rep.added.push(fname);
        new.push(to);
        jars += 1;
    }
    if !plugins {
        for c in CONFIG_DIRS.iter().filter(|c| **c != "datapacks") {
            let pre = format!("{}{c}/", top.clone().unwrap_or_default());
            if names.iter().any(|n| n.starts_with(&pre)) {
                extract_prefix(&mut z, &pre, &dir.join(c), false)?;
                rep.extra.push(format!("{c}/"));
            }
        }
    }
    if jars == 0 {
        rep.failed.push(trf!("{} (no tiene .jar dentro)", src.file_name().unwrap_or_default().to_string_lossy()));
    }
    Ok(())
}

/// Jars que trajeron los overrides del modpack (overrides/mods/...).
fn collect_new_jars(dest: &Path, new: &mut Vec<PathBuf>, rep: &mut Report) {
    let known: HashSet<PathBuf> = new.iter().cloned().collect();
    for (p, on) in jars_in(dest) {
        if on && !known.contains(&p) && mtime(&p) as u128 + 600_000 > now_ms() {
            rep.added.push(plain_name(&p));
            new.push(p);
        }
    }
}

/// Descarga siguiendo redirecciones y guarda con el nombre final del archivo.
fn download_named(url: &str, dest_dir: &Path) -> Res<PathBuf> {
    let agent: ureq::Agent = ureq::Agent::config_builder().user_agent(UA).timeout_global(Some(std::time::Duration::from_secs(600))).build().into();
    let r = agent.get(url).call().map_err(|e| e.to_string())?;
    let name = {
        use ureq::ResponseExt;
        r.get_uri().path().rsplit('/').next().unwrap_or("").to_string()
    };
    let name = percent_decode(&name);
    if name.is_empty() || !name.to_lowercase().ends_with(".jar") {
        return err(tr("CurseForge no dio un .jar"));
    }
    let to = dest_dir.join(safe_file(&name));
    let mut body = r.into_body();
    let mut reader = body.with_config().limit(u64::MAX).reader();
    let mut w = fs::File::create(&to).ctx(tr("no pude escribir"))?;
    io::copy(&mut reader, &mut w).ctx(tr("descarga interrumpida"))?;
    Ok(to)
}

fn safe_file(n: &str) -> String {
    n.chars().map(|c| if c == '/' || c == '\\' || c == ':' { '_' } else { c }).collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ───────────────────────────── datapacks ─────────────────────────────

/// Datapacks: zips o carpetas con pack.mcmeta; un zip o carpeta que solo agrupa datapacks se abre y se añaden por separado.
pub fn import_datapacks(dest: &Path, inputs: Vec<PathBuf>) -> Res<Report> {
    fs::create_dir_all(dest).ctx(tr("no pude crear la carpeta"))?;
    let mut rep = Report::default();
    for inp in inputs {
        let name = inp.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        if inp.is_dir() {
            if inp.join("pack.mcmeta").exists() {
                copy_tree(&inp, &dest.join(&name))?;
                rep.added.push(name);
            } else {
                let inner: Vec<PathBuf> = fs::read_dir(&inp).into_iter().flatten().flatten().map(|e| e.path()).collect();
                let r = import_datapacks(dest, inner)?;
                rep.added.extend(r.added);
                rep.failed.extend(r.failed);
            }
        } else if name.to_lowercase().ends_with(".zip") {
            let f = fs::File::open(&inp).ctx(tr("no pude abrir el zip"))?;
            let mut z = zip::ZipArchive::new(io::BufReader::new(f)).ctx(tr("zip no válido"))?;
            if z.by_name("pack.mcmeta").is_ok() {
                fs::copy(&inp, dest.join(&name)).ctx(tr("no pude copiar"))?;
                rep.added.push(name);
                continue;
            }
            // zip de zips o de carpetas
            let names: Vec<String> = z.file_names().filter_map(|r| r.ok()).map(|s| s.to_string()).collect();
            let mut found = 0;
            for n in names.iter().filter(|n| n.to_lowercase().ends_with(".zip") && !n.contains("..")) {
                let fname = n.rsplit('/').next().unwrap_or("").to_string();
                let mut e = z.by_name(n).ctx(tr("zip dañado"))?;
                let mut w = fs::File::create(dest.join(&fname)).ctx(tr("no pude escribir"))?;
                io::copy(&mut e, &mut w).ctx(tr("no pude descomprimir"))?;
                rep.added.push(fname);
                found += 1;
            }
            for n in names.iter().filter(|n| n.ends_with("/pack.mcmeta")) {
                let pre = n.trim_end_matches("pack.mcmeta").to_string();
                let folder = pre.trim_end_matches('/').rsplit('/').next().unwrap_or("datapack").to_string();
                extract_prefix(&mut z, &pre, &dest.join(&folder), false)?;
                rep.added.push(folder);
                found += 1;
            }
            if found == 0 {
                rep.failed.push(trf!("{} (no es un datapack)", name));
            }
        } else {
            rep.failed.push(trf!("{} (no es .zip ni carpeta)", name));
        }
    }
    Ok(rep)
}

#[cfg(test)]
mod tests {
    #[test]
    fn sha1_cache_survives() {
        let d = std::env::temp_dir().join(format!("mcst-sha-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("a.jar");
        std::fs::write(&f, "x").unwrap();
        let here = format!("{}|1|1", f.display());
        let m: std::collections::HashMap<String, String> = [(here.clone(), "a".repeat(40)), (format!("{}|1|1", d.join("no.jar").display()), "b".repeat(40))].into();
        let t = super::write_shas(&m);
        assert_eq!(super::read_shas(&t), [(here, "a".repeat(40))].into());
        assert!(super::read_shas("basura\nxx\tyy\n").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    use super::*;

    #[test]
    fn parallel_keeps_the_order() {
        let files: Vec<PathBuf> = (0..100).map(|i| PathBuf::from(i.to_string())).collect();
        assert_eq!(parallel(&files, |p| p.to_path_buf()), files);
        assert!(parallel(&[], |p| p.to_path_buf()).is_empty());
    }

    #[test]
    fn indices_de_la_instancia() {
        let h = instance_heads("Mi server", "1.21.1", Loader::NeoForge, Some("21.1.268"), vec![serde_json::json!({"path": "mods/a.jar"})]);
        let v: Vec<serde_json::Value> = h.iter().map(|(_, t)| serde_json::from_str(t).unwrap()).collect();
        assert_eq!((h[0].0, h[1].0), ("modrinth.index.json", "manifest.json"));
        assert_eq!(v[0]["dependencies"], serde_json::json!({"minecraft": "1.21.1", "neoforge": "21.1.268"}));
        assert_eq!(v[1]["minecraft"]["modLoaders"][0]["id"], "neoforge-21.1.268");
        assert_eq!(v[1]["overrides"], "overrides");
        assert_eq!((v[0]["files"][0]["path"].as_str(), v[1]["files"].as_array().unwrap().len()), (Some("mods/a.jar"), 0));
        let p = prism_heads("Mi \"server\"", "1.21.1", Loader::NeoForge, Some("21.1.268"));
        assert!(p[0].1.contains("name=\"Mi \\\"server\\\"\"\n") && p[0].1.contains("OverrideJavaArgs=true\n"));
        // la RAM y la ruta de Java son de cada jugador
        assert!(!p[0].1.contains("Xmx") && !p[0].1.contains("MemAlloc") && !p[0].1.contains("JavaPath"));
        assert!(p[1].1.contains("net.neoforged") && p[1].1.contains("21.1.268"));
        let h = instance_heads("x", "1.20.1", Loader::Fabric, Some("0.16.9"), Vec::new());
        assert!(h[0].1.contains("\"fabric-loader\": \"0.16.9\"") && h[1].1.contains("fabric-0.16.9"));
    }

    /// Mide las partes de la página «Mods» y de la exportación:
    /// `MCST_TEST_DIR=<copia de un servidor con mods> cargo test --release export_speed -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn export_speed() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let d = PathBuf::from(std::env::var("MCST_TEST_DIR").expect("MCST_TEST_DIR"));
        let step = |what: &str, f: &mut dyn FnMut()| {
            let t = std::time::Instant::now();
            f();
            println!("{what}: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        };
        let files: Vec<PathBuf> = jars_in(&d.join("mods")).into_iter().map(|j| j.0).collect();
        step("lados de los mods, primera vez", &mut || drop(classify(&d.join("mods"), &files)));
        step("lados de los mods, otra vez", &mut || drop(classify(&d.join("mods"), &files)));
        let mods = instance_mods(&d);
        step("índice de Modrinth", &mut || println!("{} en Modrinth", modrinth_files(&mods).1.len()));
        for i in 1..=2 {
            step(&format!("instancia entera, {i}"), &mut || drop(export_instance(&d, "prueba").unwrap()));
        }
        step("solo mods", &mut || drop(export_client_pack(&d, "prueba").unwrap()));
    }

    #[test]
    fn version_de_forge_antiguo() {
        assert_eq!(forge_jar("forge-1.16.5-36.2.39.jar", "1.16.5").as_deref(), Some("36.2.39"));
        assert_eq!(forge_jar("forge-1.12.2-14.23.5.2859-universal.jar", "1.12.2").as_deref(), Some("14.23.5.2859"));
        assert_eq!(forge_jar("server.jar", "1.16.5"), None);
    }
}
