//! Mundos preparados desde la app: el catálogo de mods complementarios, los mundos guardados sin generar
//! (`<mundo>/mc-server-tool-world.json`) y todo lo que se hace al pulsar «Crear mundo».
//!
//! El editor (`rtf.rs`) solo decide y guarda; aquí se instalan los mods, el terreno, el resource pack de
//! Stardust Labs (opcional, por modSyncer), el espaciado de estructuras, el punto de aparición y la pregeneración.

use crate::core::{Gc, Loader, Provider};
use crate::fallen;
use crate::i18n::tr;
use crate::trf;
use crate::util::*;
use crate::*;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const DRAFT_FILE: &str = "mc-server-tool-world.json";
/// Lo que falta por hacer cuando el mundo termine de arrancar por primera vez (aparición y Chunky).
pub const PREGEN_FILE: &str = "mc-server-tool-pregen.txt";
const SPACING_PACK: &str = "mc-server-tool-structures.zip";
/// Proyecto de Modrinth de Sparkles, el resource pack de Stardust Labs.
const SPARKLES: &str = "HfNmMQ9E";
pub const UNTOLD: &str = "railways-untold";
/// Infinite Railways ya no funciona: se retira de los servidores que lo tengan.
const OLD_RAILWAYS: &str = "create-infinite-railways";
const OLD_RAILWAYS_PAT: &str = "createinfiniterailways";
/// Dynamic Waters: Flowing Rivers. Con ReTerraForged solo da corriente donde el bioma es de río (el final, junto al mar)
/// y deja el mundo sin barrancos; con sus propios ríos el mundo no llega a generarse.
const OLD_WATERS: &str = "dynamic-waters-realistic-flowing-rivers";
const OLD_WATERS_PAT: &str = "dynamicwaters";
/// Carpeta del servidor donde va lo que la app retira: no se borra nada.
pub const RETIRED_DIR: &str = "mods-retirados";
/// Radios de la lista de la 4.10, que se guardaban por su posición.
const OLD_RADII: [u32; 6] = [0, 1000, 2000, 3000, 5000, 10000];

/// Forma de la zona que se pregenera, con su nombre en Chunky.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Square,
    Diamond,
    Circle,
}

impl Shape {
    pub const ALL: [Shape; 3] = [Shape::Square, Shape::Diamond, Shape::Circle];

    pub fn id(self) -> &'static str {
        ["square", "diamond", "circle"][self as usize]
    }

    pub fn from_id(id: &str) -> Shape {
        Shape::ALL.into_iter().find(|s| s.id() == id).unwrap_or(Shape::Square)
    }

    pub fn name(self) -> &'static str {
        match self {
            Shape::Square => tr("Cuadrado"),
            Shape::Diamond => tr("Rombo"),
            Shape::Circle => tr("Círculo"),
        }
    }

    /// (dx, dz) desde el centro, en la misma unidad que el radio.
    pub fn contains(self, dx: f64, dz: f64, r: f64) -> bool {
        match self {
            Shape::Square => dx.abs() <= r && dz.abs() <= r,
            Shape::Diamond => dx.abs() + dz.abs() <= r,
            Shape::Circle => dx * dx + dz * dz <= r * r,
        }
    }

    /// Chunks que salen con ese radio en bloques.
    pub fn chunks(self, radius: u32) -> u64 {
        if radius == 0 {
            return 0;
        }
        let r = radius as f64 / 16.0;
        let n = r.ceil() as i64;
        if self == Shape::Square {
            return (2 * n as u64 + 1).pow(2);
        }
        (-n..=n)
            .map(|x| x as f64)
            .filter(|x| x.abs() <= r)
            .map(|x| if self == Shape::Diamond { r - x.abs() } else { (r * r - x * x).sqrt() })
            .map(|half| 2 * half as u64 + 1)
            .sum()
    }
}

/// Lee radio y forma; sin forma es de la 4.10 y el radio va por posición.
pub fn read_pregen(v: &Value) -> (u32, Shape) {
    let n = v["pregen"].as_u64().unwrap_or(0);
    match v["shape"].as_str() {
        Some(id) => (n.min(MAX_RADIUS as u64) as u32, Shape::from_id(id)),
        None => (OLD_RADII.get(n as usize).copied().unwrap_or(0), Shape::Square),
    }
}

pub const MAX_RADIUS: u32 = 1_000_000;

// ───────────────────────────── catálogo ─────────────────────────────

pub struct Complement {
    pub name: &'static str,
    pub slug: &'static str,
    /// Trozo del nombre del archivo, sin signos.
    pat: &'static str,
    /// Cambia los biomas de la superficie: la vista previa tiene que cargarlo.
    pub preview: bool,
    stardust: bool,
    /// Sirve con Epic Terrain.
    pub epic: bool,
    pub desc: fn() -> &'static str,
}

const fn c(name: &'static str, slug: &'static str, pat: &'static str, desc: fn() -> &'static str) -> Complement {
    Complement { name, slug, pat, preview: false, stardust: false, epic: true, desc }
}

/// Fuera a propósito: Continents, Tectonic y demás generadores de relieve, que chocan con el del mundo.
pub static MODS: [Complement; 16] = [
    Complement { preview: true, stardust: true, ..c("Terralith", "terralith", "terralith", || tr("Terralith: casi 100 biomas nuevos hechos con bloques de vanilla. La vista previa «Biomas» enseña los suyos.")) },
    Complement { preview: true, ..c("Biomes O' Plenty", "biomes-o-plenty", "biomesoplenty", || tr("Biomes O' Plenty: más de 50 biomas. Salen en el mundo, pero no en la vista previa «Biomas», igual que dentro del juego.")) },
    Complement { preview: true, ..c("Regions Unexplored", "regions-unexplored", "regionsunexplored", || tr("Regions Unexplored: unos 80 biomas. Salen en el mundo, pero no en la vista previa «Biomas».")) },
    Complement { preview: true, epic: false, ..c("William Wythers' Overhauled Overworld", "wwoo", "wwoo", || tr("Rehace todos los biomas de vanilla, con sus propios árboles. No se combina con Terralith.")) },
    Complement { stardust: true, ..c("Incendium", "incendium", "incendium", || tr("Incendium rehace el Nether: 8 biomas, estructuras, jefes y objetos. No es compatible con Amplified Nether. Para 1.21 sus autores lo publican como versión alfa, sin soporte.")) },
    Complement { stardust: true, ..c("Amplified Nether", "amplified-nether", "amplifiednether", || tr("Amplified Nether sube el Nether a 256 bloques de alto, con sus biomas de siempre. No es compatible con Incendium: al marcar uno se desactiva el otro.")) },
    Complement { stardust: true, ..c("Nullscape", "nullscape", "nullscape", || tr("Nullscape rehace el End: islas enormes, relieve nuevo y biomas propios.")) },
    Complement { stardust: true, ..c("Structory", "structory", "structory", || tr("Structory añade estructuras con ambiente: ruinas, campamentos, cementerios, casas…")) },
    Complement { stardust: true, ..c("Structory: Towers", "structory-towers", "structorytowers", || tr("Structory: Towers añade torres distintas según el bioma, también en el Nether y el End.")) },
    c("Dungeons and Taverns", "dungeons-and-taverns", "dungeonsandtaverns", || tr("Tabernas, mazmorras y muchas estructuras más para explorar.")),
    c("Towns and Towers", "towns-and-towers", "tandt", || tr("Aldeas y puestos de saqueadores nuevos para cada bioma, y barcos.")),
    c("Explorify", "explorify", "explorify", || tr("Estructuras pequeñas al estilo de vanilla.")),
    c("Fallen Cities", fallen::SLUG, fallen::PAT, || tr("Ciudades abandonadas enormes: afueras, rascacielos en ruinas, metro con trenes y carreteras. Instala también los mods que necesita: Create y sus añadidos (Create Deco, Aeronautics, Diesel Generators, Create Nuclear, Power Grid…), Another Furniture, Sable e Immersive Vehicles con sus paquetes de coches y aviones. Tus jugadores también los necesitan (modSyncer se los envía). Solo para 1.21.1 y mundos nuevos.")),
    c("Railways Untold (Create)", UNTOLD, "railwaysuntold", || tr("Vías de Create que se generan solas por el mundo y pasan por las aldeas. Instala también Create; tus jugadores necesitan los dos.")),
    c("C2ME", "c2me", "c2me", || tr("C2ME reparte la generación de chunks entre todos los núcleos del procesador.")),
    c("C2ME OpenCL (GPU)", "c2me-ocl", "accelopencl", || tr("Genera terreno con la tarjeta gráfica. Experimental. Con ReTerraForged acelera el Nether y el End; la superficie la sigue haciendo el procesador. Necesita C2ME, que se marca solo.")),
];

