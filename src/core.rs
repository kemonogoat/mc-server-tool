//! Todo lo que no es interfaz: versiones, instaladores, Java, flags, creación de servidores, mundos y copias.

use crate::i18n::tr;
use crate::trf;
use crate::util::*;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

// ───────────────────────────── loaders ─────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Loader {
    Vanilla,
    Paper,
    Purpur,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
    Calcite,
}

pub const LOADERS: [Loader; 8] = [Loader::Vanilla, Loader::Calcite, Loader::Paper, Loader::Purpur, Loader::Fabric, Loader::Quilt, Loader::NeoForge, Loader::Forge];

impl Loader {
    pub fn id(self) -> &'static str {
        match self {
            Loader::Vanilla => "VANILLA",
            Loader::Paper => "PAPER",
            Loader::Purpur => "PURPUR",
            Loader::Fabric => "FABRIC",
            Loader::Quilt => "QUILT",
            Loader::Forge => "FORGE",
            Loader::NeoForge => "NEOFORGE",
            Loader::Calcite => "CALCITE",
        }
    }
    pub fn from_id(s: &str) -> Loader {
        LOADERS.iter().copied().find(|l| l.id() == s).unwrap_or(Loader::Vanilla)
    }
    pub fn name(self) -> &'static str {
        match self {
            Loader::Vanilla => "Vanilla",
            Loader::Paper => "Paper",
            Loader::Purpur => "Purpur",
            Loader::Fabric => "Fabric",
            Loader::Quilt => "Quilt",
            Loader::Forge => "Forge",
            Loader::NeoForge => "NeoForge",
            Loader::Calcite => "Calcite",
        }
    }
    /// Nota breve para el desplegable.
    pub fn note(self) -> &'static str {
        match self {
            Loader::Vanilla => tr("el oficial · datapacks"),
            Loader::Calcite => tr("recomendado para vanilla y datapacks · sin Java, menos RAM · solo versiones modernas"),
            Loader::Paper => tr("plugins · más rendimiento"),
            Loader::Purpur => tr("plugins · Paper con más opciones"),
            Loader::Fabric => tr("mods ligeros y de optimización"),
            Loader::Quilt => tr("mods de Fabric y Quilt"),
            Loader::NeoForge => tr("mods y modpacks modernos (1.20.2+)"),
            Loader::Forge => tr("mods y modpacks clásicos"),
        }
    }
    /// Usa Java (Calcite es un binario nativo).
    pub fn java(self) -> bool {
        self != Loader::Calcite
    }
    pub fn modded(self) -> bool {
        matches!(self, Loader::Fabric | Loader::Quilt | Loader::Forge | Loader::NeoForge)
    }

    pub fn versions(self) -> Res<Vec<String>> {
        Ok(match self {
            Loader::Vanilla => mojang_releases()?,
            Loader::Paper => {
                let mut out = Vec::new();
                collect_strings(&get_json("https://fill.papermc.io/v3/projects/paper")?["versions"], &mut out);
                sorted_releases(out)
            }
            Loader::Purpur => {
                let j = get_json("https://api.purpurmc.org/v2/purpur")?;
                sorted_releases(j["versions"].as_array().map(|a| a.iter().map(json_str).collect()).unwrap_or_default())
            }
            Loader::Fabric => get_json("https://meta.fabricmc.net/v2/versions/game")?
                .as_array()
                .map(|a| a.iter().filter(|o| o["stable"] == true).map(|o| json_str(&o["version"])).collect())
                .unwrap_or_default(),
            Loader::Quilt => get_json("https://meta.quiltmc.org/v3/versions/game")?
                .as_array()
                .map(|a| a.iter().filter(|o| o["stable"] == true).map(|o| json_str(&o["version"])).collect())
                .unwrap_or_default(),
            Loader::Forge => {
                let mut mcs: Vec<String> = forge_promos()?.keys().filter_map(|k| k.rsplit_once('-').map(|x| x.0.to_string())).collect();
                mcs.dedup();
                sorted_releases(mcs)
            }
            Loader::NeoForge => sorted_releases(neoforge_builds()?.keys().cloned().collect()),
            Loader::Calcite => {
                let mut out: Vec<String> = Vec::new();
                for r in calcite_releases()? {
                    if let Some(mc) = calcite_mc(&json_str(&r["tag_name"])) {
                        if !out.contains(&mc) {
                            out.push(mc);
                        }
                    }
                }
                out
            }
        })
    }

    pub fn install(self, mc: &str, dir: &Path, java: &Path) -> Res<Launch> {
        let jar = dir.join("server.jar");
        match self {
            Loader::Vanilla => {
                let v = mojang_version(mc)?;
                let server = &v["downloads"]["server"];
                if server.is_null() {
                    return err(trf!("Mojang no ofrece servidor para {}", mc));
                }
                download(&json_str(&server["url"]), &jar, &format!("Minecraft {mc}"))?;
                verify(&jar, "SHA-1", &json_str(&server["sha1"]))?;
                Ok(Launch::jar("server.jar"))
            }
            Loader::Paper => {
                let base = format!("https://fill.papermc.io/v3/projects/paper/versions/{mc}/builds");
                let build = match get_json(&format!("{base}/latest")) {
                    Ok(b) => b,
                    Err(_) => get_json(&base)?.as_array().and_then(|a| a.first().cloned()).ok_or(trf!("Paper no tiene builds para {}", mc))?,
                };
                let dl = &build["downloads"]["server:default"];
                if build["channel"] != "STABLE" {
                    log(trf!("Aviso: el build de Paper para {} es {} (no estable).", mc, json_str(&build["channel"])));
                }
                download(&json_str(&dl["url"]), &jar, &format!("Paper {mc} #{}", json_str(&build["id"])))?;
                verify(&jar, "SHA-256", &json_str(&dl["checksums"]["sha256"]))?;
                Ok(Launch::jar("server.jar"))
            }
            Loader::Purpur => {
                download(&format!("https://api.purpurmc.org/v2/purpur/{mc}/latest/download"), &jar, &format!("Purpur {mc}"))?;
                Ok(Launch::jar("server.jar"))
            }
            Loader::Fabric => {
                let lv = first_stable(&get_json("https://meta.fabricmc.net/v2/versions/loader")?);
                let iv = first_stable(&get_json("https://meta.fabricmc.net/v2/versions/installer")?);
                download(&format!("https://meta.fabricmc.net/v2/versions/loader/{mc}/{lv}/{iv}/server/jar"), &jar, &trf!("Fabric {} para {}", lv, mc))?;
                Ok(Launch::jar("server.jar"))
            }
            Loader::Quilt => {
                let inst = get_json("https://meta.quiltmc.org/v3/versions/installer")?;
                let url = inst.as_array().and_then(|a| a.first()).map(|o| json_str(&o["url"])).ok_or(tr("Quilt no publica instalador"))?;
                let f = dir.join("quilt-installer.jar");
                download(&url, &f, tr("Quilt (instalador)"))?;
                progress(&trf!("Instalando Quilt para {}", mc), 0, -1);
                let st = Command::new(java)
                    .args(["-jar", "quilt-installer.jar", "install", "server", mc, "--download-server", "--install-dir=."])
                    .current_dir(dir)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .ctx(tr("no pude ejecutar Java"))?;
                let _ = fs::remove_file(&f);
                if !st.success() || !dir.join("quilt-server-launch.jar").is_file() {
                    return err(trf!("el instalador de Quilt falló ({})", st));
                }
                log(trf!("✔ Quilt para {} instalado", mc));
                Ok(Launch::jar("quilt-server-launch.jar"))
            }
            Loader::Forge => {
                let promos = forge_promos()?;
                let fv = promos.get(&format!("{mc}-recommended")).or(promos.get(&format!("{mc}-latest"))).cloned().ok_or(tr("Forge no tiene esa versión"))?;
                let mut full = format!("{mc}-{fv}");
                let meta = get_string("https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml")?;
                let re = regex::Regex::new(&format!("<version>({}(?:-[^<]*)?)</version>", regex::escape(&full))).unwrap();
                if let Some(c) = re.captures(&meta) {
                    full = c[1].to_string();
                }
                let url = format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{full}/forge-{full}-installer.jar");
                run_installer(&url, &format!("Forge {full}"), dir, java, "forge")
            }
            Loader::Calcite => {
                let rel = calcite_releases()?
                    .into_iter()
                    .find(|r| calcite_mc(&json_str(&r["tag_name"])).as_deref() == Some(mc))
                    .ok_or(trf!("Calcite no tiene build para {}", mc))?;
                let suffix = if WIN {
                    "-windows-x86_64.exe"
                } else if cfg!(target_arch = "aarch64") {
                    "-linux-arm64"
                } else {
                    "-linux-x86_64"
                };
                let asset = rel["assets"].as_array().into_iter().flatten().find(|a| json_str(&a["name"]).ends_with(suffix)).ok_or(tr("Calcite no publica binario para este sistema"))?;
                let exe = if WIN { "calcite.exe" } else { "calcite" };
                let dest = dir.join(exe);
                download(&json_str(&asset["browser_download_url"]), &dest, &format!("Calcite {}", json_str(&rel["tag_name"])))?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(&dest, fs::Permissions::from_mode(0o755));
                }
                Ok(Launch { exe: Some(exe.into()), ..Default::default() })
            }
            Loader::NeoForge => {
                let v = neoforge_builds()?.get(mc).cloned().ok_or(tr("NeoForge no tiene esa versión"))?;
                let url = format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{v}/neoforge-{v}-installer.jar");
                run_installer(&url, &format!("NeoForge {v}"), dir, java, "neoforge")
            }
        }
    }
}

