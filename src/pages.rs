//! Las páginas del servidor elegido: consola, mods/plugins, datapacks, mundos, configs, miembros y ajustes.

use crate::i18n::tr;
use crate::trf;
use crate::core::{self, Gc, JavaChoice, Loader};
use crate::server::{self, State as SState};
use crate::util::*;
use crate::*;
use slint::{Model, ModelRc, VecModel};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub struct Pages {
    // consola
    con: Rc<VecModel<ConLine>>,
    con_dir: Option<PathBuf>,
    con_emitted: u64,
    con_last: u32,
    con_follow: bool,
    con_sel: Sel,
    // mods / plugins / datapacks
    files: Rc<VecModel<FileRow>>,
    file_items: Vec<Option<(PathBuf, bool)>>, // None = cabecera
    files_sel: Sel,
    files_req: u64,
    drops: Vec<PathBuf>,
    // mundos
    worlds: Rc<VecModel<WorldRow>>,
    world_items: Vec<WItem>,
    worlds_sel: Sel,
    tree: Rc<VecModel<TreeRow>>,
    tree_items: Vec<Node>,
    tree_sel: Sel,
    tree_world: String,
    names: std::collections::HashMap<String, String>,
    nw_types: Vec<(String, String, String)>,
    // configs
    cf_files: Vec<PathBuf>,
    cf_dirty: bool,
    // miembros
    members: Rc<VecModel<MemberRow>>,
    member_items: Vec<Member>,
    members_sel: Sel,
    members_sig: String,
    // ajustes
    st_javas: Vec<JavaChoice>,
    st_numeric: (bool, bool),
    st_orig: (usize, i32, i32),
    // inventario
    inv: Vec<Vec<Option<crate::nbt::Item>>>,
}

impl Default for Pages {
    fn default() -> Self {
        Pages {
            con: Rc::new(VecModel::default()),
            con_dir: None,
            con_emitted: 0,
            con_last: 0,
            con_follow: true,
            con_sel: Sel::default(),
            files: Rc::new(VecModel::default()),
            file_items: Vec::new(),
            files_sel: Sel::default(),
            files_req: 0,
            drops: Vec::new(),
            worlds: Rc::new(VecModel::default()),
            world_items: Vec::new(),
            worlds_sel: Sel::default(),
            tree: Rc::new(VecModel::default()),
            tree_items: Vec::new(),
            tree_sel: Sel::default(),
            tree_world: String::new(),
            names: Default::default(),
            nw_types: Vec::new(),
            cf_files: Vec::new(),
            cf_dirty: false,
            members: Rc::new(VecModel::default()),
            member_items: Vec::new(),
            members_sel: Sel::default(),
            members_sig: String::new(),
            st_javas: Vec::new(),
            st_numeric: (false, false),
            st_orig: (0, 0, 0),
            inv: Vec::new(),
        }
    }
}

// ───────────────────────────── selección (clic, Ctrl, Shift y arrastrar) ─────────────────────────────

#[derive(Default)]
pub struct Sel {
    pub on: Vec<bool>,
    anchor: usize,
    base: Vec<bool>,
}

impl Sel {
    fn reset(&mut self, n: usize) {
        self.on = vec![false; n];
        self.base.clear();
        self.anchor = 0;
    }
    fn press(&mut self, i: usize, ctrl: bool, shift: bool, ok: &dyn Fn(usize) -> bool) {
        let n = self.on.len();
        if i >= n || !ok(i) {
            return;
        }
        if shift {
            let (a, b) = (self.anchor.min(i), self.anchor.max(i));
            if !ctrl {
                self.on.iter_mut().for_each(|x| *x = false);
            }
            for k in a..=b {
                self.on[k] = ok(k);
            }
            self.base = self.on.clone();
            return;
        }
        if ctrl {
            self.on[i] = !self.on[i];
        } else {
            self.on.iter_mut().for_each(|x| *x = false);
            self.on[i] = true;
        }
        self.anchor = i;
        self.base = self.on.clone();
        if ctrl {
            self.base[i] = false;
        } else {
            self.base.iter_mut().for_each(|x| *x = false);
        }
    }
    /// Arrastrando con el botón pulsado: del ancla hasta `i`.
    fn drag(&mut self, i: i32, ok: &dyn Fn(usize) -> bool) {
        let n = self.on.len();
        if n == 0 {
            return;
        }
        let i = (i.max(0) as usize).min(n - 1);
        let (a, b) = (self.anchor.min(i), self.anchor.max(i));
        for k in 0..n {
            let base = self.base.get(k).copied().unwrap_or(false);
            self.on[k] = base || (k >= a && k <= b && ok(k));
        }
    }
    pub fn picked(&self) -> Vec<usize> {
        self.on.iter().enumerate().filter(|(_, b)| **b).map(|(i, _)| i).collect()
    }
}

fn sync<T: Clone + 'static>(m: &VecModel<T>, sel: &[bool], get: fn(&mut T) -> &mut bool) {
    for i in 0..m.row_count() {
        if let Some(mut r) = m.row_data(i) {
            let want = sel.get(i).copied().unwrap_or(false);
            if *get(&mut r) != want {
                *get(&mut r) = want;
                m.set_row_data(i, r);
            }
        }
    }
}

// ───────────────────────────── navegación ─────────────────────────────

