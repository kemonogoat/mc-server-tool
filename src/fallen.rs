//! Fallen Cities: el mod de ciudades abandonadas de la lista de complementarios.
//!
//! No está en Modrinth: el jar se baja de su última release de GitHub o, si no se puede, se coge de la carpeta
//! de Descargas. Con él van los mods que
//! necesita (Create y compañía) y los de sus vehículos, estos sí de Modrinth.
//!
//! Los jugadores reciben el jar del servidor por modSyncer: no tiene URL de origen porque no podrían bajarlo.

use crate::core::Loader;
use crate::i18n::tr;
use crate::mods::{self, in_range};
use crate::trf;
use crate::util::*;
use crate::worldgen::{fetch_modrinth, mods_dir, place, rename_mod};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const SLUG: &str = "fallen-cities";
/// Trozo del nombre de su jar, sin signos; también es el id del mod.
pub const PAT: &str = "fallencities";
const REPO: &str = "kemonogoat/FallenCities";
const MC: &str = "1.21.1";

/// (proyecto de Modrinth, id del mod). Sin estos no arranca.
const NEEDED: [(&str, &str); 14] = [
    ("create", "create"),
    ("create-deco", "createdeco"),
    ("another-furniture", "another_furniture"),
    ("sable", "sable"),
    ("create-aeronautics", "aeronautics_bundled"),
    ("copycats", "copycats"),
    ("create-connected", "create_connected"),
    ("create-diesel-generators", "createdieselgenerators"),
    ("createnuclear", "createnuclear"),
    ("power-grid", "powergrid"),
    // la pide Power Grid
    ("architectury-api", "architectury"),
    ("immersive-vehicles", "mts"),
    ("immersive-vehicles-official-content-pack", "mtsofficialpack"),
    ("immersive-vehicles-official-automobile-pack", "oamp"),
];
/// Los de sus trenes. Sin ellos usa unos más sencillos.
const TRAINS: [(&str, &str); 1] = [("create-steam-n-rails-1.21.1", "railways")];

pub fn fits(mc: &str, loader: Loader) -> bool {
    mc == MC && loader == Loader::NeoForge
}

pub fn page() -> String {
    format!("https://github.com/{REPO}")
}

// ───────────────────────────── el jar ─────────────────────────────

/// Versión de `FallenCities-1.21.1-<versión>.jar`, también si el navegador le añadió « (1)».
fn jar_version(name: &str) -> Option<&str> {
    let v = name.strip_prefix("FallenCities-")?.strip_prefix(MC)?.strip_prefix('-')?.strip_suffix(".jar")?;
    let v = v.split(" (").next().unwrap_or(v);
    (v.starts_with(|c: char| c.is_ascii_digit()) && !v.contains("sources")).then_some(v)
}

fn jar_name(version: &str) -> String {
    format!("FallenCities-{MC}-{version}.jar")
}

struct Release {
    version: String,
    url: String,
    sha256: String,
    published: String,
}

fn pick(v: &Value) -> Option<Release> {
    v["assets"].as_array()?.iter().find_map(|a| {
        Some(Release {
            version: jar_version(a["name"].as_str()?)?.to_string(),
            url: json_str(&a["browser_download_url"]),
            sha256: json_str(&a["digest"]).trim_start_matches("sha256:").to_string(),
            published: json_str(&v["published_at"]),
        })
    })
}

/// La última release. El repositorio es público: no hace falta sesión.
fn latest() -> Res<Release> {
    match get_json(&format!("https://api.github.com/repos/{REPO}/releases/latest")) {
        Ok(v) => pick(&v).ok_or(tr("la versión no tiene archivos").to_string()),
        Err(e) => err(trf!("no pude consultar GitHub: {}. También puedes dejar su .jar en tu carpeta de Descargas", e)),
    }
}

/// Es Fallen Cities de verdad, y no una página de error o una descarga a medias.
fn valid(jar: &Path) -> bool {
    let i = mods::read(jar);
    i.modid == PAT && i.needs.iter().any(|n| n.modid == "create")
}

