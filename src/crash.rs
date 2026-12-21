//! Por qué crasheó el servidor, al grano: mods sospechosos, entidad o bloque, jugador y causa.
//! Lee el crash report nuevo (crash-reports/) o, si no hay, las últimas líneas de la consola,
//! y guarda el informe completo en logs/ para verlo luego con «Abrir logs».

use crate::i18n::tr;
use crate::trf;
use regex::Regex;
use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Marca de las líneas de consola que se dibujan en grande.
pub const BIG: char = '\u{1}';

pub struct Report {
    /// Líneas cortas para la consola (la primera es «CRASH SUSPECT: …»).
    pub lines: Vec<String>,
}

/// ¿Las últimas líneas o un crash report nuevo dicen que fue un crash?
pub fn looks_crashed(dir: &Path, since: SystemTime, code: i32, console: &[String]) -> bool {
    let normal = code == 0 || code == 143 || code == 130;
    if !normal || newest_report(dir, since).is_some() {
        return true;
    }
    console.iter().rev().take(200).any(|l| {
        l.contains("Exception in server tick loop")
            || l.contains("Encountered an unexpected exception")
            || l.contains("This crash report has been saved to")
            || l.contains("Crash report saved to")
            || l.contains("Failed to start the minecraft server")
            || l.contains("OutOfMemoryError")
    })
}

fn newest_report(dir: &Path, since: SystemTime) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for e in fs::read_dir(dir.join("crash-reports")).ok()?.flatten() {
        let p = e.path();
        let Ok(t) = e.metadata().and_then(|m| m.modified()) else { continue };
        if t >= since && p.extension().is_some_and(|x| x == "txt") && best.as_ref().is_none_or(|b| t > b.0) {
            best = Some((t, p));
        }
    }
    best.map(|b| b.1)
}

/// Paquetes que no son de ningún mod.
fn is_core(pkg: &str) -> bool {
    const CORE: [&str; 24] = [
        "net.minecraft.", "com.mojang.", "java.", "javax.", "jdk.", "sun.", "net.neoforged.", "net.minecraftforge.", "net.fabricmc.", "org.quiltmc.",
        "org.spongepowered.", "cpw.mods.", "com.google.", "it.unimi.", "io.netty.", "org.apache.", "org.slf4j.", "com.electronwill.", "org.objectweb.",
        "joptsimple.", "MC-BOOTSTRAP", "org.lwjgl.", "com.sun.", "net.md_5.",
    ];
    CORE.iter().any(|c| pkg.starts_with(c)) || pkg.starts_with("io.papermc.") || pkg.starts_with("org.bukkit.") || pkg.starts_with("org.purpurmc.")
}

/// Jars que salen en las trazas de NeoForge/Forge pero no son mods.
fn is_core_jar(j: &str) -> bool {
    let j = j.to_lowercase();
    ["server-", "client-", "neoforge-", "forge-", "fmlcore", "fmlloader", "javafmllanguage", "lowcodelanguage", "mclanguage", "eventbus", "securejarhandler", "bootstraplauncher", "modlauncher", "mixin", "minecraft-", "coremods", "accesstransformers", "jopt", "guava", "netty", "datafixerupper", "brigadier", "authlib", "fastutil", "log4j", "slf4j"]
        .iter()
        .any(|c| j.starts_with(c))
        || j == "?"
}

/// Nombre legible de un jar: «create-1.21.1-6.0.4.jar» → «create».
fn jar_name(j: &str) -> String {
    let n = j.trim_end_matches(".jar");
    let mut out = Vec::new();
    for part in n.split(['-', '_', '+']) {
        if part.chars().next().is_some_and(|c| c.is_ascii_digit()) || part.eq_ignore_ascii_case("neoforge") || part.eq_ignore_ascii_case("fabric") || part.eq_ignore_ascii_case("forge") || part.eq_ignore_ascii_case("mc") {
            break;
        }
        out.push(part);
    }
    if out.is_empty() {
        n.to_string()
    } else {
        out.join("-")
    }
}

