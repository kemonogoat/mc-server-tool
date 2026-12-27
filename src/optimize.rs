//! «Optimizar servidor»: mods de rendimiento que solo van en el servidor. Los jugadores entran igual, sin instalar nada.
//!
//! La lista es fija a propósito: la categoría «optimization» de Modrinth mezcla mods que exigen instalarlos también en
//! el cliente o que cambian el juego. De cada grupo se pone el primero que exista para ese Minecraft y loader.

use crate::core::Loader;
use crate::i18n::tr;
use crate::trf;
use crate::util::*;
use crate::{mods, pack, worldgen};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// (proyectos de Modrinth por orden de preferencia, ids de mod que ya hacen ese trabajo)
type Group = (&'static [&'static str], &'static [&'static str]);

const GROUPS: [Group; 17] = [
    // lógica del juego
    (&["lithium", "radium", "canary"], &["lithium", "radium", "canary"]),
    // memoria
    (&["ferrite-core"], &["ferritecore"]),
    (&["modernfix", "modernfix-mvus"], &["modernfix"]),
    (&["memoryleakfix"], &["memoryleakfix"]),
    // chunks; Noisium toca lo mismo que C2ME y solo se pone si este no existe
    (&["c2me-fabric", "c2me-neoforge", "noisium", "noisiumforked"], &["c2me", "noisium"]),
    // luz
    (&["scalablelux", "starlight", "starlight-forge"], &["scalablelux", "starlight"]),
    // red
    (&["krypton", "krypton-fnp"], &["krypton", "krypton_fnp", "pluto"]),
    // servidor en general y con muchos jugadores
    (&["servercore"], &["servercore"]),
    (&["vmp-fabric"], &["vmp"]),
    // redstone, estructuras, mobs y experiencia
    (&["alternate-current"], &["alternate_current", "alternate-current"]),
    (&["structure-layout-optimizer"], &["structure_layout_optimizer"]),
    (&["async-locator"], &["asynclocator"]),
    (&["ai-improvements"], &["aiimprovements"]),
    (&["lmd"], &["letmedespawn"]),
    (&["clumps"], &["clumps"]),
    // arranque
    (&["lazydfu"], &["lazydfu"]),
    (&["smooth-boot-reloaded"], &["smoothboot"]),
];

/// Moonrise rehace chunks, luz y red a la vez: no convive con los mods que hacen lo mismo.
const MOONRISE_COVERS: [&str; 5] = ["c2me-fabric", "scalablelux", "vmp-fabric", "servercore", "lithium"];

#[derive(Clone, Default)]
pub struct Plan {
    /// (proyecto, nombre)
    pub mods: Vec<(String, String)>,
}

/// El jugador no lo necesita y en el servidor sirve.
fn server_only(p: &Value) -> bool {
    let (c, s) = (json_str(&p["client_side"]), json_str(&p["server_side"]));
    (c == "optional" || c == "unsupported") && (s == "optional" || s == "required")
}

fn projects(ids: &[String]) -> Res<HashMap<String, Value>> {
    let mut m = HashMap::new();
    if ids.is_empty() {
        return Ok(m);
    }
    let v = get_json(&format!("https://api.modrinth.com/v2/projects?ids={}", worldgen::urlenc(&json!(ids).to_string())))?;
    for p in v.as_array().into_iter().flatten() {
        m.insert(json_str(&p["slug"]), p.clone());
        m.insert(json_str(&p["id"]), p.clone());
    }
    Ok(m)
}

