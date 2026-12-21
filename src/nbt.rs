//! NBT binario (level.dat, playerdata) y SNBT (salida de /data get), lo justo para inventarios.

use crate::i18n::tr;
use crate::trf;
use std::io::Read;
use std::path::Path;

#[derive(Clone, Debug)]
pub enum Nbt {
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Nbt>),
    Compound(Vec<(String, Nbt)>),
}

impl Nbt {
    pub fn get(&self, k: &str) -> Option<&Nbt> {
        match self {
            Nbt::Compound(v) => v.iter().find(|(kk, _)| kk == k).map(|(_, x)| x),
            _ => None,
        }
    }
    pub fn num(&self) -> i64 {
        match self {
            Nbt::Int(i) => *i,
            Nbt::Float(f) => *f as i64,
            Nbt::Str(s) => s.parse().unwrap_or(0),
            _ => 0,
        }
    }
    pub fn str(&self) -> String {
        match self {
            Nbt::Str(s) => s.clone(),
            Nbt::Int(i) => i.to_string(),
            Nbt::Float(f) => f.to_string(),
            o => o.text(),
        }
    }
    pub fn list(&self) -> &[Nbt] {
        match self {
            Nbt::List(v) => v,
            _ => &[],
        }
    }
    pub fn text(&self) -> String {
        let mut s = String::new();
        self.write(&mut s);
        s
    }
    fn write(&self, s: &mut String) {
        match self {
            Nbt::Int(i) => s.push_str(&i.to_string()),
            Nbt::Float(f) => s.push_str(&f.to_string()),
            Nbt::Str(x) => {
                s.push('"');
                s.push_str(x);
                s.push('"')
            }
            Nbt::List(v) => {
                s.push('[');
                for (i, x) in v.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    x.write(s);
                }
                s.push(']');
            }
            Nbt::Compound(v) => {
                s.push('{');
                for (i, (k, x)) in v.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    s.push_str(k);
                    s.push_str(": ");
                    x.write(s);
                }
                s.push('}');
            }
        }
    }
}

// ───────────────────────────── binario ─────────────────────────────

pub fn read_file(p: &Path) -> Result<Nbt, String> {
    let raw = std::fs::read(p).map_err(|e| e.to_string())?;
    let data = if raw.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut out).map_err(|e| e.to_string())?;
        out
    } else {
        raw
    };
    let mut r = Bin { d: &data, i: 0 };
    let t = r.u8()?;
    if t != 10 {
        return Err(tr("no es NBT").into());
    }
    r.string()?;
    r.tag(10, 0)
}

struct Bin<'a> {
    d: &'a [u8],
    i: usize,
}

impl Bin<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        if self.i + n > self.d.len() {
            return Err(tr("NBT truncado").into());
        }
        let s = &self.d[self.i..self.i + n];
        self.i += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn i16(&mut self) -> Result<i16, String> {
        Ok(i16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String, String> {
        let n = self.i16()? as u16 as usize;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn tag(&mut self, t: u8, depth: u32) -> Result<Nbt, String> {
        if depth > 512 {
            return Err(tr("NBT demasiado profundo").into());
        }
        Ok(match t {
            1 => Nbt::Int(self.u8()? as i8 as i64),
            2 => Nbt::Int(self.i16()? as i64),
            3 => Nbt::Int(self.i32()? as i64),
            4 => Nbt::Int(self.i64()?),
            5 => Nbt::Float(f32::from_bits(self.i32()? as u32) as f64),
            6 => Nbt::Float(f64::from_bits(self.i64()? as u64)),
            7 => {
                let n = self.i32()?.max(0) as usize;
                Nbt::List(self.take(n)?.iter().map(|b| Nbt::Int(*b as i8 as i64)).collect())
            }
            8 => Nbt::Str(self.string()?),
            9 => {
                let et = self.u8()?;
                let n = self.i32()?.max(0) as usize;
                let mut v = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    v.push(self.tag(et, depth + 1)?);
                }
                Nbt::List(v)
            }
            10 => {
                let mut v = Vec::new();
                loop {
                    let ct = self.u8()?;
                    if ct == 0 {
                        break;
                    }
                    let k = self.string()?;
                    v.push((k, self.tag(ct, depth + 1)?));
                }
                Nbt::Compound(v)
            }
            11 => {
                let n = self.i32()?.max(0) as usize;
                let mut v = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    v.push(Nbt::Int(self.i32()? as i64));
                }
                Nbt::List(v)
            }
            12 => {
                let n = self.i32()?.max(0) as usize;
                let mut v = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    v.push(Nbt::Int(self.i64()?));
                }
                Nbt::List(v)
            }
            _ => return Err(trf!("tipo NBT desconocido {}", t)),
        })
    }
}

// ───────────────────────────── SNBT ─────────────────────────────

pub fn parse_snbt(s: &str) -> Nbt {
    let mut p = Snbt { c: s.chars().collect(), i: 0 };
    p.value()
}

struct Snbt {
    c: Vec<char>,
    i: usize,
}