/// Busca qué jar de mods/ contiene un paquete (solo lee el índice del zip).
fn jar_for_package(dir: &Path, pkg: &str) -> Option<String> {
    let path = pkg.replace('.', "/") + "/";
    for e in fs::read_dir(dir.join("mods")).ok()?.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "jar") {
            continue;
        }
        let Ok(f) = fs::File::open(&p) else { continue };
        let Ok(z) = zip::ZipArchive::new(f) else { continue };
        if z.file_names().any(|n| n.is_ok_and(|n| n.starts_with(&path))) {
            return Some(jar_name(&p.file_name().unwrap().to_string_lossy()));
        }
    }
    None
}

fn section<'a>(text: &'a str, title: &str) -> Option<&'a str> {
    let i = text.find(title)?;
    let rest = &text[i + title.len()..];
    let end = rest.find("\n-- ").unwrap_or(rest.len());
    Some(&rest[..end])
}

fn field(sec: &str, name: &str) -> Option<String> {
    sec.lines().find_map(|l| l.trim().strip_prefix(name).map(|v| v.trim().to_string())).filter(|v| !v.is_empty() && v != "~~NULL~~" && v != "~~ERROR~~")
}

pub fn analyze(dir: &Path, since: SystemTime, console: &[String]) -> Report {
    let report_file = newest_report(dir, since);
    let report = report_file.as_ref().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
    let tail: Vec<&String> = console.iter().rev().take(600).collect::<Vec<_>>().into_iter().rev().collect();
    let text = if report.is_empty() { tail.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n") } else { report.clone() };

    let mut mods: BTreeSet<String> = BTreeSet::new();
    let mut info: Vec<String> = Vec::new();

    // causa
    let desc = field(&report, "Description:");
    let exc_re = Regex::new(r"(?m)^\s*(?:Caused by: )?((?:[a-z][\w$]*\.)+[A-Z][\w$]*(?:Exception|Error)\b[^\n]*)").unwrap();
    let mut excs: Vec<String> = exc_re.captures_iter(&text).map(|c| c[1].trim().to_string()).collect();
    excs.dedup();
    // la última «Caused by» suele ser la causa real
    let root = Regex::new(r"(?m)^\s*Caused by: ([^\n]+)").unwrap().captures_iter(&text).last().map(|c| c[1].trim().to_string());
    let main_exc = root.or_else(|| excs.first().cloned());
    match (&desc, &main_exc) {
        (Some(d), Some(e)) => info.push(trf!("Causa: {} — {}", d, short(e, 220))),
        (Some(d), None) => info.push(trf!("Causa: {}", d)),
        (None, Some(e)) => info.push(trf!("Causa: {}", short(e, 240))),
        _ => {}
    }

    // casos conocidos con explicación directa
    if text.contains("OutOfMemoryError") {
        info.push(tr("Se quedó sin memoria: sube la RAM en Ajustes o quita mods pesados.").into());
    }
    if text.contains("FAILED TO BIND TO PORT") || text.contains("Address already in use") {
        info.push(tr("El puerto ya está en uso: otro servidor o programa lo tiene abierto. Cámbialo en Ajustes.").into());
    }
    // dependencias que faltan (Fabric, NeoForge, Forge)
    let dep_re = Regex::new(r"(?m)^\s*(?:- )?(Mod '[^']+' \([^)]+\)[^\n]*requires[^\n]*|Mod [\w-]+ requires [^\n]+|Missing or unsupported mandatory dependencies:[^\n]*|\S+ requires \S+ [^\n]*which is missing[^\n]*)").unwrap();
    let deps: Vec<String> = dep_re.captures_iter(&text).map(|c| short(c[1].trim(), 200)).collect::<BTreeSet<_>>().into_iter().take(5).collect();
    for d in &deps {
        info.push(trf!("Dependencia: {}", d));
    }

    // mods sospechosos que declara el propio report (NeoForge/Forge)
    if let Some(i) = report.find("Suspected Mod") {
        let block: String = report[i..].lines().skip(0).take(8).collect::<Vec<_>>().join("\n");
        let first = block.lines().next().unwrap_or("");
        let after = first.split_once(':').map(|x| x.1.trim()).unwrap_or("");
        if !after.is_empty() && !after.eq_ignore_ascii_case("none") && !after.eq_ignore_ascii_case("unknown") {
            mods.insert(after.split(',').next().unwrap_or(after).trim().to_string());
        }
        for l in block.lines().skip(1) {
            let t = l.trim();
            if t.is_empty() || !l.starts_with(['\t', ' ']) {
                break;
            }
            if let Some(name) = t.split(", Version").next() {
                if !name.starts_with("Issue tracker") && !name.starts_with("at ") {
                    mods.insert(name.to_string());
                }
            }
        }
    }
    // mixins de Fabric: handler$xxx$modid$metodo
    let mixin_re = Regex::new(r"\$[a-z0-9]{3,}\$([a-z][a-z0-9_]{1,40})\$").unwrap();
    for c in mixin_re.captures_iter(&text).take(40) {
        mods.insert(c[1].to_string());
    }
    let from_mod = Regex::new(r"from mod ([a-z][a-z0-9_]{1,40})").unwrap();
    for c in from_mod.captures_iter(&text).take(10) {
        mods.insert(c[1].to_string());
    }
    // jars en las trazas de NeoForge/Forge: ~[nombre.jar%23123!/:?]
    let jar_re = Regex::new(r"\[([\w.+\-]+\.jar)[%!:\]]").unwrap();
    for c in jar_re.captures_iter(&text).take(60) {
        if !is_core_jar(&c[1]) {
            mods.insert(jar_name(&c[1]));
        }
    }
    // paquetes de la traza que no son de Minecraft: se busca de qué jar son
    if mods.is_empty() {
        let frame = Regex::new(r"(?m)^\s*at ([a-zA-Z_][\w.$]*)\.[\w$<>]+\(").unwrap();
        let mut pkgs: Vec<String> = Vec::new();
        for c in frame.captures_iter(&text).take(80) {
            let class = &c[1];
            if is_core(class) {
                continue;
            }
            let parts: Vec<&str> = class.split('.').collect();
            let pkg = parts[..parts.len().saturating_sub(1).clamp(1, 3)].join(".");
            if !pkgs.contains(&pkg) {
                pkgs.push(pkg);
            }
            if pkgs.len() >= 3 {
                break;
            }
        }
        for p in pkgs {
            mods.insert(jar_for_package(dir, &p).unwrap_or(p));
        }
    }

    // entidad, bloque y jugador
    let mut player: Option<String> = None;
    if let Some(sec) = section(&report, "-- Entity being ticked --").or_else(|| section(&report, "-- Player being ticked --")) {
        let ty = field(sec, "Entity Type:").unwrap_or_default();
        let name = field(sec, "Entity Name:").unwrap_or_default();
        let pos = field(sec, "Entity's Exact location:").or_else(|| field(sec, "Entity's Block location:")).unwrap_or_default();
        let ty_short = ty.split(" (").next().unwrap_or(&ty).to_string();
        if ty_short.contains("player") {
            player = Some(name.clone());
        }
        info.push(trf!("Entidad: {} «{}» en {}", ty_short, name, pos));
    }
    if let Some(sec) = section(&report, "-- Block entity being ticked --").or_else(|| section(&report, "-- Block being ticked --")).or_else(|| section(&report, "-- Block being updated --")) {
        let name = field(sec, "Name:").or_else(|| field(sec, "Block:")).unwrap_or_default();
        let pos = field(sec, "Block location:").unwrap_or_default();
        info.push(trf!("Bloque: {} en {}", name, pos));
    }
    if player.is_none() {
        // lo último que hizo un jugador antes del crash
        let act = Regex::new(r": (\w{3,16}) (issued server command: [^\n]+|joined the game|left the game)").unwrap();
        let chat = Regex::new(r"\]: <(\w{3,16})> ").unwrap();
        for l in tail.iter().rev().take(80) {
            if let Some(c) = act.captures(l) {
                player = Some(format!("{} ({})", &c[1], short(&c[2], 80)));
                break;
            }
            if let Some(c) = chat.captures(l) {
                player = Some(c[1].to_string());
                break;
            }
        }
    }
    if let Some(p) = player.filter(|p| !p.is_empty()) {
        info.push(trf!("Jugador: {}", p));
    }

    // «Create (create)» ya incluye «create»
    let named: Vec<String> = mods.iter().filter_map(|m| m.rsplit_once('(').map(|x| x.1.trim_end_matches(')').to_lowercase())).collect();
    mods.retain(|m| m.contains('(') || !named.contains(&m.to_lowercase()));
    let mods_txt = if mods.is_empty() { tr("ningún mod identificado").to_string() } else { mods.iter().take(6).cloned().collect::<Vec<_>>().join(", ") };
    let mut lines = vec![format!("{BIG}CRASH SUSPECT: {mods_txt}")];
    lines.extend(info.iter().map(|l| format!("[mc-server-tool] {l}")));

    // informe completo en logs/
    let file = write_full(dir, &lines, report_file.as_deref(), &report, &tail);
    if let Some(f) = &file {
        lines.push(format!("[mc-server-tool] {}", trf!("Informe completo: logs/{} (botón «Abrir logs»)", f.file_name().unwrap().to_string_lossy())));
    }
    Report { lines }
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

fn write_full(dir: &Path, summary: &[String], report_file: Option<&Path>, report: &str, tail: &[&String]) -> Option<PathBuf> {
    let logs = dir.join("logs");
    fs::create_dir_all(&logs).ok()?;
    let name = format!("mcst-crash-{}.txt", chrono::Local::now().format("%Y-%m-%d_%H.%M.%S"));
    let mut out = String::new();
    out.push_str("==== mc-server-tool ====\n");
    for l in summary {
        out.push_str(l.trim_start_matches(BIG));
        out.push('\n');
    }
    if let Some(p) = report_file {
        out.push_str(&format!("\n==== {} ====\n", p.display()));
        out.push_str(report);
    }
    out.push_str("\n\n==== console ====\n");
    for l in tail {
        out.push_str(l);
        out.push('\n');
    }
    let p = logs.join(name);
    fs::write(&p, out).ok()?;
    Some(p)
}

// ───────────────────────────── visor de logs ─────────────────────────────

/// Logs del servidor, más nuevos primero: (ruta, fecha de modificación).
pub fn list_logs(dir: &Path) -> Vec<(PathBuf, SystemTime)> {
    let mut v = Vec::new();
    for sub in ["logs", "crash-reports"] {
        for e in fs::read_dir(dir.join(sub)).into_iter().flatten().flatten() {
            let p = e.path();
            let n = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            if !(n.ends_with(".log") || n.ends_with(".log.gz") || n.ends_with(".txt")) {
                continue;
            }
            if let Ok(t) = e.metadata().and_then(|m| m.modified()) {
                v.push((p, t));
            }
        }
    }
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

/// Texto de un log (descomprime .gz); si es enorme, solo el final.
pub fn read_log(p: &Path) -> String {
    const MAX: usize = 1 << 20;
    let mut buf = Vec::new();
    let ok = if p.to_string_lossy().ends_with(".gz") {
        fs::File::open(p).ok().map(|f| flate2::read::GzDecoder::new(f).take(64 << 20).read_to_end(&mut buf).is_ok())
    } else {
        fs::File::open(p).ok().map(|f| f.take(64 << 20).read_to_end(&mut buf).is_ok())
    };
    if ok != Some(true) {
        return tr("No se puede abrir como texto.").into();
    }
    let s = String::from_utf8_lossy(&buf);
    if s.len() > MAX {
        let mut i = s.len() - MAX;
        while !s.is_char_boundary(i) {
            i += 1;
        }
        format!("… {}\n{}", tr("(solo el final del archivo)"), &s[i..])
    } else {
        s.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcst-crash-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("crash-reports")).unwrap();
        d
    }

    #[test]
    fn neoforge_report() {
        let d = tmp("neo");
        let since = SystemTime::now() - std::time::Duration::from_secs(5);
        fs::write(
            d.join("crash-reports/crash-2026-12-20_22.00.00-server.txt"),
            "---- Minecraft Crash Report ----\n\nTime: 2026-12-20\nDescription: Ticking entity\n\njava.lang.NullPointerException: Cannot invoke \"Object.hashCode()\" because \"key\" is null\n\tat com.simibubi.create.content.trains.Carriage.tick(Carriage.java:120) ~[create-1.21.1-6.0.4.jar%23187!/:6.0.4] {re:classloading}\n\tat net.minecraft.world.entity.Entity.tick(Entity.java:400) ~[server-1.21.1.jar%23190!/:?]\n\n\nA detailed walkthrough of the error, its code path and all known details is as follows:\n---------------------------------------------------------------------------------------\n\n-- Head --\nThread: Server thread\nSuspected Mods: \n\tCreate (create), Version: 6.0.4\n\t\tIssue tracker URL: https://github.com/Creators-of-Create/Create/issues\n\n-- Entity being ticked --\nDetails:\n\tEntity Type: create:carriage_contraption (com.simibubi.create.Foo)\n\tEntity ID: 52\n\tEntity Name: Carriage Contraption\n\tEntity's Exact location: 10.50, 64.00, -3.25\n\tEntity's Block location: World: (10,64,-4)\n\n-- Affected level --\n",
        )
        .unwrap();
        let console: Vec<String> = vec!["[22:00:00] [Server thread/INFO]: Steve issued server command: /summon create:train".into()];
        assert!(looks_crashed(&d, since, 1, &console));
        let r = analyze(&d, since, &console);
        println!("{}", r.lines.join("\n"));
        assert!(r.lines[0].ends_with("CRASH SUSPECT: Create (create)"));
        assert!(r.lines.iter().any(|l| l.contains("Ticking entity") && l.contains("NullPointerException")));
        assert!(r.lines.iter().any(|l| l.contains("create:carriage_contraption") && l.contains("10.50, 64.00, -3.25")));
        assert!(r.lines.iter().any(|l| l.contains("Steve")));
        assert!(fs::read_dir(d.join("logs")).unwrap().count() == 1);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn fabric_console() {
        let d = tmp("fab");
        let since = SystemTime::now();
        let console: Vec<String> = [
            "[22:01:00] [Server thread/INFO]: Alex joined the game",
            "[22:01:05] [Server thread/ERROR]: Encountered an unexpected exception",
            "java.lang.IllegalStateException: boom",
            "\tat net.minecraft.class_3218.method_18765(class_3218.java:10)",
            "\tat net.minecraft.class_3218.handler$zza000$sodium$onTick(class_3218.java:99)",
            "[22:01:05] [Server thread/WARN]: whatever",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert!(looks_crashed(&d, since, 0, &console));
        let r = analyze(&d, since, &console);
        println!("{}", r.lines.join("\n"));
        assert!(r.lines[0].ends_with("sodium"));
        assert!(r.lines.iter().any(|l| l.contains("Alex")));
        assert!(!looks_crashed(&d, since, 0, &["[x] Stopping server".to_string()]));
        let _ = fs::remove_dir_all(&d);
    }
}
