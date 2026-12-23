//! Descargar mods, plugins y datapacks de Modrinth o CurseForge, al estilo de Prism Launcher:
//! buscar, marcar varios y confirmar al final. Las dependencias obligatorias se añaden solas.

use crate::i18n::tr;
use crate::trf;
use crate::core::Loader;
use crate::util::*;
use crate::*;
use slint::{Model, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct Hit {
    pub cf: bool,
    pub id: String,
    pub title: String,
    pub author: String,
    pub desc: String,
    pub downloads: i64,
    pub icon_url: String,
    pub client: String,
    pub server: String,
    pub web: String,
}

/// Un filtro de la barra lateral (como en la web de cada sitio).
#[derive(Clone, PartialEq)]
enum FKind {
    Header,
    Cat(String), // slug de Modrinth o id de CurseForge
    Client,
    Server,
    OpenSource,
}

#[derive(Clone)]
struct Filt {
    label: String,
    kind: FKind,
    depth: i32,
    on: bool,
}

/// Categoría tal como la da el sitio: (id, nombre, profundidad, sección).
type Cat = (String, String, i32, String);

#[derive(Default)]
struct State {
    hits: Vec<Hit>,
    picked: Vec<Hit>,
    req: u64,
    /// Hay una página pidiéndose, y ya no quedan más.
    loading: bool,
    end: bool,
    /// Resultados pedidos hasta ahora (la siguiente página empieza ahí).
    offset: usize,
    /// Lo que se buscó: lo escrito después sin pulsar Enter no cuenta para las páginas siguientes.
    asked: Option<(String, bool)>,
    rows: Option<Rc<VecModel<BrowseRow>>>,
    filters: Vec<Filt>,
    /// para qué sitio y tipo están hechos los filtros ("mr:mod", "cf:modpack"…)
    filters_for: String,
    cats: HashMap<String, Vec<Cat>>,
    icons: HashMap<String, slint::SharedPixelBuffer<slint::Rgba8Pixel>>,
}

thread_local! {
    static S: RefCell<State> = RefCell::new(State::default());
}

fn st<R>(f: impl FnOnce(&mut State) -> R) -> R {
    S.with(|s| f(&mut s.borrow_mut()))
}

/// Qué se busca según la página y el servidor.
#[derive(Clone)]
struct Target {
    kind: &'static str, // mod | plugin | datapack | modpack
    loader: &'static str,
    cf_loader: i32,
    mc: String,
}

fn target() -> Option<Target> {
    let mut t = base_target()?;
    if t.kind == "mod" && ui().get_br_tab() == 1 {
        t.kind = "modpack";
    }
    Some(t)
}

fn base_target() -> Option<Target> {
    let dir = cur_dir()?;
    let sv = crate::server::of(&dir);
    let mc = sv.meta().get("mc").cloned().unwrap_or_default();
    let page = with(|s| s.page);
    let l = sv.loader();
    Some(if page == 2 {
        Target { kind: "datapack", loader: "datapack", cf_loader: 0, mc }
    } else if matches!(l, Loader::Paper | Loader::Purpur) {
        Target { kind: "plugin", loader: if l == Loader::Purpur { "purpur" } else { "paper" }, cf_loader: 0, mc }
    } else {
        let (loader, cf) = match l {
            Loader::NeoForge => ("neoforge", 6),
            Loader::Forge => ("forge", 1),
            Loader::Quilt => ("quilt", 5),
            _ => ("fabric", 4), // vanilla se pasa a Fabric al añadir
        };
        Target { kind: "mod", loader, cf_loader: cf, mc }
    })
}

pub fn cf_key() -> String {
    with(|s| s.settings.get("curseforgeKey").cloned().unwrap_or_default())
}

pub fn open() {
    if with(|s| s.page) == 1 && cur_dir().is_some_and(|d| crate::server::of(&d).loader() == Loader::Calcite) {
        info(tr("Mods de Calcite: todavía no hay dónde descargarlos porque el soporte para mods de Calcite aún no está disponible (Calcite solo carga datapacks por ahora). Cuando salga, aparecerán aquí."));
        return;
    }
    let u = ui();
    u.set_br_tab(0);
    let Some(t) = target() else { return };
    let rows = Rc::new(VecModel::<BrowseRow>::default());
    u.set_br_rows(slint::ModelRc::from(rows.clone()));
    st(|s| {
        s.hits.clear();
        s.picked.clear();
        s.rows = Some(rows);
    });
    let what = match t.kind {
        "plugin" => tr("Plugins"),
        "datapack" => tr("Datapacks"),
        _ => tr("Mods"),
    };
    u.set_br_title(s(trf!("Descargar {}  ·  {} {}", what, if t.kind == "datapack" { "Minecraft" } else { t.loader }, t.mc)));
    u.set_br_query(s(""));
    u.set_br_key(s(cf_key()));
    u.set_br_picked(s(""));
    u.set_br_count(0);
    u.set_br_show_tabs(t.kind == "mod");
    u.set_br_sort(0);
    st(|s| s.filters_for.clear());
    u.set_br_open(true);
    u.set_br_grid(with(|s| s.settings.get("browseGrid").is_some_and(|v| v == "true")));
    search();
}

/// Al cerrar el buscador: fuera resultados e imágenes (los iconos quedan guardados para la próxima vez).
pub fn closed() {
    st(|s| {
        s.hits = Vec::new();
        s.picked = Vec::new();
        s.req += 1;
        if let Some(m) = &s.rows {
            m.set_vec(Vec::new());
        }
        s.loading = false;
        if s.icons.len() > 300 {
            s.icons = HashMap::new();
        }
    });
    trim_memory();
}

/// Cambio de pestaña (Mods / Modpacks): se vacía la selección.
pub fn tab_changed() {
    let Some(t) = target() else { return };
    st(|s| s.picked.clear());
    let u = ui();
    u.set_br_count(0);
    u.set_br_picked(s(""));
    let _ = t;
    search();
}

/// Orden de Modrinth: (nombre, índice).
const MR_SORTS: [(&str, &str); 5] = [("Relevancia", "relevance"), ("Más descargados", "downloads"), ("Más seguidos", "follows"), ("Más nuevos", "newest"), ("Actualizados", "updated")];
/// Orden de CurseForge: (nombre, sortField, ascendente).
const CF_SORTS: [(&str, i32, bool); 6] = [("Popularidad", 2, false), ("Actualizados", 3, false), ("Más nuevos", 11, false), ("Más descargados", 6, false), ("Nombre", 4, true), ("Valoración", 12, false)];

/// Nombre en español de una categoría de Modrinth (slug) o de CurseForge (nombre en inglés).
fn cat_name(id: &str) -> String {
    let es = match id.to_lowercase().as_str() {
        "adventure" => "Aventura",
        "cursed" => "Maldito",
        "decoration" | "cosmetic" => "Decoración",
        "economy" => "Economía",
        "equipment" | "armor, tools, and weapons" => "Equipamiento",
        "food" => "Comida",
        "game-mechanics" => "Mecánicas",
        "library" | "api and library" => "Librerías",
        "magic" => "Magia",
        "management" => "Administración",
        "minigame" | "minigames" => "Minijuegos",
        "mobs" => "Mobs",
        "optimization" | "performance" => "Optimización",
        "social" => "Social",
        "storage" => "Almacenamiento",
        "technology" => "Tecnología",
        "transportation" | "player transport" | "item and fluid transport" | "energy, fluid, and item transport" => "Transporte",
        "utility" | "utility & qol" => "Utilidades",
        "worldgen" | "world gen" => "Generación de mundo",
        "challenging" => "Desafío",
        "combat" => "Combate",
        "kitchen-sink" => "Kitchen sink",
        "lightweight" => "Ligeros",
        "multiplayer" => "Multijugador",
        "quests" => "Misiones",
        "high" => "Alto",
        "medium" => "Medio",
        "low" => "Bajo",
        "potato" => "Patata",
        "screenshot" => "Captura",
        "adventure and rpg" => "Aventura y RPG",
        "bug fixes" => "Correcciones",
        "education" => "Educación",
        "map and information" => "Mapa e información",
        "miscellaneous" => "Varios",
        "redstone" => "Redstone",
        "server utility" => "Utilidades de servidor",
        "biomes" => "Biomas",
        "dimensions" => "Dimensiones",
        "ores and resources" => "Minerales y recursos",
        "structures" => "Estructuras",
        "processing" => "Procesado",
        "genetics" => "Genética",
        "automation" => "Automatización",
        "farming" => "Granjas",
        "addons" => "Complementos",
        "admin tools" => "Herramientas de administración",
        "anti-griefing tools" => "Anti-griefing",
        "chat related" => "Chat",
        "developer tools" => "Herramientas de desarrollo",
        "fixes" => "Arreglos",
        "general" => "General",
        "informational" => "Información",
        "mechanics" => "Mecánicas",
        "role playing" => "Rol",
        "teleportation" => "Teletransporte",
        "website administration" => "Administración web",
        "world editing and management" => "Edición de mundos",
        "world generators" => "Generadores de mundo",
        "exploration" => "Exploración",
        "hardcore" => "Hardcore",
        "map based" => "Basados en mapa",
        "mini game" => "Minijuego",
        "sci-fi" => "Ciencia ficción",
        "skyblock" => "Skyblock",
        "small / light" => "Ligeros",
        "tech" => "Tecnología",
        "vanilla+" => "Vanilla+",
        "fabric" => "Fabric",
        "forge" => "Forge",
        "quest" => "Misiones",
        _ => "",
    };
    if es.is_empty() {
        // sin traducción: el nombre del sitio ("game-mechanics" → "Game mechanics")
        let n = id.replace('-', " ");
        let mut c = n.chars();
        return c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    }
    crate::i18n::tr(es).to_string()
}

fn sec_name(h: &str) -> String {
    crate::i18n::tr(match h {
        "features" => "Características",
        "performance impact" => "Impacto en el rendimiento",
        "resolutions" => "Resolución",
        _ => "Categorías",
    })
    .to_string()
}

fn sorts(cf: bool) -> Vec<String> {
    if cf {
        CF_SORTS.iter().map(|x| crate::i18n::tr(x.0).to_string()).collect()
    } else {
        MR_SORTS.iter().map(|x| crate::i18n::tr(x.0).to_string()).collect()
    }
}

/// Construye la barra de filtros para el sitio y el tipo actuales (pide las categorías la primera vez).
fn ensure_filters(t: &Target, cf: bool, key: &str) {
    let want = format!("{}:{}", if cf { "cf" } else { "mr" }, t.kind);
    if st(|s| s.filters_for == want) {
        return;
    }
    let u = ui();
    let sorts = sorts(cf);
    if u.get_br_sorts().row_count() != sorts.len() || u.get_br_sorts().row_data(0).map(|x| x.to_string()) != sorts.first().cloned() {
        u.set_br_sorts(strings(sorts));
        u.set_br_sort(0);
    }
    let cats = st(|s| s.cats.get(&want).cloned());
    let mut f: Vec<Filt> = Vec::new();
    if !cf && t.kind == "mod" {
        f.push(Filt { label: crate::i18n::tr("Entorno").into(), kind: FKind::Header, depth: 0, on: false });
        f.push(Filt { label: crate::i18n::tr("Cliente").into(), kind: FKind::Client, depth: 0, on: false });
        f.push(Filt { label: crate::i18n::tr("Servidor").into(), kind: FKind::Server, depth: 0, on: true });
    }
    match &cats {
        Some(cs) => {
            let mut last = String::from("\u{0}");
            for (id, name, depth, sec) in cs {
                if *sec != last {
                    f.push(Filt { label: sec_name(sec), kind: FKind::Header, depth: 0, on: false });
                    last = sec.clone();
                }
                f.push(Filt { label: name.clone(), kind: FKind::Cat(id.clone()), depth: *depth, on: false });
            }
        }
        None => {
            if !(cf && key.is_empty()) {
                f.push(Filt { label: crate::i18n::tr("Categorías").into(), kind: FKind::Header, depth: 0, on: false });
                f.push(Filt { label: crate::i18n::tr("Cargando…").into(), kind: FKind::Header, depth: 1, on: false });
                fetch_cats(t.clone(), cf, key.to_string(), want.clone());
            }
        }
    }
    if !cf {
        f.push(Filt { label: crate::i18n::tr("Licencia").into(), kind: FKind::Header, depth: 0, on: false });
        f.push(Filt { label: crate::i18n::tr("Código abierto").into(), kind: FKind::OpenSource, depth: 0, on: false });
    }
    // conserva lo marcado si solo llegaron las categorías
    let old = st(|s| if s.filters_for == want || s.filters_for == format!("{want}?") { s.filters.clone() } else { Vec::new() });
    for x in f.iter_mut() {
        if let Some(o) = old.iter().find(|o| o.kind == x.kind && o.kind != FKind::Header) {
            x.on = o.on;
        }
    }
    st(|s| {
        s.filters = f;
        s.filters_for = if cats.is_some() || (cf && key.is_empty()) { want } else { format!("{want}?") };
    });
    show_filters();
}

fn show_filters() {
    let rows: Vec<FilterRow> = st(|s| s.filters.iter().map(|f| FilterRow { text: s_(&f.label), header: f.kind == FKind::Header, on: f.on, depth: f.depth }).collect());
    ui().set_br_filters(slint::ModelRc::new(VecModel::from(rows)));
}

fn s_(x: &str) -> slint::SharedString {
    x.into()
}

fn fetch_cats(t: Target, cf: bool, key: String, want: String) {
    bg(
        move || -> Res<Vec<Cat>> {
            if cf {
                let class = cf_class(&t);
                let j = cf_get(&format!("{CF}/categories?gameId=432&classId={class}"), &key)?;
                let all: Vec<(i64, String, i64)> = j["data"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|c| c["isClass"] != true)
                    .map(|c| (c["id"].as_i64().unwrap_or(0), json_str(&c["name"]), c["parentCategoryId"].as_i64().unwrap_or(0)))
                    .collect();
                let mut top: Vec<&(i64, String, i64)> = all.iter().filter(|c| c.2 == class as i64 || !all.iter().any(|p| p.0 == c.2)).collect();
                top.sort_by_key(|c| c.1.to_lowercase());
                let mut v = Vec::new();
                for p in top {
                    v.push((p.0.to_string(), cat_name(&p.1), 0, String::new()));
                    let mut kids: Vec<&(i64, String, i64)> = all.iter().filter(|c| c.2 == p.0).collect();
                    kids.sort_by_key(|c| c.1.to_lowercase());
                    v.extend(kids.into_iter().map(|c| (c.0.to_string(), cat_name(&c.1), 1, String::new())));
                }
                Ok(v)
            } else {
                let j = get_json(&format!("{MR}/tag/category"))?;
                let kind = if t.kind == "plugin" { "mod" } else { t.kind };
                let order = ["categories", "features", "performance impact", "resolutions"];
                let mut v: Vec<Cat> = j
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|c| json_str(&c["project_type"]) == kind)
                    .map(|c| {
                        let id = json_str(&c["name"]);
                        (id.clone(), cat_name(&id), 0, json_str(&c["header"]))
                    })
                    .collect();
                v.sort_by_key(|c| (order.iter().position(|o| *o == c.3).unwrap_or(9), c.1.to_lowercase()));
                Ok(v)
            }
        },
        move |r| {
            if let Ok(v) = r {
                st(|s| s.cats.insert(want.clone(), v));
                // solo si siguen siendo los filtros a la vista
                if st(|s| s.filters_for == format!("{want}?")) {
                    if let Some(t) = target() {
                        let cf = ui().get_br_source() == 1;
                        ensure_filters(&t, cf, &cf_key());
                    }
                }
            }
        },
    );
}