pub fn get(slug: &str) -> Option<&'static Complement> {
    MODS.iter().find(|m| m.slug == slug)
}

/// Proyecto de Modrinth: el de C2ME cambia según el loader.
fn project(slug: &str, loader: Loader) -> &str {
    match (slug, loader) {
        ("c2me", Loader::Fabric) => "c2me-fabric",
        ("c2me", _) => "c2me-neoforge",
        _ => slug,
    }
}

pub fn page(slug: &str, loader: Loader) -> String {
    if slug == fallen::SLUG {
        return fallen::page();
    }
    format!("https://modrinth.com/mod/{}", project(slug, loader))
}

/// Los que no pueden ir a la vez con este.
pub fn clashes(slug: &str) -> &'static [&'static str] {
    match slug {
        "incendium" => &["amplified-nether"],
        "amplified-nether" => &["incendium"],
        "terralith" => &["wwoo"],
        "wwoo" => &["terralith"],
        _ => &[],
    }
}

/// Marca o desmarca uno, con lo que arrastra: incompatibles fuera, C2ME con su módulo de GPU.
pub fn flip(want: &mut BTreeSet<String>, slug: &str) {
    if want.remove(slug) {
        if slug == "c2me" {
            want.remove("c2me-ocl");
        }
        return;
    }
    for x in clashes(slug) {
        want.remove(*x);
    }
    if slug == "c2me-ocl" {
        want.insert("c2me".into());
    }
    want.insert(slug.into());
}

pub fn mods_dir(dir: &Path) -> PathBuf {
    dir.join("mods")
}

pub fn squash(n: &str) -> String {
    n.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// El archivo es de ese mod («structory» no cuenta para Structory: Towers, ni «c2me» para su módulo de GPU).
pub fn is_mod(file: &str, pat: &str) -> bool {
    let n = squash(file);
    n.contains(pat) && !(pat == "structory" && n.contains("structorytowers")) && !(pat == "c2me" && n.contains("opencl")) && !(pat == "tandt" && !n.starts_with("tandt"))
}

/// (activo, desactivado) por trozo de nombre.
pub fn mod_state(dir: &Path, pat: &str) -> (bool, bool) {
    let (mut on, mut off) = (false, false);
    for e in fs::read_dir(mods_dir(dir)).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if is_mod(&n, pat) {
            on |= n.ends_with(".jar");
            off |= n.ends_with(".jar.disabled");
        }
    }
    (on, off)
}

pub fn active(m: &Complement, dir: &Path) -> bool {
    mod_state(dir, m.pat).0
}

/// Los del catálogo que el servidor ya tiene activos.
pub fn installed(dir: &Path) -> BTreeSet<String> {
    MODS.iter().filter(|m| active(m, dir)).map(|m| m.slug.to_string()).collect()
}

/// Mundos y ajustes guardados de antes: donde pedían Infinite Railways va Railways Untold; Flowing Rivers se quita.
pub fn migrate(want: &mut BTreeSet<String>) {
    if want.remove(OLD_RAILWAYS) {
        want.insert(UNTOLD.into());
    }
    want.remove(OLD_WATERS);
}

/// Si el servidor puede tener ríos hechos por Dynamic Waters: están llenos de su propia agua y sin el mod se vaciarían.
fn has_waters_rivers(dir: &Path) -> bool {
    let own = fs::read_to_string(dir.join("config/dynamicwaters-common.toml")).is_ok_and(|t| {
        // sin la clave, el mod usa los suyos
        !t.lines().any(|l| l.split_once('=').is_some_and(|(k, v)| k.trim() == "normalRiverMode" && v.trim() == "\"VANILLA\""))
    });
    own || fs::read_dir(dir).into_iter().flatten().flatten().any(|w| {
        fs::read_to_string(w.path().join(DRAFT_FILE)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|v| {
            v["kind"] == "epic" && v["mods"].as_array().is_some_and(|m| m.iter().any(|x| x == OLD_WATERS))
        })
    })
}

/// Saca de mods/ los jars de los mods que ya no se ofrecen, activos o no, a `mods-retirados/`, y los quita de lo que
/// reparte modSyncer. Devuelve los archivos movidos.
pub fn retire(dir: &Path) -> Vec<String> {
    let mut moved = Vec::new();
    let mut railways_on = false;
    let jars: Vec<PathBuf> = fs::read_dir(mods_dir(dir)).into_iter().flatten().flatten().map(|e| e.path()).collect();
    for p in jars {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        let low = n.to_lowercase();
        let on = low.ends_with(".jar");
        if !(on || low.ends_with(".jar.disabled")) {
            continue;
        }
        let railways = is_mod(&low, OLD_RAILWAYS_PAT);
        if !railways && (!is_mod(&low, OLD_WATERS_PAT) || has_waters_rivers(dir)) {
            continue;
        }
        let to = dir.join(RETIRED_DIR);
        if fs::create_dir_all(&to).is_err() {
            continue;
        }
        // nunca se pisa uno que ya estuviera
        let mut dest = to.join(&n);
        let mut i = 2;
        while dest.exists() {
            dest = to.join(format!("{i}-{n}"));
            i += 1;
        }
        // en Windows, con el servidor encendido no se deja: se reintenta la próxima vez
        if fs::rename(&p, dest).is_ok() {
            railways_on |= on && railways;
            moved.push(n);
        }
    }
    if railways_on {
        // era el que ponía las vías: queda el que llevaba por debajo
        let _ = rename_mod(dir, "railwaysuntold", true);
    }
    let f = dir.join("modsyncer").join("manifest.txt");
    if let Some(t) = (!moved.is_empty()).then(|| fs::read_to_string(&f).ok()).flatten() {
        let keep: String = t.lines().filter(|l| !l.split('\t').nth(3).is_some_and(|n| moved.iter().any(|m| m == n))).map(|l| format!("{l}\n")).collect();
        let _ = fs::write(f, keep);
    }
    moved
}