/// Los que faltan y tienen versión. `loader` es el que tendrá el servidor (Vanilla pasa antes a Fabric).
pub fn plan(dir: &Path, mc: &str, loader: Loader) -> Res<Plan> {
    let dest = worldgen::mods_dir(dir);
    let jars = jars(&dest, true);
    let mut have_ids: HashSet<String> = jars.iter().map(|p| mods::read(p).modid.to_lowercase()).collect();
    // lo que ya viene dentro de otro mod activo (Fallen Cities trae Structure Layout Optimizer) no se pone dos veces
    have_ids.extend(jars.iter().filter(|p| p.extension().is_some_and(|e| e == "jar")).flat_map(|p| mods::inside(p)).map(|m| m.0.to_lowercase()));
    let have = pack::installed_projects(&dest);
    let slugs: Vec<String> = GROUPS.iter().flat_map(|g| g.0).map(|s| s.to_string()).collect();
    let info = projects(&slugs)?;
    // candidato → (nombre, dependencias obligatorias)
    let mut found: Vec<(String, String, Vec<String>)> = Vec::new();
    for (n, (options, ids)) in GROUPS.iter().enumerate() {
        progress(tr("Buscando mods de optimización"), n as u64, -1);
        let installed = ids.iter().any(|i| have_ids.contains(*i)) || options.iter().any(|o| info.get(*o).is_some_and(|p| have.contains(&json_str(&p["id"]))));
        if installed || (have_ids.contains("moonrise") && options.iter().any(|o| MOONRISE_COVERS.contains(o))) {
            continue;
        }
        for o in options.iter() {
            let Some(p) = info.get(*o).filter(|p| server_only(p)) else { continue };
            if !p["game_versions"].as_array().is_some_and(|a| a.iter().any(|v| v == mc)) {
                continue;
            }
            let vs = worldgen::versions(o, Some(&loader.id().to_lowercase()), mc)?;
            let Some(v) = vs.first() else { continue };
            let deps = |kind: &str| -> Vec<String> { v["dependencies"].as_array().into_iter().flatten().filter(|d| d["dependency_type"] == kind).map(|d| json_str(&d["project_id"])).filter(|d| !d.is_empty()).collect() };
            if deps("incompatible").iter().any(|d| have.contains(d)) {
                continue;
            }
            found.push((o.to_string(), json_str(&p["title"]), deps("required")));
            break;
        }
    }
    // una dependencia que haya que poner también en el cliente lo descarta
    let mut dep_ids: Vec<String> = found.iter().flat_map(|f| f.2.clone()).collect();
    dep_ids.sort();
    dep_ids.dedup();
    let deps = projects(&dep_ids)?;
    found.retain(|f| f.2.iter().all(|d| deps.get(d).is_some_and(server_only)));
    Ok(Plan { mods: found.into_iter().map(|f| (f.0, f.1)).collect() })
}

/// Descarga e instala el plan. Devuelve el resumen.
pub fn install(dir: &Path, mc: &str, plan: &Plan) -> Res<String> {
    let mut skipped: Vec<String> = Vec::new();
    let slugs: Vec<&str> = plan.mods.iter().map(|m| m.0.as_str()).collect();
    let mut files = match worldgen::fetch_modrinth(dir, mc, &slugs, None) {
        Ok(f) => f,
        // uno mal publicado no deja sin los demás
        Err(_) => {
            let mut all: Vec<(PathBuf, String)> = Vec::new();
            for (slug, name) in &plan.mods {
                match worldgen::fetch_modrinth(dir, mc, &[slug], None) {
                    Ok(f) => {
                        for x in f {
                            if !all.iter().any(|a| a.0 == x.0) {
                                all.push(x);
                            }
                        }
                    }
                    Err(e) => skipped.push(format!("{name} ({e})")),
                }
            }
            all
        }
    };
    let dest = worldgen::mods_dir(dir);
    let meta = crate::core::load_meta(dir);
    let mut fixed: BTreeMap<String, String> = BTreeMap::new();
    fixed.insert("minecraft".into(), mc.to_string());
    if let Some(j) = meta.get("javaMajor").filter(|j| j.parse::<u32>().is_ok()) {
        fixed.insert("java".into(), j.clone());
    }
    if let Some(v) = pack::loader_version(dir, crate::server::of(dir).loader(), mc) {
        for k in ["neoforge", "forge", "fabricloader"] {
            fixed.insert(k.into(), v.clone());
        }
    }
    let old: Vec<Decl> = jars(&dest, false).iter().map(|p| declares(p)).collect();
    // lo que no encaja con este servidor se quita antes de tocar la carpeta mods; se repite por si otro dependía de él
    loop {
        let new: Vec<Decl> = files.iter().map(|f| declares(&f.0)).collect();
        let Some((i, why)) = new.iter().enumerate().find_map(|(i, d)| misfit(d, &fixed, &old, &new, i).map(|w| (i, w))) else { break };
        skipped.push(format!("{} ({why})", new[i].name));
        let (p, _) = files.remove(i);
        let _ = fs::remove_file(p);
    }
    let names: Vec<(String, String)> = files.iter().map(|(p, _)| (pack::plain_name(p), mods::read(p).modid)).collect();
    worldgen::place(dir, &files)?;
    // también sus librerías: si un mod de los jugadores necesita alguna, `pack::classify` la devuelve al pack. Fabric API
    // no, porque los mods piden sus módulos por separado y no se sabría
    let ours: HashSet<String> = GROUPS.iter().flat_map(|g| g.1).map(|s| s.to_string()).collect();
    let mine: Vec<String> = names.iter().filter(|n| ours.contains(&n.1.to_lowercase())).map(|n| n.0.clone()).collect();
    pack::mark_server(&dest, &names.iter().filter(|n| n.1 != "fabric-api" && n.1 != "quilted_fabric_api").map(|n| n.0.clone()).collect::<Vec<_>>());
    let mut t = trf!("Optimización instalada: {} mods de servidor. Los jugadores no tienen que instalar nada.", mine.len());
    if crate::server::of(dir).running() {
        t.push_str("\n\n");
        t.push_str(tr("Reinicia el servidor para que empiecen a funcionar."));
    }
    if !skipped.is_empty() {
        t.push_str("\n\n");
        t.push_str(&trf!("No se pusieron: {}", skipped.join(", ")));
    }
    Ok(t)
}