pub fn filter_toggled(i: i32) {
    let changed = st(|s| match s.filters.get_mut(i as usize) {
        Some(f) if f.kind != FKind::Header => {
            f.on = !f.on;
            true
        }
        _ => false,
    });
    if changed {
        show_filters();
        search();
    }
}

#[derive(Clone)]
struct Filters {
    sort: usize,
    cats: Vec<String>,
    client: bool,
    server: bool,
    open_source: bool,
}

fn filters() -> Filters {
    let u = ui();
    st(|s| {
        let on = |k: &FKind| s.filters.iter().any(|f| f.on && &f.kind == k);
        Filters {
            sort: u.get_br_sort().max(0) as usize,
            cats: s.filters.iter().filter(|f| f.on).filter_map(|f| if let FKind::Cat(c) = &f.kind { Some(c.clone()) } else { None }).collect(),
            client: on(&FKind::Client),
            server: on(&FKind::Server),
            open_source: on(&FKind::OpenSource),
        }
    })
}

pub fn search() {
    let Some(t) = target() else { return };
    let u = ui();
    let q = u.get_br_query().trim().to_string();
    let cf = u.get_br_source() == 1;
    let key = cf_key();
    ensure_filters(&t, cf, &key);
    if cf && key.is_empty() {
        u.set_br_status(s(tr("CurseForge pide una clave gratuita: créala en console.curseforge.com (API keys), pégala abajo y pulsa Guardar.")));
        set_hits(Vec::new());
        return;
    }
    let f = filters();
    u.set_br_status(s(tr("Buscando…")));
    let req = st(|s| {
        s.req += 1;
        s.loading = true;
        s.end = false;
        s.offset = PAGE;
        s.asked = Some((q.clone(), cf));
        s.req
    });
    bg(
        move || if cf { cf_search(&t, &q, &key, &f, 0) } else { mr_search(&t, &q, &f, 0) },
        move |r: Res<Vec<Hit>>| {
            if st(|s| s.req) != req {
                return;
            }
            st(|s| {
                s.loading = false;
                s.end = !matches!(&r, Ok(v) if v.len() >= PAGE);
            });
            match r {
                Ok(v) => {
                    ui().set_br_status(s(if v.is_empty() { tr("Sin resultados para esta versión.") } else { "" }));
                    set_hits(v);
                }
                Err(e) => {
                    ui().set_br_status(s(trf!("Error: {}", e)));
                    set_hits(Vec::new());
                }
            }
        },
    );
}

