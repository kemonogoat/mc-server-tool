//! Iconos de servidores: el grande de la app (mc-server-tool-icon.png) y el server-icon.png de 64 px de Minecraft.

use crate::i18n::tr;
use crate::util::*;
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::fs;
use std::path::{Path, PathBuf};

pub const SERVER_ICON: &str = "mc-server-tool-icon.png";
const OLD_ICON: &str = "serversetup-icon.png";

pub const PALETTE: [u32; 8] = [0x2ea043, 0x1f6feb, 0x8957e5, 0xd29922, 0xdb6d28, 0xbf4b8a, 0x0e8a7e, 0xcf3a3a];

pub fn icon_file(dir: &Path) -> Option<PathBuf> {
    let f = dir.join(SERVER_ICON);
    let old = dir.join(OLD_ICON);
    if !f.exists() && old.exists() {
        let _ = fs::rename(&old, &f);
    }
    if f.is_file() {
        return Some(f);
    }
    let mc = dir.join("server-icon.png");
    // el generado por nosotros no se usa en la app: ahí se dibuja con texto suave
    (mc.is_file() && !icon_is_generated(dir)).then_some(mc)
}

/// Icono del servidor ya escalado (None: se dibuja uno con sus iniciales).
pub fn server_icon(dir: &Path, size: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let f = icon_file(dir)?;
    crate::mods::icon_from_bytes(&fs::read(f).ok()?, size)
}

pub fn set_server_icon(dir: &Path, src: &Path) -> Res<()> {
    let img = image::open(src).ctx(tr("formato de imagen no soportado"))?;
    let sq = square(img);
    sq.resize_exact(256, 256, image::imageops::FilterType::Lanczos3).save(dir.join(SERVER_ICON)).ctx(tr("no pude guardar el icono"))?;
    sq.resize_exact(64, 64, image::imageops::FilterType::Lanczos3).save(dir.join("server-icon.png")).ctx(tr("no pude guardar server-icon.png"))?;
    let mut m = crate::core::load_meta(dir);
    if m.remove("iconGenerated").is_some() {
        let _ = crate::core::save_meta(dir, &m);
    }
    Ok(())
}

fn square(img: image::DynamicImage) -> image::DynamicImage {
    let (w, h) = (img.width(), img.height());
    let s = w.min(h);
    img.crop_imm((w - s) / 2, (h - s) / 2, s, s)
}

/// Color e iniciales del icono generado.
pub fn generated(name: &str) -> (u32, String) {
    let n = if name.trim().is_empty() { "?" } else { name.trim() };
    let words: Vec<&str> = n.split_whitespace().collect();
    let initials: String = if words.len() > 1 {
        words[0].chars().take(1).chain(words[1].chars().take(1)).collect()
    } else {
        n.chars().take(2).collect()
    };
    // mismo hash que String.hashCode de Java, para que los colores no cambien
    let h = n.to_lowercase().encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32));
    (PALETTE[h.rem_euclid(PALETTE.len() as i32) as usize], initials.to_uppercase())
}