pub fn init(u: &AppWindow) {
    let (con, files, worlds, tree, members) = with(|st| (st.p.con.clone(), st.p.files.clone(), st.p.worlds.clone(), st.p.tree.clone(), st.p.members.clone()));
    u.set_con_lines(ModelRc::from(con));
    u.set_files(ModelRc::from(files));
    u.set_worlds(ModelRc::from(worlds));
    u.set_tree(ModelRc::from(tree));
    u.set_members(ModelRc::from(members));

    u.on_page_changed(|p| {
        if with(|st| st.page == 4 && st.p.cf_dirty) && p != 4 {
            dialog(tr("Cambios sin guardar"), tr("Hay cambios sin guardar en la config abierta."), &[tr("Guardar"), tr("Descartar"), tr("Cancelar")], 1, None, move |r, _| {
                if r == 0 {
                    cf_save();
                }
                if r == 0 || r == 1 {
                    with(|st| st.p.cf_dirty = false);
                    show(p, false);
                }
            });
            return;
        }
        show(p, false)
    });

    // consola
    u.on_con_send(|t| {
        let t = t.trim().trim_start_matches('/').to_string();
        if t.is_empty() {
            return;
        }
        if let Some(sv) = cur_server() {
            sv.send(&t, true);
        }
        ui().set_con_cmd(s(""));
        with(|st| st.p.con_follow = true);
    });
    u.on_con_copy(|| {
        let text = with(|st| {
            let picked = st.p.con_sel.picked();
            let rows: Vec<String> = if picked.is_empty() {
                st.p.con.iter().map(|l| l.text.to_string()).collect()
            } else {
                picked.iter().filter_map(|i| st.p.con.row_data(*i)).map(|l| l.text.to_string()).collect()
            };
            rows.join("\n")
        });
        copy_clipboard(&text);
    });
    u.on_con_clear(|| {
        if let Some(sv) = cur_server() {
            sv.clear_console();
        }
        with(|st| {
            st.p.con.set_vec(Vec::new());
            st.p.con_sel.reset(0);
        });
    });
    u.on_con_logs(open_logs);
    u.on_lg_pick(|i| pick_log(i as usize));
    u.on_lg_folder(|| {
        if let Some(d) = cur_dir() {
            open_path(&d.join("logs"));
        }
    });
    u.on_con_save_world(|| {
        if let Some(sv) = cur_server() {
            sv.send("save-all flush", true);
        }
    });
    u.on_con_scrolled(|y, h, vis| {
        with(|st| st.p.con_follow = -y + vis >= h - 24.0);
    });
    u.on_con_press(|i, c, sh| {
        with(|st| {
            st.p.con_sel.press(i as usize, c, sh, &|_| true);
            sync(&st.p.con, &st.p.con_sel.on, |r| &mut r.selected);
        })
    });
    u.on_con_drag(|i| {
        with(|st| {
            st.p.con_sel.drag(i, &|_| true);
            sync(&st.p.con, &st.p.con_sel.on, |r| &mut r.selected);
        })
    });

    // archivos
    u.on_files_search(|_| load_files(false));
    u.on_files_add(files_add);
    u.on_files_optimize(files_optimize);
    u.on_files_banner_clicked(|| {
        let Some(dir) = cur_dir() else { return };
        let mc = server::of(&dir).meta().get("mc").cloned().unwrap_or_default();
        confirm(&trf!("¿Pasar el servidor a Fabric {}? El mundo no cambia.", mc), tr("Pasar a Fabric"), move || {
            task(
                tr("Pasando a Fabric"),
                move || core::to_fabric(&dir).map(|_| tr("Listo: ya puedes añadir mods de servidor").to_string()),
                |_| {
                    crate::update_header();
                    load_files(false);
                },
            );
        });
    });
    u.on_files_export_pack(|| {
        let Some(sv) = cur_server() else { return };
        let (dir, name) = (sv.dir.clone(), sv.name());
        dialog(
            tr("Exportar pack para clientes"),
            tr("Instancia: lista para importar, con su versión de Minecraft, su loader y los mods. Sale un archivo por launcher: -prism.zip (ya con los argumentos de Java puestos), .mrpack para Modrinth y -curseforge.zip. Esos dos no admiten argumentos: están en -java.txt para pegarlos. La RAM la elige cada jugador.\n\nSolo mods: un zip para descomprimir en una instancia que ya tengas."),
            &[tr("Instancia"), tr("Solo mods"), tr("Cancelar")],
            -1,
            None,
            move |b, _| {
                if b != 0 && b != 1 {
                    return;
                }
                task(
                    tr("Pack para clientes"),
                    move || {
                        let v = if b == 0 { crate::pack::export_instance(&dir, &name)? } else { vec![crate::pack::export_client_pack(&dir, &name)?] };
                        Ok(trf!("Listo: {}", v.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n")))
                    },
                    |ok| {
                        if ok {
                            if let Some(d) = cur_dir() {
                                open_path(&d.join("client-pack"));
                            }
                        }
                    },
                );
            },
        );
    });
    u.on_files_pack_folder(|| {
        if let Some(d) = cur_dir() {
            open_path(&d.join("client-pack"));
        }
    });
    u.on_files_disable_client(|| {
        let Some(dir) = cur_dir() else { return };
        bg(
            move || crate::pack::client_pack(&dir).client_only_active,
            |v: Vec<PathBuf>| {
                set_enabled(v.into_iter().map(|p| (p, true)).collect(), false);
            },
        );
    });

    u.on_files_enable(|on| {
        let picked = with(|st| st.p.files_sel.picked().iter().filter_map(|i| st.p.file_items[*i].clone()).collect::<Vec<_>>());
        if picked.is_empty() {
            info(tr("Selecciona uno o varios (clic y arrastrar, o Ctrl/Shift + clic)."));
            return;
        }
        set_enabled(picked, on);
    });
    u.on_files_toggle(|i| {
        let it = with(|st| st.p.file_items.get(i as usize).cloned().flatten());
        if let Some((p, on)) = it {
            set_enabled(vec![(p, on)], !on);
        }
    });
    u.on_files_delete(files_delete);
    u.on_files_folder(|| {
        if let Some(f) = files_folder(true) {
            open_path(&f)
        }
    });
    u.on_files_open(|i| {
        let it = with(|st| st.p.file_items.get(i as usize).cloned().flatten());
        if let Some((p, _)) = it {
            open_path(p.parent().unwrap_or(&p));
        }
    });
    u.on_files_reload(|| match cur_server() {
        Some(sv) if sv.state() == SState::Online => sv.send("reload", true),
        _ => info(tr("El servidor está apagado: los datapacks se cargan al encenderlo.")),
    });
    u.on_files_press(|i, c, sh| {
        with(|st| {
            let items = &st.p.file_items;
            st.p.files_sel.press(i as usize, c, sh, &|k| items[k].is_some());
            sync(&st.p.files, &st.p.files_sel.on, |r| &mut r.selected);
        })
    });
    u.on_files_drag(|i| {
        with(|st| {
            let items = &st.p.file_items;
            st.p.files_sel.drag(i, &|k| items[k].is_some());
            sync(&st.p.files, &st.p.files_sel.on, |r| &mut r.selected);
        })
    });

    // mundos
    u.on_worlds_press(|i, c, sh| {
        with(|st| {
            let items = &st.p.world_items;
            st.p.worlds_sel.press(i as usize, c, sh, &|k| !matches!(items[k], WItem::Header));
            sync(&st.p.worlds, &st.p.worlds_sel.on, |r| &mut r.selected);
        });
        let w = with(|st| st.p.world_items.get(i as usize).cloned());
        if let Some(WItem::World(n)) = w {
            load_tree(&n);
        }
    });
    u.on_worlds_drag(|i| {
        with(|st| {
            let items = &st.p.world_items;
            st.p.worlds_sel.drag(i, &|k| !matches!(items[k], WItem::Header));
            sync(&st.p.worlds, &st.p.worlds_sel.on, |r| &mut r.selected);
        })
    });
    u.on_worlds_menu(|i| worlds_menu(i as usize));
    u.on_worlds_dbl(|i| {
        if let Some(WItem::Backup(b)) = with(|st| st.p.world_items.get(i as usize).cloned()) {
            restore(b);
        }
    });
    u.on_tree_press(|i, c, sh| {
        with(|st| {
            st.p.tree_sel.press(i as usize, c, sh, &|_| true);
            sync(&st.p.tree, &st.p.tree_sel.on, |r| &mut r.selected);
        });
        tree_info(i as usize);
    });
    u.on_tree_drag(|i| {
        with(|st| {
            st.p.tree_sel.drag(i, &|_| true);
            sync(&st.p.tree, &st.p.tree_sel.on, |r| &mut r.selected);
        })
    });
    u.on_tree_arrow(|i| tree_toggle(i as usize));
    u.on_tree_dbl(|i| {
        let Some(n) = with(|st| st.p.tree_items.get(i as usize).cloned()) else { return };
        if n.dir {
            tree_toggle(i as usize);
        } else if is_player_file(&n.path) {
            player_file_inventory(n.path);
        } else {
            open_path(&n.path);
        }
    });
    u.on_tree_menu(|i| tree_menu(i as usize));
    u.on_world_new(world_new);
    crate::rtf::init();
    u.on_nw_create(nw_create);
    u.on_draft_create(|| crate::worldgen::generate(selected_world()));
    u.on_draft_edit(|| crate::rtf::configure(&selected_world()));
    u.on_nw_type_changed(|i| {
        let t = with(|st| st.p.nw_types.get(i as usize).cloned());
        let u = ui();
        let rtf = t.as_ref().is_some_and(|t| t.1 == crate::rtf::WORLD_TYPE);
        let epic = t.as_ref().is_some_and(|t| t.1 == crate::rtf::EPIC_TYPE);
        let n = if epic {
            3
        } else if rtf {
            cur_dir().map(|d| crate::rtf::offered(&d)).unwrap_or(0)
        } else {
            0
        };
        u.set_nw_rtf(n);
        u.set_nw_rtf_note(s(match n {
            3 => tr("Montañas enormes y paisajes de fantasía sobre los biomas de siempre. Sin vista previa del mapa. En el paso siguiente eliges los mods complementarios, la separación de estructuras y la pregeneración."),
            1 => tr("Relieve realista: montañas, ríos y continentes. En el paso siguiente ves el mapa y eliges el preset, los mods complementarios, la separación de estructuras y la pregeneración."),
            _ => tr("Relieve realista: montañas, ríos y continentes, con su preset por defecto. En el paso siguiente eliges los mods complementarios. El mapa y los demás presets son solo para NeoForge 1.21.1."),
        }));
        u.set_nw_note(s(if n != 0 { tr("Se guarda en la lista de mundos. Allí pulsas «Crear mundo» cuando esté a tu gusto.").to_string() } else { new_world_note() }));
        u.set_nw_custom(t.as_ref().is_some_and(|t| t.1.is_empty()));
        u.set_nw_type_from(s(t.map(|t| if t.1.is_empty() { t.2 } else { trf!("De: {}", t.2) }).unwrap_or_default()));
    });
    u.on_world_backup(|| {
        let w = selected_world();
        backup(w);
    });
    u.on_world_import(world_import);
    u.on_world_export(|| export(selected_world()));
    u.on_world_dir(|| {
        if let Some(d) = cur_dir() {
            open_path(&d)
        }
    });
    u.on_backups_dir(|| {
        if let Some(d) = cur_dir() {
            open_path(&d.join("backups"))
        }
    });

    // configs
    u.on_cf_open(|i| {
        if with(|st| st.p.cf_dirty) {
            dialog(tr("Cambios sin guardar"), tr("Hay cambios sin guardar en la config abierta."), &[tr("Guardar"), tr("Descartar"), tr("Cancelar")], 1, None, move |r, _| {
                if r == 0 {
                    cf_save();
                }
                if r == 0 || r == 1 {
                    cf_open(i as usize);
                }
            });
        } else {
            cf_open(i as usize);
        }
    });
    u.on_cf_edited(|_| {
        with(|st| st.p.cf_dirty = true);
        ui().set_cf_dirty(true);
    });
    u.on_cf_save(cf_save);
    u.on_cf_reload(|| {
        let i = ui().get_cf_sel();
        if i >= 0 {
            cf_open(i as usize)
        }
    });
    u.on_cf_external(|| {
        let f = with(|st| st.p.cf_files.get(ui().get_cf_sel() as usize).cloned());
        if let Some(f) = f {
            open_path(&f)
        }
    });
    u.on_cf_folder(|| {
        if let Some(d) = cur_dir() {
            let c = d.join("config");
            open_path(if c.is_dir() { &c } else { &d });
        }
    });

    // miembros
    u.on_seg_changed(|i| {
        ui().set_seg(i);
        load_members();
    });
    u.on_member_add_clicked(|t| member_add(t.trim().to_string()));
    u.on_whitelist_toggled(|on| {
        let Some(sv) = cur_server() else { return };
        if sv.state() == SState::Online {
            sv.send(if on { "whitelist on" } else { "whitelist off" }, true);
        }
        let _ = set_props(&sv.dir.join("server.properties"), &[("white-list", on.to_string()), ("enforce-whitelist", on.to_string())]);
        load_members();
    });
    u.on_members_press(|i, c, sh| {
        with(|st| {
            st.p.members_sel.press(i as usize, c, sh, &|_| true);
            sync(&st.p.members, &st.p.members_sel.on, |r| &mut r.selected);
        })
    });
    u.on_members_drag(|i| {
        with(|st| {
            st.p.members_sel.drag(i, &|_| true);
            sync(&st.p.members, &st.p.members_sel.on, |r| &mut r.selected);
        })
    });
    u.on_members_menu(|i| members_menu(i as usize));
    u.on_members_dbl(|i| {
        let m = with(|st| st.p.member_items.get(i as usize).cloned());
        if let Some(m) = m.filter(|m| !m.is_ip) {
            inventory(m);
        }
    });

    // ajustes
    u.on_st_save(st_save);
    u.on_st_reset(load_settings);
    u.on_st_flags(|| {
        let Some(d) = cur_dir() else { return };
        let flags = core::read_flags(&d).join("\n");
        dialog(tr("Flags JVM"), &trf!("{}\n\nSe guardan en jvm-flags.txt (cambian solos al tocar Java, RAM o recolector).", flags), &[tr("Vale"), tr("Abrir jvm-flags.txt")], -1, None, move |r, _| {
            if r == 1 {
                open_path(&d.join("jvm-flags.txt"))
            }
        });
    });

    u.on_inv_clicked(|g, i| {
        let it = with(|st| st.p.inv.get(g as usize).and_then(|v| v.get(i as usize).cloned()).flatten());
        ui().set_inv_detail(s(it.map(|it| format!("{} ×{}   {}", it.id, it.count, it.raw)).unwrap_or_default()));
    });
}

pub fn show(page: i32, server_changed: bool) {
    let u = ui();
    with(|st| st.page = page);
    u.set_page(page);
    if server_changed {
        with(|st| {
            st.p.con_dir = None;
        });
        u.set_files_query(s(""));
    }
    match page {
        0 => load_console(),
        1 | 2 => load_files(true),
        3 => load_worlds(),
        4 => load_configs(),
        5 => load_members(),
        6 => load_settings(),
        _ => {}
    }
}

/// Lo llama el temporizador cuando algo de algún servidor cambió.
pub fn tick() {
    match with(|st| st.page) {
        0 => console_poll(),
        5 => {
            if ui().get_seg() == 0 {
                let sig = online_sig();
                if with(|st| st.p.members_sig != sig) {
                    load_members();
                }
            }
        }
        _ => {}
    }
}

/// Cada archivo soltado llega por separado: se juntan y se procesan todos a la vez.
pub fn dropped(p: PathBuf) {
    let first = with(|st| {
        st.p.drops.push(p);
        st.p.drops.len() == 1
    });
    if first {
        // un poco de margen: llegan todos y el puntero ya dice sobre qué servidor se soltó
        later(400, flush_drops);
    }
}

fn is_image(p: &Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| ["png", "jpg", "jpeg", "gif", "bmp", "ico", "webp"].contains(&e.as_str()))
}

fn flush_drops() {
    let v = with(|st| std::mem::take(&mut st.p.drops));
    if v.is_empty() {
        return;
    }
    let u = ui();
    let images = v.iter().all(|p| is_image(p));
    if images {
        if u.get_wz_open() {
            if !crate::wz_set_icon(&v[0]) {
                error(tr("Formato de imagen no soportado."));
            }
            return;
        }
        let hover = u.get_hover_server();
        let target = if hover >= 0 { Some(hover as usize) } else { with(|st| st.sel) };
        if let Some(i) = target {
            let img = v[0].clone();
            let name = with(|st| st.servers.get(i).cloned()).map(|d| server::of(&d).name()).unwrap_or_default();
            let apply = move || crate::set_icon_from(i, &img);
            // sobre un servidor de la lista o en Ajustes (donde está el icono): directo
            if hover >= 0 || with(|st| st.page) == 6 {
                apply();
            } else {
                confirm(&trf!("¿Usar esta imagen como icono de «{}»?", name), tr("Usar como icono"), apply);
            }
        }
        return;
    }
    if cur_dir().is_none() {
        return;
    }
    match with(|st| st.page) {
        1 | 2 => add_files(v),
        3 => {
            for p in v {
                import_from(p);
            }
        }
        _ => info(tr("Suelta los archivos en Mods, Datapacks o Mundos (o una imagen sobre un servidor para cambiar su icono).")),
    }
}

// ───────────────────────────── consola ─────────────────────────────

// ───────────────────────────── visor de logs ─────────────────────────────

thread_local! {
    static LOGS: std::cell::RefCell<Vec<std::path::PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn open_logs() {
    let Some(dir) = cur_dir() else { return };
    let list = crate::crash::list_logs(&dir);
    let names: Vec<String> = list
        .iter()
        .map(|(p, t)| {
            let ms = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
            let rel = p.strip_prefix(&dir).unwrap_or(p).to_string_lossy().replace('\\', "/");
            format!("{}   {}", fmt_date(ms, "%Y-%m-%d %H:%M"), rel)
        })
        .collect();
    LOGS.with(|l| *l.borrow_mut() = list.into_iter().map(|x| x.0).collect());
    let u = ui();
    u.set_lg_files(strings(names));
    u.set_lg_sel(-1);
    u.set_lg_text(s(""));
    u.set_lg_open(true);
    if LOGS.with(|l| !l.borrow().is_empty()) {
        pick_log(0);
    }
}

fn pick_log(i: usize) {
    let Some(p) = LOGS.with(|l| l.borrow().get(i).cloned()) else { return };
    ui().set_lg_sel(i as i32);
    ui().set_lg_text(s(tr("Cargando…")));
    bg(move || crate::crash::read_log(&p), move |text: String| {
        if ui().get_lg_sel() == i as i32 {
            ui().set_lg_text(s(text));
        }
    });
}

fn line_color(l: &str, prev: u32) -> u32 {
    const RED: u32 = 0xe5574f;
    const YELLOW: u32 = 0xd9a33a;
    const PLAIN: u32 = 0xc4c4c4;
    let t = l.trim_start();
    if l.starts_with("[mc-server-tool]") {
        0x86cf5a
    } else if l.starts_with("> ") {
        0x5aa2e6
    } else if l.contains("/ERROR]") || l.contains("/FATAL]") || l.contains(" ERROR ") || l.contains("[ERROR]") || l.contains("SEVERE") || t.starts_with("Caused by:") || t.starts_with("Exception in") {
        RED
    } else if l.contains("/WARN]") || l.contains(" WARN ") || l.contains("[WARN]") || l.contains("WARNING") {
        YELLOW
    } else if (t.starts_with("at ") || t.starts_with("... ") || (!l.starts_with('[') && l.starts_with([' ', '\t']))) && (prev == RED || prev == YELLOW) {
        prev
    } else if l.contains("Exception") || l.contains("ERROR") {
        RED
    } else if l.contains("WARN") {
        YELLOW
    } else {
        PLAIN
    }
}

fn load_console() {
    with(|st| {
        st.p.con_dir = None;
        st.p.con_follow = true;
    });
    console_poll();
}

fn console_poll() {
    let Some(sv) = cur_server() else { return };
    let (model, fresh, mut follow) = with(|st| {
        let fresh = st.p.con_dir.as_deref() != Some(sv.dir.as_path());
        if fresh {
            st.p.con_dir = Some(sv.dir.clone());
            st.p.con_emitted = 0;
            st.p.con_last = 0;
            st.p.con_follow = true;
        }
        (st.p.con.clone(), fresh, st.p.con_follow)
    });
    let (new, emitted, total) = {
        let g = sv.inner.lock().unwrap();
        let since = with(|st| st.p.con_emitted);
        if !fresh && g.emitted == since && g.lines.len() >= model.row_count() {
            return;
        }
        let n = if fresh || g.lines.len() < model.row_count() { g.lines.len() } else { ((g.emitted - since) as usize).min(g.lines.len()) };
        (g.lines.iter().skip(g.lines.len() - n).cloned().collect::<Vec<_>>(), g.emitted, g.lines.len())
    };
    let rows = |v: Vec<String>| {
        // las líneas sin cabecera (trazas, «Caused by», «... 12 more») siguen el color de la anterior
        let mut last = with(|st| st.p.con_last);
        let out = v
            .into_iter()
            .map(|l| {
                if let Some(big) = l.strip_prefix(crate::crash::BIG) {
                    last = 0xe5574f;
                    return ConLine { color: rgb(0xff6b5f), text: s(big), selected: false, big: true };
                }
                let c = line_color(&l, last);
                last = c;
                ConLine { color: rgb(c), text: s(l), selected: false, big: false }
            })
            .collect::<Vec<_>>();
        with(|st| st.p.con_last = last);
        out
    };
    if fresh || total < model.row_count() {
        model.set_vec(rows(new));
        with(|st| st.p.con_sel.reset(model.row_count()));
        follow = true;
    } else {
        model.extend(rows(new));
        // recortar por bloques para no rehacer el modelo en cada línea
        let extra = if model.row_count() > server::MAX_LINES + 500 { model.row_count() - server::MAX_LINES } else { 0 };
        if extra > 0 {
            let mut v: Vec<ConLine> = model.iter().skip(extra).collect();
            for l in v.iter_mut() {
                l.selected = false;
            }
            model.set_vec(v);
            with(|st| st.p.con_sel.reset(model.row_count()));
        } else {
            with(|st| st.p.con_sel.on.resize(model.row_count(), false));
        }
    }
    with(|st| st.p.con_emitted = emitted);
    if follow {
        let u = ui();
        let h = u.window().size().height as f32 / u.window().scale_factor();
        let visible = h - 58.0 - 12.0 - 30.0 - 8.0 - 8.0 - 26.0 - 12.0 - 2.0;
        let n = model.row_count();
        let big = (n.saturating_sub(50)..n).filter(|&i| model.row_data(i).is_some_and(|l| l.big)).count();
        u.set_con_y(-(((model.row_count() + big) as f32 * 17.0 - visible).max(0.0)));
    }
}

// ───────────────────────────── mods / plugins / datapacks ─────────────────────────────

fn is_plugins(dir: &Path) -> bool {
    let l = server::of(dir).loader();
    matches!(l, Loader::Paper | Loader::Purpur) || (!l.modded() && l != Loader::Calcite && dir.join("plugins").is_dir())
}

/// Carpeta de lo que muestra la página (activos o desactivados).
fn files_folder(enabled: bool) -> Option<PathBuf> {
    let d = cur_dir()?;
    Some(if with(|st| st.page) == 2 {
        d.join(core::level_name(&d)).join(if enabled { "datapacks" } else { "datapacks-disabled" })
    } else if is_plugins(&d) {
        d.join("plugins")
    } else {
        d.join("mods")
    })
}

fn list_files() -> Vec<(PathBuf, bool)> {
    let datapacks = with(|st| st.page) == 2;
    let mut out = Vec::new();
    let mut scan = |dir: PathBuf, on: Option<bool>| {
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            let n = e.file_name().to_string_lossy().to_string();
            if datapacks {
                if n.ends_with(".zip") || (p.is_dir() && p.join("pack.mcmeta").exists()) {
                    out.push((p, on.unwrap_or(true)));
                }
            } else if n.ends_with(".jar") {
                out.push((p, true));
            } else if n.ends_with(".jar.disabled") {
                out.push((p, false));
            }
        }
    };
    if datapacks {
        scan(files_folder(true).unwrap(), Some(true));
        scan(files_folder(false).unwrap(), Some(false));
    } else if let Some(f) = files_folder(true) {
        scan(f, None);
    }
    out
}

pub fn load_files(reset_sel: bool) {
    let Some(dir) = cur_dir() else { return };
    let u = ui();
    let page = with(|st| st.page);
    let plugins = is_plugins(&dir);
    let loader = server::of(&dir).loader();
    let mods_page = page == 1 && !plugins;
    if mods_page {
        crate::pack::ensure_modsyncer(&dir);
    }
    let (title, glyph) = if page == 2 { (tr("Datapacks"), "datapack") } else if plugins { ("Plugins", "plugin") } else { ("Mods", "mods") };
    u.set_files_title(s(if page == 2 { trf!("Datapacks  ·  {}", core::level_name(&dir)) } else { title.to_string() }));
    u.set_files_glyph(s(glyph));
    u.set_files_datapacks(page == 2);
    let mc = server::of(&dir).meta().get("mc").cloned().unwrap_or_default();
    let (banner, btn) = match (page, loader) {
        (1, Loader::Vanilla) if !plugins => (
            trf!("Vanilla no carga mods. Si añades mods de servidor (Lithium, C2ME, Terralith, Chunky...), la app lo pasa a Fabric {}: tus amigos siguen entrando sin instalar nada.", mc),
            tr("Pasar a Fabric").to_string(),
        ),
        (1, Loader::Calcite) => (
            tr("Aquí van los mods porteados a Calcite (carpeta mods), no los de Fabric/Forge. Calcite todavía no tiene soporte para mods: por ahora usa datapacks (Terralith, Tectonic... tienen versión datapack).").to_string(),
            String::new(),
        ),
        _ => (String::new(), String::new()),
    };
    u.set_files_banner(s(banner));
    u.set_files_banner_btn(s(btn));
    u.set_files_pack_on(mods_page && loader.modded());
    u.set_files_can_optimize(mods_page && (loader.modded() || loader == Loader::Vanilla));
    let q = u.get_files_query().to_lowercase();
    let files = list_files();
    let req = with(|st| {
        st.p.files_req += 1;
        st.p.files_req
    });
    let dir2 = dir.clone();
    type Item = (PathBuf, bool, mods::ModInfo, crate::pack::Side, String);
    bg(
        move || {
            let sides: Vec<(crate::pack::Side, String)> = if mods_page {
                let paths: Vec<PathBuf> = files.iter().map(|f| f.0.clone()).collect();
                crate::pack::classify(&dir2.join("mods"), &paths)
            } else {
                files.iter().map(|_| (crate::pack::Side::Both, String::new())).collect()
            };
            let mut v: Vec<Item> = files.into_iter().zip(sides).map(|((p, on), (side, why))| (p.clone(), on, mods::read(&p), side, why)).collect();
            v.retain(|(p, _, i, _, _)| q.is_empty() || format!("{} {}", p.file_name().unwrap().to_string_lossy(), i.name).to_lowercase().contains(&q));
            v.sort_by_key(|x| x.2.name.to_lowercase());
            let pack = if mods_page && server::of(&dir2).loader().modded() {
                let pk = crate::pack::client_pack(&dir2);
                crate::pack::write_manifest(&dir2, &pk);
                Some((pk.mods.len(), pk.client_only_active.len()))
            } else {
                None
            };
            (v, pack)
        },
        move |(v, pack): (Vec<Item>, Option<(usize, usize)>)| {
            if with(|st| st.p.files_req) != req {
                return;
            }
            use crate::pack::Side;
            let on: Vec<_> = v.iter().filter(|x| x.1).collect();
            let client_off: Vec<_> = v.iter().filter(|x| !x.1 && x.3 == Side::Client).collect();
            let off: Vec<_> = v.iter().filter(|x| !x.1 && x.3 != Side::Client).collect();
            let mut rows = Vec::new();
            let mut items = Vec::new();
            let header = |t: String| FileRow { header: true, name: s(t), ..Default::default() };
            let row = |(p, en, i, side, why): &Item| {
                let size = fs::metadata(p).map(|m| if m.is_dir() { 0 } else { m.len() as i64 }).unwrap_or(0);
                FileRow {
                    header: false,
                    name: s(&i.name),
                    version: s(&i.version),
                    desc: s(if i.desc.is_empty() { p.file_name().unwrap().to_string_lossy().to_string() } else { i.desc.split_whitespace().collect::<Vec<_>>().join(" ") }),
                    has_icon: i.icon.is_some(),
                    icon: i.icon.clone().map(slint::Image::from_rgba8).unwrap_or_default(),
                    enabled: *en,
                    client: s(if *side == Side::Client && *en { why.clone() } else { String::new() }),
                    server: s(if *side == Side::Server { why.clone() } else { String::new() }),
                    selected: false,
                    right: s(format!("{}{}", if size > 0 { format!("{}   ", fmt_bytes(size)) } else { String::new() }, fmt_date(mtime(p), "%d/%m/%Y"))),
                }
            };
            if !v.is_empty() {
                rows.push(header(trf!("Activos  ·  {}", on.len())));
                items.push(None);
            }
            for x in &on {
                rows.push(row(x));
                items.push(Some((x.0.clone(), true)));
            }
            if !client_off.is_empty() {
                rows.push(header(trf!("Solo cliente  ·  {}  ·  desactivados en el servidor, van en el pack para clientes", client_off.len())));
                items.push(None);
                for x in &client_off {
                    rows.push(row(x));
                    items.push(Some((x.0.clone(), false)));
                }
            }
            if !off.is_empty() {
                rows.push(header(trf!("Desactivados  ·  {}", off.len())));
                items.push(None);
                for x in &off {
                    rows.push(row(x));
                    items.push(Some((x.0.clone(), false)));
                }
            }
            let clients = on.iter().filter(|x| x.3 == Side::Client).count();
            let u = ui();
            u.set_files_note(s(trf!("{} / {} activos", on.len(), v.len())));
            u.set_files_warn(s(if clients == 0 {
                String::new()
            } else {
                if clients == 1 { tr("1 mod de cliente activo: no aporta nada al servidor").to_string() } else { trf!("{} mods de cliente activos: no aportan nada al servidor", clients) }
            }));
            if let Some((n, act)) = pack {
                let sync = cur_dir().is_some_and(|d| crate::pack::modsyncer_fits(&d));
                u.set_files_pack_text(s(trf!("Pack para clientes: {} mods (sin los de servidor){}", n, if sync { tr(" · con modSyncer: quien lo tenga recibe los mods solo") } else { "" })));
                u.set_files_client_active(act as i32);
            }
            with(|st| {
                // conservar la selección por ruta
                let keep: HashSet<PathBuf> = if reset_sel { HashSet::new() } else { st.p.files_sel.picked().iter().filter_map(|i| st.p.file_items.get(*i).cloned().flatten()).map(|x| x.0).collect() };
                st.p.files_sel.reset(items.len());
                for (k, it) in items.iter().enumerate() {
                    if let Some((p, _)) = it {
                        if keep.contains(p) {
                            st.p.files_sel.on[k] = true;
                            rows[k].selected = true;
                        }
                    }
                }
                st.p.file_items = items;
                st.p.files.set_vec(rows);
            });
        },
    );
}

fn set_enabled(items: Vec<(PathBuf, bool)>, enable: bool) {
    let datapacks = with(|st| st.page) == 2;
    let mut errors = Vec::new();
    for (p, on) in items {
        if on == enable {
            continue;
        }
        let n = p.file_name().unwrap().to_string_lossy().to_string();
        let target = if datapacks {
            files_folder(enable).unwrap().join(&n)
        } else if enable {
            p.with_file_name(n.trim_end_matches(".disabled"))
        } else {
            p.with_file_name(format!("{n}.disabled"))
        };
        if target.exists() {
            errors.push(trf!("ya existe {}", target.file_name().unwrap().to_string_lossy()));
            continue;
        }
        if let Some(par) = target.parent() {
            let _ = fs::create_dir_all(par);
        }
        if let Err(e) = fs::rename(&p, &target) {
            errors.push(format!("{n}: {e}"));
        }
    }
    if datapacks {
        if let Some(sv) = cur_server().filter(|s| s.state() == SState::Online) {
            sv.send("reload", true);
        }
    }
    if !errors.is_empty() {
        error(&trf!("No pude cambiar todos:\n{}", errors.join("\n")));
    }
    load_files(false);
}

fn files_delete() {
    let picked = with(|st| st.p.files_sel.picked().iter().filter_map(|i| st.p.file_items[*i].clone()).collect::<Vec<_>>());
    if picked.is_empty() {
        info(tr("Selecciona lo que quieras borrar."));
        return;
    }
    let what = if picked.len() == 1 { format!("«{}»", mods::read(&picked[0].0).name) } else { trf!("{} elementos", picked.len()) };
    confirm(&trf!("¿Borrar {}? No se puede deshacer.", what), tr("Borrar"), move || {
        for (p, _) in &picked {
            if let Err(e) = delete_tree(p) {
                error(&trf!("No pude borrar {}: {}", p.display(), e));
            }
        }
        load_files(true);
    });
}

fn files_add() {
    let datapacks = with(|st| st.page) == 2;
    let files: Box<dyn Fn()> = if datapacks {
        Box::new(|| pick(tr("Añadir datapacks"), Pick::Files(tr("Datapacks (.zip)"), &["zip"]), add_files))
    } else {
        Box::new(|| pick(tr("Añadir mods o modpacks"), Pick::Files(tr("Mods, zips y modpacks"), &["jar", "zip", "mrpack"]), add_files))
    };
    menu(vec![
        act(tr("Archivos…"), "plus", files),
        act(tr("Carpeta…"), "folder", || pick(tr("Añadir una carpeta"), Pick::Folder, add_files)),
    ]);
}

/// Mods de rendimiento solo de servidor: busca los que valen aquí, los enseña y, si se acepta, los instala.
pub fn files_optimize() {
    let Some(dir) = cur_dir() else { return };
    let sv = server::of(&dir);
    let mc = sv.meta().get("mc").cloned().unwrap_or_default();
    let vanilla = sv.loader() == Loader::Vanilla;
    let loader = if vanilla { Loader::Fabric } else { sv.loader() };
    let found: std::sync::Arc<std::sync::Mutex<crate::optimize::Plan>> = Default::default();
    let (f2, d2, mc2) = (found.clone(), dir.clone(), mc.clone());
    task(
        tr("Optimizar servidor"),
        move || {
            *f2.lock().unwrap() = crate::optimize::plan(&d2, &mc2, loader)?;
            Ok(String::new())
        },
        move |ok| {
            if !ok {
                return;
            }
            let plan = found.lock().unwrap().clone();
            if plan.mods.is_empty() {
                info(tr("No falta ninguno: este servidor ya tiene los mods de optimización que hay para su versión."));
                return;
            }
            let names = plan.mods.iter().map(|m| m.1.clone()).collect::<Vec<_>>().join(", ");
            let mut text = trf!("Se instalarán {} mods de optimización solo de servidor: {}.\n\nLos jugadores no tienen que instalar nada.", plan.mods.len(), names);
            if vanilla {
                text.push_str("\n\n");
                text.push_str(&trf!("Vanilla no carga mods: el servidor pasará a Fabric {}. El mundo no cambia.", mc));
            }
            dialog(tr("Optimizar servidor"), &text, &[tr("Instalar"), tr("Cancelar")], -1, None, move |r, _| {
                if r != 0 {
                    return;
                }
                task(
                    tr("Optimizar servidor"),
                    move || {
                        if vanilla {
                            core::to_fabric(&dir)?;
                        }
                        crate::optimize::install(&dir, &mc, &plan)
                    },
                    |ok| {
                        crate::update_header();
                        load_files(false);
                        if ok {
                            info(&crate::last_msg());
                        }
                    },
                );
            });
        },
    );
}

pub fn add_files(v: Vec<PathBuf>) {
    let Some(dir) = cur_dir() else { return };
    let datapacks = with(|st| st.page) == 2;
    if datapacks {
        let Some(dest) = files_folder(true) else { return };
        task(
            tr("Añadiendo datapacks"),
            move || crate::pack::import_datapacks(&dest, v).map(|r| r.text(false).replace("mods", "datapacks").replace("mod", "datapack")),
            |ok| {
                load_files(false);
                if let Some(sv) = cur_server().filter(|s| s.state() == SState::Online) {
                    sv.send("reload", true);
                }
                if ok {
                    info(&crate::last_msg());
                }
            },
        );
        return;
    }
    let plugins = is_plugins(&dir);
    let loader = server::of(&dir).loader();
    if loader == Loader::Calcite {
        info(tr("El soporte para mods de Calcite aún no está disponible. Cuando exista, aquí irán los mods porteados a Calcite; los de Fabric/Forge no funcionan. Por ahora usa datapacks."));
        return;
    }
    let go = move |dir: PathBuf, v: Vec<PathBuf>, convert: bool| {
        let name = server::of(&dir).name();
        task(
            &trf!("Añadiendo a «{}»", name),
            move || {
                if convert {
                    core::to_fabric(&dir)?;
                }
                let r = crate::pack::import(&dir, v, plugins)?;
                Ok(r.text(plugins))
            },
            move |ok| {
                crate::update_header();
                load_files(false);
                if ok {
                    info(&crate::last_msg());
                }
            },
        );
    };
    if loader == Loader::Vanilla && !plugins {
        let mc = server::of(&dir).meta().get("mc").cloned().unwrap_or_default();
        confirm(
            &trf!("Vanilla no carga mods. ¿Pasar el servidor a Fabric {}?\n\nEl mundo no cambia y los jugadores siguen entrando sin mods si los mods son solo de servidor (Lithium, C2ME, Terralith, Chunky...).", mc),
            tr("Pasar a Fabric y añadir"),
            move || go(dir, v, true),
        );
        return;
    }
    go(dir, v, false);
}

// ───────────────────────────── mundos ─────────────────────────────

#[derive(Clone)]
enum WItem {
    Header,
    World(String),
    Backup(PathBuf),
}

#[derive(Clone)]
struct Node {
    path: PathBuf,
    depth: i32,
    dir: bool,
    open: bool,
}

pub fn load_worlds() {
    let Some(dir) = cur_dir() else { return };
    let active = core::level_name(&dir);
    let worlds = core::worlds(&dir);
    let backups = core::backups(&dir);
    let mut rows = vec![WorldRow { kind: 2, name: s(tr("Mundos")), ..Default::default() }];
    let mut items = vec![WItem::Header];
    for w in &worlds {
        let exists = dir.join(w).join("level.dat").exists();
        let draft = crate::worldgen::is_draft(&dir, w) && *w != active;
        rows.push(WorldRow {
            kind: 0,
            name: s(w),
            info: s(if exists {
                "…"
            } else if draft {
                tr("guardado, falta crearlo")
            } else {
                tr("sin generar: se crea al encender")
            }),
            active: *w == active,
            exists,
            selected: false,
        });
        items.push(WItem::World(w.clone()));
    }
    rows.push(WorldRow { kind: 2, name: s(trf!("Copias de seguridad  ·  {}", backups.len())), ..Default::default() });
    items.push(WItem::Header);
    for b in &backups {
        let size = fs::metadata(b).map(|m| m.len() as i64).unwrap_or(0);
        rows.push(WorldRow {
            kind: 1,
            name: s(b.file_stem().unwrap().to_string_lossy().to_string()),
            info: s(format!("{}  ·  {}", fmt_date(mtime(b), "%d/%m %H:%M"), fmt_bytes(size))),
            active: false,
            exists: true,
            selected: false,
        });
        items.push(WItem::Backup(b.clone()));
    }
    let names = core::known_names(&dir);
    with(|st| {
        st.p.worlds_sel.reset(items.len());
        if !worlds.is_empty() {
            st.p.worlds_sel.on[1] = true;
            rows[1].selected = true;
        }
        st.p.world_items = items;
        st.p.worlds.set_vec(rows);
        st.p.names = names;
    });
    load_tree(worlds.first().map_or("", |w| w));
    ui().set_worlds_info(s(if worlds.is_empty() {
        tr("Todavía no hay ningún mundo: se crea al encender el servidor, o antes con «Nuevo mundo».")
    } else {
        tr("Clic derecho en un mundo, copia o archivo para más opciones.")
    }));
    // tamaños sin congelar la ventana
    let list: Vec<(usize, PathBuf)> = worlds.iter().enumerate().map(|(i, w)| (i + 1, dir.join(w))).collect();
    let d2 = dir.clone();
    bg(
        move || list.into_iter().map(|(i, p)| (i, folder_size(&p), p)).collect::<Vec<_>>(),
        move |v: Vec<(usize, i64, PathBuf)>| {
            if cur_dir().as_deref() != Some(d2.as_path()) {
                return;
            }
            let m = with(|st| st.p.worlds.clone());
            for (i, size, p) in v {
                if let Some(mut r) = m.row_data(i) {
                    if r.exists && p.file_name().map(|n| n.to_string_lossy() == r.name.as_str()).unwrap_or(false) {
                        r.info = s(format!("{}{}", fmt_bytes(size), if r.active { tr("  ·  mundo activo") } else { "" }));
                        m.set_row_data(i, r);
                    }
                }
            }
        },
    );
}

/// El servidor terminó de arrancar: si se está viendo su lista de mundos vacía, ya hay uno.
pub fn world_ready(dir: &Path) {
    let empty = with(|st| st.page == 3 && !st.p.world_items.iter().any(|w| matches!(w, WItem::World(_))));
    if empty && cur_dir().as_deref() == Some(dir) {
        load_worlds();
    }
}

/// Elige un mundo de la lista por su nombre.
pub fn pick_world(name: &str) {
    let Some(i) = with(|st| st.p.world_items.iter().position(|w| matches!(w, WItem::World(n) if n == name))) else { return };
    ui().invoke_worlds_press(i as i32, false, false);
}

/// Barra de «Crear mundo» y «Configurar» del mundo elegido, si está guardado sin generar.
fn show_draft(dir: &Path, world: &str) {
    let u = ui();
    if world.is_empty() || !crate::worldgen::is_draft(dir, world) {
        u.set_draft(0);
        return;
    }
    let what = crate::worldgen::Draft::load(dir, world).map(|d| d.preset_name).unwrap_or_default();
    let active = core::level_name(dir) == world;
    u.set_draft(if active { 2 } else { 1 });
    u.set_draft_info(s(if active {
        trf!("«{}»  ·  {}  ·  se genera al encender el servidor. Si lo cambias, vuelve a pulsar «Crear mundo».", world, what)
    } else {
        trf!("«{}»  ·  {}  ·  guardado, todavía sin crear.", world, what)
    }));
}

fn selected_world() -> String {
    with(|st| st.p.tree_world.clone())
}

fn children(p: &Path) -> Vec<PathBuf> {
    const ORDER: [&str; 13] = ["region", "DIM-1", "DIM1", "playerdata", "entities", "poi", "data", "datapacks", "advancements", "stats", "dimensions", "serverconfig", "level.dat"];
    let mut v: Vec<PathBuf> = fs::read_dir(p).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.sort_by_key(|x| {
        let n = x.file_name().unwrap().to_string_lossy().to_string();
        let o = ORDER.iter().position(|k| *k == n).unwrap_or(99);
        (o, !x.is_dir(), n.to_lowercase())
    });
    v.truncate(3000);
    v
}

fn load_tree(world: &str) {
    let Some(dir) = cur_dir() else { return };
    show_draft(&dir, world);
    let mut nodes = Vec::new();
    for p in core::world_parts(&dir, world) {
        nodes.push(Node { path: p, depth: 0, dir: true, open: false });
    }
    if nodes.is_empty() && !world.is_empty() {
        nodes.push(Node { path: dir.join(world), depth: 0, dir: false, open: false });
    }
    let open_first = nodes.first().is_some_and(|n| n.dir);
    with(|st| {
        st.p.tree_world = world.to_string();
        st.p.tree_items = nodes;
    });
    if open_first {
        tree_toggle(0);
    } else {
        render_tree();
    }
}

fn tree_toggle(i: usize) {
    with(|st| {
        let Some(n) = st.p.tree_items.get(i).cloned() else { return };
        if !n.dir {
            return;
        }
        if n.open {
            let mut end = i + 1;
            while end < st.p.tree_items.len() && st.p.tree_items[end].depth > n.depth {
                end += 1;
            }
            st.p.tree_items.drain(i + 1..end);
        } else {
            let kids: Vec<Node> = children(&n.path).into_iter().map(|p| Node { dir: p.is_dir(), path: p, depth: n.depth + 1, open: false }).collect();
            st.p.tree_items.splice(i + 1..i + 1, kids);
        }
        st.p.tree_items[i].open = !n.open;
    });
    render_tree();
}

fn is_player_file(p: &Path) -> bool {
    let n = p.file_name().unwrap_or_default().to_string_lossy();
    n.len() == 40 && n.ends_with(".dat") && p.parent().and_then(|x| x.file_name()).is_some_and(|x| x == "playerdata")
}

fn describe(p: &Path, world: &str, names: &std::collections::HashMap<String, String>) -> String {
    let n = p.file_name().unwrap_or_default().to_string_lossy().to_string();
    let parent = p.parent().and_then(|x| x.file_name()).map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    if n == world {
        return tr("Mundo principal (Overworld)").into();
    }
    if n == format!("{world}_nether") {
        return tr("Nether (Paper/Spigot lo guarda aparte)").into();
    }
    if n == format!("{world}_the_end") {
        return tr("End (Paper/Spigot lo guarda aparte)").into();
    }
    static REGION: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    if let Some(c) = REGION.get_or_init(|| regex::Regex::new(r"^r\.(-?\d+)\.(-?\d+)\.mca$").unwrap()).captures(&n) {
        let (x, z): (i64, i64) = (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0));
        return trf!("chunks {}…{}, {}…{}  (bloques X {} a {}, Z {} a {})", x * 32, x * 32 + 31, z * 32, z * 32 + 31, x * 512, x * 512 + 511, z * 512, z * 512 + 511);
    }
    if matches!(parent.as_str(), "playerdata" | "advancements" | "stats") && (n.ends_with(".dat") || n.ends_with(".json") || n.ends_with(".dat_old")) {
        let uuid = n.split('.').next().unwrap_or("").to_lowercase();
        let who = names.get(&uuid).cloned().unwrap_or(tr("jugador desconocido").into());
        let what = match parent.as_str() {
            "playerdata" => tr("inventario, posición y vida"),
            "stats" => tr("estadísticas"),
            _ => tr("logros"),
        };
        return format!("{who} · {what}");
    }
    match n.as_str() {
        "region" => if parent == "DIM-1" { tr("Terreno del Nether") } else if parent == "DIM1" { tr("Terreno del End") } else { tr("Terreno (chunks)") }.into(),
        "DIM-1" => "Nether".into(),
        "DIM1" => "End".into(),
        "entities" => tr("Mobs, animales y entidades").into(),
        "poi" => tr("Puntos de interés: camas, aldeanos, portales").into(),
        "playerdata" => tr("Inventario y posición de cada jugador").into(),
        "advancements" => tr("Logros de cada jugador").into(),
        "stats" => tr("Estadísticas de cada jugador").into(),
        "data" => tr("Mapas, raids, scoreboards y datos de mods").into(),
        "datapacks" => tr("Datapacks activos del mundo").into(),
        "datapacks-disabled" => tr("Datapacks desactivados (mc-server-tool)").into(),
        "dimensions" => tr("Dimensiones extra (mods o datapacks)").into(),
        "serverconfig" => tr("Config del servidor de cada mod (Forge/NeoForge)").into(),
        "level.dat" => tr("Datos del mundo: semilla, hora, reglas, spawn").into(),
        "level.dat_old" => tr("Copia anterior de level.dat").into(),
        "session.lock" => tr("Bloqueo mientras el servidor usa el mundo").into(),
        "uid.dat" => tr("Identificador del mundo (Paper/Spigot)").into(),
        "icon.png" => tr("Icono del mundo").into(),
        "paper-world.yml" => tr("Config de Paper para este mundo").into(),
        "raids.dat" => tr("Raids en curso").into(),
        "idcounts.dat" => tr("Contador de mapas").into(),
        "scoreboard.dat" => tr("Scoreboards y equipos").into(),
        "chunks.dat" => tr("Chunks forzados (/forceload)").into(),
        "random_sequences.dat" => tr("Semillas de botín").into(),
        _ if n.starts_with("map_") && n.ends_with(".dat") => trf!("Mapa #{}", n.chars().filter(|c| c.is_ascii_digit()).collect::<String>()),
        _ => String::new(),
    }
}