fn calcite_releases() -> Res<Vec<serde_json::Value>> {
    Ok(get_json("https://api.github.com/repos/tinuxongit/calcite/releases?per_page=40")?.as_array().cloned().unwrap_or_default())
}

/// "26.4.1-beta-1" → "26.4.1"
fn calcite_mc(tag: &str) -> Option<String> {
    let v = tag.split('-').next()?;
    (v.contains('.') && v.chars().all(|c| c.is_ascii_digit() || c == '.')).then(|| v.to_string())
}

/// Cómo se arranca: con -jar, con los argfiles de Forge/NeoForge modernos o un binario nativo (Calcite).
#[derive(Default, Clone)]
pub struct Launch {
    pub exe: Option<String>,
    pub jar: Option<String>,
    pub unix_args: Option<String>,
    pub win_args: Option<String>,
}

impl Launch {
    fn jar(j: &str) -> Launch {
        Launch { jar: Some(j.into()), ..Default::default() }
    }
    pub fn args(&self, unix: bool) -> Vec<String> {
        if let Some(j) = &self.jar {
            return vec!["-jar".into(), j.clone()];
        }
        vec![format!("@{}", if unix { self.unix_args.clone() } else { self.win_args.clone() }.unwrap_or_default())]
    }
    pub fn of(meta: &BTreeMap<String, String>) -> Launch {
        Launch { exe: meta.get("exe").cloned(), jar: meta.get("jar").cloned(), unix_args: meta.get("unixArgs").cloned(), win_args: meta.get("winArgs").cloned() }
    }
}

fn run_installer(url: &str, label: &str, dir: &Path, java: &Path, kind: &str) -> Res<Launch> {
    let inst = dir.join(format!("{kind}-installer.jar"));
    download(url, &inst, &trf!("{} (instalador)", label))?;
    log(trf!("Instalando {} (puede tardar un par de minutos)...", label));
    progress(&trf!("Instalando {}", label), 0, -1);
    let logf = dir.join(format!("{kind}-installer.log"));
    let out = fs::File::create(&logf).ctx(tr("no pude crear el log"))?;
    let status = Command::new(java)
        .args(["-jar", &format!("{kind}-installer.jar"), "--installServer"])
        .current_dir(dir)
        .stdout(out.try_clone().ctx("log")?)
        .stderr(out)
        .stdin(Stdio::null())
        .status()
        .ctx(tr("no pude ejecutar Java"))?;
    if !status.success() {
        return err(trf!("el instalador falló ({}). Revisa {}", status, logf.display()));
    }
    for f in [format!("{kind}-installer.jar"), format!("{kind}-installer.log"), format!("{kind}-installer.jar.log"), "run.sh".into(), "run.bat".into(), "user_jvm_args.txt".into()] {
        let _ = fs::remove_file(dir.join(f));
    }
    log(trf!("✔ {} instalado", label));
    let mut l = Launch::default();
    let libs = dir.join("libraries");
    let mut stack = vec![libs];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let rel = p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
            match e.file_name().to_string_lossy().as_ref() {
                "unix_args.txt" => l.unix_args = Some(rel),
                "win_args.txt" => l.win_args = Some(rel),
                _ => {}
            }
        }
    }
    if l.unix_args.is_some() && l.win_args.is_some() {
        return Ok(l);
    }
    // Forge antiguo (1.16 y anteriores): un jar en la raíz
    for e in fs::read_dir(dir).ctx(tr("no pude leer la carpeta"))?.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with(&format!("{kind}-")) && n.ends_with(".jar") && !n.contains("installer") {
            return Ok(Launch::jar(&n));
        }
    }
    err(trf!("no encontré cómo arrancar el servidor instalado en {}", dir.display()))
}