fn fmt_downloads(n: i64) -> String {
    if n >= 1_000_000 {
        format!("{:.1} M", n as f64 / 1e6)
    } else if n >= 1000 {
        format!("{} k", n / 1000)
    } else {
        n.to_string()
    }
}

/// Resultados por página, en los dos sitios.
const PAGE: usize = 40;
/// Los iconos se guardan a este tamaño (cuadrícula); la lista los usa a la mitad.
const ICON: u32 = 64;
const ICONS_KEPT: usize = 500;

/// Se llega al final de lo que hay: la página siguiente se añade debajo.
pub fn more() {
    let Some(t) = target() else { return };
    let Some((q, cf, from, req)) = st(|s| {
        if s.loading || s.end || s.hits.is_empty() {
            return None;
        }
        let (q, cf) = s.asked.clone()?;
        s.loading = true;
        Some((q, cf, s.offset, s.req))
    }) else {
        return;
    };
    let (key, f) = (cf_key(), filters());
    ui().set_br_status(s(tr("Cargando más…")));
    bg(
        move || if cf { cf_search(&t, &q, &key, &f, from) } else { mr_search(&t, &q, &f, from) },
        move |r: Res<Vec<Hit>>| {
            if st(|s| s.req) != req {
                return;
            }
            st(|s| s.loading = false);
            match r {
                Ok(v) => {
                    ui().set_br_status(s(""));
                    st(|s| {
                        s.end = v.len() < PAGE;
                        s.offset += PAGE;
                    });
                    add_hits(v);
                }
                // al seguir bajando se vuelve a intentar
                Err(e) => ui().set_br_status(s(trf!("Error: {}", e))),
            }
        },
    );
}

