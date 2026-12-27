//! Lee mods, plugins y datapacks (nombre, versión, icono), detecta mods de cliente y busca tipos de mundo.

use crate::i18n::tr;
use crate::trf;
use regex::Regex;
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Default)]
pub struct ModInfo {
    pub name: String,
    pub version: String,
    pub desc: String,
    /// Si es un mod solo de cliente, por qué lo sabemos.
    pub client: Option<String>,
    /// Si es un mod solo de servidor (el cliente no lo necesita), por qué lo sabemos.
    pub server: Option<String>,
    pub modid: String,
    /// Lo que declara necesitar. De Fabric, solo los ids: sus rangos se escriben de otra forma.
    pub needs: Vec<Need>,
    pub icon: Option<SharedPixelBuffer<Rgba8Pixel>>,
}

/// Una dependencia de `neoforge.mods.toml`: obligatoria o, si es `clash`, incompatible.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    pub modid: String,
    /// Rango de Maven: `[6.0.7,6.1.0)`. Vacío: cualquiera.
    pub range: String,
    pub clash: bool,
}

static CACHE: Mutex<Option<HashMap<String, ModInfo>>> = Mutex::new(None);

fn key(p: &Path) -> String {
    let m = fs::metadata(p).ok();
    format!("{}|{}|{}", p.display(), crate::util::mtime(p), m.map(|m| if m.is_dir() { 0 } else { m.len() }).unwrap_or(0))
}

pub fn base_name(p: &Path) -> String {
    let mut n = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    for s in [".disabled", ".jar", ".zip"] {
        if let Some(x) = n.strip_suffix(s) {
            n = x.to_string();
        }
    }
    n
}

pub fn read(p: &Path) -> ModInfo {
    let k = key(p);
    if let Some(m) = CACHE.lock().unwrap().as_ref().and_then(|c| c.get(&k)) {
        return m.clone();
    }
    let mut m = if p.is_dir() { folder_pack(p) } else { jar(p).unwrap_or_default() };
    if m.name.trim().is_empty() {
        m.name = base_name(p);
    }
    CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(k, m.clone());
    m
}