static CACHE: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);

fn cached(key: &str, f: impl FnOnce() -> Res<Value>) -> Res<Value> {
    if let Some(v) = CACHE.lock().unwrap().as_ref().and_then(|m| m.get(key).cloned()) {
        return Ok(v);
    }
    let v = f()?;
    CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(key.into(), v.clone());
    Ok(v)
}

fn forge_promos() -> Res<BTreeMap<String, String>> {
    let j = cached("forge", || get_json("https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json"))?;
    Ok(j["promos"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), json_str(v))).collect()).unwrap_or_default())
}

/// Versión de MC → build de NeoForge más reciente (estable si la hay; si no, beta).
fn neoforge_builds() -> Res<BTreeMap<String, String>> {
    let j = cached("neoforge", || get_json("https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge"))?;
    let (mut stable, mut beta) = (BTreeMap::<String, String>::new(), BTreeMap::<String, String>::new());
    for v in j["versions"].as_array().into_iter().flatten().map(json_str) {
        if v.contains("alpha") || v.contains('+') || v.contains("snapshot") {
            continue;
        }
        let p: Vec<&str> = v.split(['.', '-']).collect();
        if p.len() < 3 || p[0].parse::<u32>().is_err() {
            continue;
        }
        let major: u32 = p[0].parse().unwrap();
        let mc = if major >= 25 {
            format!("{}.{}{}", p[0], p[1], if p[2] == "0" { String::new() } else { format!(".{}", p[2]) })
        } else {
            format!("1.{}{}", p[0], if p[1] == "0" { String::new() } else { format!(".{}", p[1]) })
        };
        let t = if v.contains("beta") { &mut beta } else { &mut stable };
        if t.get(&mc).is_none_or(|cur| cmp_ver(&v, cur).is_gt()) {
            t.insert(mc, v.clone());
        }
    }
    beta.extend(stable);
    Ok(beta)
}

fn first_stable(j: &Value) -> String {
    let a = j.as_array().cloned().unwrap_or_default();
    a.iter().find(|o| o["stable"] == true).or(a.first()).map(|o| json_str(&o["version"])).unwrap_or_default()
}

fn collect_strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| collect_strings(x, out)),
        Value::Object(o) => o.values().for_each(|x| collect_strings(x, out)),
        _ => {}
    }
}

fn sorted_releases(mut v: Vec<String>) -> Vec<String> {
    let re = regex::Regex::new(r"^\d+(\.\d+)+$").unwrap();
    v.retain(|s| re.is_match(s));
    v.sort_by(|a, b| cmp_ver(b, a));
    v.dedup();
    v
}

// ───────────────────────────── Mojang ─────────────────────────────

fn manifest() -> Res<Value> {
    cached("manifest", || get_json("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"))
}

fn mojang_releases() -> Res<Vec<String>> {
    Ok(manifest()?["versions"].as_array().into_iter().flatten().filter(|o| o["type"] == "release").map(|o| json_str(&o["id"])).collect())
}

fn mojang_version(id: &str) -> Res<Value> {
    let m = manifest()?;
    let url = m["versions"].as_array().into_iter().flatten().find(|o| o["id"] == id).map(|o| json_str(&o["url"])).ok_or(trf!("Mojang no conoce la versión {}", id))?;
    cached(&format!("v:{id}"), || get_json(&url))
}

pub fn required_java(mc: &str) -> i32 {
    match mojang_version(mc) {
        Ok(v) => v["javaVersion"]["majorVersion"].as_i64().unwrap_or(8) as i32,
        Err(_) => {
            if cmp_ver(mc, "26").is_ge() {
                25
            } else if cmp_ver(mc, "1.20.5").is_ge() {
                21
            } else if cmp_ver(mc, "1.18").is_ge() {
                17
            } else if cmp_ver(mc, "1.17").is_ge() {
                16
            } else {
                8
            }
        }
    }
}

/// UUID de una cuenta premium, o None si no existe.
pub fn premium_uuid(name: &str) -> Res<Option<String>> {
    let (code, body) = get_status(&format!("https://api.mojang.com/users/profiles/minecraft/{name}"))?;
    if code == 404 || code == 204 {
        return Ok(None);
    }
    if code / 100 != 2 {
        return err(trf!("Mojang respondió HTTP {}", code));
    }
    let v: Value = serde_json::from_str(&body).ctx(tr("respuesta no válida"))?;
    let hex = json_str(&v["id"]);
    if hex.len() != 32 {
        return Ok(None);
    }
    Ok(Some(format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])))
}

// ───────────────────────────── Java ─────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provider {
    Graal,
    Temurin,
    Zulu,
}

pub const PROVIDERS: [Provider; 3] = [Provider::Graal, Provider::Temurin, Provider::Zulu];

impl Provider {
    pub fn key(self) -> &'static str {
        match self {
            Provider::Graal => "graal",
            Provider::Temurin => "temurin",
            Provider::Zulu => "zulu",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Provider::Graal => "GraalVM",
            Provider::Temurin => "Eclipse Temurin",
            Provider::Zulu => "Azul Zulu",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Provider::Graal => tr("el más rápido"),
            Provider::Temurin => tr("estable, compatible con todo"),
            Provider::Zulu => tr("todas las versiones, también Java 8"),
        }
    }
    pub fn available(self, major: i32) -> bool {
        if self != Provider::Graal {
            return true;
        }
        if major != 17 && major < 21 {
            return false;
        }
        static OK: Mutex<Option<HashMap<i32, bool>>> = Mutex::new(None);
        if let Some(v) = OK.lock().unwrap().as_ref().and_then(|m| m.get(&major).copied()) {
            return v;
        }
        let v = head_ok(&graal_url(major));
        OK.lock().unwrap().get_or_insert_with(HashMap::new).insert(major, v);
        v
    }
    fn urls(self, major: i32) -> Res<Vec<String>> {
        let a = arch();
        Ok(match self {
            Provider::Graal => vec![graal_url(major)],
            Provider::Zulu => {
                let (os, ext) = if WIN { ("windows", "zip") } else if MAC { ("macos", "zip") } else { ("linux_glibc", "tar.gz") };
                let mut out = Vec::new();
                for kind in ["jre", "jdk"] {
                    let j = get_json(&format!("https://api.azul.com/metadata/v1/zulu/packages/?java_version={major}&os={os}&arch={a}&archive_type={ext}&java_package_type={kind}&javafx_bundled=false&crac_supported=false&latest=true&release_status=ga&availability_types=CA&page_size=1"))?;
                    for o in j.as_array().into_iter().flatten() {
                        out.push(json_str(&o["download_url"]));
                    }
                }
                if out.is_empty() {
                    return err(trf!("Azul no tiene Zulu {} para este sistema", major));
                }
                out
            }
            Provider::Temurin => {
                let os = if WIN { "windows" } else if MAC { "mac" } else { "linux" };
                ["jre", "jdk"].iter().map(|i| format!("https://api.adoptium.net/v3/binary/latest/{major}/ga/{os}/{a}/{i}/hotspot/normal/eclipse")).collect()
            }
        })
    }
}

fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x64"
    }
}

fn graal_url(major: i32) -> String {
    let os = if WIN { "windows" } else if MAC { "macos" } else { "linux" };
    let file = format!("_{os}-{}_bin.{}", arch(), if WIN { "zip" } else { "tar.gz" });
    if major == 17 {
        format!("https://download.oracle.com/graalvm/17/archive/graalvm-jdk-17.0.12{file}")
    } else {
        format!("https://download.oracle.com/graalvm/{major}/latest/graalvm-jdk-{major}{file}")
    }
}

pub fn runtimes() -> PathBuf {
    app_dir().join("runtimes")
}

#[derive(Clone, Debug)]
pub struct JavaChoice {
    pub home: PathBuf,
    pub exe: PathBuf,
    pub major: i32,
    pub version: String,
    pub vendor: String,
    pub download: Option<Provider>,
    pub recommended: bool,
}

impl JavaChoice {
    pub fn graal(&self) -> bool {
        self.download == Some(Provider::Graal) || self.vendor.to_lowercase().contains("graal")
    }
    pub fn title(&self) -> String {
        match self.download {
            Some(p) => trf!("Descargar {} {}", p.label(), self.major),
            None => format!("Java {}{}", self.version, if self.vendor.is_empty() { String::new() } else { format!(" · {}", self.vendor) }),
        }
    }
    pub fn detail(&self) -> String {
        match self.download {
            Some(p) => p.about().into(),
            None => self.home.display().to_string(),
        }
    }
}

static JAVA_CACHE: Mutex<Option<Vec<JavaChoice>>> = Mutex::new(None);

pub fn find_javas() -> Vec<JavaChoice> {
    if let Some(c) = JAVA_CACHE.lock().unwrap().clone() {
        return c;
    }
    let mut homes: Vec<PathBuf> = Vec::new();
    if let Some(jh) = std::env::var_os("JAVA_HOME") {
        homes.push(jh.into());
    }
    let h = home();
    let mut roots: Vec<PathBuf> = vec![runtimes(), h.join(".jdks"), h.join(".sdkman/candidates/java")];
    if WIN {
        for pf in [std::env::var_os("ProgramFiles"), std::env::var_os("ProgramFiles(x86)"), Some("C:\\Program Files".into())].into_iter().flatten() {
            for v in ["Java", "Eclipse Adoptium", "Eclipse Foundation", "Microsoft", "Zulu", "BellSoft", "Amazon Corretto", "Semeru"] {
                roots.push(PathBuf::from(&pf).join(v));
            }
        }
    } else if MAC {
        roots.push("/Library/Java/JavaVirtualMachines".into());
        roots.push(h.join("Library/Java/JavaVirtualMachines"));
    } else {
        for r in ["/usr/lib/jvm", "/usr/java", "/opt/java", "/opt/jdk"] {
            roots.push(r.into());
        }
    }
    for r in roots {
        if let Ok(rd) = fs::read_dir(&r) {
            for e in rd.flatten() {
                let p = e.path();
                homes.push(if MAC && p.join("Contents/Home").is_dir() { p.join("Contents/Home") } else { p });
            }
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&path) {
            let exe = d.join(JAVA_EXE);
            if exe.is_file() {
                if let Ok(real) = fs::canonicalize(&exe) {
                    if let Some(h) = real.parent().and_then(|p| p.parent()) {
                        homes.push(h.to_path_buf());
                    }
                }
            }
        }
    }
    let mut out: Vec<JavaChoice> = Vec::new();
    for h in homes {
        if !h.join("bin").join(JAVA_EXE).is_file() {
            continue;
        }
        let Ok(real) = fs::canonicalize(&h) else { continue };
        if out.iter().any(|j| j.home == real) {
            continue;
        }
        let Some(ver) = java_version(&real) else { continue };
        out.push(JavaChoice {
            exe: real.join("bin").join(JAVA_EXE),
            major: java_major(&ver),
            version: ver,
            vendor: java_vendor(&real),
            home: real,
            download: None,
            recommended: false,
        });
    }
    out.sort_by(|a, b| b.major.cmp(&a.major));
    *JAVA_CACHE.lock().unwrap() = Some(out.clone());
    out
}