fn set_hits(v: Vec<Hit>) {
    st(|s| {
        s.hits.clear();
        if v.is_empty() {
            s.end = true;
        }
    });
    if let Some(m) = st(|s| s.rows.clone()) {
        m.set_vec(Vec::new());
    }
    ui().set_br_y(0.0);
    add_hits(v);
}

/// Añade al final, sin repetir los que cambiaron de página entre una petición y otra.
fn add_hits(v: Vec<Hit>) {
    let (from, new) = st(|s| {
        let mut seen: HashSet<String> = s.hits.iter().map(|h| h.id.clone()).collect();
        let new: Vec<Hit> = v.into_iter().filter(|h| seen.insert(h.id.clone())).collect();
        let from = s.hits.len();
        s.hits.extend(new.iter().cloned());
        (from, new)
    });
    let picked: HashSet<String> = st(|s| s.picked.iter().map(|h| h.id.clone()).collect());
    let rows: Vec<BrowseRow> = new
        .iter()
        .map(|h| BrowseRow {
            title: s(&h.title),
            author: s(if h.author.is_empty() { String::new() } else { trf!("por {}", h.author) }),
            desc: s(h.desc.split_whitespace().collect::<Vec<_>>().join(" ")),
            downloads: s(trf!("{} descargas", fmt_downloads(h.downloads))),
            tag: s(match (h.client.as_str(), h.server.as_str()) {
                (_, "unsupported") => tr("solo cliente"),
                ("unsupported", _) => tr("solo servidor"),
                ("optional", "required") => tr("servidor"),
                _ => "",
            }),
            selected: picked.contains(&h.id),
            ..Default::default()
        })
        .collect();
    if let Some(m) = st(|s| s.rows.clone()) {
        m.extend(rows);
    }
    load_icons(from, new.iter().map(|h| h.icon_url.clone()).collect());
}