/// Aviso de lo que `retire` ha movido.
pub fn retired_msg(server: &str, moved: &[String]) -> String {
    let has = |pat: &str| moved.iter().any(|n| is_mod(n, pat));
    let mut out = Vec::new();
    if has(OLD_RAILWAYS_PAT) {
        out.push(trf!("Infinite Railways ya no funciona: lo he movido de «{}» a su carpeta mods-retirados, sin borrarlo. Para las vías queda Railways Untold.", server));
    }
    if has(OLD_WATERS_PAT) {
        out.push(trf!("Flowing Rivers solo funciona en una pequeña parte de los ríos de ReTerraForged y quita los barrancos: lo he movido de «{}» a su carpeta mods-retirados, sin borrarlo.", server));
    }
    out.join("\n\n")
}

/// Fallen Cities puesto a mano en la carpeta mods: cuenta como marcado aunque el mundo a medias sea de antes.
pub fn add_manual(dir: &Path, want: &mut BTreeSet<String>) {
    if get(fallen::SLUG).is_some_and(|m| active(m, dir)) {
        want.insert(fallen::SLUG.to_string());
    }
}

/// De una sola consulta: los que tienen versión para este Minecraft y loader.
pub fn available(mc: &str, loader: Loader) -> Res<HashSet<String>> {
    let ids: Vec<&str> = MODS.iter().filter(|m| m.slug != fallen::SLUG).map(|m| project(m.slug, loader)).collect();
    let v = get_json(&format!("https://api.modrinth.com/v2/projects?ids={}", urlenc(&json!(ids).to_string())))?;
    let has = |v: &Value, k: &str| v.as_array().is_some_and(|a| a.iter().any(|x| x == k));
    let ok: HashSet<String> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| has(&p["game_versions"], mc) && has(&p["loaders"], &loader.id().to_lowercase()))
        .map(|p| json_str(&p["slug"]))
        .collect();
    let has = |m: &Complement| match m.slug {
        fallen::SLUG => fallen::fits(mc, loader),
        _ => ok.contains(project(m.slug, loader)),
    };
    Ok(MODS.iter().filter(|m| has(m)).map(|m| m.slug.to_string()).collect())
}

/// Sin conexión con Modrinth: todos los que podrían servir. Al crear el mundo ya se dirá cuál falla.
pub fn maybe_available(mc: &str, loader: Loader) -> HashSet<String> {
    MODS.iter().filter(|m| m.slug != fallen::SLUG || fallen::fits(mc, loader)).map(|m| m.slug.to_string()).collect()
}

/// Por qué este equipo no puede usar el módulo de GPU de C2ME (None: puede).
pub fn gpu_block() -> Option<&'static str> {
    // pruebas: MCST_OPENCL da el driver por bueno
    if std::env::var("MCST_OPENCL").is_ok() {
        return None;
    }
    // el de Mesa (rusticl) puede generar terreno corrupto: no cuenta como compatible
    #[cfg(target_os = "linux")]
    let driver = fs::read_dir("/etc/OpenCL/vendors").into_iter().flatten().flatten().any(|e| !e.file_name().to_string_lossy().contains("rusticl"));
    #[cfg(windows)]
    let driver = Path::new("C:\\Windows\\System32\\OpenCL.dll").exists();
    #[cfg(not(any(target_os = "linux", windows)))]
    let driver = false;
    (!driver).then(|| tr("tu gráfica no tiene un driver OpenCL compatible"))
}

/// Ese módulo pide Java 25: la del mismo proveedor que ya usa el servidor (None: ya la tiene).
pub fn gpu_java(dir: &Path) -> Option<Provider> {
    let m = crate::core::load_meta(dir);
    if m.get("javaMajor").and_then(|j| j.parse::<i32>().ok()).unwrap_or(0) >= 25 {
        return None;
    }
    let exe = crate::core::java_exe_of(dir, &m);
    let exe = fs::canonicalize(&exe).unwrap_or(exe);
    let vendor = exe.parent().and_then(Path::parent).map(crate::core::java_vendor).unwrap_or_default();
    Some(provider_of(&vendor))
}

/// Los que la app no descarga (Oracle, Microsoft…) pasan a Temurin.
fn provider_of(vendor: &str) -> Provider {
    match vendor {
        "GraalVM" => Provider::Graal,
        "Zulu" => Provider::Zulu,
        _ => Provider::Temurin,
    }
}

/// Pone Java 25 en el servidor conservando su RAM y su recolector.
fn install_java25(dir: &Path, prov: Provider) -> Res<()> {
    let m = crate::core::load_meta(dir);
    let java = crate::core::download_java(prov, 25)?;
    let ram = m.get("ramMb").and_then(|r| r.parse().ok()).unwrap_or(4096);
    let gc = if m.get("gc").is_some_and(|g| g == "ZGC") { Gc::Zgc } else { Gc::Aikar };
    crate::core::reconfigure(dir, java, ram, gc)
}

// ───────────────────────────── descargas de Modrinth ─────────────────────────────

pub fn urlenc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// El jar declara `modLoader`: sin él, NeoForge 1.21 no arranca («is not a valid mod file»).
/// Pasa con versiones publicadas para varios Minecraft a la vez (Structory: Towers 1.0.17).
fn neoforge_accepts(jar: &Path) -> bool {
    let Some(mut z) = fs::File::open(jar).ok().and_then(|f| zip::ZipArchive::new(f).ok()) else { return false };
    let mut t = String::new();
    // sin ese archivo es una librería u otro tipo de jar: no se juzga aquí
    let Ok(mut e) = z.by_name("META-INF/neoforge.mods.toml") else { return true };
    e.read_to_string(&mut t).is_ok() && declares_loader(&t)
}

fn declares_loader(toml: &str) -> bool {
    toml.lines().take_while(|l| !l.trim_start().starts_with("[[")).any(|l| l.split('=').next().is_some_and(|k| k.trim() == "modLoader"))
}

/// Versiones de un proyecto para ese loader y Minecraft, las estables primero.
pub fn versions(project: &str, loader: Option<&str>, mc: &str) -> Res<Vec<Value>> {
    // Quilt carga también los de Fabric
    let l = loader.map(|l| format!("&loaders={}", urlenc(&if l == "quilt" { json!([l, "fabric"]) } else { json!([l]) }.to_string()))).unwrap_or_default();
    let v = get_json(&format!("https://api.modrinth.com/v2/project/{project}/version?game_versions={}{l}", urlenc(&json!([mc]).to_string())))?;
    let (mut stable, rest): (Vec<Value>, Vec<Value>) = v.as_array().cloned().unwrap_or_default().into_iter().partition(|v| v["version_type"] == "release");
    stable.extend(rest);
    Ok(stable)
}

/// Proyectos que hacen falta desde cierta versión, aunque sea una beta y haya otra estable más vieja.
/// A Steam 'n' Rails 0.2 le faltan bloques que usan los trenes de Fallen Cities.
const AT_LEAST: [(&str, &str); 1] = [("create-steam-n-rails-1.21.1", "0.3.0")];

/// Compara solo los números del principio: «0.3.0-beta.2+neoforge» llega a «0.3.0».
fn reaches(version: &str, min: &str) -> bool {
    let n = version.find(|c: char| !c.is_ascii_digit() && c != '.').map_or(version, |i| &version[..i]);
    cmp_ver(n.trim_end_matches('.'), min).is_ge()
}