fn render_tree() {
    let rows: Vec<TreeRow> = with(|st| {
        let world = st.p.tree_world.clone();
        st.p
            .tree_items
            .iter()
            .map(|nd| {
                let n = nd.path.file_name().unwrap_or_default().to_string_lossy().to_string();
                let glyph = if nd.dir {
                    if n.starts_with("DIM") || n.ends_with("_nether") || n.ends_with("_the_end") || n == world {
                        "world"
                    } else if n == "playerdata" {
                        "members"
                    } else {
                        "folder"
                    }
                } else if is_player_file(&nd.path) {
                    "user"
                } else if n.ends_with(".png") {
                    "image"
                } else {
                    "file"
                };
                let color = if n == "DIM-1" || n.ends_with("_nether") {
                    rgb(0xd9644a)
                } else if n == "DIM1" || n.ends_with("_the_end") {
                    rgb(0xc9b8e8)
                } else if glyph == "world" {
                    rgb(0x86cf5a)
                } else if glyph == "user" {
                    rgb(0x5aa2e6)
                } else {
                    rgb(0x8c8c8c)
                };
                let mut desc = describe(&nd.path, &world, &st.p.names);
                if !nd.dir {
                    let size = fs::metadata(&nd.path).map(|m| m.len() as i64).unwrap_or(0);
                    if size > 0 {
                        desc = if desc.is_empty() { fmt_bytes(size) } else { format!("{desc} · {}", fmt_bytes(size)) };
                    }
                }
                TreeRow { name: s(n), depth: nd.depth, dir: nd.dir, open: nd.open, desc: s(desc), glyph: s(glyph), color, selected: false }
            })
            .collect()
    });
    with(|st| {
        st.p.tree_sel.reset(rows.len());
        st.p.tree.set_vec(rows);
    });
}