impl Snbt {
    fn ws(&mut self) {
        while self.i < self.c.len() && self.c[self.i].is_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&self) -> char {
        self.c.get(self.i).copied().unwrap_or('\0')
    }
    fn value(&mut self) -> Nbt {
        self.ws();
        match self.peek() {
            '{' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.ws();
                    if self.peek() == '}' || self.i >= self.c.len() {
                        self.i += 1;
                        break;
                    }
                    let k = self.key();
                    self.ws();
                    if self.peek() == ':' {
                        self.i += 1;
                    }
                    let x = self.value();
                    v.push((k, x));
                    self.ws();
                    if self.peek() == ',' {
                        self.i += 1;
                    }
                }
                Nbt::Compound(v)
            }
            '[' => {
                self.i += 1;
                // [I; 1, 2] / [B; ...] / [L; ...]
                if self.c.get(self.i + 1) == Some(&';') {
                    self.i += 2;
                }
                let mut v = Vec::new();
                loop {
                    self.ws();
                    if self.peek() == ']' || self.i >= self.c.len() {
                        self.i += 1;
                        break;
                    }
                    v.push(self.value());
                    self.ws();
                    if self.peek() == ',' {
                        self.i += 1;
                    }
                }
                Nbt::List(v)
            }
            '"' | '\'' => Nbt::Str(self.quoted()),
            _ => {
                let start = self.i;
                while self.i < self.c.len() && !",}]:".contains(self.c[self.i]) {
                    self.i += 1;
                }
                let t: String = self.c[start..self.i].iter().collect::<String>().trim().to_string();
                number(&t)
            }
        }
    }
    fn key(&mut self) -> String {
        self.ws();
        if matches!(self.peek(), '"' | '\'') {
            return self.quoted();
        }
        let start = self.i;
        while self.i < self.c.len() && self.c[self.i] != ':' && !self.c[self.i].is_whitespace() {
            self.i += 1;
        }
        self.c[start..self.i].iter().collect()
    }
    fn quoted(&mut self) -> String {
        let q = self.peek();
        self.i += 1;
        let mut s = String::new();
        while self.i < self.c.len() && self.c[self.i] != q {
            if self.c[self.i] == '\\' && self.i + 1 < self.c.len() {
                self.i += 1;
            }
            s.push(self.c[self.i]);
            self.i += 1;
        }
        self.i += 1;
        s
    }
}

fn number(t: &str) -> Nbt {
    if t == "true" {
        return Nbt::Int(1);
    }
    if t == "false" {
        return Nbt::Int(0);
    }
    let b = t.trim_end_matches(['b', 'B', 's', 'S', 'l', 'L']);
    if let Ok(i) = b.parse::<i64>() {
        return Nbt::Int(i);
    }
    let f = t.trim_end_matches(['f', 'F', 'd', 'D']);
    if let Ok(x) = f.parse::<f64>() {
        return Nbt::Float(x);
    }
    Nbt::Str(t.to_string())
}

// ───────────────────────────── objetos ─────────────────────────────

#[derive(Clone)]
pub struct Item {
    pub slot: i32,
    pub id: String,
    pub count: i64,
    pub raw: String,
}

impl Item {
    pub fn pretty(&self) -> String {
        let p = self.id.split_once(':').map(|x| x.1).unwrap_or(&self.id);
        p.split('_')
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut c = w.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
    pub fn modid(&self) -> String {
        self.id.split_once(':').map(|x| x.0.to_string()).unwrap_or("minecraft".into())
    }
}

fn item(m: &Nbt, slot: i32) -> Option<Item> {
    let id = m.get("id")?.str();
    let count = m.get("count").or(m.get("Count")).map(|c| c.num()).unwrap_or(1);
    Some(Item { slot, id, count, raw: m.text() })
}

/// Slots: 0-8 barra rápida, 9-35 inventario, 100-103 armadura (botas..casco), -106 mano izquierda.
pub fn items(inv: Option<&Nbt>) -> Vec<Item> {
    inv.map(|i| i.list().iter().filter_map(|m| item(m, m.get("Slot").map(|s| s.num()).unwrap_or(0) as i32)).collect()).unwrap_or_default()
}

/// 1.21.5+: armadura y mano izquierda van en "equipment".
pub fn equipment(eq: Option<&Nbt>, out: &mut Vec<Item>) {
    let Some(eq) = eq else { return };
    for (i, k) in ["feet", "legs", "chest", "head"].iter().enumerate() {
        if let Some(it) = eq.get(k).and_then(|m| item(m, 100 + i as i32)) {
            out.retain(|x| x.slot != it.slot);
            out.push(it);
        }
    }
    if let Some(it) = eq.get("offhand").and_then(|m| item(m, -106)) {
        out.retain(|x| x.slot != -106);
        out.push(it);
    }
}

pub fn from_player_file(p: &Path) -> Result<Vec<Item>, String> {
    let root = read_file(p)?;
    let mut out = items(root.get("Inventory"));
    equipment(root.get("equipment"), &mut out);
    Ok(out)
}