fn main_file(v: &Value) -> Option<&Value> {
    let f = v["files"].as_array()?;
    f.iter().find(|f| f["primary"] == true).or(f.first())
}

/// Descarga de Modrinth, para el loader y la versión del servidor, estos proyectos y sus dependencias obligatorias que falten.
pub fn install_modrinth(dir: &Path, mc: &str, projects: &[&str]) -> Res<Vec<String>> {
    let files = fetch_modrinth(dir, mc, projects, None)?;
    place(dir, &files)?;
    Ok(files.iter().map(|(p, _)| crate::pack::plain_name(p)).collect())
}

/// Solo los descarga, a una carpeta temporal: (archivo, URL). Con `until` coge versiones publicadas hasta esa fecha.
pub fn fetch_modrinth(dir: &Path, mc: &str, projects: &[&str], until: Option<&str>) -> Res<Vec<(PathBuf, String)>> {
    let mut files = Vec::new();
    let r = fetch_into(dir, mc, projects, until, &mut files);
    if r.is_err() {
        for (p, _) in &files {
            let _ = fs::remove_file(p);
        }
    }
    r.map(|_| files)
}

/// Pasa a la carpeta mods lo que bajó `fetch_modrinth`.
pub fn place(dir: &Path, files: &[(PathBuf, String)]) -> Res<()> {
    if files.is_empty() {
        return Ok(());
    }
    let rep = crate::pack::import(dir, files.iter().map(|f| f.0.clone()).collect(), false)?;
    for (p, url) in files {
        crate::pack::record_source(&mods_dir(dir), &crate::pack::plain_name(p), url);
        let _ = fs::remove_file(p);
    }
    rep.failed.into_iter().next().map_or(Ok(()), Err)
}

fn fetch_into(dir: &Path, mc: &str, projects: &[&str], until: Option<&str>, files: &mut Vec<(PathBuf, String)>) -> Res<()> {
    let mods = mods_dir(dir);
    let loader = crate::server::of(dir).loader();
    let mut have = crate::pack::installed_projects(&mods);
    let tmp = dir.join(".mcst-downloads");
    let _ = fs::create_dir_all(&tmp);
    // proyecto y, si importa, la fecha tope de la versión
    let mut queue: Vec<(String, Option<String>)> = projects.iter().map(|p| (p.to_string(), until.map(String::from))).collect();
    let mut seen = HashSet::new();
    while let Some((p, until)) = queue.pop() {
        if !seen.insert(p.clone()) {
            continue;
        }
        let none = || trf!("{} no tiene versión para {} {}", p, loader.name(), mc);
        let mut vs = versions(&p, Some(&loader.id().to_lowercase()), mc)?;
        if let Some(t) = &until {
            let old: Vec<Value> = vs.iter().filter(|v| json_str(&v["date_published"]) <= *t).cloned().collect();
            if !old.is_empty() {
                vs = old;
            }
        }
        if let Some((_, min)) = AT_LEAST.iter().find(|(s, _)| *s == p) {
            let new: Vec<Value> = vs.iter().filter(|v| reaches(&json_str(&v["version_number"]), min)).cloned().collect();
            if !new.is_empty() {
                vs = new;
            }
        }
        let pid = json_str(&vs.first().ok_or_else(none)?["project_id"]);
        if have.contains(&pid) {
            continue;
        }
        have.insert(pid);
        // si el jar viene mal hecho se prueba con la versión anterior
        let mut found = None;
        for v in vs.iter().take(6) {
            let f = main_file(v).ok_or(tr("la versión no tiene archivos"))?;
            let (furl, name) = (json_str(&f["url"]), json_str(&f["filename"]));
            let to = tmp.join(&name);
            download(&furl, &to, &name)?;
            if loader != Loader::NeoForge || cmp_ver(mc, "26").is_ge() || neoforge_accepts(&to) {
                found = Some((v, to, furl));
                break;
            }
            let _ = fs::remove_file(&to);
        }
        let (v, to, furl) = found.ok_or_else(none)?;
        files.push((to, furl));
        for d in v["dependencies"].as_array().into_iter().flatten() {
            if d["dependency_type"] == "required" {
                let id = json_str(&d["project_id"]);
                if !id.is_empty() {
                    queue.push((id, until.clone()));
                }
            }
        }
    }
    Ok(())
}

/// Activa o desactiva lo que ya está en la carpeta mods.
pub fn rename_mod(dir: &Path, pat: &str, on: bool) -> Res<()> {
    for e in fs::read_dir(mods_dir(dir)).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        let low = n.to_lowercase();
        if !is_mod(&low, pat) {
            continue;
        }
        if !on && low.ends_with(".jar") {
            fs::rename(e.path(), e.path().with_file_name(format!("{n}.disabled"))).map_err(|e| format!("{n}: {e}"))?;
        } else if on && low.ends_with(".jar.disabled") {
            fs::rename(e.path(), e.path().with_file_name(n.trim_end_matches(".disabled"))).map_err(|e| format!("{n}: {e}"))?;
        }
    }
    Ok(())
}

/// Deja activos justo los marcados, de entre los que cumplan `only`. Devuelve los que no se pudieron poner.
pub fn apply(dir: &Path, want: &BTreeSet<String>, only: impl Fn(&Complement) -> bool) -> Vec<String> {
    let sv = crate::server::of(dir);
    let mc = sv.meta().get("mc").cloned().unwrap_or_default();
    let mut bad = Vec::new();
    let list: Vec<&Complement> = MODS.iter().filter(|m| only(m)).collect();
    retire(dir);
    // primero lo que sobra: así los incompatibles nunca coinciden
    for m in list.iter().filter(|m| !want.contains(m.slug)) {
        if let Err(e) = rename_mod(dir, m.pat, false) {
            bad.push(format!("{} ({e})", m.name));
        }
    }
    for m in list.iter().filter(|m| want.contains(m.slug)) {
        let (on, off) = mod_state(dir, m.pat);
        let r = if m.slug == fallen::SLUG {
            // también cuando ya está: puede faltar o estar desactivado algo de lo que necesita
            log(m.name);
            fallen::install(dir).map(|warn| bad.extend(warn))
        } else if on {
            Ok(())
        } else if off {
            rename_mod(dir, m.pat, true)
        } else {
            log(m.name);
            install_modrinth(dir, &mc, &[project(m.slug, sv.loader())]).map(|_| ())
        };
        if let Err(e) = r {
            bad.push(format!("{} ({e})", m.name));
        }
    }
    bad
}

/// Sparkles va con los mods de Stardust Labs: opcional para cada jugador, por modSyncer.
pub fn sync_sparkles(dir: &Path, mc: &str) -> Res<()> {
    let packs = dir.join("modsyncer").join("resourcepacks");
    let ours = |n: &str| n.to_lowercase().starts_with("sparkles") && n.ends_with(".zip");
    let have: Vec<PathBuf> = fs::read_dir(&packs).into_iter().flatten().flatten().filter(|e| ours(&e.file_name().to_string_lossy())).map(|e| e.path()).collect();
    if MODS.iter().any(|m| m.stardust && active(m, dir)) {
        if have.is_empty() {
            let vs = versions(SPARKLES, None, mc)?;
            let f = vs.first().and_then(main_file).ok_or_else(|| trf!("{} no tiene versión para {} {}", "Sparkles", "Minecraft", mc))?;
            fs::create_dir_all(&packs).ctx(tr("no pude crear la carpeta"))?;
            let mut name = json_str(&f["filename"]);
            if !ours(&name) {
                name = "Sparkles.zip".into();
            }
            let to = packs.join(&name);
            download(&json_str(&f["url"]), &to, &name)?;
            verify(&to, "SHA-1", &json_str(&f["hashes"]["sha1"]))?;
        }
    } else {
        for p in have {
            let _ = fs::remove_file(p);
        }
    }
    // la 4.9.0 lo ponía en server.properties para todos
    let props = dir.join("server.properties");
    if read_props(&props).get("resource-pack").is_some_and(|u| u.contains(SPARKLES)) {
        set_props(&props, &[("resource-pack", String::new()), ("resource-pack-sha1", String::new())])?;
    }
    crate::pack::write_manifest(dir, &crate::pack::client_pack(dir));
    Ok(())
}