/// Cambio entre lista y cuadrícula: se recuerda, y los iconos van a otro tamaño.
pub fn view_changed() {
    let grid = ui().get_br_grid();
    with(|s| s.settings.insert("browseGrid".into(), grid.to_string()));
    save_settings();
    ui().set_br_y(0.0);
    load_icons(0, st(|s| s.hits.iter().map(|h| h.icon_url.clone()).collect()));
}

fn put_icon(m: &VecModel<BrowseRow>, i: usize, px: &slint::SharedPixelBuffer<slint::Rgba8Pixel>) {
    let Some(mut r) = m.row_data(i) else { return };
    r.icon = slint::Image::from_rgba8(if ui().get_br_grid() { px.clone() } else { crate::mods::half_icon(px) });
    r.has_icon = true;
    m.set_row_data(i, r);
}

/// Iconos después, sin bloquear: varios a la vez, cada uno en cuanto llega, y guardados para la próxima búsqueda.
fn load_icons(from: usize, urls: Vec<String>) {
    let req = st(|s| s.req);
    let Some(m) = st(|s| s.rows.clone()) else { return };
    let mut todo: Vec<(usize, String)> = Vec::new();
    for (i, u) in urls.into_iter().enumerate().filter(|(_, u)| !u.is_empty()) {
        match st(|s| s.icons.get(&u).cloned()) {
            Some(px) => put_icon(&m, from + i, &px),
            None => todo.push((from + i, u)),
        }
    }
    if todo.is_empty() {
        return;
    }
    // se sacan por el final: los de arriba, primero
    todo.reverse();
    let todo = std::sync::Arc::new(std::sync::Mutex::new(todo));
    for _ in 0..6 {
        let todo = todo.clone();
        std::thread::spawn(move || loop {
            let Some((i, url)) = todo.lock().unwrap().pop() else { break };
            let Some(px) = get_bytes(&url, 2 << 20).ok().and_then(|b| crate::mods::icon_from_bytes(&b, ICON)) else { continue };
            let _ = slint::invoke_from_event_loop(move || {
                st(|s| {
                    if s.icons.len() > ICONS_KEPT {
                        s.icons.clear();
                    }
                    s.icons.insert(url, px.clone());
                });
                if st(|s| s.req) != req {
                    return;
                }
                if let Some(m) = st(|s| s.rows.clone()) {
                    put_icon(&m, i, &px);
                }
            });
        });
    }
}