fn tree_info(i: usize) {
    let Some(dir) = cur_dir() else { return };
    let Some(n) = with(|st| st.p.tree_items.get(i).cloned()) else { return };
    let rel = n.path.strip_prefix(&dir).unwrap_or(&n.path).to_string_lossy().replace('\\', "/");
    let extra = if is_player_file(&n.path) { tr("  ·  doble clic: ver inventario") } else { "" };
    ui().set_worlds_info(s(format!("{rel}{extra}")));
}

fn worlds_menu(i: usize) {
    let Some(it) = with(|st| st.p.world_items.get(i).cloned()) else { return };
    let Some(dir) = cur_dir() else { return };
    match it {
        WItem::Header => {}
        WItem::World(w) => {
            load_tree(&w);
            let active = core::level_name(&dir) == w;
            let mut items = Vec::new();
            let draft = crate::worldgen::is_draft(&dir, &w);
            if draft {
                let (w1, w2) = (w.clone(), w.clone());
                items.push(act(tr("Crear mundo"), "check", move || crate::worldgen::generate(w1.clone())));
                items.push(act(tr("Configurar"), "settings", move || crate::rtf::configure(&w2)));
            }
            if !active && !draft {
                let w2 = w.clone();
                items.push(act(tr("Usar este mundo"), "check", move || use_world(&w2)));
            }
            let (w3, w4, w5, d) = (w.clone(), w.clone(), w.clone(), dir.clone());
            items.push(act(tr("Copia de seguridad"), "backup", move || backup(w3.clone())));
            items.push(act(tr("Exportar…"), "save", move || export(w4.clone())));
            items.push(act(tr("Abrir ruta"), "folder", move || open_path(&d.join(&w5))));
            let w6 = w.clone();
            items.push(danger(tr("Borrar mundo…"), "trash", move || delete_world(w6.clone())));
            menu(items);
        }
        WItem::Backup(b) => {
            let (b1, b2, b3) = (b.clone(), b.clone(), b.clone());
            menu(vec![
                act(tr("Restaurar (volver a esta copia)"), "restart", move || restore(b1.clone())),
                {
                    let b = b.clone();
                    act(tr("Usar como mundo activo (con el nombre de la copia)"), "check", move || backup_as_world(b.clone()))
                },
                act(tr("Mostrar en la carpeta"), "folder", move || open_path(b2.parent().unwrap())),
                danger(tr("Borrar copia"), "trash", move || {
                    let b = b3.clone();
                    confirm(&trf!("¿Borrar la copia {}?", b.file_name().unwrap().to_string_lossy()), tr("Borrar copia"), move || {
                        let _ = fs::remove_file(&b);
                        load_worlds();
                    })
                }),
            ]);
        }
    }
}