// ───────────────────────────── mundos guardados ─────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Rtf,
    Epic,
}

/// Un mundo preparado en el editor. Se guarda en su carpeta y se genera con «Crear mundo».
#[derive(Clone, Debug)]
pub struct Draft {
    pub kind: Kind,
    pub seed: String,
    pub structures: bool,
    pub mods: BTreeSet<String>,
    /// Multiplicador del espaciado de todas las estructuras (1 = el de cada mod).
    pub spacing: f64,
    /// Radio de pregeneración en bloques (0: no).
    pub pregen: u32,
    pub shape: Shape,
    pub spawn: Option<(i32, i32)>,
    pub preset_name: String,
    /// Opciones de cuevas de Fallen Cities: [menos cuevas, cavernas de cristal].
    pub caves: [bool; 2],
    /// Lo que necesita el editor para volver a abrirlo.
    pub editor: Value,
}

impl Draft {
    pub fn load(dir: &Path, world: &str) -> Option<Draft> {
        let v: Value = serde_json::from_str(&fs::read_to_string(dir.join(world).join(DRAFT_FILE)).ok()?).ok()?;
        let (pregen, shape) = read_pregen(&v);
        let xz = |k: usize| v["spawn"][k].as_i64().map(|n| n as i32);
        Some(Draft {
            kind: if v["kind"] == "epic" { Kind::Epic } else { Kind::Rtf },
            seed: json_str(&v["seed"]),
            structures: v["structures"].as_bool().unwrap_or(true),
            mods: {
                let mut m = v["mods"].as_array().into_iter().flatten().map(json_str).collect();
                migrate(&mut m);
                m
            },
            spacing: v["spacing"].as_f64().unwrap_or(1.0).clamp(0.25, 4.0),
            pregen,
            shape,
            spawn: xz(0).zip(xz(1)),
            preset_name: json_str(&v["preset"]),
            caves: read_caves(&v),
            editor: v["editor"].clone(),
        })
    }

    pub fn save(&self, dir: &Path, world: &str) -> Res<()> {
        let v = json!({
            "kind": if self.kind == Kind::Epic { "epic" } else { "rtf" },
            "seed": self.seed, "structures": self.structures, "mods": self.mods, "spacing": self.spacing, "pregen": self.pregen, "shape": self.shape.id(),
            "spawn": self.spawn.map(|(x, z)| json!([x, z])), "preset": self.preset_name, "caves": self.caves, "editor": self.editor,
        });
        let d = dir.join(world);
        fs::create_dir_all(&d).ctx(tr("no pude crear la carpeta"))?;
        fs::write(d.join(DRAFT_FILE), serde_json::to_string_pretty(&v).unwrap_or_default()).ctx(tr("no pude guardar el mundo"))
    }
}

pub fn read_caves(v: &Value) -> [bool; 2] {
    [0, 1].map(|i| v["caves"][i].as_bool().unwrap_or(false))
}

/// Está preparado pero sin generar todavía.
pub fn is_draft(dir: &Path, world: &str) -> bool {
    let d = dir.join(world);
    d.join(DRAFT_FILE).is_file() && !d.join("level.dat").exists()
}

// ───────────────────────────── ajustes de compatibilidad ─────────────────────────────