/// Clic derecho en un resultado.
pub fn row_menu(i: i32) {
    let Some(h) = st(|s| s.hits.get(i as usize).cloned()) else { return };
    let web = h.web.clone();
    let picked = st(|s| s.picked.iter().any(|p| p.id == h.id));
    menu(vec![
        act(tr("Abrir página"), "link", move || open_url(&web)),
        act(if picked { tr("Quitar de la selección") } else { tr("Elegir") }, "check", move || toggle(i)),
    ]);
}

pub fn toggle(i: i32) {
    let Some(h) = st(|s| s.hits.get(i as usize).cloned()) else { return };
    let on = st(|s| {
        if let Some(k) = s.picked.iter().position(|x| x.id == h.id) {
            s.picked.remove(k);
            false
        } else {
            s.picked.push(h.clone());
            true
        }
    });
    if let Some(m) = st(|s| s.rows.clone()) {
        if let Some(mut r) = m.row_data(i as usize) {
            r.selected = on;
            m.set_row_data(i as usize, r);
        }
    }
    let names: Vec<String> = st(|s| s.picked.iter().map(|h| h.title.clone()).collect());
    let u = ui();
    u.set_br_count(names.len() as i32);
    u.set_br_picked(s(names.join(", ")));
}

pub fn save_key(k: String) {
    with(|s| {
        if k.trim().is_empty() {
            s.settings.remove("curseforgeKey");
        } else {
            s.settings.insert("curseforgeKey".into(), k.trim().to_string());
        }
    });
    save_settings();
    search();
}

// ───────────────────────────── Modrinth ─────────────────────────────

const MR: &str = "https://api.modrinth.com/v2";

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn mr_loaders(t: &Target) -> Vec<&'static str> {
    match (t.kind, t.loader) {
        ("plugin", _) => vec!["paper", "purpur", "spigot", "bukkit"],
        ("datapack", _) => vec!["datapack"],
        (_, "quilt") => vec!["quilt", "fabric"],
        (_, l) => vec![l],
    }
}

fn mr_search(t: &Target, q: &str, f: &Filters, from: usize) -> Res<Vec<Hit>> {
    let mut facets: Vec<Vec<String>> = vec![vec![format!("project_type:{}", t.kind)], vec![format!("versions:{}", t.mc)]];
    if t.kind != "datapack" {
        facets.push(mr_loaders(t).iter().map(|l| format!("categories:{l}")).collect());
    }
    for c in &f.cats {
        facets.push(vec![format!("categories:{c}")]);
    }
    if f.server && t.kind == "mod" {
        facets.push(vec!["server_side:required".into(), "server_side:optional".into()]);
    }
    if f.client && t.kind == "mod" {
        facets.push(vec!["client_side:required".into(), "client_side:optional".into()]);
    }
    if f.open_source {
        facets.push(vec!["open_source:true".into()]);
    }
    let url = format!(
        "{MR}/search?query={}&limit={PAGE}&offset={from}&index={}&facets={}",
        enc(q),
        if q.is_empty() && f.sort == 0 { "downloads" } else { MR_SORTS[f.sort.min(MR_SORTS.len() - 1)].1 },
        enc(&serde_json::to_string(&facets).unwrap_or_default())
    );
    let j = get_json(&url)?;
    Ok(j["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|h| Hit {
            cf: false,
            id: json_str(&h["project_id"]),
            title: json_str(&h["title"]),
            author: json_str(&h["author"]),
            desc: json_str(&h["description"]),
            downloads: h["downloads"].as_i64().unwrap_or(0),
            icon_url: json_str(&h["icon_url"]),
            client: json_str(&h["client_side"]),
            server: json_str(&h["server_side"]),
            web: format!("https://modrinth.com/{}/{}", Some(json_str(&h["project_type"])).filter(|x| !x.is_empty()).unwrap_or_else(|| "project".into()), json_str(&h["slug"])),
        })
        .collect())
}