fn jars(dir: &Path, disabled: bool) -> Vec<PathBuf> {
    let ok = |p: &PathBuf| {
        let n = p.to_string_lossy().to_lowercase();
        n.ends_with(".jar") || (disabled && n.ends_with(".jar.disabled"))
    };
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(ok).collect()
}

/// Lo que un jar dice de sí mismo, sea de Fabric o de Forge.
#[derive(Default, Debug)]
struct Decl {
    name: String,
    id: String,
    version: String,
    /// (id, rangos: basta con uno, es incompatibilidad)
    needs: Vec<(String, Vec<String>, bool)>,
    fabric: bool,
}

fn declares(p: &Path) -> Decl {
    let i = mods::read(p);
    let mut d = Decl { name: i.name, id: i.modid, version: i.version, ..Default::default() };
    let read = |name: &str| {
        let mut z = zip::ZipArchive::new(fs::File::open(p).ok()?).ok()?;
        let mut t = String::new();
        z.by_name(name).ok()?.read_to_string(&mut t).ok()?;
        Some(t)
    };
    // un jar que vale para los dos loaders se juzga por el de Forge, que es el que da error al arrancar
    if read("META-INF/neoforge.mods.toml").or_else(|| read("META-INF/mods.toml")).is_some() {
        d.needs = i.needs.into_iter().map(|n| (n.modid, vec![n.range], n.clash)).collect();
    } else if let Some(j) = read("fabric.mod.json").and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        d.fabric = true;
        for (key, clash) in [("depends", false), ("breaks", true)] {
            for (id, r) in j[key].as_object().into_iter().flatten() {
                let ranges = match r {
                    Value::Array(a) => a.iter().map(json_str).collect(),
                    r => vec![json_str(r)],
                };
                d.needs.push((id.clone(), ranges, clash));
            }
        }
    }
    d
}

fn matches(version: &str, range: &str, fabric: bool) -> bool {
    if fabric {
        fabric_range(version, range)
    } else {
        mods::in_range(version, range)
    }
}

