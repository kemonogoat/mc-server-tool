//! Traducciones. El texto original está en español; el idioma sale de la configuración del sistema
//! (o de MCST_LANG). La tabla `i18n/strings.tsv` sirve a la vez para la interfaz (Slint) y para el código.
//! Solo se carga la columna del idioma elegido, y sin copiar el texto: se queda donde está en el binario.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Columnas de la tabla, en orden.
pub const LANGS: [&str; 7] = ["es", "en", "pt", "de", "ru", "zh", "ja"];

static TABLE: &str = include_str!("../i18n/strings.tsv");
static LANG: OnceLock<&'static str> = OnceLock::new();
static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();

/// Idioma de la app: el del sistema si está traducido; si no, inglés.
pub fn lang() -> &'static str {
    LANG.get_or_init(|| {
        let want = std::env::var("MCST_LANG").ok().filter(|l| !l.is_empty()).or_else(sys_locale::get_locale).unwrap_or_default().to_lowercase();
        let base = want.split(['-', '_', '.', '@']).next().unwrap_or("");
        LANGS.iter().copied().find(|l| *l == base).unwrap_or(if want.is_empty() { "es" } else { "en" })
    })
}

fn unescape(s: &'static str) -> &'static str {
    if !s.contains('\\') {
        return s;
    }
    Box::leak(s.replace("\\n", "\n").replace("\\t", "\t").replace("\\\\", "\\").into_boxed_str())
}

fn map() -> &'static HashMap<&'static str, &'static str> {
    MAP.get_or_init(|| {
        let col = LANGS.iter().position(|l| *l == lang()).unwrap_or(0);
        let mut m = HashMap::new();
        if col == 0 {
            return m;
        }
        for line in TABLE.lines().skip(1) {
            let mut it = line.split('\t');
            let (Some(es), Some(tr)) = (it.next(), it.nth(col - 1)) else { continue };
            if !es.is_empty() && !tr.is_empty() {
                m.insert(unescape(es), unescape(tr));
            }
        }
        m
    })
}

/// Texto traducido (o el original si falta).
pub fn tr(s: &'static str) -> &'static str {
    map().get(s).copied().unwrap_or(s)
}

/// Rellena `{}` (en orden) y `{0}`, `{1}`… en un texto traducido.
pub fn fill(tpl: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(tpl.len() + 16);
    let mut next = 0;
    let mut rest = tpl;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(j) = after.find('}') {
            let inner = &after[..j];
            if inner.is_empty() {
                out.push_str(args.get(next).map(|s| s.as_str()).unwrap_or(""));
                next += 1;
                rest = &after[j + 1..];
                continue;
            }
            if let Ok(n) = inner.parse::<usize>() {
                out.push_str(args.get(n).map(|s| s.as_str()).unwrap_or(""));
                rest = &after[j + 1..];
                continue;
            }
        }
        out.push('{');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `trf!("Descargando {} de {}", a, b)`: traduce la plantilla y la rellena.
#[macro_export]
macro_rules! trf {
    ($s:literal $(, $a:expr)* $(,)?) => {
        $crate::i18n::fill($crate::i18n::tr($s), &[$(($a).to_string()),*])
    };
}