type Tune = (&'static str, &'static str, &'static str);

/// Cambia esos valores en un .toml de NeoForge sin tocar lo demás. Lo que falte lo completa el mod al arrancar.
fn tune(old: &str, set: &[Tune]) -> String {
    let mut out = Vec::new();
    let mut left: Vec<&Tune> = set.iter().collect();
    let mut section = String::new();
    // las claves nuevas van al final de su sección, antes de la siguiente
    let flush = |section: &str, left: &mut Vec<&Tune>, out: &mut Vec<String>| {
        left.retain(|t| {
            if t.0 == section {
                out.push(format!("\t{} = {}", t.1, t.2));
            }
            t.0 != section
        });
    };
    for l in old.lines() {
        let tr = l.trim();
        if tr.starts_with('[') && tr.ends_with(']') {
            flush(&section, &mut left, &mut out);
            section = tr.trim_matches(|c| c == '[' || c == ']' || c == '"').to_string();
        } else if let Some(i) = left.iter().position(|t| t.0 == section && tr.split('=').next().is_some_and(|k| k.trim() == t.1)) {
            let t = left.remove(i);
            out.push(format!("\t{} = {}", t.1, t.2));
            continue;
        }
        out.push(l.to_string());
    }
    flush(&section, &mut left, &mut out);
    while let Some(t) = left.first().copied() {
        out.push(format!("[{}]", t.0));
        flush(t.0, &mut left, &mut out);
    }
    out.join("\n") + "\n"
}

fn tune_config(dir: &Path, file: &str, set: &[Tune]) -> Res<()> {
    let f = dir.join("config").join(file);
    let old = fs::read_to_string(&f).unwrap_or_default();
    fs::create_dir_all(dir.join("config")).ctx(tr("no pude crear la carpeta"))?;
    fs::write(&f, tune(&old, set)).ctx(tr("no pude guardar el mundo"))
}

/// Las lee Fallen Cities al generar. Van en la config del servidor: cada mundo vuelve a poner las suyas.
fn tune_caves(dir: &Path, caves: [bool; 2]) -> Res<()> {
    let b = |v: bool| if v { "true" } else { "false" };
    tune_config(dir, "fallencities-common.toml", &[("cuevas", "pocas_cuevas", b(caves[0])), ("cuevas", "cavernas_de_cristal", b(caves[1]))])
}

// ───────────────────────────── crear el mundo ─────────────────────────────

/// Datapack de Epic Terrain en el mundo: el normal, o el «Compatible» si hay mods de biomas (el normal no admite TerraBlender).
fn install_epic(dir: &Path, world: &str, mc: &str) -> Res<()> {
    let packs = dir.join(world).join("datapacks");
    fs::create_dir_all(&packs).ctx(tr("no pude crear la carpeta"))?;
    let biomes = mod_state(dir, "terrablender").0 || MODS.iter().any(|m| m.preview && active(m, dir));
    let mut order = vec!["epicterrain", "epic-terrain_compatible"];
    if biomes {
        order.remove(0);
    }
    for p in order {
        let vs = versions(p, Some("datapack"), mc)?;
        // las «configured» piden otro mod más para sus ajustes
        let Some(f) = vs.iter().filter_map(main_file).find(|f| !json_str(&f["filename"]).contains("configured")) else { continue };
        for e in fs::read_dir(&packs).into_iter().flatten().flatten() {
            if squash(&e.file_name().to_string_lossy()).contains("epicterrain") {
                let _ = fs::remove_file(e.path());
            }
        }
        let name = json_str(&f["filename"]).replace(['~', ' '], "-");
        let to = packs.join(&name);
        download(&json_str(&f["url"]), &to, &name)?;
        return verify(&to, "SHA-1", &json_str(&f["hashes"]["sha1"]));
    }
    Err(trf!("{} no tiene versión para {} {}", "Epic Terrain", "Minecraft", mc))
}

/// «Crear mundo»: instala lo elegido, deja el mundo como activo y ofrece encender el servidor.
pub fn generate(world: String) {
    let Some(dir) = cur_dir() else { return };
    let Some(d) = Draft::load(&dir, &world) else { return };
    let sv = crate::server::of(&dir);
    if sv.running() {
        error(tr("Apaga el servidor antes de crear el mundo: hay que cambiar sus mods."));
        return;
    }
    let mc = sv.meta().get("mc").cloned().unwrap_or_default();
    let (dir2, w) = (dir.clone(), world.clone());
    let bad = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let bad2 = bad.clone();
    task(
        &trf!("Creando «{}»", world),
        move || {
            let mut want = d.mods.clone();
            let mut no_java = None;
            if want.contains("c2me-ocl") {
                if gpu_block().is_some() {
                    want.remove("c2me-ocl");
                } else if let Some(p) = gpu_java(&dir2) {
                    if let Err(e) = install_java25(&dir2, p) {
                        want.remove("c2me-ocl");
                        no_java = Some(format!("C2ME OpenCL ({} 25: {e})", p.label()));
                    }
                }
            }
            let mut failed = apply(&dir2, &want, |_| true);
            failed.extend(no_java);
            if d.kind == Kind::Rtf {
                rename_mod(&dir2, "reterraforged", true)?;
            } else {
                // los dos rehacen el relieve de la superficie
                rename_mod(&dir2, "reterraforged", false)?;
                install_epic(&dir2, &w, &mc)?;
                // sin este arreglo los lagos de Epic Terrain fallan desde 1.21
                if cmp_ver(&mc, "1.21").is_ge() {
                    install_modrinth(&dir2, &mc, &["worldgenfeaturefix"])?;
                }
            }
            if sv.loader() == Loader::Fabric {
                install_modrinth(&dir2, &mc, &["fabric-api"])?;
            }
            if want.contains(fallen::SLUG) {
                tune_caves(&dir2, d.caves)?;
            }
            let radius = d.pregen;
            if radius > 0 {
                if let Err(e) = install_modrinth(&dir2, &mc, &["chunky"]) {
                    failed.push(format!("Chunky ({e})"));
                }
            }
            if let Err(e) = sync_sparkles(&dir2, &mc) {
                failed.push(format!("Sparkles ({e})"));
            }
            let todo = dir2.join(PREGEN_FILE);
            let _ = fs::remove_file(&todo);
            if radius > 0 || d.spawn.is_some() {
                let v = json!({"world": w, "radius": radius, "shape": d.shape.id(), "spawn": d.spawn.map(|(x, z)| json!([x, z]))});
                fs::write(&todo, v.to_string()).ctx(tr("no pude guardar la pregeneración"))?;
            }
            set_props(
                &dir2.join("server.properties"),
                &[
                    ("level-name", w.clone()),
                    ("level-seed", d.seed.clone()),
                    ("level-type", "minecraft:normal".into()),
                    ("generate-structures", d.structures.to_string()),
                ],
            )?;
            *bad2.lock().unwrap() = failed;
            Ok(String::new())
        },
        move |ok| {
            crate::pages::load_worlds();
            // la Java pudo cambiar
            crate::update_header();
            if !ok {
                return;
            }
            let bad = bad.lock().unwrap().join("\n");
            // pruebas: MCST_START enciende el servidor sin preguntar
            if std::env::var("MCST_START").is_ok() {
                eprintln!("sin instalar: {bad}");
                if let Err(e) = crate::server::of(&dir).start() {
                    eprintln!("{e}");
                }
                return;
            }
            let mut q = trf!("«{}» es ahora el mundo activo. Se genera al encender el servidor.", world);
            if !bad.is_empty() {
                q = format!("{q}\n\n{}", trf!("No pude instalar:\n{}", bad));
            }
            dialog(tr("Mundo creado"), &q, &[tr("Encender ahora"), tr("Más tarde")], -1, None, move |b, _| {
                if b == 0 {
                    if let Err(e) = crate::server::of(&dir).start() {
                        error(&e);
                    }
                }
            });
        },
    );
}

/// Al volver a un mundo hecho aquí, reactiva lo que otro mundo hubiera desactivado (sin sus mods no cargaría).
pub fn wake(dir: &Path, world: &str) -> Res<()> {
    let Some(d) = Draft::load(dir, world) else { return Ok(()) };
    rename_mod(dir, "reterraforged", d.kind == Kind::Rtf)?;
    for m in d.mods.iter().filter_map(|m| get(m)) {
        for x in clashes(m.slug).iter().filter_map(|x| get(x)) {
            rename_mod(dir, x.pat, false)?;
        }
        rename_mod(dir, m.pat, true)?;
        if m.slug == fallen::SLUG {
            fallen::wake(dir)?;
            tune_caves(dir, d.caves)?;
        }
    }
    Ok(())
}

/// El servidor terminó de arrancar: punto de aparición elegido y pregeneración con Chunky.
pub fn on_online(sv: &crate::server::Server, dir: &Path) {
    let f = dir.join(PREGEN_FILE);
    let Ok(t) = fs::read_to_string(&f) else { return };
    // hasta la 4.9 era solo el radio
    let v: Value = serde_json::from_str(t.trim()).unwrap_or(Value::Null);
    let radius = v["radius"].as_u64().or(v.as_u64()).unwrap_or(0);
    // se pidió para otro mundo: se queda esperando al suyo
    if v["world"].as_str().is_some_and(|w| w != crate::core::level_name(dir)) {
        return;
    }
    let _ = fs::remove_file(&f);
    let mut cmds = Vec::new();
    let mut center = "chunky spawn".to_string();
    if let (Some(x), Some(z)) = (v["spawn"][0].as_i64(), v["spawn"][1].as_i64()) {
        sv.emit(trf!("[mc-server-tool] Punto de aparición: {} {}", x, z));
        cmds.push(format!("setworldspawn {x} 100 {z}"));
        cmds.push(format!("forceload add {x} {z}"));
        // la altura del suelo solo se sabe con el chunk cargado, y generarlo tarda: se reintenta
        let dir = dir.to_path_buf();
        std::thread::spawn(move || {
            let sv = crate::server::of(&dir);
            for wait in [4, 8, 20, 40] {
                std::thread::sleep(std::time::Duration::from_secs(wait));
                if sv.state() != crate::server::State::Online {
                    return;
                }
                sv.send(&format!("execute in minecraft:overworld if loaded {x} 0 {z} positioned {x} 0 {z} positioned over motion_blocking_no_leaves run setworldspawn ~ ~ ~"), false);
            }
            sv.send(&format!("forceload remove {x} {z}"), false);
        });
        center = format!("chunky center {x} {z}");
    }
    if radius > 0 {
        sv.emit(trf!("[mc-server-tool] Pregenerando {} bloques de radio con Chunky…", radius));
        cmds.extend(["chunky world minecraft:overworld".to_string(), format!("chunky shape {}", Shape::from_id(v["shape"].as_str().unwrap_or("")).id()), center, format!("chunky radius {radius}"), "chunky quiet 15".into(), "chunky start".into()]);
        // si Chunky recordaba una tarea de otro mundo, «start» pide confirmación para empezar la nueva
        cmds.push("chunky confirm".into());
    }
    for c in cmds {
        sv.send(&c, true);
    }
}

// ───────────────────────────── espaciado de estructuras ─────────────────────────────

/// `spacing` y `separation` por el multiplicador, sin salirse de lo que admite el juego.
pub fn scale(spacing: i64, separation: i64, k: f64) -> (i64, i64) {
    let sp = ((spacing as f64 * k).round() as i64).clamp(1, 4096);
    (sp, ((separation as f64 * k).round() as i64).clamp(0, sp - 1))
}

/// Antes de encender: rehace el datapack que reparte las estructuras del mundo activo con los mods que haya ahora
/// (así no nombra estructuras de un mod quitado, que impedirían cargar el mundo).
pub fn before_start(dir: &Path) {
    let moved = retire(dir);
    if !moved.is_empty() {
        let sv = crate::server::of(dir);
        sv.emit(format!("[mc-server-tool] {}", retired_msg(&sv.name(), &moved)));
    }
    let world = crate::core::level_name(dir);
    let Some(d) = Draft::load(dir, &world) else { return };
    let packs = dir.join(&world).join("datapacks");
    let out = packs.join(SPACING_PACK);
    let _ = fs::remove_file(&out);
    if (d.spacing - 1.0).abs() < 0.001 {
        return;
    }
    let sets = scaled_sets(&jars_with_data(dir), &packs, d.spacing);
    let _ = fs::create_dir_all(&packs);
    if !sets.is_empty() {
        let _ = write_pack(&out, &sets);
    }
}

/// Jars que pueden traer conjuntos de estructuras: Minecraft y los mods activos.
fn jars_with_data(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut vanilla = Vec::new();
    let mut st = vec![dir.join("libraries/net/minecraft/server"), dir.join("versions"), dir.join(".fabric/server")];
    while let Some(d) = st.pop() {
        for p in fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.is_dir() {
                st.push(p);
            } else if p.extension().is_some_and(|x| x == "jar") {
                vanilla.push(p);
            }
        }
    }
    let mods = fs::read_dir(mods_dir(dir)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jar")).collect();
    (vanilla, mods)
}

/// Conjuntos de un zip: ruta dentro del datapack → JSON.
fn sets_in(p: &Path) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    let Some(mut z) = fs::File::open(p).ok().and_then(|f| zip::ZipArchive::new(std::io::BufReader::new(f)).ok()) else { return out };
    let names: Vec<String> = z.file_names().filter_map(|n| n.ok()).map(|n| n.to_string()).filter(|n| n.starts_with("data/") && n.contains("/worldgen/structure_set/") && n.ends_with(".json")).collect();
    for n in names {
        let mut t = String::new();
        if z.by_name(&n).ok().and_then(|mut e| e.read_to_string(&mut t).ok()).is_some() {
            if let Ok(v) = serde_json::from_str(&t) {
                out.insert(n, v);
            }
        }
    }
    out
}