/// Condiciones de Fabric separadas por espacios (`>=0.18.3 <1`). Solo compara números; lo que no entiende, vale.
fn fabric_range(version: &str, range: &str) -> bool {
    let nums = |v: &str| -> Vec<u64> {
        let mut n: Vec<u64> = v.trim_start_matches("mc").split(['-', '+']).next().unwrap_or("").split('.').map_while(|x| x.parse().ok()).collect();
        while n.last() == Some(&0) {
            n.pop();
        }
        n
    };
    let v = nums(version);
    v.is_empty()
        || range.split_whitespace().all(|c| {
            let at = c.find(|c: char| c.is_ascii_digit()).unwrap_or(c.len());
            let (op, r) = (&c[..at], &c[at..]);
            let n = nums(r);
            if n.is_empty() || r.contains(['x', 'X', '*']) {
                return true;
            }
            match op {
                ">=" => v >= n,
                ">" => v > n,
                "<=" => v <= n,
                "<" => v < n,
                "" | "=" => v == n,
                // misma versión mayor (^) o menor (~)
                "^" => v >= n && v.first() == n.first(),
                "~" => v >= n && v.first() == n.first() && v.get(1).unwrap_or(&0) == n.get(1).unwrap_or(&0),
                _ => true,
            }
        })
}

/// Por qué el jar nuevo `me` no puede ir en este servidor.
fn misfit(d: &Decl, fixed: &BTreeMap<String, String>, old: &[Decl], new: &[Decl], me: usize) -> Option<String> {
    let others = || old.iter().chain(new.iter().enumerate().filter(|(i, _)| *i != me).map(|(_, d)| d));
    for (id, ranges, clash) in &d.needs {
        let hit = |v: &str| ranges.iter().any(|r| matches(v, r, d.fabric));
        if let Some(v) = fixed.get(id) {
            if hit(v) == *clash {
                let what = match id.as_str() {
                    "java" => "Java",
                    "neoforge" => "NeoForge",
                    "fabricloader" => "Fabric Loader",
                    "forge" => "Forge",
                    _ => "Minecraft",
                };
                return Some(trf!("pide {} {}", what, ranges.join(" / ")));
            }
            continue;
        }
        if let Some(o) = others().find(|o| o.id == *id) {
            if hit(&o.version) == *clash {
                return Some(if *clash { trf!("no es compatible con «{}»", o.name) } else { trf!("pide {} {}", o.name, ranges.join(" / ")) });
            }
        }
    }
    // y al revés: un mod que ya estaba no lo admite
    old.iter()
        .find(|o| o.needs.iter().any(|(id, r, clash)| *clash && *id == d.id && r.iter().any(|r| matches(&d.version, r, o.fabric))))
        .map(|o| trf!("no es compatible con «{}»", o.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert!(fabric_range("0.18.4", ">=0.18.3"));
        assert!(!fabric_range("0.17.2", ">=0.18.3"));
        assert!(!fabric_range("21", ">=22"));
        assert!(fabric_range("21", "*"));
        assert!(fabric_range("1.21.1", "~1.21-") && !fabric_range("1.20.1", "~1.21"));
        assert!(!fabric_range("1.21.1", ">=1.20 <1.21"));
        assert!(fabric_range("1.21.1", "1.21.x"));
    }

    #[test]
    fn clashes() {
        let d = |id: &str, needs: Vec<(&str, &str, bool)>| Decl { name: id.into(), id: id.into(), version: "1.0".into(), fabric: true, needs: needs.into_iter().map(|n| (n.0.into(), vec![n.1.into()], n.2)).collect() };
        let fixed = BTreeMap::from([("java".to_string(), "17".to_string())]);
        assert!(misfit(&d("a", vec![("java", ">=21", false)]), &fixed, &[], &[], 0).is_some());
        assert!(misfit(&d("a", vec![("java", ">=17", false)]), &fixed, &[], &[], 0).is_none());
        assert!(misfit(&d("a", vec![("b", "*", true)]), &fixed, &[d("b", vec![])], &[], 0).is_some());
        assert!(misfit(&d("a", vec![]), &fixed, &[d("b", vec![("a", "*", true)])], &[], 0).is_some());
        assert!(misfit(&d("a", vec![("falta", "*", true)]), &fixed, &[d("b", vec![])], &[], 0).is_none());
    }

    #[test]
    fn sides() {
        assert!(server_only(&json!({"client_side": "optional", "server_side": "optional"})));
        assert!(!server_only(&json!({"client_side": "required", "server_side": "required"})));
        assert!(!server_only(&json!({"client_side": "optional", "server_side": "unsupported"})));
    }
}