pub fn java_version(home: &Path) -> Option<String> {
    if let Ok(rel) = fs::read_to_string(home.join("release")) {
        for l in rel.lines() {
            if let Some(v) = l.strip_prefix("JAVA_VERSION=") {
                return Some(v.replace('"', "").trim().to_string());
            }
        }
    }
    let out = Command::new(home.join("bin").join(JAVA_EXE)).arg("-version").output().ok()?;
    let s = String::from_utf8_lossy(&out.stderr).to_string() + &String::from_utf8_lossy(&out.stdout);
    regex::Regex::new(r#"version "([^"]+)""#).unwrap().captures(&s).map(|c| c[1].to_string())
}

pub fn java_vendor(home: &Path) -> String {
    let Ok(rel) = fs::read_to_string(home.join("release")) else { return String::new() };
    if rel.contains("GRAALVM_VERSION") || rel.to_lowercase().contains("graalvm") {
        return "GraalVM".into();
    }
    if let Some(c) = regex::Regex::new(r#"IMPLEMENTOR="([^"]+)""#).unwrap().captures(&rel) {
        let v = &c[1];
        for (k, n) in [("Adoptium", "Temurin"), ("Azul", "Zulu"), ("Oracle", "Oracle"), ("Microsoft", "Microsoft"), ("Amazon", "Corretto"), ("BellSoft", "Liberica")] {
            if v.contains(k) {
                return n.into();
            }
        }
        return v.to_string();
    }
    String::new()
}

pub fn java_major(v: &str) -> i32 {
    let p: Vec<&str> = v.split(['.', '_', '+', '-']).collect();
    if p.first() == Some(&"1") {
        p.get(1).and_then(|s| s.parse().ok()).unwrap_or(0)
    } else {
        p.first().and_then(|s| s.parse().ok()).unwrap_or(0)
    }
}

/// Opciones de Java para una versión de Minecraft, con la mejor primero y marcada como recomendada.
pub fn java_options(required: i32) -> Vec<JavaChoice> {
    let want = if required == 16 { 17 } else { required };
    let installed = find_javas();
    let mut out: Vec<JavaChoice> = Vec::new();
    let rt = runtimes();
    for p in PROVIDERS {
        if !p.available(want) {
            continue;
        }
        let have = installed.iter().any(|j| j.major == want && j.home.starts_with(&rt) && j.home.file_name().is_some_and(|n| n.to_string_lossy().starts_with(p.key())));
        if have {
            continue;
        }
        out.push(JavaChoice { home: PathBuf::new(), exe: PathBuf::new(), major: want, version: want.to_string(), vendor: String::new(), download: Some(p), recommended: false });
    }
    out.extend(installed);
    let best = out
        .iter()
        .position(|j| j.major == want && j.graal() && j.download.is_none())
        .or_else(|| out.iter().position(|j| j.download == Some(Provider::Graal)))
        .or_else(|| out.iter().position(|j| j.download.is_none() && (j.major == want || j.major == required)))
        .or_else(|| out.iter().position(|j| j.download == Some(Provider::Temurin)));
    if let Some(i) = best {
        let mut b = out.remove(i);
        b.recommended = true;
        out.insert(0, b);
    }
    out
}

pub fn java_advice(mc: &str, required: i32, best: Option<&JavaChoice>) -> String {
    let need = trf!("Minecraft {} usa Java {}", mc, required);
    match best {
        None => need,
        Some(b) if b.graal() => need + tr(" · recomendado GraalVM"),
        Some(b) if b.download.is_none() => need + tr(" · recomendado la que ya tienes"),
        Some(b) => need + &trf!(" · recomendado {}", b.download.unwrap().label()),
    }
}

/// Descarga (o reutiliza) la Java de ese proveedor en la carpeta compartida.
pub fn download_java(prov: Provider, major: i32) -> Res<JavaChoice> {
    let rt = runtimes();
    let target = rt.join(format!("{}-{major}", prov.key()));
    if !target.join("bin").join(JAVA_EXE).is_file() {
        fs::create_dir_all(&rt).ctx(tr("no pude crear la carpeta de Javas"))?;
        let tmp = rt.join(format!("{}-{major}.download", prov.key()));
        let mut last = String::new();
        let mut ok = false;
        for url in prov.urls(major)? {
            match download(&url, &tmp, &format!("{} {major}", prov.label())) {
                Ok(()) => {
                    ok = true;
                    break;
                }
                Err(e) => last = e,
            }
        }
        if !ok {
            return err(trf!("no pude descargar {} {}: {}", prov.label(), major, last));
        }
        progress(&trf!("Descomprimiendo {} {}", prov.label(), major), 0, -1);
        let ext = rt.join(format!("{}-{major}.extract", prov.key()));
        delete_tree(&ext)?;
        fs::create_dir_all(&ext).ctx(tr("no pude crear carpeta"))?;
        let head = fs::read(&tmp).map(|b| b.get(..2).map(|x| x.to_vec()).unwrap_or_default()).unwrap_or_default();
        if head == b"PK" {
            unzip(&tmp, &ext)?;
        } else {
            untar_gz(&tmp, &ext)?;
        }
        let _ = fs::remove_file(&tmp);
        let home = find_java_home(&ext).ok_or(tr("el archivo de Java descargado no contiene bin/java"))?;
        delete_tree(&target)?;
        fs::rename(&home, &target).ctx(tr("no pude mover la Java"))?;
        delete_tree(&ext)?;
        *JAVA_CACHE.lock().unwrap() = None;
    }
    let version = java_version(&target).unwrap_or(major.to_string());
    let j = JavaChoice {
        exe: target.join("bin").join(JAVA_EXE),
        major: java_major(&version),
        version,
        vendor: java_vendor(&target),
        home: target.clone(),
        download: None,
        recommended: false,
    };
    log(trf!("✔ {} {} lista en {}", prov.label(), j.version, target.display()));
    Ok(j)
}

fn find_java_home(dir: &Path) -> Option<PathBuf> {
    let mut queue = vec![dir.to_path_buf()];
    while !queue.is_empty() {
        let mut next = Vec::new();
        for d in queue {
            if d.join("bin").join(JAVA_EXE).is_file() {
                return Some(d);
            }
            if let Ok(rd) = fs::read_dir(&d) {
                next.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
            }
        }
        queue = next;
    }
    None
}

// ───────────────────────────── flags ─────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Gc {
    Aikar,
    Zgc,
}

pub fn build_flags(gc: Gc, ram_mb: i32, major: i32) -> Vec<String> {
    let mem = if ram_mb % 1024 == 0 { format!("{}G", ram_mb / 1024) } else { format!("{ram_mb}M") };
    let mut f: Vec<String> = vec![format!("-Xms{mem}"), format!("-Xmx{mem}")];
    if gc == Gc::Zgc && major >= 21 {
        f.extend(["-XX:+UseZGC", "-XX:+AlwaysPreTouch", "-XX:+DisableExplicitGC", "-XX:+PerfDisableSharedMem"].map(String::from));
        if major < 23 {
            f.insert(3, "-XX:+ZGenerational".into());
        }
    } else {
        let big = ram_mb >= 12 * 1024;
        let p = |a: i32, b: i32| if big { a } else { b };
        f.extend([
            "-XX:+UseG1GC".into(),
            "-XX:+ParallelRefProcEnabled".into(),
            "-XX:MaxGCPauseMillis=200".into(),
            "-XX:+UnlockExperimentalVMOptions".into(),
            "-XX:+DisableExplicitGC".into(),
            "-XX:+AlwaysPreTouch".into(),
            format!("-XX:G1NewSizePercent={}", p(40, 30)),
            format!("-XX:G1MaxNewSizePercent={}", p(50, 40)),
            format!("-XX:G1HeapRegionSize={}", if big { "16M" } else { "8M" }),
            format!("-XX:G1ReservePercent={}", p(15, 20)),
            "-XX:G1HeapWastePercent=5".into(),
            "-XX:G1MixedGCCountTarget=4".into(),
            format!("-XX:InitiatingHeapOccupancyPercent={}", p(20, 15)),
            "-XX:G1MixedGCLiveThresholdPercent=90".into(),
            "-XX:G1RSetUpdatingPauseTimePercent=5".into(),
            "-XX:SurvivorRatio=32".into(),
            "-XX:+PerfDisableSharedMem".into(),
            "-XX:MaxTenuringThreshold=1".into(),
            "-Dusing.aikars.flags=https://mcflags.emc.gs".into(),
            "-Daikars.new.flags=true".into(),
        ]);
    }
    f
}