fn tree_menu(i: usize) {
    let Some(n) = with(|st| st.p.tree_items.get(i).cloned()) else { return };
    let Some(dir) = cur_dir() else { return };
    let mut items = Vec::new();
    if is_player_file(&n.path) {
        let p = n.path.clone();
        items.push(act(tr("Ver inventario"), "inventory", move || player_file_inventory(p.clone())));
    }
    if !n.dir {
        let p = n.path.clone();
        items.push(act(tr("Abrir"), "file", move || open_path(&p)));
    }
    let (p1, p2, p3) = (n.path.clone(), n.path.clone(), n.path.clone());
    items.push(act(tr("Abrir ruta"), "folder", move || open_path(if p1.is_dir() { &p1 } else { p1.parent().unwrap() })));
    items.push(act(tr("Copiar ruta"), "copy", move || copy_clipboard(&p2.display().to_string())));
    items.push(danger(tr("Borrar…"), "trash", move || {
        let p = p3.clone();
        let rel = p.strip_prefix(&dir).unwrap_or(&p).display().to_string();
        confirm(&trf!("¿Borrar «{}»? No se puede deshacer.", rel), tr("Borrar"), move || {
            if let Err(e) = delete_tree(&p) {
                error(&trf!("No pude borrar: {}", e));
            }
            let w = selected_world();
            load_tree(&w);
        });
    }));
    menu(items);
}

fn running_active_guard(world: &str) -> bool {
    let Some(sv) = cur_server() else { return true };
    if sv.running() && core::level_name(&sv.dir) == world {
        error(tr("Apaga el servidor antes de tocar el mundo activo."));
        return true;
    }
    false
}

fn use_world(w: &str) {
    let Some(sv) = cur_server() else { return };
    if let Err(e) = set_props(&sv.dir.join("server.properties"), &[("level-name", w.to_string())]) {
        error(&e);
        return;
    }
    if !sv.running() {
        if let Err(e) = crate::worldgen::wake(&sv.dir, w) {
            error(&e);
        }
    }
    load_worlds();
    if sv.running() {
        info(&trf!("Ahora el mundo activo es «{}». Reinicia el servidor para cargarlo.", w));
    }
}

/// Hay un mundo elegido; si no, lo dice.
fn some_world(w: &str) -> bool {
    if w.is_empty() {
        info(tr("Este servidor todavía no tiene ningún mundo."));
    }
    !w.is_empty()
}

fn backup(w: String) {
    if !some_world(&w) {
        return;
    }
    let Some(sv) = cur_server() else { return };
    let online = sv.state() == SState::Online;
    if online {
        sv.send("save-all flush", true);
    }
    let dir = sv.dir.clone();
    task(
        &trf!("Copia de seguridad de {}", w),
        move || {
            if online {
                std::thread::sleep(std::time::Duration::from_millis(1500));
            }
            progress(&trf!("Comprimiendo {}…", w), 0, -1);
            let z = core::backup_world(&dir, &w)?;
            Ok(trf!("Copia guardada: {} ({})", z.file_name().unwrap().to_string_lossy(), fmt_bytes(fs::metadata(&z).map(|m| m.len() as i64).unwrap_or(0))))
        },
        |_| load_worlds(),
    );
}

fn restore(zip: PathBuf) {
    let Some(dir) = cur_dir() else { return };
    let w = core::backup_world_name(&zip);
    if running_active_guard(&w) {
        return;
    }
    dialog(
        tr("Restaurar copia"),
        &trf!("Se reemplazará el mundo «{}» por la copia\n{}  ({}).\n\nSi el mundo actual sigue sirviendo, guárdalo antes por si acaso.", w, zip.file_name().unwrap().to_string_lossy(), fmt_date(mtime(&zip), "%d/%m %H:%M")),
        &[tr("Restaurar y guardar el actual"), tr("Restaurar sin guardar"), tr("Cancelar")],
        1,
        None,
        move |r, _| {
            if r != 0 && r != 1 {
                return;
            }
            task(
                &trf!("Restaurando {}", w),
                move || {
                    if r == 0 && !core::world_parts(&dir, &w).is_empty() {
                        progress(tr("Guardando el mundo actual…"), 0, -1);
                        core::backup_world(&dir, &w)?;
                    }
                    progress(&trf!("Restaurando {}…", zip.file_name().unwrap().to_string_lossy()), 0, -1);
                    core::restore_backup(&dir, &zip)?;
                    Ok(trf!("Mundo «{}» restaurado", w))
                },
                |_| load_worlds(),
            );
        },
    );
}

/// Copia → mundo nuevo con el nombre de la copia, y pasa a ser el activo.
fn backup_as_world(zip: PathBuf) {
    let Some(dir) = cur_dir() else { return };
    if let Some(sv) = cur_server().filter(|s| s.running()) {
        let _ = sv;
        info(tr("Apaga el servidor antes de cambiar de mundo."));
        return;
    }
    task(
        tr("Usando la copia como mundo"),
        move || {
            let name = core::import_world(&dir, &zip)?;
            set_props(&dir.join("server.properties"), &[("level-name", name.clone())])?;
            Ok(trf!("«{}» es ahora el mundo activo", name))
        },
        |_| {
            load_worlds();
            crate::update_header();
        },
    );
}

fn world_import() {
    dialog(tr("Importar mundo"), tr("¿Desde dónde?"), &[".zip", tr("Carpeta"), tr("Cancelar")], -1, None, |r, _| match r {
        0 => pick(tr("Mundo a importar (.zip)"), Pick::File(tr("Mundos (.zip)"), &["zip"]), |v| import_from(v[0].clone())),
        1 => pick(tr("Carpeta del mundo (con level.dat)"), Pick::Folder, |v| import_from(v[0].clone())),
        _ => {}
    });
}

fn import_from(src: PathBuf) {
    let Some(dir) = cur_dir() else { return };
    task(
        tr("Importando mundo"),
        move || {
            progress(&trf!("Copiando {}…", src.file_name().unwrap_or_default().to_string_lossy()), 0, -1);
            let n = core::import_world(&dir, &src)?;
            Ok(trf!("Mundo importado como «{}». Clic derecho → «Usar este mundo» para activarlo.", n))
        },
        |_| load_worlds(),
    );
}

fn export(w: String) {
    if !some_world(&w) {
        return;
    }
    let Some(sv) = cur_server() else { return };
    pick(&trf!("Exportar «{}» como .zip", w), Pick::Save(format!("{w}.zip")), move |v| {
        let mut target = v[0].clone();
        if target.extension().is_none_or(|e| e != "zip") {
            target = target.with_file_name(format!("{}.zip", target.file_name().unwrap().to_string_lossy()));
        }
        let online = sv.state() == SState::Online;
        if online {
            sv.send("save-all flush", true);
        }
        let dir = sv.dir.clone();
        let w2 = w.clone();
        task(
            &trf!("Exportando {}", w),
            move || {
                if online {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                }
                progress(&trf!("Comprimiendo {}…", w2), 0, -1);
                core::zip_world(&dir, &w2, &target)?;
                Ok(trf!("Exportado a {}", target.display()))
            },
            |_| {},
        );
    });
}