fn scaled_sets(jars: &(Vec<PathBuf>, Vec<PathBuf>), world_packs: &Path, k: f64) -> BTreeMap<String, Value> {
    let mut sets = BTreeMap::new();
    for j in &jars.0 {
        sets.extend(sets_in(j));
    }
    // un mod manda sobre Minecraft; si dos mods tocan el mismo no se sabe cuál gana: se deja como está
    let mut from_mod = BTreeMap::new();
    let mut twice = HashSet::new();
    for j in &jars.1 {
        for (n, v) in sets_in(j) {
            if from_mod.insert(n.clone(), v).is_some() {
                twice.insert(n);
            }
        }
    }
    sets.extend(from_mod);
    // los datapacks del mundo mandan sobre todos
    for p in fs::read_dir(world_packs).into_iter().flatten().flatten().map(|e| e.path()) {
        if p.is_file() {
            sets.extend(sets_in(&p));
        }
    }
    sets.retain(|n, v| {
        let p = &mut v["placement"];
        let (Some(a), Some(b)) = (p["spacing"].as_i64(), p["separation"].as_i64()) else { return false };
        let (sp, se) = scale(a, b, k);
        p["spacing"] = json!(sp);
        p["separation"] = json!(se);
        !twice.contains(n)
    });
    sets
}