/// Prueba los flags con la Java elegida y quita los que esa versión ya no reconoce.
pub fn validate_flags(java: &Path, flags: Vec<String>) -> Vec<String> {
    let mut f = flags;
    let bad = regex::Regex::new(r"(?:Unrecognized VM option|Ignoring option) '?([+-]?[A-Za-z0-9_]+)").unwrap();
    for _ in 0..15 {
        let args: Vec<&String> = f.iter().filter(|s| !s.starts_with("-Xms") && *s != "-XX:+AlwaysPreTouch").collect();
        let Ok(o) = Command::new(java).args(args).arg("-version").output() else { return f };
        let out = String::from_utf8_lossy(&o.stderr).to_string() + &String::from_utf8_lossy(&o.stdout);
        let Some(c) = bad.captures(&out) else {
            if !o.status.success() {
                log(trf!("Aviso: Java no aceptó los flags:\n{}", out.trim()));
            }
            return f;
        };
        let name = c[1].trim_start_matches(['+', '-']).to_string();
        let before = f.len();
        f.retain(|s| !(s.starts_with("-XX:") && s[4..].trim_start_matches(['+', '-']).split('=').next() == Some(name.as_str())));
        if f.len() == before {
            return f;
        }
        log(trf!("(quitado -XX:{}: esta versión de Java ya no lo usa)", name));
    }
    f
}

// ───────────────────────────── metadatos y scripts ─────────────────────────────

pub const META: &str = "mc-server-tool.properties";
const OLD_META: &str = "serversetup.properties";

pub fn is_server(dir: &Path) -> bool {
    dir.join(META).is_file() || dir.join(OLD_META).is_file()
}

fn meta_file(dir: &Path) -> PathBuf {
    let f = dir.join(META);
    let old = dir.join(OLD_META);
    if !f.exists() && old.exists() && fs::rename(&old, &f).is_err() {
        return old;
    }
    f
}

pub fn load_meta(dir: &Path) -> BTreeMap<String, String> {
    read_props(&meta_file(dir))
}

pub fn save_meta(dir: &Path, m: &BTreeMap<String, String>) -> Res<()> {
    write_props(&meta_file(dir), m, "mc-server-tool: datos de este servidor")
}

pub fn java_exe_of(dir: &Path, meta: &BTreeMap<String, String>) -> PathBuf {
    match meta.get("java").map(String::as_str) {
        Some("local") => dir.join("java").join("bin").join(JAVA_EXE),
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => PathBuf::from("java"),
    }
}

pub fn read_flags(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join("jvm-flags.txt"))
        .map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect())
        .unwrap_or_default()
}

pub fn start_command(dir: &Path) -> Vec<String> {
    let m = load_meta(dir);
    if let Some(e) = m.get("exe") {
        return vec![dir.join(e).display().to_string(), "nogui".into()];
    }
    let exe = java_exe_of(dir, &m);
    let mut cmd = vec![if exe.is_file() { exe.display().to_string() } else { "java".into() }];
    cmd.extend(read_flags(dir));
    cmd.extend(Launch::of(&m).args(!WIN));
    cmd.push("nogui".into());
    cmd
}

pub fn write_scripts(dir: &Path, java: &Path, launch: &Launch) -> Res<()> {
    if let Some(e) = &launch.exe {
        let shp = dir.join("start.sh");
        fs::write(&shp, format!("#!/usr/bin/env sh\n# Creado por mc-server-tool (Calcite, sin Java).\ncd \"$(dirname \"$0\")\" || exit 1\nexec ./{e} nogui \"$@\"\n")).ctx(tr("no pude escribir start.sh"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&shp, fs::Permissions::from_mode(0o755));
        }
        return fs::write(dir.join("start.bat"), format!("@echo off\r\ncd /d \"%~dp0\"\r\n{e} nogui %*\r\npause\r\n")).ctx(tr("no pude escribir start.bat"));
    }
    let (unix_java, win_java) = if java.starts_with(dir) {
        ("java/bin/java".to_string(), "java\\bin\\java.exe".to_string())
    } else if WIN {
        ("java".into(), java.display().to_string())
    } else {
        (java.display().to_string(), "java".into())
    };
    let sh = format!(
        "#!/usr/bin/env sh\n# Creado por mc-server-tool (también se puede iniciar desde la app). Flags en jvm-flags.txt.\ncd \"$(dirname \"$0\")\" || exit 1\nJAVA=\"{unix_java}\"\nFLAGS=$(grep -v '^#' jvm-flags.txt | tr '\\n' ' ')\n# shellcheck disable=SC2086\nexec \"$JAVA\" $FLAGS {} nogui \"$@\"\n",
        launch.args(true).join(" ")
    );
    let shp = dir.join("start.sh");
    fs::write(&shp, sh).ctx(tr("no pude escribir start.sh"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&shp, fs::Permissions::from_mode(0o755));
    }
    let bat = format!(
        "@echo off\r\nrem Creado por mc-server-tool (también se puede iniciar desde la app). Flags en jvm-flags.txt.\r\ncd /d \"%~dp0\"\r\nsetlocal EnableDelayedExpansion\r\nset FLAGS=\r\nfor /f \"usebackq eol=# delims=\" %%a in (\"jvm-flags.txt\") do set FLAGS=!FLAGS! %%a\r\n\"{win_java}\" !FLAGS! {} nogui %*\r\npause\r\n",
        launch.args(false).join(" ")
    );
    fs::write(dir.join("start.bat"), bat).ctx(tr("no pude escribir start.bat"))
}

/// Cambia Java, RAM o recolector: flags nuevos validados, metadatos y scripts.
pub fn reconfigure(dir: &Path, java: JavaChoice, ram_mb: i32, gc: Gc) -> Res<()> {
    let java = match java.download {
        Some(p) => download_java(p, java.major)?,
        None => java,
    };
    let flags = validate_flags(&java.exe, build_flags(gc, ram_mb, java.major));
    fs::write(dir.join("jvm-flags.txt"), flags.join("\n") + "\n").ctx(tr("no pude escribir jvm-flags.txt"))?;
    let mut m = load_meta(dir);
    m.insert("java".into(), java.exe.display().to_string());
    m.insert("javaMajor".into(), java.major.to_string());
    m.insert("gc".into(), if gc == Gc::Zgc { "ZGC" } else { "AIKAR" }.into());
    m.insert("ramMb".into(), ram_mb.to_string());
    save_meta(dir, &m)?;
    write_scripts(dir, &java.exe, &Launch::of(&m))
}