fn delete_world(w: String) {
    if running_active_guard(&w) {
        return;
    }
    let Some(dir) = cur_dir() else { return };
    confirm(&trf!("¿Borrar el mundo «{}» entero? No se puede deshacer.\n(Haz antes una copia de seguridad si dudas.)", w), tr("Borrar mundo"), move || {
        for p in core::world_parts(&dir, &w) {
            if let Err(e) = delete_tree(&p) {
                error(&trf!("No pude borrar: {}", e));
            }
        }
        if core::planned_world(&dir).as_ref() == Some(&w) {
            let _ = core::set_planned_world(&dir, None);
        }
        load_worlds();
    });
}

fn world_new() {
    let Some(dir) = cur_dir() else { return };
    let mc = core::load_meta(&dir).get("mc").cloned().unwrap_or_default();
    let mut name = "world".to_string();
    let mut i = 2;
    while dir.join(&name).exists() || core::planned_world(&dir).as_ref() == Some(&name) {
        name = format!("world{i}");
        i += 1;
    }
    let u = ui();
    u.set_nw_name(s(name));
    u.set_nw_seed(s(""));
    u.set_nw_structures(true);
    u.set_nw_types(strings(vec![tr("Buscando tipos de mundo…").to_string()]));
    u.set_nw_type(0);
    u.set_nw_type_from(s(""));
    u.set_nw_custom(false);
    u.set_nw_custom_type(s(""));
    u.set_nw_note(s(new_world_note()));
    let epic = crate::rtf::epic_offered(&dir);
    let offered = crate::rtf::offered(&dir);
    let installed = crate::rtf::rtf_jar(&dir).is_some();
    u.set_nw_rtf(0);
    if offered != 0 {
        crate::rtf::load_versions(dir.clone());
    }
    u.set_nw_open(true);
    bg(
        move || {
            let mut v: Vec<(String, String, String)> = mods::world_types(&dir, &mc).into_iter().map(|t| (t.label, t.value, t.from)).collect();
            v.push((tr("Custom").into(), String::new(), tr("escribe tú el level-type").into()));
            v
        },
        move |mut v: Vec<(String, String, String)>| {
            let u = ui();
            if epic {
                v.insert(1.min(v.len()), ("Epic Terrain".into(), crate::rtf::EPIC_TYPE.into(), "Modrinth".into()));
            }
            if offered != 0 {
                v.insert(1.min(v.len()), ("ReTerraForged".into(), crate::rtf::WORLD_TYPE.into(), "GitHub".into()));
            }
            u.set_nw_types(strings(v.iter().map(|t| if t.2 == "Minecraft" { t.0.clone() } else { format!("{}  ·  {}", t.0, t.2) })));
            // si ya está instalado, lo normal es querer otro mundo suyo
            let i = if offered != 0 && installed { 1 } else { 0 };
            // pruebas: MCST_NW_TYPE=<n> elige ese tipo de mundo
            let i = std::env::var("MCST_NW_TYPE").ok().and_then(|n| n.parse().ok()).unwrap_or(i);
            with(|st| st.p.nw_types = v);
            u.set_nw_type(i);
            u.invoke_nw_type_changed(i);
        },
    );
}

fn new_world_note() -> String {
    let running = cur_server().is_some_and(|sv| sv.running());
    if running {
        tr("Se generará al reiniciar el servidor. El mundo actual no se borra: sigue en la lista.")
    } else {
        tr("Se generará la próxima vez que enciendas el servidor. El mundo actual no se borra: sigue en la lista.")
    }
    .into()
}

fn nw_create() {
    let Some(sv) = cur_server() else { return };
    let u = ui();
    let name = safe_name(&u.get_nw_name());
    if name.is_empty() {
        return;
    }
    if sv.dir.join(&name).join("level.dat").exists() {
        error(&trf!("Ya hay un mundo llamado «{}».", name));
        return;
    }
    let Some(mut t) = with(|st| st.p.nw_types.get(u.get_nw_type() as usize).cloned()) else { return };
    let kind = match t.1.as_str() {
        crate::rtf::WORLD_TYPE => Some(crate::worldgen::Kind::Rtf),
        crate::rtf::EPIC_TYPE => Some(crate::worldgen::Kind::Epic),
        _ => None,
    };
    if let Some(kind) = kind {
        crate::rtf::from_dialog(sv.dir.clone(), name, kind);
        return;
    }
    if t.1.is_empty() {
        t.1 = u.get_nw_custom_type().trim().to_string();
        t.0 = t.1.clone();
        if t.1.is_empty() {
            error(tr("Escribe el level-type del mundo custom."));
            return;
        }
    }
    let r = set_props(
        &sv.dir.join("server.properties"),
        &[
            ("level-name", name.clone()),
            ("level-seed", u.get_nw_seed().trim().to_string()),
            ("level-type", t.1.clone()),
            ("generate-structures", u.get_nw_structures().to_string()),
        ],
    );
    let r = r.and_then(|_| core::set_planned_world(&sv.dir, Some(&name)));
    u.set_nw_open(false);
    if let Err(e) = r {
        error(&e);
        return;
    }
    load_worlds();
    info(&trf!("Listo: «{}» ({}) es el mundo activo. {}", name, t.0, if sv.running() { tr("Reinicia el servidor para generarlo.") } else { tr("Se genera al encender el servidor.") }));
}

// ───────────────────────────── configs ─────────────────────────────

const TEXT_EXT: [&str; 16] = ["properties", "toml", "json", "json5", "jsonc", "yml", "yaml", "cfg", "conf", "txt", "ini", "snbt", "mcmeta", "js", "zs", "csv"];
const SKIP_ROOT: [&str; 15] = [
    "mc-server-tool.properties", "mc-server-tool-rtf.json", "mc-server-tool-pregen.txt", "serversetup.properties", "usercache.json", "eula.txt", "banned-players.json", "banned-ips.json", "version_history.json",
    ".console_history", "whitelist.json", "ops.json", "jvm-flags.txt", "help.yml", "permissions.yml",
];