// Fuente 5x7 para el server-icon.png generado (estilo pixel, como Minecraft).
const FONT: [(char, [u8; 7]); 37] = [
    ('A', [14, 17, 17, 31, 17, 17, 17]), ('B', [30, 17, 17, 30, 17, 17, 30]), ('C', [14, 17, 16, 16, 16, 17, 14]),
    ('D', [30, 17, 17, 17, 17, 17, 30]), ('E', [31, 16, 16, 30, 16, 16, 31]), ('F', [31, 16, 16, 30, 16, 16, 16]),
    ('G', [14, 17, 16, 23, 17, 17, 15]), ('H', [17, 17, 17, 31, 17, 17, 17]), ('I', [14, 4, 4, 4, 4, 4, 14]),
    ('J', [7, 2, 2, 2, 2, 18, 12]), ('K', [17, 18, 20, 24, 20, 18, 17]), ('L', [16, 16, 16, 16, 16, 16, 31]),
    ('M', [17, 27, 21, 21, 17, 17, 17]), ('N', [17, 17, 25, 21, 19, 17, 17]), ('O', [14, 17, 17, 17, 17, 17, 14]),
    ('P', [30, 17, 17, 30, 16, 16, 16]), ('Q', [14, 17, 17, 17, 21, 18, 13]), ('R', [30, 17, 17, 30, 20, 18, 17]),
    ('S', [15, 16, 16, 14, 1, 1, 30]), ('T', [31, 4, 4, 4, 4, 4, 4]), ('U', [17, 17, 17, 17, 17, 17, 14]),
    ('V', [17, 17, 17, 17, 17, 10, 4]), ('W', [17, 17, 17, 21, 21, 21, 10]), ('X', [17, 17, 10, 4, 10, 17, 17]),
    ('Y', [17, 17, 10, 4, 4, 4, 4]), ('Z', [31, 1, 2, 4, 8, 16, 31]), ('0', [14, 17, 19, 21, 25, 17, 14]),
    ('1', [4, 12, 4, 4, 4, 4, 14]), ('2', [14, 17, 1, 2, 4, 8, 31]), ('3', [30, 1, 1, 14, 1, 1, 30]),
    ('4', [2, 6, 10, 18, 31, 2, 2]), ('5', [31, 16, 30, 1, 1, 17, 14]), ('6', [6, 8, 16, 30, 17, 17, 14]),
    ('7', [31, 1, 2, 4, 8, 8, 8]), ('8', [14, 17, 17, 14, 17, 17, 14]), ('9', [14, 17, 17, 15, 1, 2, 12]),
    ('?', [14, 17, 1, 2, 4, 0, 4]),
];

/// server-icon.png de 64 px con el color y las iniciales del servidor, si no tiene icono propio.
pub fn write_generated(dir: &Path, name: &str) {
    let (c, ini) = generated(name);
    let (r, g, b) = ((c >> 16) as u8, (c >> 8) as u8, c as u8);
    let mut img = image::RgbaImage::new(64, 64);
    for (x, y, p) in img.enumerate_pixels_mut() {
        // cuadrado con esquinas recortadas, un poco más claro arriba
        let corner = (x < 3 || x > 60) && (y < 3 || y > 60);
        if corner {
            continue;
        }
        let k = if y < 32 { 18 } else { 0 };
        *p = image::Rgba([r.saturating_add(k), g.saturating_add(k), b.saturating_add(k), 255]);
    }
    let glyphs: Vec<[u8; 7]> = ini.chars().take(2).map(|ch| FONT.iter().find(|(f, _)| *f == ch).map(|x| x.1).unwrap_or(FONT[36].1)).collect();
    let scale = 4u32;
    let w = glyphs.len() as u32 * 5 * scale + (glyphs.len() as u32 - 1) * scale;
    let (x0, y0) = ((64 - w) / 2, (64 - 7 * scale) / 2);
    for (i, gl) in glyphs.iter().enumerate() {
        let gx = x0 + i as u32 * 6 * scale;
        for (row, bits) in gl.iter().enumerate() {
            for col in 0..5u32 {
                if bits & (1 << (4 - col)) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            img.put_pixel(gx + col * scale + dx, y0 + row as u32 * scale + dy, image::Rgba([255, 255, 255, 255]));
                        }
                    }
                }
            }
        }
    }
    if img.save(dir.join("server-icon.png")).is_ok() {
        let mut m = crate::core::load_meta(dir);
        m.insert("iconGenerated".into(), "true".into());
        let _ = crate::core::save_meta(dir, &m);
    }
}

pub fn icon_is_generated(dir: &Path) -> bool {
    crate::core::load_meta(dir).get("iconGenerated").is_some_and(|v| v == "true")
}
