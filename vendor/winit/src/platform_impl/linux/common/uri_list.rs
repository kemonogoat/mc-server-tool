//! Lectura de `text/uri-list`, el formato con el que los gestores de archivos sueltan archivos (X11 y Wayland).

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

pub const MIME: &str = "text/uri-list";

/// Rutas locales de la lista. Lo que no sea un archivo local que exista se salta sin descartar el resto.
pub fn parse(data: &[u8]) -> Vec<PathBuf> {
    data.split(|b| matches!(b, b'\r' | b'\n' | 0))
        .filter_map(|line| {
            let rest = line.strip_prefix(b"file:")?;
            // file:///ruta, file://equipo/ruta o file:/ruta
            let path = match rest.strip_prefix(b"//") {
                Some(r) => &r[r.iter().position(|b| *b == b'/')?..],
                None => rest,
            };
            PathBuf::from(OsString::from_vec(percent_decode(path))).canonicalize().ok()
        })
        .collect()
}

fn percent_decode(s: &[u8]) -> Vec<u8> {
    let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16)).map(|d| d as u8);
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' {
            if let (Some(a), Some(b)) = (hex(s.get(i + 1)), hex(s.get(i + 2))) {
                out.push(a << 4 | b);
                i += 3;
                continue;
            }
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists() {
        let dir = std::env::temp_dir().canonicalize().unwrap().join("winit uri ñ%");
        std::fs::create_dir_all(&dir).unwrap();
        let enc = dir.to_str().unwrap().replace('%', "%25").replace(' ', "%20").replace('ñ', "%C3%B1");
        let one = vec![dir.clone()];
        assert_eq!(parse(format!("file://{enc}\r\n").as_bytes()), one);
        assert_eq!(parse(format!("file://localhost{enc}\n").as_bytes()), one);
        assert_eq!(parse(format!("file:{enc}").as_bytes()), one);
        // una entrada mala no estropea las demás
        let mixed = format!("# x\r\nhttps://a.b/c\r\nfile:///no/existe\r\nfile://\r\nfile://{enc}\r\n\0");
        assert_eq!(parse(mixed.as_bytes()), one);
        assert!(parse(b"").is_empty());
        std::fs::remove_dir(&dir).unwrap();
    }
}