fn fetch(r: &Release, tmp: &Path) -> Res<PathBuf> {
    let name = jar_name(&r.version);
    let to = tmp.join(&name);
    download(&r.url, &to, &name)?;
    if !r.sha256.is_empty() {
        verify(&to, "SHA-256", &r.sha256)?;
    }
    if !valid(&to) {
        let _ = fs::remove_file(&to);
        return err(trf!("{} no es un jar de Fallen Cities", name));
    }
    Ok(to)
}

/// El más nuevo de esa carpeta que valga.
fn local(dir: &Path) -> Option<(PathBuf, String)> {
    let mut v: Vec<(PathBuf, String)> = fs::read_dir(dir).ok()?.flatten().filter_map(|e| Some((e.path(), jar_version(&e.file_name().to_string_lossy())?.to_string()))).collect();
    v.sort_by(|a, b| cmp_ver(&b.1, &a.1));
    v.into_iter().find(|(p, _)| valid(p))
}

/// Deja el jar en `tmp`. Devuelve también la fecha tope para sus dependencias, si viene de una release.
fn obtain(tmp: &Path) -> Res<(PathBuf, Option<String>)> {
    let why = match latest().and_then(|r| Ok((fetch(&r, tmp)?, cap(&r)))) {
        Ok(r) => return Ok(r),
        Err(e) => e,
    };
    let Some((p, version)) = local(&crate::browse::downloads_dir()) else { return Err(why) };
    let to = tmp.join(jar_name(&version));
    log(trf!("Uso {} de tu carpeta de Descargas", jar_name(&version)));
    fs::copy(&p, &to).ctx(tr("no pude copiar"))?;
    Ok((to, None))
}