/// Vanilla → Fabric con la misma versión: así carga mods de servidor y los jugadores siguen entrando sin mods.
pub fn to_fabric(dir: &Path) -> Res<()> {
    let mut m = load_meta(dir);
    let mc = m.get("mc").cloned().ok_or(tr("no sé la versión de Minecraft de este servidor"))?;
    let java = java_exe_of(dir, &m);
    let launch = Loader::Fabric.install(&mc, dir, &java)?;
    m.insert("loader".into(), Loader::Fabric.id().into());
    m.insert("jar".into(), launch.jar.clone().unwrap_or_else(|| "server.jar".into()));
    save_meta(dir, &m)?;
    fs::create_dir_all(dir.join("mods")).ctx(tr("no pude crear mods/"))?;
    write_scripts(dir, &java, &launch)?;
    log(trf!("✔ Ahora es Fabric {}", mc));
    Ok(())
}

// ───────────────────────────── crear ─────────────────────────────

pub struct Plan {
    pub name: String,
    pub dir: PathBuf,
    pub loader: Loader,
    pub mc: String,
    /// None con Calcite.
    pub java: Option<JavaChoice>,
    pub ram_mb: i32,
    pub gc: Gc,
    pub premium: bool,
    pub icon: Option<PathBuf>,
    pub port: i32,
    pub motd: String,
    pub host: String,
    pub zerotier_net: String,
}

pub fn create(p: Plan) -> Res<PathBuf> {
    let dir = p.dir.clone();
    fs::create_dir_all(&dir).ctx(tr("no pude crear la carpeta"))?;
    log(trf!("Carpeta: {}", dir.display()));
    let java = match p.java.clone() {
        Some(j) => Some(match j.download {
            Some(pr) => download_java(pr, j.major)?,
            None => j,
        }),
        None => None,
    };
    let java_exe = java.as_ref().map(|j| j.exe.clone()).unwrap_or_default();
    let launch = p.loader.install(&p.mc, &dir, &java_exe)?;
    if let Some(j) = &java {
        progress(tr("Optimizando flags JVM"), 0, -1);
        let flags = validate_flags(&j.exe, build_flags(p.gc, p.ram_mb, j.major));
        fs::write(dir.join("jvm-flags.txt"), flags.join("\n") + "\n").ctx(tr("no pude escribir jvm-flags.txt"))?;
    }
    fs::write(dir.join("eula.txt"), "# Aceptada automáticamente por mc-server-tool: https://aka.ms/MinecraftEULA\neula=true\n").ctx("eula")?;
    set_props(
        &dir.join("server.properties"),
        &[
            ("online-mode", p.premium.to_string()),
            ("motd", if p.motd.trim().is_empty() { p.name.clone() } else { p.motd.trim().to_string() }),
            ("server-port", p.port.to_string()),
            ("white-list", "false".into()),
            ("enforce-whitelist", "false".into()),
            ("allow-flight", "true".into()),
            ("pvp", "true".into()),
        ],
    )?;
    if !dir.join("whitelist.json").exists() {
        let _ = fs::write(dir.join("whitelist.json"), "[]\n");
    }
    if p.loader.modded() {
        let _ = fs::create_dir_all(dir.join("mods"));
    } else if p.loader != Loader::Vanilla {
        let _ = fs::create_dir_all(dir.join("plugins"));
    }
    let mut m = BTreeMap::new();
    m.insert("name".into(), p.name.clone());
    m.insert("loader".into(), p.loader.id().into());
    m.insert("mc".into(), p.mc.clone());
    m.insert("premium".into(), p.premium.to_string());
    if let Some(j) = &java {
        m.insert("java".into(), j.exe.display().to_string());
        m.insert("javaMajor".into(), j.major.to_string());
        m.insert("gc".into(), if p.gc == Gc::Zgc { "ZGC" } else { "AIKAR" }.into());
        m.insert("ramMb".into(), p.ram_mb.to_string());
    }
    m.insert("host".into(), p.host.clone());
    if !p.zerotier_net.is_empty() {
        m.insert("zerotierNet".into(), p.zerotier_net.clone());
    }
    if let Some(e) = &launch.exe {
        m.insert("exe".into(), e.clone());
    } else if let Some(j) = &launch.jar {
        m.insert("jar".into(), j.clone());
    } else {
        m.insert("unixArgs".into(), launch.unix_args.clone().unwrap_or_default());
        m.insert("winArgs".into(), launch.win_args.clone().unwrap_or_default());
    }
    save_meta(&dir, &m)?;
    write_scripts(&dir, &java_exe, &launch)?;
    match &p.icon {
        Some(icon) => {
            if let Err(e) = crate::icons::set_server_icon(&dir, icon) {
                log(trf!("Aviso: no pude usar el icono ({})", e));
            }
        }
        None => crate::icons::write_generated(&dir, &p.name),
    }
    log(trf!("✔ EULA aceptada, server.properties ({}), start.sh y start.bat listos", if p.premium { "premium" } else { "no premium" }));
    Ok(dir)
}

// ───────────────────────────── mundos ─────────────────────────────

pub fn level_name(dir: &Path) -> String {
    let n = get_prop(&dir.join("server.properties"), "level-name", "world");
    if n.trim().is_empty() {
        "world".into()
    } else {
        n
    }
}

/// Mundos: carpetas con level.dat (sin las _nether/_the_end de Paper). El activo siempre primero.
pub fn worlds(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| e.path().join("level.dat").is_file() || e.path().join(crate::worldgen::DRAFT_FILE).is_file()).map(|e| e.file_name().to_string_lossy().to_string()).collect())
        .unwrap_or_default();
    let all = out.clone();
    out.retain(|n| {
        !(n.strip_suffix("_nether").is_some_and(|b| all.iter().any(|x| x == b)) || n.strip_suffix("_the_end").is_some_and(|b| all.iter().any(|x| x == b)))
    });
    out.sort_by_key(|n| n.to_lowercase());
    // el activo, primero. Si todavía no existe solo sale si se creó en «Nuevo mundo»: el «world» de fábrica no lo ha pedido nadie
    let active = level_name(dir);
    if out.contains(&active) || planned_world(dir).as_ref() == Some(&active) {
        out.retain(|n| *n != active);
        out.insert(0, active);
    }
    out
}

const PLANNED: &str = "plannedWorld";

/// Mundo creado en la app que se generará al encender el servidor.
pub fn planned_world(dir: &Path) -> Option<String> {
    load_meta(dir).get(PLANNED).cloned()
}

pub fn set_planned_world(dir: &Path, world: Option<&str>) -> Res<()> {
    let mut m = load_meta(dir);
    match world {
        Some(w) => m.insert(PLANNED.into(), w.into()),
        None => m.remove(PLANNED),
    };
    save_meta(dir, &m)
}

pub fn world_parts(dir: &Path, world: &str) -> Vec<PathBuf> {
    // sin nombre sería la carpeta entera del servidor
    if world.is_empty() {
        return Vec::new();
    }
    [world.to_string(), format!("{world}_nether"), format!("{world}_the_end")].iter().map(|n| dir.join(n)).filter(|p| p.is_dir()).collect()
}