fn is_text(p: &Path) -> bool {
    p.extension().map(|e| TEXT_EXT.contains(&e.to_string_lossy().to_lowercase().as_str())).unwrap_or(false)
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let mut v: Vec<PathBuf> = fs::read_dir(dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.sort();
    for p in v {
        if p.is_dir() {
            if depth > 0 {
                walk(&p, depth - 1, out);
            }
        } else if is_text(&p) && out.len() < 3000 {
            out.push(p);
        }
    }
}

fn load_configs() {
    let Some(dir) = cur_dir() else { return };
    let mut files = Vec::new();
    let sp = dir.join("server.properties");
    if sp.exists() {
        files.push(sp.clone());
    }
    let mut root: Vec<PathBuf> = fs::read_dir(&dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    root.sort();
    for p in root {
        let n = p.file_name().unwrap().to_string_lossy().to_string();
        if p.is_file() && is_text(&p) && p != sp && !SKIP_ROOT.contains(&n.as_str()) && !n.ends_with(".log") {
            files.push(p);
        }
    }
    walk(&dir.join("config"), 8, &mut files);
    walk(&dir.join(core::level_name(&dir)).join("serverconfig"), 4, &mut files);
    walk(&dir.join("defaultconfigs"), 4, &mut files);
    walk(&dir.join("plugins"), 2, &mut files);
    let names: Vec<String> = files.iter().map(|p| p.strip_prefix(&dir).unwrap_or(p).to_string_lossy().replace('\\', "/")).collect();
    let u = ui();
    u.set_cf_files(strings(names));
    with(|st| {
        st.p.cf_files = files;
        st.p.cf_dirty = false;
    });
    u.set_cf_dirty(false);
    u.set_cf_sel(-1);
    u.set_cf_text(s(""));
    u.set_cf_note(s(tr("Elige un archivo. Ctrl+S guarda.")));
    if with(|st| !st.p.cf_files.is_empty()) {
        cf_open(0);
    }
}

fn cf_open(i: usize) {
    let Some(f) = with(|st| st.p.cf_files.get(i).cloned()) else { return };
    let u = ui();
    let size = fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
    if size > 2 << 20 {
        u.set_cf_note(s(trf!("{} es muy grande ({}): ábrelo fuera.", f.display(), fmt_bytes(size as i64))));
        return;
    }
    match fs::read(&f).map(|b| String::from_utf8(b)) {
        Ok(Ok(t)) => {
            u.set_cf_sel(i as i32);
            u.set_cf_text(s(t));
            u.set_cf_dirty(false);
            with(|st| st.p.cf_dirty = false);
            u.set_cf_note(s(trf!("{}  ·  {}  ·  modificado {}", f.display(), fmt_bytes(size as i64), fmt_date(mtime(&f), "%d/%m/%Y %H:%M"))));
        }
        _ => u.set_cf_note(s(tr("No se puede abrir como texto."))),
    }
}

fn cf_save() {
    let u = ui();
    let Some(f) = with(|st| st.p.cf_files.get(u.get_cf_sel() as usize).cloned()) else { return };
    match fs::write(&f, u.get_cf_text().as_str()) {
        Ok(()) => {
            with(|st| st.p.cf_dirty = false);
            u.set_cf_dirty(false);
            let running = cur_server().is_some_and(|s| s.running());
            u.set_cf_note(s(trf!("Guardado {}{}", f.file_name().unwrap().to_string_lossy(), if running { tr("  ·  reinicia el servidor para aplicarlo") } else { "" })));
        }
        Err(e) => error(&trf!("No pude guardar: {}", e)),
    }
}

// ───────────────────────────── miembros ─────────────────────────────

#[derive(Clone)]
struct Member {
    name: String,
    uuid: Option<String>,
    ip: Option<String>,
    is_ip: bool,
    op: bool,
}

fn avatar(name: &str) -> (slint::Color, String) {
    let (c, _) = icons::generated(name);
    (rgb(c), name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default())
}

fn online_sig() -> String {
    cur_server()
        .map(|sv| {
            let g = sv.inner.lock().unwrap();
            let mut v: Vec<String> = g.online.values().map(|o| format!("{}:{}:{}", o.name, o.ping, o.ip)).collect();
            v.sort();
            format!("{:?}{}", g.state, v.join(","))
        })
        .unwrap_or_default()
}

fn load_members() {
    let Some(sv) = cur_server() else { return };
    let d = sv.dir.clone();
    let u = ui();
    let seg = u.get_seg();
    let ops: HashSet<String> = core::read_json_list(&d.join("ops.json")).iter().filter_map(|o| o.get("name")).map(|n| json_str(n).to_lowercase()).collect();
    let mut items = Vec::new();
    let mut rows = Vec::new();
    let note;
    match seg {
        0 => {
            let g = sv.inner.lock().unwrap();
            let mut on: Vec<server::Online> = g.online.values().cloned().collect();
            on.sort_by_key(|o| o.name.to_lowercase());
            let names = core::known_names(&d);
            for o in &on {
                let op = ops.contains(&o.name.to_lowercase());
                let sub = [
                    if op { "OP".to_string() } else { String::new() },
                    o.ip.clone(),
                    trf!("conectado {}", ago(now_ms().saturating_sub(o.since))),
                ]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join("  ·  ");
                let (c, ini) = avatar(&o.name);
                rows.push(MemberRow { name: s(&o.name), sub: s(sub), ping: o.ping, show_ping: true, initials: s(ini), color: c, selected: false, op });
                let uuid = names.iter().find(|(_, n)| n.eq_ignore_ascii_case(&o.name)).map(|(u, _)| u.clone());
                items.push(Member { name: o.name.clone(), uuid, ip: if o.ip.is_empty() { None } else { Some(o.ip.clone()) }, is_ip: false, op });
            }
            note = if g.state == SState::Off {
                tr("El servidor está apagado.").to_string()
            } else if on.is_empty() {
                tr("No hay nadie conectado.").to_string()
            } else {
                if on.len() == 1 { tr("1 conectado").to_string() } else { trf!("{} conectados", on.len()) }
            };
            drop(g);
            let sig = online_sig();
            with(|st| st.p.members_sig = sig);
        }
        _ => {
            let files: &[(&str, bool)] = match seg {
                1 => &[("whitelist.json", false)],
                2 => &[("ops.json", false)],
                _ => &[("banned-players.json", false), ("banned-ips.json", true)],
            };
            for (f, ips) in files {
                for o in core::read_json_list(&d.join(f)) {
                    let name = json_str(o.get(if *ips { "ip" } else { "name" }).unwrap_or(&serde_json::Value::Null));
                    let uuid = o.get("uuid").map(json_str);
                    let mut detail = Vec::new();
                    if let Some(l) = o.get("level") {
                        detail.push(trf!("nivel {}", json_str(l)));
                    }
                    if let Some(r) = o.get("reason") {
                        let exp = o.get("expires").map(json_str).unwrap_or_default();
                        detail.push(format!("{}{}", json_str(r), if exp.is_empty() || exp == "forever" { String::new() } else { trf!("  ·  hasta {}", exp) }));
                    }
                    if let Some(u) = &uuid {
                        detail.push(u.clone());
                    }
                    let op = !ips && ops.contains(&name.to_lowercase());
                    let (c, ini) = if *ips { (rgb(0x444444), "IP".to_string()) } else { avatar(&name) };
                    rows.push(MemberRow { name: s(&name), sub: s(detail.join("  ·  ")), ping: -1, show_ping: false, initials: s(ini), color: c, selected: false, op: op && seg != 2 });
                    items.push(Member { name, uuid, ip: None, is_ip: *ips, op });
                }
            }
            let n = rows.len();
            note = match seg {
                1 => {
                    let on = get_prop(&d.join("server.properties"), "white-list", "false") == "true";
                    u.set_whitelist_on(on);
                    if n == 0 {
                        tr("Nadie en la whitelist.").into()
                    } else {
                        trf!("{} en la whitelist{}", n, if on { "" } else { tr("  ·  la whitelist está desactivada: entra cualquiera") })
                    }
                }
                2 => if n == 0 { tr("No hay operadores.").into() } else { if n == 1 { tr("1 operador").to_string() } else { trf!("{} operadores", n) } },
                _ => if n == 0 { tr("No hay nadie baneado.").into() } else { if n == 1 { tr("1 baneado").to_string() } else { trf!("{} baneados", n) } },
            };
        }
    }
    let counts = [
        sv.inner.lock().unwrap().online.len(),
        core::read_json_list(&d.join("whitelist.json")).len(),
        core::read_json_list(&d.join("ops.json")).len(),
        core::read_json_list(&d.join("banned-players.json")).len() + core::read_json_list(&d.join("banned-ips.json")).len(),
    ];
    let segs = [tr("Conectados"), tr("Whitelist"), tr("Operadores"), tr("Baneados")];
    u.set_seg_names(strings(segs.iter().zip(counts).map(|(n, c)| if c > 0 { format!("{n}  {c}") } else { n.to_string() })));
    u.set_members_note(s(note));
    with(|st| {
        // conservar selección por nombre
        let keep: HashSet<String> = st.p.members_sel.picked().iter().filter_map(|i| st.p.member_items.get(*i)).map(|m| m.name.clone()).collect();
        st.p.members_sel.reset(items.len());
        for (k, m) in items.iter().enumerate() {
            if keep.contains(&m.name) {
                st.p.members_sel.on[k] = true;
                rows[k].selected = true;
            }
        }
        st.p.member_items = items;
        st.p.members.set_vec(rows);
    });
}

fn reload_soon() {
    later(700, load_members);
}

fn selected_members(i: usize) -> Vec<Member> {
    with(|st| {
        if !st.p.members_sel.on.get(i).copied().unwrap_or(false) {
            st.p.members_sel.press(i, false, false, &|_| true);
            sync(&st.p.members, &st.p.members_sel.on, |r| &mut r.selected);
        }
        st.p.members_sel.picked().iter().filter_map(|k| st.p.member_items.get(*k).cloned()).collect()
    })
}

fn members_menu(i: usize) {
    let sel = selected_members(i);
    let Some(first) = sel.first().cloned() else { return };
    let seg = ui().get_seg();
    let mut items: Vec<Action> = Vec::new();
    let one = sel.len() == 1;
    if one && !first.is_ip {
        let m = first.clone();
        items.push(act(tr("Ver inventario"), "inventory", move || inventory(m.clone())));
    }
    if seg == 0 {
        let (a, b) = (sel.clone(), sel.clone());
        items.push(act(tr("Expulsar…"), "kick", move || kick(a.clone())));
        items.push(act(tr("Banear…"), "ban", move || ban(b.clone())));
        if let (true, Some(ip)) = (one, first.ip.clone()) {
            items.push(act(tr("Banear IP"), "ban", move || {
                if let Some(sv) = cur_server() {
                    sv.send(&format!("ban-ip {ip}"), true);
                }
                reload_soon();
            }));
        }
        let c = sel.clone();
        items.push(act(if first.op { tr("Quitar OP") } else { tr("Dar OP") }, "op", move || toggle_op(c.clone())));
        let n = first.name.clone();
        items.push(act(tr("Copiar nombre"), "copy", move || copy_clipboard(&n)));
        if let Some(ip) = first.ip.clone() {
            items.push(act(tr("Copiar IP"), "copy", move || copy_clipboard(&ip)));
        }
    } else {
        let c = sel.clone();
        items.push(danger(if seg == 3 { tr("Perdonar (pardon)") } else if seg == 2 { tr("Quitar OP") } else { tr("Quitar de la lista") }, "minus", move || remove_members(c.clone())));
        if seg == 1 {
            let (a, b) = (sel.clone(), sel.clone());
            items.push(act(tr("Dar / quitar OP"), "op", move || toggle_op(a.clone())));
            items.push(act(tr("Banear…"), "ban", move || ban(b.clone())));
        }
        if seg == 2 {
            let b = sel.clone();
            items.push(act(tr("Banear…"), "ban", move || ban(b.clone())));
        }
        if let Some(u) = first.uuid.clone() {
            items.push(act(tr("Copiar UUID"), "copy", move || copy_clipboard(&u)));
        }
        let n = first.name.clone();
        items.push(act(tr("Copiar nombre"), "copy", move || copy_clipboard(&n)));
    }
    menu(items);
}

fn kick(sel: Vec<Member>) {
    let Some(sv) = cur_server() else { return };
    let who = if sel.len() == 1 { sel[0].name.clone() } else { trf!("{} jugadores", sel.len()) };
    ask(&trf!("Expulsar a {}", who), tr("Motivo (opcional):"), "", move |r| {
        for m in &sel {
            sv.send(&format!("kick {}{}", m.name, if r.trim().is_empty() { String::new() } else { format!(" {}", r.trim()) }), true);
        }
        reload_soon();
    });
}

fn ban(sel: Vec<Member>) {
    let Some(sv) = cur_server() else { return };
    let who = if sel.len() == 1 { sel[0].name.clone() } else { trf!("{} jugadores", sel.len()) };
    ask(&trf!("Banear a {}", who), tr("Motivo (opcional):"), "", move |r| {
        let reason = r.trim().to_string();
        for m in &sel {
            ban_one(&sv, &m.name, &reason);
        }
        reload_soon();
    });
}

fn ban_one(sv: &std::sync::Arc<server::Server>, name: &str, reason: &str) {
    if sv.state() == SState::Online {
        sv.send(&format!("ban {name}{}", if reason.is_empty() { String::new() } else { format!(" {reason}") }), true);
        return;
    }
    let dir = sv.dir.clone();
    let name = name.to_string();
    let reason = if reason.is_empty() { "Banned by an operator.".to_string() } else { reason.to_string() };
    let premium = sv.premium();
    bg(
        move || -> Res<()> {
            let uuid = core::uuid_of(&dir, &name, premium)?;
            let f = dir.join("banned-players.json");
            let mut rows = core::read_json_list(&f);
            rows.retain(|o| !o.get("name").map(json_str).unwrap_or_default().eq_ignore_ascii_case(&name));
            let mut m = serde_json::Map::new();
            m.insert("uuid".into(), uuid.into());
            m.insert("name".into(), name.clone().into());
            m.insert("created".into(), fmt_date(now_ms() as i64, "%Y-%m-%d %H:%M:%S %z").into());
            m.insert("source".into(), "mc-server-tool".into());
            m.insert("expires".into(), "forever".into());
            m.insert("reason".into(), reason.into());
            rows.push(m);
            core::write_json_list(&f, &rows)
        },
        |r: Res<()>| {
            if let Err(e) = r {
                error(&trf!("No pude banear: {}", e));
            }
            load_members();
        },
    );
}

fn toggle_op(sel: Vec<Member>) {
    let Some(sv) = cur_server() else { return };
    let dir = sv.dir.clone();
    let ops: HashSet<String> = core::read_json_list(&dir.join("ops.json")).iter().filter_map(|o| o.get("name")).map(|n| json_str(n).to_lowercase()).collect();
    if sv.state() == SState::Online {
        for m in &sel {
            sv.send(&format!("{} {}", if ops.contains(&m.name.to_lowercase()) { "deop" } else { "op" }, m.name), true);
        }
        reload_soon();
        return;
    }
    let premium = sv.premium();
    bg(
        move || -> Res<()> {
            let f = dir.join("ops.json");
            let mut rows = core::read_json_list(&f);
            for m in &sel {
                if ops.contains(&m.name.to_lowercase()) {
                    rows.retain(|o| !o.get("name").map(json_str).unwrap_or_default().eq_ignore_ascii_case(&m.name));
                } else {
                    let uuid = match &m.uuid {
                        Some(u) => u.clone(),
                        None => core::uuid_of(&dir, &m.name, premium)?,
                    };
                    let mut o = serde_json::Map::new();
                    o.insert("uuid".into(), uuid.into());
                    o.insert("name".into(), m.name.clone().into());
                    o.insert("level".into(), 4.into());
                    o.insert("bypassesPlayerLimit".into(), false.into());
                    rows.push(o);
                }
            }
            core::write_json_list(&f, &rows)
        },
        |r: Res<()>| {
            if let Err(e) = r {
                error(&e);
            }
            load_members();
        },
    );
}

fn remove_members(sel: Vec<Member>) {
    let Some(sv) = cur_server() else { return };
    let seg = ui().get_seg();
    if sv.state() == SState::Online {
        for m in &sel {
            let cmd = match seg {
                1 => format!("whitelist remove {}", m.name),
                2 => format!("deop {}", m.name),
                _ => format!("{} {}", if m.is_ip { "pardon-ip" } else { "pardon" }, m.name),
            };
            sv.send(&cmd, true);
        }
        reload_soon();
        return;
    }
    let edit = |file: &str, key: &str, names: Vec<String>| {
        let f = sv.dir.join(file);
        let mut rows = core::read_json_list(&f);
        rows.retain(|o| !names.iter().any(|n| o.get(key).map(json_str).unwrap_or_default().eq_ignore_ascii_case(n)));
        if let Err(e) = core::write_json_list(&f, &rows) {
            error(&e);
        }
    };
    let players: Vec<String> = sel.iter().filter(|m| !m.is_ip).map(|m| m.name.clone()).collect();
    let ips: Vec<String> = sel.iter().filter(|m| m.is_ip).map(|m| m.name.clone()).collect();
    match seg {
        1 => edit("whitelist.json", "name", players),
        2 => edit("ops.json", "name", players),
        _ => {
            edit("banned-players.json", "name", players);
            edit("banned-ips.json", "ip", ips);
        }
    }
    load_members();
}

fn member_add(name: String) {
    let Some(sv) = cur_server() else { return };
    if name.is_empty() {
        return;
    }
    let seg = ui().get_seg();
    let is_ip = name.contains('.') && name.chars().all(|c| c.is_ascii_hexdigit() || c == '.' || c == ':');
    if !is_ip && !(name.len() <= 16 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
        error(tr("Nombre de Minecraft no válido (3-16 letras, números o _)."));
        return;
    }
    ui().set_member_add(s(""));
    let online = sv.state() == SState::Online;
    match seg {
        1 => {
            if online {
                sv.send(&format!("whitelist add {name}"), true);
                reload_soon();
                return;
            }
            let dir = sv.dir.clone();
            let premium = sv.premium();
            bg(
                move || -> Res<()> {
                    let uuid = core::uuid_of(&dir, &name, premium)?;
                    let f = dir.join("whitelist.json");
                    let mut rows = core::read_json_list(&f);
                    if !rows.iter().any(|o| o.get("name").map(json_str).unwrap_or_default().eq_ignore_ascii_case(&name)) {
                        let mut o = serde_json::Map::new();
                        o.insert("uuid".into(), uuid.into());
                        o.insert("name".into(), name.into());
                        rows.push(o);
                    }
                    core::write_json_list(&f, &rows)
                },
                |r: Res<()>| {
                    if let Err(e) = r {
                        error(&trf!("No encontré la cuenta: {}", e));
                    }
                    load_members();
                },
            );
        }
        2 => toggle_op(vec![Member { name, uuid: None, ip: None, is_ip: false, op: false }]),
        3 => {
            if is_ip {
                if online {
                    sv.send(&format!("ban-ip {name}"), true);
                    reload_soon();
                } else {
                    info(tr("Para banear IPs enciende el servidor."));
                }
            } else {
                ask(&trf!("Banear a {}", name), tr("Motivo (opcional):"), "", move |r| {
                    ban_one(&sv, &name, r.trim());
                    reload_soon();
                });
            }
        }
        _ => {}
    }
}

// ───────────────────────────── inventario ─────────────────────────────

fn show_inventory(who: &str, how: &str, items: Vec<crate::nbt::Item>) {
    let by = |slot: i32| items.iter().find(|i| i.slot == slot).cloned();
    let groups: Vec<Vec<i32>> = vec![vec![103, 102, 101, 100], (9..36).collect(), (0..9).collect(), vec![-106]];
    let hints = |slot: i32| match slot {
        103 => tr("Casco"),
        102 => tr("Peto"),
        101 => tr("Grebas"),
        100 => tr("Botas"),
        -106 => tr("Mano izq."),
        _ => "",
    };
    let mut inv = Vec::new();
    let mut models: Vec<ModelRc<InvCell>> = Vec::new();
    for g in &groups {
        let its: Vec<Option<crate::nbt::Item>> = g.iter().map(|s| by(*s)).collect();
        let cells: Vec<InvCell> = g
            .iter()
            .zip(&its)
            .map(|(slot, it)| match it {
                Some(it) => {
                    let modid = it.modid();
                    let c = if modid == "minecraft" { 0x6a6a6a } else { icons::generated(&modid).0 };
                    InvCell { name: s(it.pretty()), short: s(it.pretty()), count: it.count as i32, empty: false, hint: s(""), color: rgb(c) }
                }
                None => InvCell { empty: true, hint: s(hints(*slot)), ..Default::default() },
            })
            .collect();
        models.push(ModelRc::new(VecModel::from(cells)));
        inv.push(its);
    }
    with(|st| st.p.inv = inv);
    let u = ui();
    u.set_inv_armor(models[0].clone());
    u.set_inv_main(models[1].clone());
    u.set_inv_hot(models[2].clone());
    u.set_inv_off(models[3].clone());
    u.set_inv_title(s(who));
    u.set_inv_sub(s(trf!("· {}  ·  {} objetos", how, items.len())));
    u.set_inv_detail(s(""));
    u.set_inv_open(true);
}

fn inventory(m: Member) {
    let Some(sv) = cur_server() else { return };
    let online_now = sv.state() == SState::Online && sv.inner.lock().unwrap().online.contains_key(&m.name);
    if online_now {
        let name = m.name.clone();
        let sv2 = sv.clone();
        bg(
            move || {
                let any = regex::Regex::new(&format!("{} has the following entity data: |No entity was found|Found no elements matching|Unknown or incomplete command", regex::escape(&name))).unwrap();
                let inv = sv2.request(&format!("data get entity {name} Inventory"), &any, 4000);
                let eq = sv2.request(&format!("data get entity {name} equipment"), &any, 2000);
                (name, inv, eq)
            },
            |(name, inv, eq): (String, Option<String>, Option<String>)| {
                let Some(r) = inv.filter(|r| r.contains("entity data: ")) else {
                    error(&trf!("El servidor no devolvió el inventario de {}.", name));
                    return;
                };
                let snbt = |l: &str| crate::nbt::parse_snbt(&l[l.find("entity data: ").unwrap() + 13..]);
                let mut items = crate::nbt::items(Some(&snbt(&r)));
                if let Some(e) = eq.filter(|e| e.contains("entity data: ")) {
                    crate::nbt::equipment(Some(&snbt(&e)), &mut items);
                }
                show_inventory(&name, tr("en vivo"), items);
            },
        );
        return;
    }
    let dir = sv.dir.clone();
    let premium = sv.premium();
    let name = m.name.clone();
    let uuid = m.uuid.clone();
    bg(
        move || -> Res<(String, Vec<crate::nbt::Item>)> {
            let u = match uuid {
                Some(u) => u,
                None => core::uuid_of(&dir, &name, premium)?,
            };
            let dat = dir.join(core::level_name(&dir)).join("playerdata").join(format!("{u}.dat"));
            if !dat.exists() {
                return err(trf!("{} no está conectado y todavía no tiene datos guardados en este mundo.", name));
            }
            Ok((name, crate::nbt::from_player_file(&dat)?))
        },
        |r: Res<(String, Vec<crate::nbt::Item>)>| match r {
            Ok((n, items)) => show_inventory(&n, tr("desconectado · guardado al salir"), items),
            Err(e) => info(&e),
        },
    );
}

fn player_file_inventory(p: PathBuf) {
    let uuid = p.file_stem().unwrap().to_string_lossy().to_lowercase();
    let who = with(|st| st.p.names.get(&uuid).cloned()).unwrap_or(uuid);
    match crate::nbt::from_player_file(&p) {
        Ok(items) => show_inventory(&who, tr("guardado en el mundo"), items),
        Err(e) => error(&trf!("No pude leer el archivo del jugador: {}", e)),
    }
}

// ───────────────────────────── ajustes ─────────────────────────────

fn load_settings() {
    let Some(sv) = cur_server() else { return };
    let d = sv.dir.clone();
    let m = sv.meta();
    let props = d.join("server.properties");
    let u = ui();
    u.set_st_name(s(sv.name()));
    u.set_st_motd(s(get_prop(&props, "motd", "A Minecraft Server")));
    // RAM, puerto y números: campos de texto
    let ram = m.get("ramMb").and_then(|v| v.parse::<i32>().ok()).unwrap_or(2048);
    u.set_st_ram(s(ram_gb(ram)));
    let gc = if m.get("gc").map(String::as_str) == Some("ZGC") { 1 } else { 0 };
    u.set_st_gc(gc);
    u.set_st_port(s(sv.port()));
    u.set_st_premium(sv.premium());
    let hk = crate::host::kind_of(&d);
    u.set_st_host(crate::host::KINDS.iter().position(|k| *k == hk).map(|i| i as i32).unwrap_or(-1));
    u.set_st_ztnet(s(m.get("zerotierNet").cloned().unwrap_or_default()));
    let java_on = !m.contains_key("exe");
    u.set_st_java_on(java_on);
    // modo y dificultad (texto o número en versiones viejas)
    let mode = get_prop(&props, "gamemode", "survival");
    let diff = get_prop(&props, "difficulty", "easy");
    let modes = ["survival", "creative", "adventure", "spectator"];
    let diffs = ["peaceful", "easy", "normal", "hard"];
    let idx = |v: &str, names: &[&str]| v.parse::<i32>().ok().unwrap_or_else(|| names.iter().position(|n| *n == v).unwrap_or(0) as i32);
    u.set_st_mode(idx(&mode, &modes));
    u.set_st_diff(idx(&diff, &diffs));
    u.set_st_maxp(s(get_prop(&props, "max-players", "20")));
    u.set_st_view(s(get_prop(&props, "view-distance", "10")));
    u.set_st_sim(s(get_prop(&props, "simulation-distance", "10")));
    u.set_st_pvp(get_prop(&props, "pvp", "true") == "true");
    u.set_st_flight(get_prop(&props, "allow-flight", "true") == "true");
    u.set_st_hardcore(get_prop(&props, "hardcore", "false") == "true");
    u.set_st_cmdblock(get_prop(&props, "enable-command-block", "false") == "true");
    u.set_st_note(s(if sv.running() { tr("Los cambios se aplican al reiniciar el servidor.") } else { "" }));
    // Java: la actual y, aparte, las opciones para su versión
    let cur_exe = core::java_exe_of(&d, &m);
    let cur_home = cur_exe.parent().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_default();
    let cur_ver = core::java_version(&cur_home).unwrap_or_else(|| m.get("javaMajor").cloned().unwrap_or("?".into()));
    let current = JavaChoice {
        exe: cur_exe.clone(),
        major: core::java_major(&cur_ver),
        version: cur_ver.clone(),
        vendor: core::java_vendor(&cur_home),
        home: cur_home,
        download: None,
        recommended: false,
    };
    u.set_st_javas(strings(vec![current.title()]));
    u.set_st_java(0);
    u.set_st_java_note(s(format!("{}", cur_exe.display())));
    with(|st| {
        st.p.st_javas = vec![current.clone()];
        st.p.st_numeric = (mode.parse::<i32>().is_ok(), diff.parse::<i32>().is_ok());
        st.p.st_orig = (0, ram, gc);
    });
    let mc = m.get("mc").cloned().unwrap_or_default();
    let d2 = d.clone();
    if !java_on {
        return;
    }
    bg(
        move || {
            let need = if mc.is_empty() || mc == "?" { current.major } else { core::required_java(&mc) };
            let opts = core::java_options(need);
            (need, opts, mc)
        },
        move |(need, opts, mc): (i32, Vec<JavaChoice>, String)| {
            if cur_dir().as_deref() != Some(d2.as_path()) || with(|st| st.page) != 6 {
                return;
            }
            let u = ui();
            if u.get_st_java() != 0 {
                return;
            }
            let mut list = with(|st| st.p.st_javas.clone());
            for o in opts {
                if o.download.is_none() && o.exe == list[0].exe {
                    continue;
                }
                list.push(o);
            }
            u.set_st_javas(strings(list.iter().enumerate().map(|(i, j)| if i == 0 { j.title() } else { java_label(j) })));
            u.set_st_java(0);
            u.set_st_java_note(s(trf!("{}   ·   Minecraft {} necesita Java {}.", list[0].exe.display(), mc, need)));
            with(|st| st.p.st_javas = list);
        },
    );
}

fn st_save() {
    let Some(sv) = cur_server() else { return };
    let d = sv.dir.clone();
    let u = ui();
    let (javas, numeric, orig) = with(|st| (st.p.st_javas.clone(), st.p.st_numeric, st.p.st_orig));
    let java_on = u.get_st_java_on();
    let ram = if java_on {
        let Some(r) = parse_ram(&u.get_st_ram()) else {
            error(tr("Escribe la RAM en GB, por ejemplo 4.0 o 4.5."));
            return;
        };
        r
    } else {
        orig.1
    };
    let Some(hk) = usize::try_from(u.get_st_host()).ok().and_then(|i| crate::host::KINDS.get(i).copied()) else {
        error(tr("Elige el método de host."));
        return;
    };
    let ztnet = u.get_st_ztnet().trim().to_string();
    let Some(port) = parse_port(&u.get_st_port()) else {
        error(tr("Puerto no válido (1-65535)."));
        return;
    };
    let num = |t: slint::SharedString, lo: i32, hi: i32, what: &str| -> Option<i32> {
        let v = t.trim().parse::<i32>().ok().filter(|v| (lo..=hi).contains(v));
        if v.is_none() {
            error(&trf!("{}: escribe un número entre {} y {}.", what, lo, hi));
        }
        v
    };
    let Some(maxp) = num(u.get_st_maxp(), 1, 10000, tr("Jugadores máx.")) else { return };
    let Some(view) = num(u.get_st_view(), 2, 32, tr("Dist. render")) else { return };
    let Some(sim) = num(u.get_st_sim(), 2, 32, tr("Dist. simul.")) else { return };
    let name = u.get_st_name().trim().to_string();
    if !name.is_empty() {
        let mut m = core::load_meta(&d);
        m.insert("name".into(), name);
        m.insert("premium".into(), u.get_st_premium().to_string());
        m.insert("host".into(), hk.id().into());
        if ztnet.is_empty() {
            m.remove("zerotierNet");
        } else {
            m.insert("zerotierNet".into(), ztnet.clone());
        }
        if let Err(e) = core::save_meta(&d, &m) {
            error(&e);
            return;
        }
        if crate::icons::icon_is_generated(&d) {
            crate::icons::write_generated(&d, &u.get_st_name());
        }
    }
    let modes = ["survival", "creative", "adventure", "spectator"];
    let diffs = ["peaceful", "easy", "normal", "hard"];
    let mi = u.get_st_mode().clamp(0, 3);
    let di = u.get_st_diff().clamp(0, 3);
    let props: Vec<(&str, String)> = vec![
        ("motd", u.get_st_motd().to_string()),
        ("server-port", port.to_string()),
        ("online-mode", u.get_st_premium().to_string()),
        ("gamemode", if numeric.0 { mi.to_string() } else { modes[mi as usize].to_string() }),
        ("difficulty", if numeric.1 { di.to_string() } else { diffs[di as usize].to_string() }),
        ("max-players", maxp.to_string()),
        ("view-distance", view.to_string()),
        ("simulation-distance", sim.to_string()),
        ("pvp", u.get_st_pvp().to_string()),
        ("allow-flight", u.get_st_flight().to_string()),
        ("hardcore", (u.get_st_hardcore() && mi == 0).to_string()),
        ("enable-command-block", u.get_st_cmdblock().to_string()),
    ];
    if let Err(e) = set_props(&d.join("server.properties"), &props) {
        error(&e);
        return;
    }
    if let Some(i) = with(|st| st.sel) {
        refresh_server_row(i);
    }
    // el método o el puerto pudieron cambiar: volver a conectar
    crate::host::ensure(d.clone());
    update_header();
    let ji = u.get_st_java().max(0) as usize;
    let gi = u.get_st_gc();
    let running = sv.running();
    let after = move || {
        let msg = if running { tr("Guardado. Reinicia el servidor para aplicar los cambios.") } else { "Guardado." };
        ui().set_st_note(s(msg));
    };
    if !java_on || (ji, ram, gi) == (orig.0, orig.1, orig.2) {
        after();
        return;
    }
    let java = javas.get(ji).cloned().unwrap_or_else(|| javas[0].clone());
    let gc = if gi == 1 { Gc::Zgc } else { Gc::Aikar };
    task(
        tr("Aplicando Java, RAM y recolector"),
        move || {
            core::reconfigure(&d, java, ram, gc)?;
            Ok(tr("Flags JVM actualizados").into())
        },
        move |_| {
            load_settings();
            update_header();
            after();
        },
    );
}