/// Las dependencias, de hasta una semana después de la release: lo posterior no está probado con ella.
fn cap(r: &Release) -> Option<String> {
    let d = chrono::DateTime::parse_from_rfc3339(&r.published).ok()? + chrono::Duration::days(7);
    Some(d.format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

// ───────────────────────────── sus mods ─────────────────────────────

struct Jar {
    path: PathBuf,
    id: String,
    version: String,
    on: bool,
}

fn jars(dir: &Path) -> Vec<Jar> {
    let mut v: Vec<Jar> = fs::read_dir(mods_dir(dir))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter_map(|path| {
            let n = path.file_name()?.to_string_lossy().to_lowercase();
            let on = n.ends_with(".jar");
            (on || n.ends_with(".jar.disabled")).then(|| {
                let i = mods::read(&path);
                Jar { path, id: i.modid, version: i.version, on }
            })
        })
        .collect();
    // primero los activos; después, el más nuevo
    v.sort_by(|a, b| b.on.cmp(&a.on).then_with(|| cmp_ver(&b.version, &a.version)));
    v
}

/// La de `libraries/net/neoforged/neoforge/<versión>/…`.
fn neoforge_in(args: &str) -> Option<String> {
    let p = args.replace('\\', "/");
    let v = p.split("/neoforge/").nth(1)?.split('/').next()?.to_string();
    v.starts_with(|c: char| c.is_ascii_digit()).then_some(v)
}

/// Añade los que van dentro de esos jars: `aeronautics` llega en el paquete de Create Aeronautics.
fn unpack<'a>(present: &mut BTreeMap<String, String>, jars: impl Iterator<Item = &'a PathBuf>) {
    for (id, v) in jars.flat_map(|j| mods::inside(j)) {
        present.entry(id).or_insert(v);
    }
}

/// Lo que esos jars piden se cumple con los mods que habrá (id → versión) y el NeoForge del servidor.
fn check(new: &[PathBuf], present: &BTreeMap<String, String>, neoforge: Option<&str>) -> Res<()> {
    for j in new {
        let i = mods::read(j);
        for n in &i.needs {
            if n.modid == "neoforge" {
                if let Some(v) = neoforge.filter(|v| !in_range(v, &n.range)) {
                    return err(trf!("{} necesita NeoForge {} y este servidor tiene {}: actualiza NeoForge", i.name, n.range.trim_matches(['[', '(', ',', ')', ']']), v));
                }
                continue;
            }
            match present.get(&n.modid) {
                Some(_) if n.clash && n.range.is_empty() => return err(trf!("{} no es compatible con «{}»", i.name, n.modid)),
                Some(v) if n.clash && !v.is_empty() && in_range(v, &n.range) => return err(trf!("{} no es compatible con «{}»", i.name, n.modid)),
                Some(v) if !n.clash && !in_range(v, &n.range) => return err(trf!("{} necesita «{}» {} y tienes {}", i.name, n.modid, n.range, v)),
                // de los demás puede ir dentro del propio jar; los de Fallen Cities se conocen todos
                None if !n.clash && i.modid == PAT && n.modid != "minecraft" => return err(trf!("esta versión pide también «{}»: actualiza MC Server Tool", n.modid)),
                _ => {}
            }
        }
    }
    Ok(())
}

/// Lo que hay que hacer para que estén todos los de una lista.
#[derive(Default)]
struct Plan {
    enable: Vec<PathBuf>,
    files: Vec<(PathBuf, String)>,
}

impl Plan {
    /// Baja lo que falte y comprueba que encaja, sin tocar todavía la carpeta mods. `with`: jars que van con ellos.
    fn make(dir: &Path, list: &[(&str, &str)], with: &[PathBuf], until: &dyn Fn() -> Option<String>) -> Res<Plan> {
        let have = jars(dir);
        let mut p = Plan::default();
        let mut missing = Vec::new();
        for (project, id) in list {
            match have.iter().find(|j| j.id == *id) {
                Some(j) if j.on => {}
                Some(j) => p.enable.push(j.path.clone()),
                None => missing.push(*project),
            }
        }
        if !missing.is_empty() {
            p.files = fetch_modrinth(dir, MC, &missing, until().as_deref())?;
            // una dependencia puede estar ya puesta con otro archivo que Modrinth no conoce
            p.files.retain(|(f, _)| !have.iter().any(|j| j.id == mods::read(f).modid));
        }
        let new: Vec<PathBuf> = p.enable.iter().chain(p.files.iter().map(|f| &f.0)).chain(with).cloned().collect();
        let mut present: BTreeMap<String, String> = have.iter().filter(|j| j.on).map(|j| (j.id.clone(), j.version.clone())).collect();
        present.extend(new.iter().map(|f| mods::read(f)).map(|i| (i.modid, i.version)));
        unpack(&mut present, have.iter().filter(|j| j.on).map(|j| &j.path).chain(&new));
        let meta = crate::core::load_meta(dir);
        let neoforge = ["unixArgs", "winArgs"].iter().find_map(|k| neoforge_in(meta.get(*k)?));
        if let Err(e) = check(&new, &present, neoforge.as_deref()) {
            p.discard();
            return Err(e);
        }
        Ok(p)
    }

    fn apply(&self, dir: &Path) -> Res<()> {
        let r = self.enable.iter().try_for_each(|p| enable(p)).and_then(|_| place(dir, &self.files));
        self.discard();
        r
    }

    fn discard(&self) {
        for (f, _) in &self.files {
            let _ = fs::remove_file(f);
        }
    }
}

fn enable(p: &Path) -> Res<()> {
    let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    fs::rename(p, p.with_file_name(n.trim_end_matches(".disabled"))).map_err(|e| format!("{n}: {e}"))
}

/// Pone Fallen Cities con todo lo que necesita. Si no puede, lo deja desactivado: a medias el servidor no arrancaría.
/// Devuelve el aviso de lo prescindible que no se pudo poner.
pub fn install(dir: &Path) -> Res<Option<String>> {
    let tmp = dir.join(".mcst-downloads").join(PAT);
    let r = fs::create_dir_all(&tmp).ctx(tr("no pude crear la carpeta")).and_then(|_| put(dir, &tmp));
    let _ = fs::remove_dir_all(&tmp);
    if r.is_err() {
        let _ = rename_mod(dir, PAT, false);
    }
    r
}

fn put(dir: &Path, tmp: &Path) -> Res<Option<String>> {
    let mc = crate::core::load_meta(dir).get("mc").cloned().unwrap_or_default();
    if !fits(&mc, crate::server::of(dir).loader()) {
        return err(trf!("solo existe para NeoForge {}", MC));
    }
    let have = jars(dir).into_iter().find(|j| j.id == PAT);
    let (jar, limit) = match &have {
        Some(j) => (j.path.clone(), None),
        None => obtain(tmp)?,
    };
    // si el jar ya estaba, la fecha solo hace falta cuando hay algo que bajar
    let until = || limit.clone().or_else(|| have.as_ref().and_then(|_| cap(&latest().ok()?)));

    let base = Plan::make(dir, &NEEDED, std::slice::from_ref(&jar), &until)?;
    base.apply(dir)?;
    let on = jars(dir);
    if let Some((_, id)) = NEEDED.iter().find(|(_, id)| !on.iter().any(|j| j.on && j.id == *id)) {
        return err(trf!("no pude activar «{}»", id));
    }
    match &have {
        Some(j) if j.on => {}
        Some(j) => enable(&j.path)?,
        None => {
            let rep = crate::pack::import(dir, vec![jar], false)?;
            if let Some(e) = rep.failed.first() {
                return Err(e.clone());
            }
        }
    }

    // edificios, vehículos y trenes del usuario: son de otros autores y no van ni en el mod ni en la app
    let mut bad = Vec::new();
    let own = app_dir().join(PAT);
    if own.is_dir() {
        match copy_missing(&own, &dir.join("config").join(PAT)) {
            Ok(n) if n > 0 => log(trf!("Copiados {} archivos de edificios y vehículos", n)),
            Ok(_) => {}
            Err(e) => bad.push(trf!("Edificios y vehículos de Fallen Cities ({})", e)),
        }
    }
    if let Err(e) = Plan::make(dir, &TRAINS, &[], &until).and_then(|p| p.apply(dir)) {
        bad.push(trf!("Mods de los trenes de Fallen Cities ({})", e));
    }
    Ok((!bad.is_empty()).then(|| bad.join("\n")))
}

/// Reactiva lo suyo que esté desactivado, sin descargar nada (al volver a un mundo que lo usa).
pub fn wake(dir: &Path) -> Res<()> {
    let off = fs::read_dir(mods_dir(dir)).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".jar.disabled"));
    if !off {
        return Ok(());
    }
    let have = jars(dir);
    for (_, id) in NEEDED.iter().chain(&TRAINS) {
        if let Some(j) = have.iter().find(|j| j.id == *id).filter(|j| !j.on) {
            enable(&j.path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcst-fallen-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("mods")).unwrap();
        d
    }

    fn jar(p: &Path, id: &str, version: &str, needs: &[(&str, &str, &str)]) -> PathBuf {
        let mut t = format!("modLoader=\"javafml\"\n[[mods]]\nmodId=\"{id}\"\nversion=\"{version}\"\ndisplayName=\"{id}\"\n");
        for (m, kind, range) in needs {
            t += &format!("[[dependencies.{id}]]\nmodId=\"{m}\"\ntype=\"{kind}\"\nversionRange=\"{range}\"\nside=\"BOTH\"\n");
        }
        let mut z = zip::ZipWriter::new(fs::File::create(p).unwrap());
        z.start_file("META-INF/neoforge.mods.toml", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(t.as_bytes()).unwrap();
        z.finish().unwrap();
        p.to_path_buf()
    }

    #[test]
    fn only_neoforge_1_21_1() {
        assert!(fits("1.21.1", Loader::NeoForge));
        for (mc, l) in [("1.21.1", Loader::Fabric), ("1.21.1", Loader::Forge), ("1.21", Loader::NeoForge), ("1.21.4", Loader::NeoForge), ("1.21.10", Loader::NeoForge)] {
            assert!(!fits(mc, l), "{mc}");
            assert!(!crate::worldgen::maybe_available(mc, l).contains(SLUG), "{mc}");
        }
        assert!(crate::worldgen::maybe_available("1.21.1", Loader::NeoForge).contains(SLUG));
    }

    #[test]
    fn release_asset() {
        assert_eq!(jar_version("FallenCities-1.21.1-2.0.0.jar"), Some("2.0.0"));
        assert_eq!(jar_version("FallenCities-1.21.1-2.0.0 (1).jar"), Some("2.0.0"));
        for n in ["FallenCities-1.21.1-2.0.0-sources.jar", "FallenCities-1.20.1-2.0.0.jar", "FallenCities-1.21.10-2.0.0.jar", "FallenCities-1.21.1-2.0.0.jar.part", "otro.jar"] {
            assert_eq!(jar_version(n), None, "{n}");
        }
        let a = |n: &str| json!({"name": n, "browser_download_url": format!("https://github.com/{n}"), "digest": "sha256:ab"});
        let v = json!({"published_at": "2026-12-22T12:30:56Z", "assets": [a("notas.txt"), a("FallenCities-1.21.1-2.0.0-sources.jar"), a("FallenCities-1.21.1-2.0.0.jar")]});
        let r = pick(&v).unwrap();
        assert_eq!((r.version.as_str(), r.url.as_str(), r.sha256.as_str()), ("2.0.0", "https://github.com/FallenCities-1.21.1-2.0.0.jar", "ab"));
        assert_eq!(cap(&r).unwrap(), "2026-12-29T12:30:56Z");
        assert!(pick(&json!({"assets": []})).is_none());
    }

    #[test]
    fn newest_valid_local_jar() {
        let d = scratch("local");
        assert!(local(&d).is_none());
        let create = [("create", "required", "[6.0.7,6.1.0)")];
        jar(&d.join("FallenCities-1.21.1-1.0.0.jar"), PAT, "1.0.0", &create);
        jar(&d.join("FallenCities-1.21.1-1.10.0.jar"), PAT, "1.10.0", &create);
        // más nuevo, pero no es un jar
        fs::write(d.join("FallenCities-1.21.1-2.0.0.jar"), "<html>").unwrap();
        assert_eq!(local(&d).unwrap().1, "1.10.0");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn requirements() {
        assert_eq!(neoforge_in("libraries/net/neoforged/neoforge/21.1.268/unix_args.txt").as_deref(), Some("21.1.268"));
        assert_eq!(neoforge_in("libraries\\net\\neoforged\\neoforge\\21.1.200\\win_args.txt").as_deref(), Some("21.1.200"));
        assert_eq!(neoforge_in(""), None);
        let d = scratch("check");
        let have = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<BTreeMap<_, _>>();
        let add = [jar(&d.join("a.jar"), "createaddition", "1.7.2", &[("neoforge", "required", "[21.1.248,)"), ("create", "required", "[6.0.7,6.1.0)"), ("jei", "optional", "[99,)"), ("scalablelux", "incompatible", "")])];
        let ok = have(&[("create", "6.0.10")]);
        assert!(check(&add, &ok, Some("21.1.248")).is_ok());
        assert!(check(&add, &ok, None).is_ok());
        assert!(check(&add, &ok, Some("21.1.247")).unwrap_err().contains("21.1.248"));
        assert!(check(&add, &have(&[("create", "6.1.0")]), None).is_err());
        assert!(check(&add, &have(&[("create", "6.0.10"), ("scalablelux", "1.0")]), None).is_err());
        // a Fallen Cities no puede faltarle nada
        let fc = [jar(&d.join("f.jar"), PAT, "3.0.0", &[("create", "required", "[6.0.7,6.1.0)"), ("nuevo", "required", "")])];
        assert!(check(&fc, &ok, None).unwrap_err().contains("nuevo"));
        // Aeronautics va dentro de su paquete
        let fc = [jar(&d.join("g.jar"), PAT, "3.0.0", &[("aeronautics", "required", "[1.3.3,)")])];
        let mut with = have(&[("aeronautics_bundled", "1.3.3")]);
        assert!(check(&fc, &with, None).is_err());
        let inner = fs::read(jar(&d.join("in.jar"), "aeronautics", "1.3.3", &[])).unwrap();
        let outer = d.join("bundled.jar");
        let mut z = zip::ZipWriter::new(fs::File::create(&outer).unwrap());
        z.start_file("META-INF/jarjar/aeronautics.jar", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&inner).unwrap();
        z.finish().unwrap();
        assert_eq!(mods::inside(&outer), [("aeronautics".to_string(), "1.3.3".to_string())]);
        unpack(&mut with, std::iter::once(&outer));
        assert!(check(&fc, &with, None).is_ok());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn jar_put_by_hand_counts_as_chosen() {
        let d = scratch("mano");
        let mut want = std::collections::BTreeSet::new();
        crate::worldgen::add_manual(&d, &mut want);
        assert!(want.is_empty());
        let j = jar(&d.join("mods/FallenCities-1.21.1-2.2.0 (1).jar"), PAT, "2.2.0", &[]);
        crate::worldgen::add_manual(&d, &mut want);
        assert!(want.contains(SLUG) && crate::worldgen::installed(&d).contains(SLUG));
        // desactivado por el usuario: no se marca solo
        fs::rename(&j, d.join("mods/FallenCities-1.21.1-2.2.0.jar.disabled")).unwrap();
        want.clear();
        crate::worldgen::add_manual(&d, &mut want);
        assert!(want.is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn wakes_what_it_needs() {
        let d = scratch("wake");
        jar(&d.join("mods/create-6.0.9.jar.disabled"), "create", "6.0.9", &[]);
        jar(&d.join("mods/create-6.0.10.jar.disabled"), "create", "6.0.10", &[]);
        jar(&d.join("mods/sable.jar"), "sable", "2.0.7", &[]);
        jar(&d.join("mods/otro.jar.disabled"), "otro", "1", &[]);
        wake(&d).unwrap();
        let mut n: Vec<String> = fs::read_dir(d.join("mods")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        n.sort();
        assert_eq!(n, ["create-6.0.10.jar", "create-6.0.9.jar.disabled", "otro.jar.disabled", "sable.jar"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn own_files_do_not_overwrite() {
        let d = scratch("own");
        for (f, t) in [("a/packs/x.zip", "nuevo"), ("a/packs/y.zip", "nuevo"), ("b/packs/x.zip", "mío")] {
            fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            fs::write(d.join(f), t).unwrap();
        }
        assert_eq!(copy_missing(&d.join("a"), &d.join("b")).unwrap(), 1);
        assert_eq!(fs::read_to_string(d.join("b/packs/x.zip")).unwrap(), "mío");
        assert!(d.join("b/packs/y.zip").is_file());
        let _ = fs::remove_dir_all(&d);
    }

    /// Necesita red (y acceso al repositorio o el jar en Descargas):
    /// `MCST_TEST_DIR=<servidor NeoForge 1.21.1 de prueba> cargo test fallen -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn installs() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let d = PathBuf::from(std::env::var("MCST_TEST_DIR").expect("MCST_TEST_DIR"));
        let r = install(&d);
        println!("{r:?}");
        for j in jars(&d) {
            println!("{} {} {} {}", if j.on { "+" } else { "-" }, j.id, j.version, j.path.file_name().unwrap().to_string_lossy());
        }
        println!("{}", PROG.lock().unwrap().lines.join("\n"));
        r.unwrap();
    }
}