pub fn zip_world(dir: &Path, world: &str, out: &Path) -> Res<PathBuf> {
    let parts = world_parts(dir, world);
    if parts.is_empty() {
        return err(trf!("el mundo \"{}\" todavía no existe (arranca el servidor una vez)", world));
    }
    zip_dirs(dir, &parts, out)?;
    Ok(out.to_path_buf())
}

/// Copia en backups/<mundo>@<mes-dia-hora>.zip
pub fn backup_world(dir: &Path, world: &str) -> Res<PathBuf> {
    let b = dir.join("backups");
    fs::create_dir_all(&b).ctx(tr("no pude crear backups"))?;
    let ts = fmt_date(now_ms() as i64, "%m-%d-%H.%M");
    let mut zip = b.join(format!("{world}@{ts}.zip"));
    let mut i = 2;
    while zip.exists() {
        zip = b.join(format!("{world}@{ts}-{i}.zip"));
        i += 1;
    }
    zip_world(dir, world, &zip)
}

pub fn backups(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir.join("backups"))
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "zip")).collect())
        .unwrap_or_default();
    v.sort_by_key(|p| std::cmp::Reverse(mtime(p)));
    v
}

pub fn backup_world_name(zip: &Path) -> String {
    let n = zip.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    if let Some(at) = n.rfind('@') {
        return n[..at].to_string();
    }
    n.split('_').next().unwrap_or(&n).to_string()
}

pub fn restore_backup(dir: &Path, zip: &Path) -> Res<()> {
    let world = backup_world_name(zip);
    let tmp = dir.join(".restore.tmp");
    delete_tree(&tmp)?;
    fs::create_dir_all(&tmp).ctx(tr("no pude crear carpeta temporal"))?;
    unzip(zip, &tmp)?;
    for p in world_parts(dir, &world) {
        delete_tree(&p)?;
    }
    for e in fs::read_dir(&tmp).ctx(tr("no pude restaurar"))?.flatten() {
        let target = dir.join(e.file_name());
        delete_tree(&target)?;
        fs::rename(e.path(), &target).ctx(tr("no pude restaurar"))?;
    }
    delete_tree(&tmp)
}

/// Importa un mundo desde una carpeta o un .zip. Devuelve el nombre con el que quedó.
pub fn import_world(dir: &Path, src: &Path) -> Res<String> {
    let tmp = dir.join(".import.tmp");
    delete_tree(&tmp)?;
    let res = (|| {
        let (root, mut base) = if src.is_dir() {
            (src.to_path_buf(), src.file_name().unwrap().to_string_lossy().to_string())
        } else {
            fs::create_dir_all(&tmp).ctx("tmp")?;
            unzip(src, &tmp)?;
            // el nombre del zip (o de la copia: "world@12-20-01.00" → "world 12-20 01.00") pasa al mundo
            let b = src.file_stem().unwrap().to_string_lossy().to_string();
            (tmp.clone(), b.replacen('@', " ", 1).replace('-', "-"))
        };
        // level.dat menos profundo (el principal antes que su nether/end)
        let mut found: Option<PathBuf> = None;
        let mut queue = vec![root.clone()];
        for _ in 0..5 {
            let mut next = Vec::new();
            for d in &queue {
                if d.join("level.dat").is_file() {
                    let n = d.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                    if found.is_none() || !(n.ends_with("_nether") || n.ends_with("_the_end")) {
                        if found.as_ref().is_none_or(|f| {
                            let fnm = f.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                            fnm.ends_with("_nether") || fnm.ends_with("_the_end")
                        }) {
                            found = Some(d.clone());
                        }
                    }
                }
                if let Ok(rd) = fs::read_dir(d) {
                    next.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
                }
            }
            if found.is_some() {
                break;
            }
            queue = next;
        }
        let world_dir = found.ok_or(tr("ahí no hay ningún mundo de Minecraft (falta level.dat)"))?;
        if world_dir != root && !src.is_dir() && base.trim().is_empty() {
            base = world_dir.file_name().unwrap().to_string_lossy().to_string();
        }
        let mut base: String = base.chars().map(|c| if c.is_ascii_alphanumeric() || " _.-".contains(c) { c } else { '_' }).collect();
        base = base.trim().to_string();
        if base.is_empty() {
            base = "mundo".into();
        }
        let mut name = base.clone();
        let mut i = 2;
        while dir.join(&name).exists() {
            name = format!("{base}_{i}");
            i += 1;
        }
        copy_tree(&world_dir, &dir.join(&name))?;
        let orig = world_dir.file_name().unwrap().to_string_lossy().to_string();
        for suf in ["_nether", "_the_end"] {
            let extra = world_dir.with_file_name(format!("{orig}{suf}"));
            if extra.is_dir() && !src.is_dir() {
                copy_tree(&extra, &dir.join(format!("{name}{suf}")))?;
            }
        }
        Ok(name)
    })();
    let _ = delete_tree(&tmp);
    res
}

// ───────────────────────────── listas JSON (whitelist, ops, baneados) ─────────────────────────────

pub fn read_json_list(f: &Path) -> Vec<serde_json::Map<String, Value>> {
    fs::read_to_string(f)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_array().cloned())
        .map(|a| a.into_iter().filter_map(|o| o.as_object().cloned()).collect())
        .unwrap_or_default()
}

pub fn write_json_list(f: &Path, rows: &[serde_json::Map<String, Value>]) -> Res<()> {
    let v = Value::Array(rows.iter().cloned().map(Value::Object).collect());
    fs::write(f, serde_json::to_string_pretty(&v).unwrap() + "\n").ctx(tr("no pude guardar"))
}

/// UUID (minúsculas) → nombre, de usercache, whitelist, ops y baneados.
pub fn known_names(dir: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for f in ["usercache.json", "whitelist.json", "ops.json", "banned-players.json"] {
        for o in read_json_list(&dir.join(f)) {
            if let (Some(u), Some(n)) = (o.get("uuid"), o.get("name")) {
                out.entry(json_str(u).to_lowercase()).or_insert(json_str(n));
            }
        }
    }
    out
}

/// UUID de un jugador: conocido, premium (Mojang) o calculado offline.
pub fn uuid_of(dir: &Path, name: &str, premium: bool) -> Res<String> {
    for (u, n) in known_names(dir) {
        if n.eq_ignore_ascii_case(name) {
            return Ok(u);
        }
    }
    if premium {
        premium_uuid(name)?.ok_or(trf!("no existe la cuenta premium «{}»", name))
    } else {
        Ok(offline_uuid(name))
    }
}
