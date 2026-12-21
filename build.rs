//! Compila la interfaz y genera los .po de Slint desde i18n/strings.tsv (la misma tabla que usa el código).

use std::fmt::Write as _;

const LANGS: [&str; 7] = ["es", "en", "pt", "de", "ru", "zh", "ja"];

fn po_str(s: &str) -> String {
    // la tabla guarda \n y \t escapados; en .po van igual, solo hay que escapar las comillas
    s.replace('"', "\\\"")
}

fn main() {
    println!("cargo:rerun-if-changed=i18n/strings.tsv");
    println!("cargo:rerun-if-changed=ui");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("tr");
    let table = std::fs::read_to_string("i18n/strings.tsv").expect("i18n/strings.tsv");
    for (col, lang) in LANGS.iter().enumerate().skip(1) {
        let mut po = String::from("msgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\n");
        let mut seen = std::collections::HashSet::new();
        for line in table.lines().skip(1) {
            let cells: Vec<&str> = line.split('\t').collect();
            let (Some(es), Some(tr)) = (cells.first(), cells.get(col)) else { continue };
            if es.is_empty() || tr.is_empty() || !seen.insert(*es) {
                continue;
            }
            let _ = write!(po, "msgid \"{}\"\nmsgstr \"{}\"\n\n", po_str(es), po_str(tr));
        }
        let dir = out.join(lang).join("LC_MESSAGES");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mc-server-tool.po"), po).unwrap();
    }
    let cfg = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .with_bundled_translations(&out)
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", cfg).expect("compilar la interfaz");
}