fn write_pack(out: &Path, sets: &BTreeMap<String, Value>) -> Res<()> {
    let mut z = zip::ZipWriter::new(fs::File::create(out).ctx(tr("no pude crear el zip"))?);
    let o = zip::write::SimpleFileOptions::default();
    let mut meta = Map::new();
    // vale para cualquier versión: solo lleva conjuntos de estructuras, que no han cambiado de forma
    meta.insert("pack".into(), json!({"description": "mc-server-tool", "pack_format": 48, "supported_formats": [15, 9999], "min_format": 15, "max_format": 9999}));
    z.start_file("pack.mcmeta", o).ctx("zip")?;
    z.write_all(Value::Object(meta).to_string().as_bytes()).ctx("zip")?;
    for (n, v) in sets {
        z.start_file(n, o).ctx("zip")?;
        z.write_all(v.to_string().as_bytes()).ctx("zip")?;
    }
    z.finish().ctx("zip")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn java_25_del_mismo_proveedor() {
        assert_eq!(provider_of("GraalVM"), Provider::Graal);
        assert_eq!(provider_of("Zulu"), Provider::Zulu);
        assert_eq!(provider_of("Oracle"), Provider::Temurin);
    }

    use super::*;

    #[test]
    fn file_names() {
        let hit = |f: &str| MODS.iter().filter(|m| is_mod(f, m.pat)).map(|m| m.slug).collect::<Vec<_>>();
        assert_eq!(hit("Structory_26.2_v1.3.7.jar"), ["structory"]);
        assert_eq!(hit("Structory_Towers_1.21.x_v1.0.15.jar"), ["structory-towers"]);
        assert_eq!(hit("c2me-neoforge-mc1.21.1-0.4.0-alpha.0.124.jar"), ["c2me"]);
        assert_eq!(hit("c2me-neoforge-opts-accel-opencl-mc1.21.1-0.4.0-alpha.0.124.jar"), ["c2me-ocl"]);
        assert_eq!(hit("t_and_t-fabric-neoforge-1.13.11.jar"), ["towns-and-towers"]);
        assert_eq!(hit("dynamicwaters-15.0.1-neoforge+1.21.1.jar"), [""; 0]);
    }

    #[test]
    fn retires_infinite_railways() {
        let d = std::env::temp_dir().join(format!("mcst-retire-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("mods")).unwrap();
        fs::create_dir_all(d.join("modsyncer")).unwrap();
        fs::create_dir_all(d.join(RETIRED_DIR)).unwrap();
        fs::write(d.join(RETIRED_DIR).join("create-infinite-railways-0.3.1.jar"), "antes").unwrap();
        fs::write(d.join("mods/create-infinite-railways-0.3.1.jar"), "ahora").unwrap();
        fs::write(d.join("mods/railwaysuntold-1.2.2.jar.disabled"), "u").unwrap();
        fs::write(d.join("modsyncer/manifest.txt"), "# x\nmod\ta\t1\tcreate-infinite-railways-0.3.1.jar\tcreateinfiniterailways\tmods/create-infinite-railways-0.3.1.jar\t\t1\nmod\tb\t1\trailwaysuntold-1.2.2.jar\tu\tmods/railwaysuntold-1.2.2.jar\t\t1\n").unwrap();
        assert_eq!(retire(&d), ["create-infinite-railways-0.3.1.jar"]);
        assert!(!d.join("mods/create-infinite-railways-0.3.1.jar").exists());
        assert!(d.join("mods/railwaysuntold-1.2.2.jar").is_file());
        assert_eq!(fs::read_to_string(d.join(RETIRED_DIR).join("create-infinite-railways-0.3.1.jar")).unwrap(), "antes");
        assert_eq!(fs::read_to_string(d.join(RETIRED_DIR).join("2-create-infinite-railways-0.3.1.jar")).unwrap(), "ahora");
        let t = fs::read_to_string(d.join("modsyncer/manifest.txt")).unwrap();
        assert!(!t.contains("infinite") && t.contains("railwaysuntold-1.2.2.jar"), "{t}");
        assert!(retire(&d).is_empty());
        let mut w: BTreeSet<String> = [OLD_RAILWAYS.to_string()].into();
        migrate(&mut w);
        assert_eq!(w.into_iter().collect::<Vec<_>>(), [UNTOLD]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn retires_flowing_rivers() {
        let d = std::env::temp_dir().join(format!("mcst-waters-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        for x in ["mods", "config", "world"] {
            fs::create_dir_all(d.join(x)).unwrap();
        }
        let jar = "dynamicwaters-15.0.1-neoforge+1.21.1.jar";
        let cfg = d.join("config/dynamicwaters-common.toml");
        fs::write(d.join("mods").join(jar), "x").unwrap();
        fs::write(d.join("mods/railwaysuntold-1.2.2.jar.disabled"), "u").unwrap();
        // con ríos del propio mod se queda donde está
        fs::write(&cfg, "[Generation]\n\t#(normalRiverMode = VANILLA)\n\tnormalRiverMode = \"DYNAMIC\"\n").unwrap();
        assert!(retire(&d).is_empty());
        fs::write(&cfg, "[Generation]\n\tnormalRiverMode = \"VANILLA\"\n").unwrap();
        fs::write(d.join("world").join(DRAFT_FILE), json!({"kind": "epic", "mods": [OLD_WATERS]}).to_string()).unwrap();
        assert!(retire(&d).is_empty());
        fs::write(d.join("world").join(DRAFT_FILE), json!({"kind": "rtf", "mods": [OLD_WATERS]}).to_string()).unwrap();
        let moved = retire(&d);
        assert_eq!(moved, [jar]);
        assert!(d.join(RETIRED_DIR).join(jar).is_file() && !d.join("mods").join(jar).exists());
        // las vías no tienen nada que ver
        assert!(d.join("mods/railwaysuntold-1.2.2.jar.disabled").is_file());
        assert!(!retired_msg("x", &moved).contains("Infinite"));
        let mut w: BTreeSet<String> = [OLD_WATERS.to_string()].into();
        migrate(&mut w);
        assert!(w.is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn flipping() {
        let mut w = BTreeSet::new();
        flip(&mut w, "amplified-nether");
        flip(&mut w, "incendium");
        flip(&mut w, "c2me-ocl");
        assert_eq!(w.iter().map(|s| s.as_str()).collect::<Vec<_>>(), ["c2me", "c2me-ocl", "incendium"]);
        flip(&mut w, "c2me");
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn tuning() {
        let set: [Tune; 3] = [("A", "x", "1"), ("A", "y", "2"), ("B", "x", "3")];
        assert_eq!(tune("", &set), "[A]\n\tx = 1\n\ty = 2\n[B]\n\tx = 3\n");
        assert_eq!(tune("[A]\n\t#x = 0\n\tx = 9\n\tz = 5\n[C]\n\tx = 7\n", &set), "[A]\n\t#x = 0\n\tx = 1\n\tz = 5\n\ty = 2\n[C]\n\tx = 7\n[B]\n\tx = 3\n");
    }

    #[test]
    fn cave_options() {
        let d = std::env::temp_dir().join(format!("mcst-caves-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("config")).unwrap();
        let f = d.join("config/fallencities-common.toml");
        fs::write(&f, "[general]\n\tx = 1\n[cuevas]\n\tpocas_cuevas = false\n").unwrap();
        tune_caves(&d, [true, false]).unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "[general]\n\tx = 1\n[cuevas]\n\tpocas_cuevas = true\n\tcavernas_de_cristal = false\n");
        // con la sección ya puesta: solo cambian sus dos valores
        tune_caves(&d, [false, true]).unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "[general]\n\tx = 1\n[cuevas]\n\tpocas_cuevas = false\n\tcavernas_de_cristal = true\n");
        // la de una versión anterior, sin la sección
        fs::write(&f, "#Ciudades\n[ciudades]\n\t#De 0 a 1\n\tprobabilidad = 0.5\n").unwrap();
        tune_caves(&d, [false, true]).unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "#Ciudades\n[ciudades]\n\t#De 0 a 1\n\tprobabilidad = 0.5\n[cuevas]\n\tpocas_cuevas = false\n\tcavernas_de_cristal = true\n");
        // servidor sin estrenar: ni archivo ni carpeta
        fs::remove_dir_all(d.join("config")).unwrap();
        tune_caves(&d, [true, true]).unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "[cuevas]\n\tpocas_cuevas = true\n\tcavernas_de_cristal = true\n");
        assert_eq!(read_caves(&json!({"caves": [false, true]})), [false, true]);
        // los mundos guardados de antes no las traen
        assert_eq!(read_caves(&json!({})), [false, false]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn pregen_shapes() {
        assert_eq!(Shape::Square.chunks(1000), 127 * 127);
        assert_eq!(Shape::Diamond.chunks(32), 13);
        assert_eq!(Shape::Circle.chunks(32), 13);
        assert_eq!(Shape::Circle.chunks(0), 0);
        assert_eq!(read_pregen(&json!({"pregen": 3})), (3000, Shape::Square));
        assert_eq!(read_pregen(&json!({"pregen": 1500, "shape": "circle"})), (1500, Shape::Circle));
    }

    #[test]
    fn spacing_stays_valid() {
        assert_eq!(scale(34, 8, 1.0), (34, 8));
        assert_eq!(scale(34, 8, 2.0), (68, 16));
        assert_eq!(scale(2, 1, 0.25), (1, 0));
        for k in [0.25, 0.3, 0.77, 4.0] {
            let (a, b) = scale(3, 2, k);
            assert!(b < a);
        }
    }

    #[test]
    fn jars_without_mod_loader() {
        assert!(declares_loader("modLoader = \"javafml\"\nloaderVersion=\"[1,)\"\n[[mods]]\nmodId=\"a\""));
        assert!(!declares_loader("license=\"x\"\n[[mods]]\nmodId=\"a\"\nmodLoader=\"tarde\""));
        assert!(reaches("0.3.0-beta.2+neoforge-mc1.21.1", "0.3.0") && reaches("0.10.0", "0.3.0"));
        assert!(!reaches("0.2.1+neoforge-mc1.21.1", "0.3.0"));
    }
}