/// Archivo a bajar: (url, nombre, sha1, dependencias obligatorias como ids).
fn mr_resolve(t: &Target, id: &str) -> Res<(String, String, String, Vec<String>)> {
    let loaders = serde_json::to_string(&mr_loaders(t)).unwrap_or_default();
    let url = format!("{MR}/project/{id}/version?loaders={}&game_versions={}", enc(&loaders), enc(&format!(r#"["{}"]"#, t.mc)));
    let vs = get_json(&url)?;
    let arr = vs.as_array().cloned().unwrap_or_default();
    let v = arr.iter().find(|v| v["version_type"] == "release").or(arr.first()).ok_or(trf!("no hay versión para {} {}", t.loader, t.mc))?;
    let files = v["files"].as_array().cloned().unwrap_or_default();
    let f = files
        .iter()
        .find(|f| f["primary"] == true && (t.kind != "modpack" || json_str(&f["filename"]).ends_with(".mrpack")))
        .or(files.iter().find(|f| t.kind != "modpack" || json_str(&f["filename"]).ends_with(".mrpack")))
        .ok_or(tr("la versión no tiene archivos"))?;
    let deps = v["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["dependency_type"] == "required")
        .map(|d| json_str(&d["project_id"]))
        .filter(|p| !p.is_empty())
        .collect();
    Ok((json_str(&f["url"]), json_str(&f["filename"]), json_str(&f["hashes"]["sha1"]), deps))
}

// ───────────────────────────── CurseForge (API oficial, con tu clave) ─────────────────────────────

const CF: &str = "https://api.curseforge.com/v1";

fn cf_class(t: &Target) -> i32 {
    match t.kind {
        "plugin" => 5,
        "datapack" => 6945,
        "modpack" => 4471,
        _ => 6,
    }
}

fn cf_get(url: &str, key: &str) -> Res<serde_json::Value> {
    get_json_h(url, &[("x-api-key", key), ("Accept", "application/json")]).map_err(|e| if e.contains("403") { tr("la clave de CurseForge no es válida").into() } else { e })
}

fn cf_search(t: &Target, q: &str, key: &str, f: &Filters, from: usize) -> Res<Vec<Hit>> {
    let (_, sort, asc) = CF_SORTS[f.sort.min(CF_SORTS.len() - 1)];
    let mut url = format!("{CF}/mods/search?gameId=432&classId={}&searchFilter={}&gameVersion={}&sortField={sort}&sortOrder={}&pageSize={PAGE}&index={from}", cf_class(t), enc(q), enc(&t.mc), if asc { "asc" } else { "desc" });
    if !f.cats.is_empty() {
        url.push_str(&format!("&categoryIds={}", enc(&format!("[{}]", f.cats.iter().take(10).cloned().collect::<Vec<_>>().join(",")))));
    }
    if t.cf_loader > 0 {
        url.push_str(&format!("&modLoaderType={}", t.cf_loader));
    }
    let j = cf_get(&url, key)?;
    Ok(j["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| Hit {
            cf: true,
            id: m["id"].as_i64().unwrap_or(0).to_string(),
            title: json_str(&m["name"]),
            author: m["authors"].as_array().and_then(|a| a.first()).map(|a| json_str(&a["name"])).unwrap_or_default(),
            desc: json_str(&m["summary"]),
            downloads: m["downloadCount"].as_f64().unwrap_or(0.0) as i64,
            icon_url: json_str(&m["logo"]["thumbnailUrl"]),
            client: String::new(),
            server: String::new(),
            web: json_str(&m["links"]["websiteUrl"]),
        })
        .collect())
}

/// (url o vacío si el autor no deja descargar desde otras apps, nombre, página de descarga, dependencias).
fn cf_resolve(t: &Target, id: &str, key: &str) -> Res<(String, String, String, Vec<String>)> {
    let mut url = format!("{CF}/mods/{id}/files?gameVersion={}&pageSize=20", enc(&t.mc));
    if t.cf_loader > 0 && t.kind == "mod" {
        url.push_str(&format!("&modLoaderType={}", t.cf_loader));
    }
    let j = cf_get(&url, key)?;
    let files = j["data"].as_array().cloned().unwrap_or_default();
    let f = files.iter().find(|f| f["releaseType"] == 1).or(files.first()).ok_or(trf!("no hay archivo para {} {}", t.loader, t.mc))?;
    let fid = f["id"].as_i64().unwrap_or(0);
    let web = json_str(&cf_get(&format!("{CF}/mods/{id}"), key)?["data"]["links"]["websiteUrl"]);
    let deps = f["dependencies"].as_array().into_iter().flatten().filter(|d| d["relationType"] == 3).map(|d| d["modId"].as_i64().unwrap_or(0).to_string()).collect();
    Ok((json_str(&f["downloadUrl"]), json_str(&f["fileName"]), format!("{web}/download/{fid}"), deps))
}

// ───────────────────────────── confirmar ─────────────────────────────

/// Un archivo que el usuario baja a mano (CurseForge con descargas de terceros desactivadas).
#[derive(Clone)]
struct Manual {
    name: String,
    link: String,
}

pub fn confirm() {
    let picked = st(|s| s.picked.clone());
    if picked.is_empty() {
        return;
    }
    let Some(t) = target() else { return };
    let Some(dir) = cur_dir() else { return };
    ui().set_br_open(false);
    let key = cf_key();
    let dl_dir = dir.join(".mcst-downloads");
    let manual: std::sync::Arc<std::sync::Mutex<Vec<Manual>>> = Default::default();
    let manual2 = manual.clone();
    let dir2 = dir.clone();
    let t2 = t.clone();
    task(
        &trf!("Descargando {} elemento(s)", picked.len()),
        move || {
            let _ = std::fs::create_dir_all(&dl_dir);
            let mods_dir = dir2.join(if t2.kind == "plugin" { "plugins" } else { "mods" });
            let mut have: HashSet<String> = if t2.kind == "mod" { crate::pack::installed_projects(&mods_dir) } else { HashSet::new() };
            let mut queue: Vec<(bool, String, String)> = picked.iter().map(|h| (h.cf, h.id.clone(), h.title.clone())).collect();
            let mut done: HashSet<String> = HashSet::new();
            let mut files: Vec<(PathBuf, String)> = Vec::new();
            let mut fails: Vec<String> = Vec::new();
            while let Some((cf, id, title)) = queue.pop() {
                if !done.insert(format!("{cf}{id}")) {
                    continue;
                }
                progress(&trf!("Buscando {}", title), done.len() as u64, (done.len() + queue.len()) as i64);
                let r = if cf { cf_resolve(&t2, &id, &key) } else { mr_resolve(&t2, &id).map(|(u, n, _sha, d)| (u, n, String::new(), d)) };
                match r {
                    Ok((url, name, link, deps)) => {
                        for d in deps {
                            if !have.contains(&d) {
                                queue.push((cf, d.clone(), trf!("dependencia de {}", title)));
                            }
                        }
                        have.insert(id.clone());
                        if url.is_empty() {
                            manual2.lock().unwrap().push(Manual { name, link });
                            continue;
                        }
                        let to = dl_dir.join(&name);
                        match download(&url, &to, &name) {
                            Ok(()) => files.push((to, url)),
                            Err(e) => fails.push(format!("{title}: {e}")),
                        }
                    }
                    Err(e) => fails.push(format!("{title}: {e}")),
                }
            }
            let paths: Vec<PathBuf> = files.iter().map(|f| f.0.clone()).collect();
            let mut rep = if t2.kind == "datapack" {
                let dest = dir2.join(crate::core::level_name(&dir2)).join("datapacks");
                crate::pack::import_datapacks(&dest, paths)?
            } else {
                crate::pack::import(&dir2, paths, t2.kind == "plugin")?
            };
            for (p, url) in &files {
                if t2.kind == "mod" || t2.kind == "plugin" {
                    crate::pack::record_source(&mods_dir, &crate::pack::plain_name(p), url);
                }
                let _ = std::fs::remove_file(p);
            }
            rep.failed.extend(fails);
            let m = manual2.lock().unwrap().len();
            if m > 0 {
                rep.warn.push(trf!("{} de CurseForge no dejan descargar desde otras apps: ahora se abren sus enlaces de descarga; en cuanto el archivo llegue a tu carpeta de Descargas, la app lo añade sola.", m));
            }
            Ok(rep.text(t2.kind == "plugin"))
        },
        move |ok| {
            crate::pages::load_files(false);
            if ok {
                info(&last_msg());
            }
            let m = manual.lock().unwrap().clone();
            if !m.is_empty() {
                for x in &m {
                    open_url(&x.link);
                }
                watch_downloads(dir, m);
            }
        },
    );
}

pub fn downloads_dir() -> PathBuf {
    if let Ok(o) = std::process::Command::new("xdg-user-dir").arg("DOWNLOAD").output() {
        let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if !p.is_empty() && Path::new(&p).is_dir() {
            return PathBuf::from(p);
        }
    }
    for n in ["Downloads", "Descargas"] {
        let p = home().join(n);
        if p.is_dir() {
            return p;
        }
    }
    home().join("Downloads")
}

/// Espera a que los archivos bajados a mano aparezcan en Descargas y los añade.
fn watch_downloads(dir: PathBuf, files: Vec<Manual>) {
    let dl = downloads_dir();
    bg(
        move || {
            let mut found = Vec::new();
            let mut left: Vec<Manual> = files;
            let t = Instant::now();
            while !left.is_empty() && t.elapsed() < Duration::from_secs(20 * 60) {
                left.retain(|m| {
                    let p = dl.join(&m.name);
                    // terminado: existe y no hay .part/.crdownload al lado
                    let busy = dl.join(format!("{}.part", m.name)).exists() || dl.join(format!("{}.crdownload", m.name)).exists();
                    if p.is_file() && !busy {
                        found.push(p);
                        false
                    } else {
                        true
                    }
                });
                std::thread::sleep(Duration::from_secs(2));
            }
            (found, left.into_iter().map(|m| m.name).collect::<Vec<_>>())
        },
        move |(found, left): (Vec<PathBuf>, Vec<String>)| {
            if !found.is_empty() {
                let d = dir.clone();
                task(
                    tr("Añadiendo lo descargado"),
                    move || {
                        let r = crate::pack::import(&d, found.clone(), false)?;
                        for p in &found {
                            let _ = std::fs::remove_file(p);
                        }
                        Ok(r.text(false))
                    },
                    |ok| {
                        crate::pages::load_files(false);
                        if ok {
                            info(&last_msg());
                        }
                    },
                );
            }
            if !left.is_empty() {
                error(&trf!("No llegaron a Descargas en 20 minutos: {}", left.join(", ")));
            }
        },
    );
}