fn entry(z: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<Vec<u8>> {
    let mut e = z.by_name(name).ok()?;
    if e.size() > 16 << 20 {
        return None;
    }
    let mut v = Vec::with_capacity(e.size() as usize);
    e.read_to_end(&mut v).ok()?;
    Some(v)
}

fn text(z: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<String> {
    entry(z, name).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Los mods que lleva dentro (jar-in-jar de NeoForge): (id, versión). El cargador los da por puestos.
pub fn inside(p: &Path) -> Vec<(String, String)> {
    let Some(mut z) = fs::File::open(p).ok().and_then(|f| zip::ZipArchive::new(f).ok()) else { return Vec::new() };
    let names: Vec<String> = z.file_names().filter_map(Result::ok).filter(|n| n.starts_with("META-INF/jarjar/") && n.ends_with(".jar")).map(|n| n.into_owned()).collect();
    names
        .iter()
        .filter_map(|n| {
            // Create Aeronautics lleva uno de 25 MB: aquí no sirve el tope de `entry`
            let mut b = Vec::new();
            z.by_name(n).ok()?.take(128 << 20).read_to_end(&mut b).ok()?;
            let mut inner = zip::ZipArchive::new(std::io::Cursor::new(b)).ok()?;
            let mut t = String::new();
            inner.by_name("META-INF/neoforge.mods.toml").ok()?.take(1 << 20).read_to_string(&mut t).ok()?;
            let kv = toml_kv(&t[t.find("[[mods]]")?..]);
            Some((kv.get("modId")?.clone(), kv.get("version").cloned().unwrap_or_default()))
        })
        .collect()
}

fn toml_kv(t: &str) -> HashMap<String, String> {
    static Q: OnceLock<Regex> = OnceLock::new();
    let q = Q.get_or_init(|| Regex::new(r#"(?m)^\s*(\w+)\s*=\s*(?:"((?:[^"\\]|\\.)*)"|'''([\s\S]*?)'''|'([^']*)'|(true|false))"#).unwrap());
    let mut m = HashMap::new();
    for c in q.captures_iter(t) {
        let v = c.get(2).or(c.get(3)).or(c.get(4)).or(c.get(5)).map(|x| x.as_str().to_string()).unwrap_or_default();
        m.entry(c[1].to_string()).or_insert(v);
    }
    m
}

/// Dependencias obligatorias e incompatibles; las opcionales y las que son solo del cliente no cuentan.
fn needs(toml: &str) -> Vec<Need> {
    let mut blocks: Vec<String> = Vec::new();
    let mut inside = false;
    for l in toml.lines() {
        if l.trim_start().starts_with('[') {
            inside = l.trim_start().starts_with("[[dependencies");
            if inside {
                blocks.push(String::new());
            }
        } else if inside {
            if let Some(b) = blocks.last_mut() {
                b.push_str(l);
                b.push('\n');
            }
        }
    }
    blocks
        .iter()
        .filter_map(|b| {
            let kv = toml_kv(b);
            let get = |k: &str| kv.get(k).map(|v| v.to_lowercase()).unwrap_or_default();
            let clash = get("type") == "incompatible";
            let required = get("type") == "required" || (get("type").is_empty() && get("mandatory") != "false");
            let modid = kv.get("modId").cloned().filter(|m| !m.is_empty())?;
            ((clash || required) && get("side") != "client").then(|| Need { modid, range: kv.get("versionRange").cloned().unwrap_or_default(), clash })
        })
        .collect()
}

/// La versión cae en ese rango de Maven. Compara solo la parte numérica: ante la duda, vale.
pub fn in_range(version: &str, range: &str) -> bool {
    let base = |v: &str| {
        // «1.21.1-6.0.10» y «mc1.21.1-6.0.10»: la primera es la de Minecraft
        let v = v.trim().trim_start_matches("mc");
        let v = v.strip_prefix("1.21.1-").unwrap_or(v);
        let mut n: Vec<u64> = v.split(['-', '+']).next().unwrap_or("").split('.').map_while(|x| x.parse().ok()).collect();
        while n.last() == Some(&0) {
            n.pop();
        }
        n
    };
    let (v, r) = (base(version), range.trim());
    // varios rangos seguidos («[1,2),[3,)»): no se juzgan
    if v.is_empty() || r.is_empty() || r.matches(['[', '(']).count() > 1 {
        return true;
    }
    let Some(inner) = r.strip_prefix(['[', '(']) else { return v >= base(r) };
    let inner = inner.trim_end_matches([']', ')']);
    let Some((lo, hi)) = inner.split_once(',') else { return v == base(inner) };
    let (lo, hi) = (lo.trim(), hi.trim());
    (lo.is_empty() || v > base(lo) || (r.starts_with('[') && v == base(lo))) && (hi.is_empty() || v < base(hi) || (r.ends_with(']') && v == base(hi)))
}

fn yaml(y: &str, key: &str) -> String {
    y.lines()
        .find_map(|l| l.strip_prefix(key).and_then(|r| r.trim_start().strip_prefix(':')))
        .map(|v| v.trim().trim_matches(['\'', '"']).to_string())
        .unwrap_or_default()
}

fn manifest_version(z: &mut zip::ZipArchive<fs::File>) -> String {
    text(z, "META-INF/MANIFEST.MF")
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("Implementation-Version:").map(|v| v.trim().to_string())))
        .unwrap_or_default()
}

pub fn icon_from_bytes(b: &[u8], size: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let img = image::load_from_memory(b).ok()?;
    let img = if img.width() > size * 2 || img.height() > size * 2 { img.resize(size * 2, size * 2, image::imageops::FilterType::Triangle) } else { img };
    let img = img.resize_exact(size, size, if img.width() < size { image::imageops::FilterType::Nearest } else { image::imageops::FilterType::Triangle });
    let rgba = img.to_rgba8();
    Some(SharedPixelBuffer::clone_from_slice(rgba.as_raw(), size, size))
}

/// El mismo icono a la mitad de tamaño (la interfaz no suaviza al reducir).
pub fn half_icon(px: &SharedPixelBuffer<Rgba8Pixel>) -> SharedPixelBuffer<Rgba8Pixel> {
    let (w, h) = (px.width(), px.height());
    let Some(img) = image::RgbaImage::from_raw(w, h, px.as_bytes().to_vec()) else { return px.clone() };
    let img = image::imageops::resize(&img, w / 2, h / 2, image::imageops::FilterType::Triangle);
    SharedPixelBuffer::clone_from_slice(img.as_raw(), w / 2, h / 2)
}

fn jar(p: &Path) -> Option<ModInfo> {
    let f = fs::File::open(p).ok()?;
    let mut z = zip::ZipArchive::new(f).ok()?;
    let mut m = ModInfo::default();
    let mut logo: Option<String> = None;
    let mut modid = String::new();
    let toml = text(&mut z, "META-INF/neoforge.mods.toml").or_else(|| text(&mut z, "META-INF/mods.toml"));
    if let Some(t) = toml {
        m.needs = needs(&t);
        let (head, body) = match t.find("[[mods]]") {
            Some(i) => (&t[..i], &t[i..]),
            None => ("", t.as_str()),
        };
        let body = match body[8.min(body.len())..].find("[[") {
            Some(n) => &body[..n + 8],
            None => body,
        };
        let top = toml_kv(head);
        let kv = toml_kv(body);
        m.name = kv.get("displayName").cloned().unwrap_or_default();
        m.version = kv.get("version").cloned().unwrap_or_default();
        m.desc = kv.get("description").cloned().unwrap_or_default();
        modid = kv.get("modId").cloned().unwrap_or_default();
        logo = kv.get("logoFile").or(top.get("logoFile")).cloned();
        let display = kv.get("displayTest").or(top.get("displayTest")).cloned().unwrap_or_default();
        if kv.get("clientSideOnly").or(top.get("clientSideOnly")).is_some_and(|v| v == "true") {
            m.client = Some(tr("el mod se declara «clientSideOnly»").into());
        } else if display == "IGNORE_SERVER_VERSION" {
            m.client = Some(tr("el mod dice que el servidor no lo necesita (displayTest)").into());
        } else if display == "IGNORE_ALL_VERSION" {
            m.server = Some(tr("el mod dice que el cliente no lo necesita (displayTest)").into());
        }
        // dependencias marcadas solo para un lado
        let sides: Vec<String> = t.lines().filter_map(|l| l.trim().strip_prefix("side").and_then(|r| r.trim_start().strip_prefix('=')).map(|v| v.trim().trim_matches(['"', '\'']).to_uppercase())).collect();
        if m.client.is_none() && !sides.is_empty() && sides.iter().all(|x| x == "CLIENT") {
            m.client = Some(tr("todas sus dependencias son de cliente").into());
        }
    } else if let Some(t) = text(&mut z, "fabric.mod.json").or_else(|| text(&mut z, "quilt.mod.json")) {
        let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
        let (meta, ver, env, id) = if j.get("quilt_loader").is_some() {
            let ql = &j["quilt_loader"];
            (ql["metadata"].clone(), ql["version"].clone(), j["minecraft"]["environment"].clone(), ql["id"].clone())
        } else {
            (j.clone(), j["version"].clone(), j["environment"].clone(), j["id"].clone())
        };
        m.name = crate::util::json_str(&meta["name"]);
        m.version = crate::util::json_str(&ver);
        m.desc = crate::util::json_str(&meta["description"]);
        modid = crate::util::json_str(&id);
        m.needs = j["depends"].as_object().into_iter().flatten().map(|(id, _)| Need { modid: id.clone(), range: String::new(), clash: false }).collect();
        if env == "client" {
            m.client = Some(tr("el mod se declara solo de cliente (environment: client)").into());
        } else if env == "server" || env == "dedicated_server" {
            m.server = Some(tr("el mod se declara solo de servidor (environment: server)").into());
        }
        logo = match &meta["icon"] {
            serde_json::Value::Object(o) => o.iter().min_by_key(|(k, _)| (k.parse::<i32>().unwrap_or(999) - 32).abs()).map(|(_, v)| crate::util::json_str(v)),
            serde_json::Value::String(s) => Some(s.clone()),
            _ => None,
        };
    } else if let Some(y) = text(&mut z, "paper-plugin.yml").or_else(|| text(&mut z, "plugin.yml")) {
        m.name = yaml(&y, "name");
        m.version = yaml(&y, "version");
        m.desc = yaml(&y, "description");
    } else if let Some(t) = text(&mut z, "mcmod.info") {
        // Forge 1.12: un array (o {modList:[...]})
        let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
        let first = if j.is_array() { j[0].clone() } else { j["modList"][0].clone() };
        m.name = crate::util::json_str(&first["name"]);
        m.version = crate::util::json_str(&first["version"]);
        m.desc = crate::util::json_str(&first["description"]);
        modid = crate::util::json_str(&first["modid"]);
        logo = first["logoFile"].as_str().map(String::from);
    } else if let Some(t) = text(&mut z, "pack.mcmeta") {
        m.desc = pack_description(&t);
        logo = Some("pack.png".into());
    }
    if m.version.contains("${") {
        m.version = manifest_version(&mut z);
    }
    m.modid = modid.clone();
    if m.server.is_none() && is_known_server(&modid) {
        m.server = Some(trf!("«{}» es un mod conocido solo de servidor", modid));
    }
    if m.client.is_none() {
        let fname = p.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        if fname.contains("optifine") || z.by_name("optifine/Config.class").is_ok() || z.by_name("net/optifine/Config.class").is_ok() {
            m.client = Some(tr("OptiFine solo cambia gráficos").into());
        } else if is_known_client(&modid) {
            m.client = Some(trf!("«{}» es un mod conocido solo de cliente", modid));
        }
    }
    if let Some(l) = logo.filter(|l| !l.is_empty()) {
        if let Some(b) = entry(&mut z, l.trim_start_matches('/')) {
            m.icon = icon_from_bytes(&b, 24);
        }
    }
    m.desc = m.desc.trim().to_string();
    Some(m)
}

fn folder_pack(dir: &Path) -> ModInfo {
    ModInfo {
        name: base_name(dir),
        desc: fs::read_to_string(dir.join("pack.mcmeta")).map(|t| pack_description(&t)).unwrap_or_default(),
        icon: fs::read(dir.join("pack.png")).ok().and_then(|b| icon_from_bytes(&b, 24)),
        ..Default::default()
    }
}

fn pack_description(json: &str) -> String {
    let j: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let d = &j["pack"]["description"];
    let s = match d {
        serde_json::Value::Object(o) => o.get("text").map(crate::util::json_str).unwrap_or_default(),
        serde_json::Value::Array(a) => a.iter().map(|x| if x.is_object() { crate::util::json_str(&x["text"]) } else { crate::util::json_str(x) }).collect(),
        o => crate::util::json_str(o),
    };
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '§' {
            it.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// Mods que solo cambian gráficos, sonido, HUD o controles: en un servidor no hacen nada (o lo rompen).
const CLIENT_ONLY: &[&str] = &[
    "sodium", "sodium_extra", "sodiumextra", "reeses_sodium_options", "sodiumoptionsapi", "sodiumdynamiclights", "indium",
    "embeddium", "embeddiumplus", "rubidium", "rubidium_extra", "magnesium", "textrues_embeddium_options", "flerovium",
    "oculus", "iris", "optifine", "optifabric", "xaerominimap", "xaerominimapfair", "xaeroworldmap", "betterf3",
    "controlling", "mousetweaks", "mousewheelie", "dynamic_fps", "dynamicfps", "entityculling", "moreculling", "continuity",
    "modmenu", "catalogue", "legendarytooltips", "ambientsounds", "sound_physics_remastered", "presencefootsteps",
    "fallingleaves", "notenoughanimations", "firstperson", "firstpersonmod", "skinlayers3d", "skinlayers", "fancymenu",
    "drippyloadingscreen", "konkrete", "melody", "betterbiomeblend", "cullleaves", "chat_heads", "chatheads", "compactf3plus",
    "badoptimizations", "chloride", "zoomify", "ok_zoomer", "okzoomer", "wi_zoom", "lambdynlights", "dynamiclights",
    "immediatelyfast", "enhancedblockentities", "citresewn", "cit_resewn", "animatica", "shouldersurfing", "freelook",
    "torohealth", "neat", "blur", "fpsreducer", "visuality", "particlerain", "eatinganimation", "waveycapes",
    "customskinloader", "entity_texture_features", "entity_model_features", "puzzle", "betterpingdisplay", "betterclouds",
    "fabricskyboxes", "nicer_skies", "chunkanimator", "betteradvancements", "fastload", "enchdesc", "toastcontrol",
    "clienttweaks", "itemborders", "jeresources_client", "screenshot_viewer", "loadingscreentips", "smoothscroll",
    "smoothscrollingeverywhere", "cherishedworlds", "seamless_loading_screen", "farsight_view", "bobby", "lighty",
    "betterthirdperson", "camerautils", "inventoryhud", "durabilitytooltip", "appleskin_client", "highlight",
    "mixin_conflict_helper", "yosbr", "searchables_client", "resourcepackoverrides", "packmenu", "iceberg_client",
    "tipsmod", "chatimage", "emojiful_client", "fpsdisplay", "betterfpsdist", "nochatreports_client", "sound_controller",
    "auudio", "extrasounds", "dashloader", "fastquit", "rrls", "simplemenu", "panorama", "custommainmenu", "mainmenucredits",
];

/// Mods que solo hacen algo en el servidor: los clientes no los necesitan.
const SERVER_ONLY: &[&str] = &[
    "chunky", "chunkyborder", "ledger", "luckperms", "servercore", "simplebackups", "ftbbackups2", "textile_backup", "dcintegration",
    "bluemap", "dynmap", "squaremap", "spark_server", "prometheus_exporter", "ksyxis", "alternate_current", "vmp", "noisium",
    "fabricproxy-lite", "crossstitch", "styledchat", "styled_chat", "placeholder-api", "polymer", "carpet_extra", "worldedit_server",
    "playerroles", "simplevoicechat_server", "nochatreports_server", "packetfixer", "connectivity", "servertick", "lagremover",
    "clumps_server", "minimotd", "tabtps", "essential_commands", "kubejs_server", "modsyncer_server",
];

fn is_known_server(id: &str) -> bool {
    !id.is_empty() && SERVER_ONLY.contains(&id.to_lowercase().as_str())
}

pub fn is_known_client(id: &str) -> bool {
    !id.is_empty() && CLIENT_ONLY.contains(&id.to_lowercase().as_str())
}

// ───────────────────────────── tipos de mundo ─────────────────────────────

pub struct WorldType {
    pub label: String,
    /// Valor para level-type en server.properties.
    pub value: String,
    pub from: String,
}

/// Tipos de mundo: los de vanilla más los que traen los mods (world_preset en 1.19+, generator.* en versiones viejas).
pub fn world_types(dir: &Path, mc: &str) -> Vec<WorldType> {
    let modern = crate::util::cmp_ver(mc, "1.19").is_ge();
    let old = crate::util::cmp_ver(mc, "1.13").is_lt();
    let mut out: Vec<WorldType> = Vec::new();
    let vanilla: &[(&str, &str, &str)] = if modern {
        &[("Normal", "minecraft:normal", ""), ("Plano", "minecraft:flat", ""), ("Biomas grandes", "minecraft:large_biomes", ""), ("Amplificado", "minecraft:amplified", ""), ("Un solo bioma", "minecraft:single_biome_surface", "")]
    } else if old {
        &[("Normal", "DEFAULT", ""), ("Plano", "FLAT", ""), ("Biomas grandes", "LARGEBIOMES", ""), ("Amplificado", "AMPLIFIED", ""), ("Personalizado", "CUSTOMIZED", "")]
    } else {
        &[("Normal", "default", ""), ("Plano", "flat", ""), ("Biomas grandes", "largeBiomes", ""), ("Amplificado", "amplified", "")]
    };
    for (l, v, _) in vanilla {
        out.push(WorldType { label: crate::i18n::tr(l).to_string(), value: v.to_string(), from: "Minecraft".into() });
    }
    let mut jars: Vec<std::path::PathBuf> = fs::read_dir(dir.join("mods"))
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jar")).collect())
        .unwrap_or_default();
    jars.sort();
    for j in jars {
        let Ok(f) = fs::File::open(&j) else { continue };
        let Ok(mut z) = zip::ZipArchive::new(f) else { continue };
        let modname = read(&j).name;
        let names: Vec<String> = z.file_names().filter_map(|r| r.ok()).map(|c| c.to_string()).collect();
        // nombres traducidos: generator.<ns>.<id> (o generator.<id>)
        let mut lang: HashMap<String, String> = HashMap::new();
        for n in names.iter().filter(|n| n.starts_with("assets/") && n.contains("/lang/")) {
            let low = n.to_lowercase();
            if !(low.ends_with("/en_us.json") || low.ends_with("/en_us.lang") || low.ends_with("/es_es.json") || low.ends_with("/es_mx.json") || low.ends_with("/es_es.lang")) {
                continue;
            }
            let es = low.contains("/es_");
            let Some(t) = text(&mut z, n) else { continue };
            let pairs: Vec<(String, String)> = if low.ends_with(".json") {
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&t)
                    .map(|o| o.into_iter().filter(|(k, _)| k.starts_with("generator.")).map(|(k, v)| (k, crate::util::json_str(&v))).collect())
                    .unwrap_or_default()
            } else {
                t.lines().filter(|l| l.starts_with("generator.")).filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect()
            };
            for (k, v) in pairs {
                if es || !lang.contains_key(&k) {
                    lang.insert(k, v);
                }
            }
        }
        let mut found: Vec<(String, String)> = Vec::new();
        // presets que el mod enseña en la pantalla de crear mundo (tags normal/extended)
        let mut shown: Option<Vec<String>> = None;
        for tag in ["data/minecraft/tags/worldgen/world_preset/normal.json", "data/minecraft/tags/worldgen/world_preset/extended.json"] {
            if let Some(t) = text(&mut z, tag) {
                let j: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
                let v = shown.get_or_insert_with(Vec::new);
                for x in j["values"].as_array().into_iter().flatten() {
                    v.push(if x.is_object() { crate::util::json_str(&x["id"]) } else { crate::util::json_str(x) });
                }
            }
        }
        if modern {
            for n in &names {
                // data/<ns>/worldgen/world_preset/<id>.json
                let Some(rest) = n.strip_prefix("data/") else { continue };
                let parts: Vec<&str> = rest.split('/').collect();
                if parts.len() == 4 && parts[1] == "worldgen" && parts[2] == "world_preset" && parts[3].ends_with(".json") && parts[0] != "minecraft" {
                    let id = parts[3].trim_end_matches(".json");
                    if shown.as_ref().is_some_and(|v| !v.contains(&format!("{}:{id}", parts[0]))) {
                        continue;
                    }
                    let label = lang.get(&format!("generator.{}.{id}", parts[0])).cloned().unwrap_or_else(|| pretty(id));
                    found.push((label, format!("{}:{id}", parts[0])));
                }
            }
        } else {
            for (k, v) in &lang {
                let id = &k["generator.".len()..];
                if id.ends_with(".info") || id.contains("customized") || id.contains(".desc") || id.contains("tooltip") {
                    continue;
                }
                let value = if old { id.to_string() } else { id.replacen('.', ":", 1) };
                found.push((v.clone(), value));
            }
        }
        found.sort();
        found.dedup_by(|a, b| a.1 == b.1);
        for (label, value) in found {
            if out.iter().any(|w| w.value == value) {
                continue;
            }
            out.push(WorldType { label, value, from: modname.clone() });
        }
    }
    out
}

fn pretty(id: &str) -> String {
    id.split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn maven_ranges() {
        use super::in_range;
        assert!(in_range("6.0.10", "[6.0.7,6.1.0)"));
        assert!(!in_range("6.1.0", "[6.0.7,6.1.0)"));
        assert!(!in_range("6.0.6", "[6.0.7,6.1.0)"));
        assert!(in_range("3.0.11+mc.1.21.1-neoforge", "[3.0.0,)"));
        assert!(in_range("1.21.1-6.0.10", "[6.0.10-0,)"));
        assert!(in_range("21.1.268", "21.1.228"));
        assert!(!in_range("21.1.200", "21.1.228"));
        assert!(in_range("2.1", "[2.1.0]"));
        assert!(!in_range("0.8.15", "(,0.8.14-beta.3+mc1.21.1)"));
        // lo que no se entiende no bloquea
        assert!(in_range("", "[1,)"));
        assert!(in_range("5", "[1,2),[4,)"));
    }

    #[test]
    fn toml_needs() {
        let t = "modLoader=\"javafml\"\n[[mods]]\nmodId=\"a\"\n[[dependencies.a]]\n modId = \"create\"\n mandatory=true\n versionRange=\"[6,)\"\n[[dependencies.a]]\nmodId=\"jei\"\ntype=\"optional\"\n[[dependencies.a]]\nmodId=\"flywheel\"\ntype=\"required\"\nside=\"CLIENT\"\n[[dependencies.a]]\nmodId=\"scalablelux\"\ntype=\"incompatible\"\n[x]\nmodId=\"no\"\n";
        let n = super::needs(t);
        assert_eq!(n.iter().map(|n| (n.modid.as_str(), n.range.as_str(), n.clash)).collect::<Vec<_>>(), [("create", "[6,)", false), ("scalablelux", "", true)]);
    }

    #[test]
    fn world_types_of_dir() {
        if let Ok(d) = std::env::var("MCST_TEST_DIR") {
            for t in super::world_types(std::path::Path::new(&d), &std::env::var("MCST_TEST_MC").unwrap_or("1.21.1".into())) {
                println!("{} = {} ({})", t.label, t.value, t.from);
            }
        }
    }
}
