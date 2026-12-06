//! Estado do aplicativo, menus, painéis e atalhos.

use crate::camera::Camera;
use crate::csg::BoolOp;
use crate::doc::{Document, FaceLock, History, PxRect, SelMode, Selection};
use crate::mesh::Hit;
use crate::primitives::{self, Prim};
use crate::render::Renderer;
use crate::texture::{Image, Rgba};
use crate::theme::{self as th, Settings, Theme};
use crate::{demo, io, ui as kit};
use eframe::egui::{self, Color32, Key, Pos2, Sense, Stroke};
use glam::{Vec2, Vec3};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Move,
    Rotate,
    Scale,
    Pencil,
    Eraser,
    Fill,
    Picker,
    TileDraw,
    TileUv,
}

impl Tool {
    pub const ALL: [Tool; 10] =
        [Tool::Select, Tool::Move, Tool::Rotate, Tool::Scale, Tool::Pencil, Tool::Eraser, Tool::Fill, Tool::Picker, Tool::TileDraw, Tool::TileUv];

    pub fn is_transform(self) -> bool {
        matches!(self, Tool::Select | Tool::Move | Tool::Rotate | Tool::Scale)
    }
    pub fn is_paint(self) -> bool {
        matches!(self, Tool::Pencil | Tool::Eraser | Tool::Fill | Tool::Picker)
    }
    pub fn is_tile(self) -> bool {
        matches!(self, Tool::TileDraw | Tool::TileUv)
    }
    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Selecionar",
            Tool::Move => "Mover",
            Tool::Rotate => "Girar",
            Tool::Scale => "Escalar",
            Tool::Pencil => "Pincel",
            Tool::Eraser => "Borracha",
            Tool::Fill => "Balde",
            Tool::Picker => "Conta-gotas",
            Tool::TileDraw => "Tile",
            Tool::TileUv => "Tile na face",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Tool::Select => "C",
            Tool::Move => "G",
            Tool::Rotate => "R",
            Tool::Scale => "L",
            Tool::Pencil => "B",
            Tool::Eraser => "O",
            Tool::Fill => "K",
            Tool::Picker => "I",
            Tool::TileDraw => "T",
            Tool::TileUv => "U",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Select => "Clique seleciona · Shift soma · arraste = caixa de seleção · setas movem pela grade",
            Tool::Move | Tool::Rotate | Tool::Scale => "Arraste as alças do gizmo · Ctrl inverte o encaixe · clique seleciona · setas movem pela grade",
            Tool::Pencil | Tool::Eraser => "Pinte no modelo ou na textura · Shift+clique traça uma linha desde o último pixel · Alt+clique captura a cor · [ ] tamanho",
            Tool::Fill => "Preenche a área clicada (veja o modo do balde no painel)",
            Tool::Picker => "Clique no modelo ou na textura para capturar a cor",
            Tool::TileDraw => "Escolha o tile na textura e clique no plano · Ctrl+clique apaga · Alt+clique leva o plano à face · Z gira · V espelha",
            Tool::TileUv => "Clique (ou arraste) nas faces para aplicar o tile escolhido na textura · Z gira · V espelha",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillMode {
    Contiguous,
    Face,
}

/// Um elemento selecionável da cena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elem {
    Object(usize),
    Face(usize, usize),
    Edge(usize, u32, u32),
    Vertex(usize, u32),
}

/// Ação que descarta o documento atual e por isso pede confirmação.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    New,
    Open,
    Demo,
    Quit,
}

/// Último ponto pintado no modelo (início da linha reta com Shift).
#[derive(Clone, Copy)]
pub struct PaintMark {
    pub pos: Vec3,
    pub obj: usize,
    pub face: usize,
    pub px: (i32, i32),
}

pub enum Drag {
    None,
    Gizmo {
        handle: Option<usize>,
        start: Pos2,
        pivot: Vec3,
        orig: Vec<(usize, u32, Vec3)>,
        changed: bool,
        /// Faces com o tamanho do pixel travado, e a textura como era antes do arrasto.
        locks: Vec<FaceLock>,
        live: bool,
        tex0: std::sync::Arc<Image>,
        allocs0: Vec<PxRect>,
    },
    BoxSel { start: Pos2 },
    Paint { last: Pos2 },
    Tile { last: Option<[i32; 3]>, changed: bool },
    TexPaint { last: (i32, i32) },
    TileSelect { start: (i32, i32) },
    UvMove { start: Vec2, orig: Vec<((usize, usize), Vec<Vec2>)>, changed: bool },
}

pub struct App {
    pub doc: Document,
    pub history: History,
    pub sel: Selection,
    pub sel_mode: SelMode,
    pub primary: Option<usize>,
    pub tool: Tool,
    pub cam: Camera,
    pub renderer: Option<Renderer>,
    pub color: Rgba,
    pub color2: Rgba,
    pub brush: i32,
    pub fill_mode: FillMode,
    pub tile_size: i32,
    pub tile_sel: [i32; 4],
    pub tile_rot: u8,
    pub tile_flip: bool,
    pub plane_axis: usize,
    pub plane_offset: f32,
    pub snap: bool,
    pub grid_step: f32,
    pub angle_step: f32,
    pub show_grid: bool,
    pub show_wire: bool,
    pub lighting: bool,
    pub cull: bool,
    pub show_all_uvs: bool,
    pub drag: Drag,
    pub hover: Option<(usize, Hit)>,
    pub hover_elem: Option<Elem>,
    confirm: Option<Pending>,
    allow_close: bool,
    tex_last_size: (u32, u32),
    pub tile_preview: Option<[Vec3; 4]>,
    pub tex_zoom: f32,
    pub tex_pan: egui::Vec2,
    pub tex_fit: bool,
    pub tex_dirty: bool,
    pub path: Option<PathBuf>,
    pub modified: bool,
    pub status: String,
    pub prim_size: Vec3,
    pub prim_sides: u32,
    pub extrude_dist: f32,
    /// Escala aplicada à ponta da extrusão (1 = reta, < 1 afina, > 1 alarga).
    pub extrude_scale: f32,
    pub inset_amount: f32,
    pub weld_dist: f32,
    pub join_clean: bool,
    /// Ao esticar, a textura ganha pixels em vez de esticar os existentes.
    pub lock_texel: bool,
    /// Há retângulos do atlas que talvez tenham ficado sem uso.
    pub gc_pending: bool,
    pub recent: Vec<Rgba>,
    ramp_base: Rgba,
    ramp_seen: Rgba,
    /// Espelho de pintura: eixo (0 = X, 1 = Y, 2 = Z).
    pub symmetry: Option<usize>,
    pub sym_origin: bool,
    pub last_paint: Option<PaintMark>,
    pub last_px: Option<(i32, i32)>,
    pub fly_speed: f32,
    /// Largura / altura do viewport 3D no último quadro.
    pub view_aspect: f32,
    pub rmb_orbit: bool,
    pub settings: Settings,
    saved_settings: Settings,
    applied_look: Option<(usize, u32)>,
    cards: std::collections::HashMap<&'static str, bool>,
    show_help: bool,
    show_mcp: bool,
    resize_dialog: Option<(u32, u32)>,
    rename: Option<(usize, String)>,
    shot: Option<String>,
    script: Vec<String>,
    frame_no: u64,
    title: String,
    /// Traço simulado (frações do viewport), só para testes automatizados.
    pub test_stroke: Option<[f32; 4]>,
    input: std::collections::VecDeque<String>,
    input_mods: egui::Modifiers,
    input_pos: Pos2,
    shot_frame: u64,
    pub mcp: Option<crate::mcp::Server>,
    pub pending_shot: Option<crate::tools::PendingShot>,
    /// Retângulo do viewport 3D (em pontos) e pixels por ponto, para recortar capturas.
    pub viewport_rect: egui::Rect,
}

fn menu_item(ui: &mut egui::Ui, label: &str, shortcut: &str) -> bool {
    let clicked = ui.add(egui::Button::new(label).shortcut_text(shortcut)).clicked();
    if clicked {
        ui.close_menu();
    }
    clicked
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = Settings::load();
        let mut app = App {
            doc: Document::default(),
            history: History::default(),
            sel: Selection::default(),
            sel_mode: SelMode::Object,
            primary: None,
            tool: Tool::Select,
            cam: Camera::default(),
            renderer: cc.wgpu_render_state.as_ref().map(Renderer::new),
            color: [223, 62, 35, 255],
            color2: [255, 255, 255, 255],
            brush: 1,
            fill_mode: FillMode::Contiguous,
            tile_size: 16,
            tile_sel: [0, 0, 16, 16],
            tile_rot: 0,
            tile_flip: false,
            plane_axis: 1,
            plane_offset: 0.0,
            snap: true,
            grid_step: 0.25,
            angle_step: 15.0,
            show_grid: true,
            show_wire: false,
            lighting: true,
            cull: false,
            show_all_uvs: false,
            drag: Drag::None,
            hover: None,
            hover_elem: None,
            confirm: None,
            allow_close: false,
            tex_last_size: (0, 0),
            tile_preview: None,
            tex_zoom: 4.0,
            tex_pan: egui::Vec2::ZERO,
            tex_fit: true,
            tex_dirty: true,
            path: None,
            modified: false,
            status: "Bem-vindo! WASD voa, Q/E desce/sobe, botão direito olha em volta, roda dá zoom. Menu Ajuda mostra os atalhos.".into(),
            prim_size: Vec3::ONE,
            prim_sides: 8,
            extrude_dist: 0.5,
            extrude_scale: 1.0,
            inset_amount: 0.25,
            weld_dist: 0.01,
            join_clean: true,
            lock_texel: true,
            gc_pending: false,
            recent: Vec::new(),
            ramp_base: [223, 62, 35, 255],
            ramp_seen: [223, 62, 35, 255],
            symmetry: None,
            sym_origin: false,
            last_paint: None,
            last_px: None,
            fly_speed: 6.0,
            view_aspect: 1.0,
            rmb_orbit: false,
            settings: settings.clone(),
            saved_settings: settings.clone(),
            applied_look: None,
            cards: std::collections::HashMap::new(),
            show_help: false,
            show_mcp: false,
            resize_dialog: None,
            rename: None,
            shot: std::env::var("ARCANA_SHOT").ok(),
            script: std::env::var("ARCANA_SCRIPT").map(|s| s.split(',').map(|x| x.trim().to_string()).collect()).unwrap_or_default(),
            frame_no: 0,
            title: String::new(),
            test_stroke: None,
            input: std::env::var("ARCANA_INPUT").map(|s| s.split(';').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default(),
            input_mods: egui::Modifiers::NONE,
            input_pos: Pos2::ZERO,
            shot_frame: 0,
            mcp: None,
            pending_shot: None,
            viewport_rect: egui::Rect::NOTHING,
        };
        app.fly_speed = settings.fly_speed;
        app.rmb_orbit = settings.rmb_orbit;
        app.lock_texel = settings.lock_texel;
        app.new_document();
        if settings.mcp_enabled && std::env::var_os("ARCANA_NO_MCP").is_none() {
            app.mcp = Some(crate::mcp::Server::start(cc.egui_ctx.clone()));
        }
        app
    }

    // ---------------------------------------------------------------- arquivo

    pub fn theme(&self) -> &'static Theme {
        Theme::get(self.settings.theme)
    }

    /// Aplica tema/escala quando mudam e grava as preferências alteradas.
    fn sync_look(&mut self, ctx: &egui::Context) {
        let scale_key = (self.settings.ui_scale * 100.0).round() as u32;
        if self.applied_look != Some((self.settings.theme, scale_key)) {
            self.theme().apply(ctx);
            ctx.set_zoom_factor(self.settings.ui_scale.clamp(0.7, 2.0));
            self.applied_look = Some((self.settings.theme, scale_key));
        }
        self.settings.fly_speed = self.fly_speed;
        self.settings.rmb_orbit = self.rmb_orbit;
        self.settings.lock_texel = self.lock_texel;
        if self.settings != self.saved_settings && self.shot.is_none() && !ctx.input(|i| i.pointer.any_down()) {
            self.settings.save();
            self.saved_settings = self.settings.clone();
        }
    }

    fn card_open(&mut self, key: &'static str) -> bool {
        *self.cards.entry(key).or_insert(true)
    }

    fn reset_view_state(&mut self) {
        self.history.clear();
        self.sel.clear();
        self.primary = None;
        self.drag = Drag::None;
        self.last_paint = None;
        self.last_px = None;
        self.tex_dirty = true;
        self.tex_fit = true;
        self.modified = false;
    }

    pub fn new_document(&mut self) {
        self.doc = Document::default();
        let cube = primitives::cube(Vec3::ONE);
        let oi = self.doc.add_object("Cubo", cube);
        for v in &mut self.doc.objects[oi].mesh.verts {
            v.y += 0.5;
        }
        self.path = None;
        self.cam = Camera::default();
        self.reset_view_state();
    }

    pub fn load_demo(&mut self) {
        self.doc = demo::build();
        self.path = None;
        self.cam = Camera { target: Vec3::new(0.0, 0.9, 0.0), yaw: 0.6, pitch: 0.42, dist: 9.5, ortho: false };
        self.reset_view_state();
        self.say("Cena de exemplo carregada — experimente o Pincel (B) direto no modelo");
    }

    fn open(&mut self) {
        let Some(p) = rfd::FileDialog::new().add_filter("Projeto Arcana 3D", &["a3d"]).pick_file() else { return };
        match io::load_project(&p) {
            Ok(doc) => {
                self.doc = doc;
                self.say(format!("Aberto: {}", p.display()));
                self.path = Some(p);
                self.reset_view_state();
                self.frame_view();
            }
            Err(e) => self.say(format!("Erro ao abrir: {e}")),
        }
    }

    fn save(&mut self, save_as: bool) {
        let path = match (&self.path, save_as) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new().add_filter("Projeto Arcana 3D", &["a3d"]).set_file_name("modelo.a3d").save_file(),
        };
        let Some(mut p) = path else { return };
        if p.extension().is_none() {
            p.set_extension("a3d");
        }
        match io::save_project(&self.doc, &p) {
            Ok(()) => {
                self.say(format!("Salvo em {}", p.display()));
                self.path = Some(p);
                self.modified = false;
            }
            Err(e) => self.say(format!("Erro ao salvar: {e}")),
        }
    }

    fn export(&mut self, glb: bool) {
        let (name, ext) = if glb { ("glTF binário", "glb") } else { ("Wavefront OBJ", "obj") };
        let Some(mut p) = rfd::FileDialog::new().add_filter(name, &[ext]).set_file_name(format!("modelo.{ext}")).save_file() else { return };
        if p.extension().is_none() {
            p.set_extension(ext);
        }
        let r = if glb { io::export_glb(&self.doc, &p) } else { io::export_obj(&self.doc, &p) };
        match r {
            Ok(()) => self.say(format!("Exportado: {}", p.display())),
            Err(e) => self.say(format!("Erro ao exportar: {e}")),
        }
    }

    fn import_obj(&mut self) {
        let Some(p) = rfd::FileDialog::new().add_filter("Wavefront OBJ", &["obj"]).pick_file() else { return };
        match io::import_obj(&p, self.doc.tex.w, self.doc.tex.h) {
            Ok(list) => {
                self.push_undo();
                self.sel.clear();
                self.sel_mode = SelMode::Object;
                let n = list.len();
                for (name, mesh) in list {
                    let oi = self.doc.add_object(&name, mesh);
                    self.sel.objects.insert(oi);
                }
                self.tex_dirty = true;
                self.frame_view();
                self.say(format!("{n} objeto(s) importado(s) de {}", p.display()));
            }
            Err(e) => self.say(format!("Erro ao importar: {e}")),
        }
    }

    fn import_texture(&mut self) {
        let Some(p) = rfd::FileDialog::new().add_filter("Imagem PNG", &["png"]).pick_file() else { return };
        match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| Image::from_png(&b)) {
            Ok(img) if img.w <= 4096 && img.h <= 4096 => {
                self.push_undo();
                self.doc.tex = std::sync::Arc::new(img);
                self.doc.allocs.clear();
                self.tex_dirty = true;
                self.tex_fit = true;
                self.say(format!("Textura substituída por {} (as UVs foram mantidas)", p.display()));
            }
            Ok(_) => self.say("Imagem grande demais (máximo 4096×4096)"),
            Err(e) => self.say(format!("Erro ao ler a imagem: {e}")),
        }
    }

    fn export_texture(&mut self) {
        let Some(mut p) = rfd::FileDialog::new().add_filter("Imagem PNG", &["png"]).set_file_name("textura.png").save_file() else { return };
        if p.extension().is_none() {
            p.set_extension("png");
        }
        match self.doc.tex.to_png().and_then(|b| std::fs::write(&p, b).map_err(|e| e.to_string())) {
            Ok(()) => self.say(format!("Textura salva em {}", p.display())),
            Err(e) => self.say(format!("Erro ao salvar a textura: {e}")),
        }
    }

    /// Executa a ação agora, ou pede confirmação se houver alterações não salvas.
    fn request(&mut self, p: Pending, ctx: &egui::Context) {
        if self.modified {
            self.confirm = Some(p);
        } else {
            self.run_pending(p, ctx);
        }
    }

    fn run_pending(&mut self, p: Pending, ctx: &egui::Context) {
        match p {
            Pending::New => self.new_document(),
            Pending::Open => self.open(),
            Pending::Demo => self.load_demo(),
            Pending::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    pub fn set_tool(&mut self, t: Tool) {
        self.tool = t;
        self.drag = Drag::None;
        self.say(format!("{}: {}", t.label(), t.hint()));
    }

    // ---------------------------------------------------------------- atalhos

    /// Voo estilo Roblox Studio: WASD anda, Q desce, E sobe, Shift devagar.
    fn fly_camera(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || self.confirm.is_some() || self.resize_dialog.is_some() || !matches!(self.drag, Drag::None) {
            return;
        }
        let (fwd, right, up, slow, dt) = ctx.input(|i| {
            if i.modifiers.command || i.modifiers.alt {
                return (0.0, 0.0, 0.0, false, 0.0);
            }
            let axis = |plus: Key, minus: Key| (i.key_down(plus) as i32 - i.key_down(minus) as i32) as f32;
            (axis(Key::W, Key::S), axis(Key::D, Key::A), axis(Key::E, Key::Q), i.modifiers.shift, i.stable_dt.min(0.05))
        });
        if fwd == 0.0 && right == 0.0 && up == 0.0 {
            return;
        }
        let step = self.fly_speed * if slow { 0.3 } else { 1.0 } * dt;
        self.cam.fly(fwd * step, right * step, up * step);
        ctx.request_repaint();
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || !matches!(self.drag, Drag::None) {
            return;
        }
        let (cmd, shift, alt) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift, i.modifiers.alt));
        let hit = |k: Key| ctx.input(|i| i.key_pressed(k));
        if alt {
            return;
        }
        if cmd {
            if hit(Key::Z) {
                if shift {
                    self.redo()
                } else {
                    self.undo()
                }
            } else if hit(Key::Y) {
                self.redo();
            } else if hit(Key::S) {
                self.save(shift);
            } else if hit(Key::O) {
                self.request(Pending::Open, ctx);
            } else if hit(Key::N) {
                self.request(Pending::New, ctx);
            } else if hit(Key::D) {
                self.duplicate_selected();
            } else if hit(Key::A) {
                self.select_all();
            } else if hit(Key::E) {
                if shift {
                    self.extrude_and_scale();
                } else {
                    self.extrude();
                }
            } else if hit(Key::J) {
                self.join_objects();
            } else if hit(Key::F) {
                self.make_face();
            } else if hit(Key::R) {
                self.rotate90(1);
            } else if hit(Key::T) {
                self.rotate90(0);
            } else if hit(Key::M) {
                self.optimize_selected();
            }
            // Como no Roblox Studio: Ctrl+1..4 = selecionar, mover, escalar, girar.
            for (k, t) in [(Key::Num1, Tool::Select), (Key::Num2, Tool::Move), (Key::Num3, Tool::Scale), (Key::Num4, Tool::Rotate)] {
                if hit(k) {
                    self.set_tool(t);
                }
            }
            return;
        }
        for t in Tool::ALL {
            if let Some(k) = Key::from_name(t.key()) {
                if hit(k) {
                    self.set_tool(t);
                }
            }
        }
        for (k, m) in [(Key::Num1, SelMode::Object), (Key::Num2, SelMode::Face), (Key::Num3, SelMode::Edge), (Key::Num4, SelMode::Vertex)] {
            if hit(k) {
                self.set_mode(m);
            }
        }
        if hit(Key::Delete) || hit(Key::Backspace) {
            self.delete_selected();
        }
        if hit(Key::Escape) {
            self.sel.clear();
        }
        if hit(Key::F) || hit(Key::Home) {
            self.frame_view();
        }
        if hit(Key::M) {
            self.merge_center();
        }
        if hit(Key::N) {
            self.flip_normals();
        }
        if hit(Key::J) {
            self.connect_verts();
        }
        if hit(Key::P) {
            self.separate();
        }
        if hit(Key::X) {
            std::mem::swap(&mut self.color, &mut self.color2);
        }
        if hit(Key::OpenBracket) {
            self.brush = (self.brush - 1).max(1);
        }
        if hit(Key::CloseBracket) {
            self.brush = (self.brush + 1).min(16);
        }
        if hit(Key::Comma) {
            self.step_shade(-1);
        }
        if hit(Key::Period) {
            self.step_shade(1);
        }
        if hit(Key::Z) {
            self.tile_rot = (self.tile_rot + 1) % 4;
        }
        if hit(Key::V) {
            self.tile_flip = !self.tile_flip;
        }
        if self.tool.is_tile() {
            let step = self.tile_sel[2].max(1) as f32 / self.doc.ppu as f32;
            if hit(Key::PageUp) {
                self.plane_offset += step;
            }
            if hit(Key::PageDown) {
                self.plane_offset -= step;
            }
            if hit(Key::Tab) {
                self.plane_axis = (self.plane_axis + 1) % 3;
            }
        } else if self.tool.is_transform() {
            // Setas: empurram a seleção um passo de grade, relativo à câmera.
            let flat = |v: Vec3| {
                let v = Vec3::new(v.x, 0.0, v.z);
                if v.x.abs() >= v.z.abs() {
                    Vec3::X * v.x.signum()
                } else {
                    Vec3::Z * v.z.signum()
                }
            };
            let right = flat(self.cam.right());
            let fwd = Vec3::Y.cross(right);
            for (k, d) in [
                (Key::ArrowRight, right),
                (Key::ArrowLeft, -right),
                (Key::ArrowUp, fwd),
                (Key::ArrowDown, -fwd),
                (Key::PageUp, Vec3::Y),
                (Key::PageDown, Vec3::NEG_Y),
            ] {
                if hit(k) {
                    self.nudge(d);
                }
            }
        }
    }

    /// Anda um tom na rampa de sombra/luz da cor atual (teclas , e .).
    fn step_shade(&mut self, dir: i32) {
        if self.color != self.ramp_seen {
            self.ramp_base = self.color;
        }
        let ramp = crate::color::ramp(self.ramp_base);
        let i = ramp.iter().position(|c| *c == self.color).unwrap_or(crate::color::RAMP / 2) as i32;
        let j = (i + dir).clamp(0, crate::color::RAMP as i32 - 1) as usize;
        self.color = ramp[j];
        self.ramp_seen = self.color;
        self.say(if dir < 0 { "Tom mais escuro (sombra)" } else { "Tom mais claro (luz)" });
    }

    /// Registra a cor atual nas últimas usadas.
    pub fn note_color(&mut self) {
        if self.tool == Tool::Eraser {
            return;
        }
        let c = self.color;
        self.recent.retain(|x| *x != c);
        self.recent.insert(0, c);
        self.recent.truncate(16);
    }

    // ---------------------------------------------------------------- menus

    fn menu_bar(&mut self, ctx: &egui::Context) {
        let theme = *self.theme();
        egui::TopBottomPanel::top("menu").frame(egui::Frame::new().fill(th::c(theme.header)).inner_margin(egui::Margin::symmetric(10, 5))).show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.label(egui::RichText::new("Arcana 3D").strong().size(14.5).color(theme.accent_text()));
                ui.add_space(10.0);
                ui.menu_button("Arquivo", |ui| {
                    if menu_item(ui, "Novo", "Ctrl+N") {
                        self.request(Pending::New, ctx);
                    }
                    if menu_item(ui, "Abrir…", "Ctrl+O") {
                        self.request(Pending::Open, ctx);
                    }
                    if menu_item(ui, "Salvar", "Ctrl+S") {
                        self.save(false);
                    }
                    if menu_item(ui, "Salvar como…", "Ctrl+Shift+S") {
                        self.save(true);
                    }
                    ui.separator();
                    if menu_item(ui, "Importar OBJ…", "") {
                        self.import_obj();
                    }
                    if menu_item(ui, "Exportar OBJ + PNG…", "") {
                        self.export(false);
                    }
                    if menu_item(ui, "Exportar glTF (.glb)…", "") {
                        self.export(true);
                    }
                    ui.separator();
                    if menu_item(ui, "Abrir cena de exemplo", "") {
                        self.request(Pending::Demo, ctx);
                    }
                    ui.separator();
                    if menu_item(ui, "Sair", "") {
                        self.request(Pending::Quit, ctx);
                    }
                });
                ui.menu_button("Editar", |ui| {
                    if menu_item(ui, "Desfazer", "Ctrl+Z") {
                        self.undo();
                    }
                    if menu_item(ui, "Refazer", "Ctrl+Shift+Z") {
                        self.redo();
                    }
                    ui.separator();
                    if menu_item(ui, "Selecionar tudo", "Ctrl+A") {
                        self.select_all();
                    }
                    if menu_item(ui, "Limpar seleção", "Esc") {
                        self.sel.clear();
                    }
                    ui.separator();
                    if menu_item(ui, "Duplicar", "Ctrl+D") {
                        self.duplicate_selected();
                    }
                    if menu_item(ui, "Apagar", "Del") {
                        self.delete_selected();
                    }
                    ui.separator();
                    if menu_item(ui, "Encaixar na grade", "") {
                        self.snap_to_grid();
                    }
                    if menu_item(ui, "Girar 90° (em pé)", "Ctrl+R") {
                        self.rotate90(1);
                    }
                    if menu_item(ui, "Tombar 90°", "Ctrl+T") {
                        self.rotate90(0);
                    }
                    ui.separator();
                    for (i, n) in ["Espelhar em X", "Espelhar em Y", "Espelhar em Z"].iter().enumerate() {
                        if menu_item(ui, n, "") {
                            self.mirror(i);
                        }
                    }
                    ui.separator();
                    for (i, n) in ["Duplicar espelhado em X", "Duplicar espelhado em Y", "Duplicar espelhado em Z"].iter().enumerate() {
                        if ui.add(egui::Button::new(*n)).on_hover_text("Cria a outra metade do objeto do outro lado do plano que passa pela origem e solda as duas").clicked() {
                            ui.close_menu();
                            self.mirror_copy(i);
                        }
                    }
                });
                ui.menu_button("Adicionar", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Tamanho");
                        for k in 0..3 {
                            ui.add(egui::DragValue::new(&mut self.prim_size[k]).speed(0.0625).range(0.0625..=64.0).prefix(["x ", "y ", "z "][k]));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Lados / degraus");
                        ui.add(egui::DragValue::new(&mut self.prim_sides).range(3..=32));
                    });
                    ui.separator();
                    for p in Prim::ALL {
                        let label = if p.uses_sides() { format!("{} ({})", p.label(), self.prim_sides) } else { p.label().to_string() };
                        if ui.button(label).clicked() {
                            self.add_primitive(p);
                            ui.close_menu();
                        }
                    }
                });
                ui.menu_button("Malha", |ui| {
                    if menu_item(ui, "Extrudir faces", "Ctrl+E") {
                        self.extrude();
                    }
                    if menu_item(ui, "Extrudir e escalar", "Ctrl+Shift+E") {
                        self.extrude_and_scale();
                    }
                    if menu_item(ui, "Inset (face interna)", "") {
                        self.inset();
                    }
                    if menu_item(ui, "Subdividir", "") {
                        self.subdivide();
                    }
                    if menu_item(ui, "Triangular", "") {
                        self.triangulate();
                    }
                    if menu_item(ui, "Inverter normais", "N") {
                        self.flip_normals();
                    }
                    ui.separator();
                    if menu_item(ui, "Criar face / ponte", "Ctrl+F") {
                        self.make_face();
                    }
                    if menu_item(ui, "Mesclar vértices no centro", "M") {
                        self.merge_center();
                    }
                    if menu_item(ui, "Dividir arestas ao meio", "") {
                        self.split_edges();
                    }
                    if menu_item(ui, "Conectar 2 vértices (cortar face)", "J") {
                        self.connect_verts();
                    }
                    if menu_item(ui, "Separar faces em novo objeto", "P") {
                        self.separate();
                    }
                    ui.separator();
                    if menu_item(ui, "Unir objetos (otimizado)", "Ctrl+J") {
                        self.join_objects();
                    }
                    if menu_item(ui, "Otimizar malha", "Ctrl+M") {
                        self.optimize_selected();
                    }
                    if menu_item(ui, "Soldar vértices próximos", "") {
                        self.weld();
                    }
                    ui.separator();
                    if menu_item(ui, "Booleana: União", "") {
                        self.boolean(BoolOp::Union);
                    }
                    if menu_item(ui, "Booleana: Subtrair", "") {
                        self.boolean(BoolOp::Subtract);
                    }
                    if menu_item(ui, "Booleana: Interseção", "") {
                        self.boolean(BoolOp::Intersect);
                    }
                });
                ui.menu_button("Textura", |ui| {
                    if menu_item(ui, "Importar PNG (tileset)…", "") {
                        self.import_texture();
                    }
                    if menu_item(ui, "Exportar PNG…", "") {
                        self.export_texture();
                    }
                    if menu_item(ui, "Redimensionar tela…", "") {
                        self.resize_dialog = Some((self.doc.tex.w, self.doc.tex.h));
                    }
                    ui.separator();
                    if menu_item(ui, "Refazer UV da seleção", "") {
                        self.auto_uv_selected();
                    }
                    if menu_item(ui, "Girar UV 90°", "") {
                        self.rotate_uv();
                    }
                    if menu_item(ui, "Espelhar UV na horizontal", "") {
                        self.flip_uv(false);
                    }
                    if menu_item(ui, "Espelhar UV na vertical", "") {
                        self.flip_uv(true);
                    }
                    if menu_item(ui, "Limpar pixels fora das faces", "") {
                        self.clear_unused_pixels();
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("Pixels por unidade");
                        ui.add(egui::DragValue::new(&mut self.doc.ppu).range(1..=128)).on_hover_text("Tamanho padrão do pixel: quantos pixels de textura cabem em 1 unidade do mundo");
                    });
                    ui.checkbox(&mut self.lock_texel, "Manter tamanho do pixel ao esticar")
                        .on_hover_text("Ao esticar ou escalar, a face ganha mais pixels em vez de esticar os que já tem");
                });
                ui.menu_button("Ver", |ui| {
                    ui.checkbox(&mut self.show_grid, "Grade");
                    ui.checkbox(&mut self.show_wire, "Arestas (wireframe)");
                    ui.checkbox(&mut self.lighting, "Sombreamento");
                    ui.checkbox(&mut self.cull, "Ocultar faces de costas");
                    ui.checkbox(&mut self.cam.ortho, "Câmera ortográfica");
                    ui.separator();
                    ui.menu_button("Tema", |ui| {
                        for (i, t) in th::THEMES.iter().enumerate() {
                            if ui.selectable_label(self.settings.theme == i, t.name).clicked() {
                                self.settings.theme = i;
                                ui.close_menu();
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tamanho da interface");
                        ui.add(egui::Slider::new(&mut self.settings.ui_scale, 0.8..=1.6).step_by(0.05).suffix("×"));
                    });
                    ui.separator();
                    ui.checkbox(&mut self.rmb_orbit, "Botão direito orbita em vez de olhar")
                        .on_hover_text("Desligado (padrão, como no Roblox Studio): botão direito olha em volta e Alt+botão direito orbita. Ligado: o contrário.");
                    ui.horizontal(|ui| {
                        ui.label("Velocidade do voo");
                        ui.add(egui::DragValue::new(&mut self.fly_speed).speed(0.25).range(0.5..=60.0));
                    });
                    ui.separator();
                    if menu_item(ui, "Enquadrar seleção", "F") {
                        self.frame_view();
                    }
                    if menu_item(ui, "Restaurar câmera", "") {
                        self.cam = Camera::default();
                    }
                });
                ui.menu_button("Ajuda", |ui| {
                    if menu_item(ui, "Atalhos e dicas", "") {
                        self.show_help = true;
                    }
                    if menu_item(ui, "Conectar uma IA (MCP)…", "") {
                        self.show_mcp = true;
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("tema").width(150.0).selected_text(theme.name).show_ui(ui, |ui| {
                        for (i, t) in th::THEMES.iter().enumerate() {
                            ui.selectable_value(&mut self.settings.theme, i, t.name);
                        }
                    });
                    ui.label(egui::RichText::new("Tema").color(theme.weak_text()));
                    ui.add_space(10.0);
                    let on = self.mcp_running();
                    let r = ui.add(egui::Button::new(egui::RichText::new(if on { "IA conectável" } else { "IA desligada" }).small()).frame(false));
                    kit::status_dot(ui, on);
                    if r.on_hover_text("Servidor MCP para uma IA criar e pintar modelos aqui. Clique para ver como conectar.").clicked() {
                        self.show_mcp = true;
                    }
                });
            });
        });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        let theme = *self.theme();
        egui::TopBottomPanel::bottom("status").frame(egui::Frame::new().fill(th::c(theme.header)).inner_margin(egui::Margin::symmetric(10, 4))).show(ctx, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (v, f, t) = self.doc.counts();
                ui.label(egui::RichText::new(format!("{} objetos · {v} vértices · {f} faces · {t} triângulos", self.doc.objects.len())).color(theme.weak_text()).small());
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&self.status).color(theme.accent_text())).truncate());
                });
            });
        });
    }

    // ---------------------------------------------------------------- painel esquerdo

    fn left_panel(&mut self, ctx: &egui::Context) {
        let theme = *self.theme();
        // Faixa de ferramentas com ícones, como a do Blender.
        egui::SidePanel::left("faixa").resizable(false).exact_width(50.0).frame(egui::Frame::new().fill(th::c(theme.header)).inner_margin(egui::Margin::symmetric(5, 8))).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 4.0);
            for (i, t) in Tool::ALL.into_iter().enumerate() {
                if i == 4 || i == 8 {
                    ui.add_space(4.0);
                    let (r, _) = ui.allocate_exact_size(egui::vec2(40.0, 1.0), Sense::hover());
                    ui.painter().line_segment([r.left_center() + egui::vec2(6.0, 0.0), r.right_center() - egui::vec2(6.0, 0.0)], Stroke::new(1.0_f32, th::c(theme.widget)));
                    ui.add_space(4.0);
                }
                let resp = kit::icon_button(ui, &theme, 40.0, self.tool == t, |p, r, col| kit::tool_icon(p, r, t, col));
                if resp.on_hover_text(format!("{}  [{}]\n{}", t.label(), t.key(), t.hint())).clicked() {
                    self.set_tool(t);
                }
            }
        });
        egui::SidePanel::left("ferramentas").resizable(false).exact_width(244.0).frame(egui::Frame::new().fill(th::c(theme.panel)).inner_margin(egui::Margin::symmetric(8, 8))).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(ui.available_width());
                let mut open = self.card_open("tool");
                kit::card(ui, &theme, self.tool.label(), &mut open, |ui| self.tool_options(ui));
                self.cards.insert("tool", open);
                self.mesh_buttons(ui, &theme);
            });
        });
    }

    fn tool_options(&mut self, ui: &mut egui::Ui) {
        if self.tool.is_paint() {
            ui.horizontal(|ui| {
                ui.label("Tamanho");
                ui.add(egui::Slider::new(&mut self.brush, 1..=16).suffix(" px"));
            });
            ui.label("Balde preenche:");
            ui.radio_value(&mut self.fill_mode, FillMode::Contiguous, "Área de mesma cor (na face)");
            ui.radio_value(&mut self.fill_mode, FillMode::Face, "A face inteira");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Espelho");
                ui.selectable_value(&mut self.symmetry, None, "Não");
                for (k, n) in ["X", "Y", "Z"].iter().enumerate() {
                    ui.selectable_value(&mut self.symmetry, Some(k), *n).on_hover_text("Pinta ao mesmo tempo o lado oposto do modelo neste eixo");
                }
            });
            if self.symmetry.is_some() {
                ui.checkbox(&mut self.sym_origin, "Espelhar pela origem do mundo").on_hover_text("Desligado: o espelho passa pelo centro do objeto pintado");
            }
            ui.label(egui::RichText::new("Shift+clique: linha reta desde o último pixel · , e . escurecem/clareiam a cor · a borracha deixa o pixel transparente (vira recorte).").weak().small());
        } else if self.tool.is_tile() {
            ui.horizontal(|ui| {
                ui.label("Grade do tile");
                let before = self.tile_size;
                egui::ComboBox::from_id_salt("tile_size").width(64.0).selected_text(format!("{} px", self.tile_size)).show_ui(ui, |ui| {
                    for s in [4, 8, 16, 32, 64] {
                        ui.selectable_value(&mut self.tile_size, s, format!("{s} px"));
                    }
                });
                if before != self.tile_size {
                    self.tile_sel = [0, 0, self.tile_size, self.tile_size];
                }
            });
            ui.label(format!("Tile: {}×{} px em ({}, {})", self.tile_sel[2], self.tile_sel[3], self.tile_sel[0], self.tile_sel[1]));
            ui.horizontal(|ui| {
                if ui.button(format!("Girar {}°", self.tile_rot as u32 * 90)).on_hover_text("Tecla Z").clicked() {
                    self.tile_rot = (self.tile_rot + 1) % 4;
                }
                ui.toggle_value(&mut self.tile_flip, "Espelhar").on_hover_text("Tecla V");
            });
            ui.add_space(4.0);
            ui.label("Plano de trabalho");
            ui.horizontal(|ui| {
                for (k, n) in ["X", "Y", "Z"].iter().enumerate() {
                    ui.selectable_value(&mut self.plane_axis, k, *n);
                }
                ui.add(egui::DragValue::new(&mut self.plane_offset).speed(0.0625).prefix("= "));
            });
            ui.label(egui::RichText::new("Tab troca o eixo · PgUp/PgDn move o plano · Alt+clique numa face leva o plano até ela").weak().small());
        } else {
            ui.checkbox(&mut self.snap, "Encaixar ao arrastar").on_hover_text("Segure Ctrl para inverter enquanto arrasta");
            ui.checkbox(&mut self.lock_texel, "Manter tamanho do pixel")
                .on_hover_text("Ao esticar ou escalar, a face ganha mais pixels de textura em vez de esticar os que já tem. O tamanho padrão fica em menu Textura, em \"Pixels por unidade\".");
            ui.horizontal(|ui| {
                ui.label("Passo");
                egui::ComboBox::from_id_salt("grid_step").width(96.0).selected_text(step_label(self.grid_step)).show_ui(ui, |ui| {
                    for s in [1.0, 0.5, 0.25, 0.125, 0.0625] {
                        ui.selectable_value(&mut self.grid_step, s, step_label(s));
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("Ângulo");
                egui::ComboBox::from_id_salt("angle_step").width(96.0).selected_text(format!("{}°", self.angle_step)).show_ui(ui, |ui| {
                    for s in [5.0, 15.0, 22.5, 45.0, 90.0] {
                        ui.selectable_value(&mut self.angle_step, s, format!("{s}°"));
                    }
                });
            });
        }
    }

    fn mesh_buttons(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let btn = |ui: &mut egui::Ui, label: &str, tip: &str| ui.add_sized([101.0, 24.0], egui::Button::new(label)).on_hover_text(tip).clicked();
        let mut open = self.card_open("malha");
        kit::card(ui, theme, "Malha", &mut open, |ui| {
            egui::Grid::new("mesh_ops").num_columns(2).spacing([4.0, 4.0]).show(ui, |ui| {
                if btn(ui, "Extrudir", "Puxa as faces selecionadas para fora (Ctrl+E)") {
                    self.extrude();
                }
                if btn(ui, "Inset", "Cria uma face menor dentro de cada face selecionada") {
                    self.inset();
                }
                ui.end_row();
                if btn(ui, "Subdividir", "Divide as faces em partes menores") {
                    self.subdivide();
                }
                if btn(ui, "Triangular", "Converte as faces em triângulos") {
                    self.triangulate();
                }
                ui.end_row();
                if btn(ui, "Criar face", "Fecha um buraco com 3+ vértices ou 2 arestas (Ctrl+F)") {
                    self.make_face();
                }
                if btn(ui, "Mesclar", "Funde os vértices selecionados no centro (M)") {
                    self.merge_center();
                }
                ui.end_row();
                if btn(ui, "Dividir aresta", "Cria um vértice no meio de cada aresta selecionada") {
                    self.split_edges();
                }
                if btn(ui, "Conectar", "Corta a face entre 2 vértices selecionados (J)") {
                    self.connect_verts();
                }
                ui.end_row();
                if btn(ui, "Inverter", "Inverte o lado de fora das faces (N)") {
                    self.flip_normals();
                }
                if btn(ui, "Separar", "Leva as faces selecionadas para um novo objeto (P)") {
                    self.separate();
                }
                ui.end_row();
                if btn(ui, "Duplicar", "Ctrl+D") {
                    self.duplicate_selected();
                }
                if btn(ui, "Apagar", "Del") {
                    self.delete_selected();
                }
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.label("Extrusão");
                ui.add(egui::DragValue::new(&mut self.extrude_dist).speed(0.0625).range(-16.0..=16.0));
                ui.label("Inset");
                ui.add(egui::DragValue::new(&mut self.inset_amount).speed(0.01).range(0.05..=0.95));
            });
            ui.horizontal(|ui| {
                ui.label("Escala da ponta");
                ui.add(egui::DragValue::new(&mut self.extrude_scale).speed(0.01).range(0.0..=8.0).suffix("×"))
                    .on_hover_text("1× = extrusão reta · menor que 1 afina a ponta (como um tronco de pirâmide) · maior que 1 alarga");
            });
            if ui.add_sized([ui.available_width(), 24.0], egui::Button::new("Extrudir e escalar a ponta")).on_hover_text("Extruda e já abre o gizmo de escala para ajustar a ponta arrastando (Ctrl+Shift+E)").clicked() {
                self.extrude_and_scale();
            }
        });
        self.cards.insert("malha", open);
        let mut open = self.card_open("juncoes");
        kit::card(ui, theme, "Junções", &mut open, |ui| {
            egui::Grid::new("join_ops").num_columns(2).spacing([4.0, 4.0]).show(ui, |ui| {
                if btn(ui, "Unir objetos", "Junta os objetos selecionados em um só: funde os sólidos, solda as emendas e reduz as faces (Ctrl+J)") {
                    self.join_objects();
                }
                if btn(ui, "Soldar", "Funde vértices mais próximos que a distância abaixo") {
                    self.weld();
                }
                ui.end_row();
                if btn(ui, "Otimizar", "Reduz as faces dos objetos selecionados sem mudar a forma nem a pintura (Ctrl+M)") {
                    self.optimize_selected();
                }
                if btn(ui, "Espelhar cópia", "Cria a outra metade do objeto no eixo X (outros eixos no menu Editar) e solda as duas") {
                    self.mirror_copy(0);
                }
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.label("Distância");
                ui.add(egui::DragValue::new(&mut self.weld_dist).speed(0.005).range(0.0001..=2.0));
            });
            ui.checkbox(&mut self.join_clean, "Otimizar ao unir")
                .on_hover_text("Ao unir/soldar: remove o que ficou por dentro, funde faces vizinhas no mesmo plano e descarta vértices sobrando. A pintura é preservada.");
            ui.label("Booleanas (2 objetos):");
            egui::Grid::new("bool_ops").num_columns(2).spacing([4.0, 4.0]).show(ui, |ui| {
                if btn(ui, "União", "Funde os dois sólidos e remove tudo que ficou por dentro") {
                    self.boolean(BoolOp::Union);
                }
                if btn(ui, "Subtrair", "Remove do primeiro objeto selecionado o volume do segundo") {
                    self.boolean(BoolOp::Subtract);
                }
                ui.end_row();
                if btn(ui, "Interseção", "Mantém só o volume em comum") {
                    self.boolean(BoolOp::Intersect);
                }
                ui.end_row();
            });
        });
        self.cards.insert("juncoes", open);
        let mut open = self.card_open("uv");
        kit::card(ui, theme, "UV", &mut open, |ui| {
            egui::Grid::new("uv_ops").num_columns(2).spacing([4.0, 4.0]).show(ui, |ui| {
                if btn(ui, "Refazer UV", "Dá a cada face selecionada um retângulo próprio, sem esticar os pixels") {
                    self.auto_uv_selected();
                }
                if btn(ui, "Girar UV", "Gira a textura da face em 90°") {
                    self.rotate_uv();
                }
                ui.end_row();
                if btn(ui, "Espelhar H", "Espelha a UV na horizontal") {
                    self.flip_uv(false);
                }
                if btn(ui, "Espelhar V", "Espelha a UV na vertical") {
                    self.flip_uv(true);
                }
                ui.end_row();
            });
            ui.add(egui::Label::new(egui::RichText::new("Com Selecionar/Mover ativo, arraste na textura para reposicionar a UV das faces selecionadas.").weak().small()).wrap());
        });
        self.cards.insert("uv", open);
    }

    // ---------------------------------------------------------------- painel direito

    fn right_panel(&mut self, ctx: &egui::Context) {
        let theme = *self.theme();
        egui::SidePanel::right("direita")
            .default_width(350.0)
            .width_range(290.0..=640.0)
            .frame(egui::Frame::new().fill(th::c(theme.panel)).inner_margin(egui::Margin::symmetric(8, 8)))
            .show(ctx, |ui| {
                egui::Frame::new().fill(th::c(theme.card)).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                    self.tex_editor_ui(ui);
                });
                ui.add_space(6.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut open = self.card_open("cor");
                    kit::card(ui, &theme, "Cor", &mut open, |ui| self.color_ui(ui));
                    self.cards.insert("cor", open);
                    let mut open = self.card_open("objetos");
                    let title = format!("Objetos ({})", self.doc.objects.len());
                    kit::card(ui, &theme, &title, &mut open, |ui| self.objects_ui(ui));
                    self.cards.insert("objetos", open);
                });
            });
    }

    fn color_ui(&mut self, ui: &mut egui::Ui) {
        let c32 = |c: Rgba| Color32::from_rgb(c[0], c[1], c[2]);
        ui.horizontal(|ui| {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(46.0, 46.0), Sense::click());
            let p = ui.painter();
            let back = egui::Rect::from_min_size(rect.min + egui::vec2(18.0, 18.0), egui::vec2(26.0, 26.0));
            let front = egui::Rect::from_min_size(rect.min, egui::vec2(30.0, 30.0));
            p.rect(back, 2.0, c32(self.color2), Stroke::new(1.0_f32, Color32::from_gray(160)), egui::StrokeKind::Inside);
            p.rect(front, 2.0, c32(self.color), Stroke::new(1.5_f32, Color32::WHITE), egui::StrokeKind::Inside);
            if resp.on_hover_text("Clique (ou tecla X) para trocar a cor principal pela secundária").clicked() {
                std::mem::swap(&mut self.color, &mut self.color2);
            }
            ui.vertical(|ui| {
                ui.strong("Principal");
                ui.monospace(format!("#{:02x}{:02x}{:02x}", self.color[0], self.color[1], self.color[2]));
            });
        });
        let mut c = c32(self.color);
        ui.spacing_mut().slider_width = (ui.available_width() - 90.0).clamp(120.0, 220.0);
        if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque) {
            self.color = [c.r(), c.g(), c.b(), 255];
        }
        if self.color != self.ramp_seen {
            self.ramp_base = self.color;
            self.ramp_seen = self.color;
        }
        let avail = ui.available_width();
        let mut pick = None;
        let row = |ui: &mut egui::Ui, colors: &[Rgba], current: Rgba, pick: &mut Option<Rgba>| {
            let size = ((avail - 2.0 * (colors.len() as f32 - 1.0)) / colors.len() as f32).clamp(14.0, 30.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                for c in colors {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, 22.0), Sense::click());
                    let selected = *c == current;
                    ui.painter().rect(
                        rect,
                        2.0,
                        c32(*c),
                        Stroke::new(if selected { 2.0_f32 } else { 1.0 }, if selected { Color32::WHITE } else { Color32::from_black_alpha(140) }),
                        egui::StrokeKind::Inside,
                    );
                    if resp.on_hover_text(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])).clicked() {
                        *pick = Some(*c);
                    }
                }
            });
        };
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.strong("Sombras e luzes");
            ui.label(egui::RichText::new("teclas , e .").weak().small());
        });
        row(ui, &crate::color::ramp(self.ramp_base), self.color, &mut pick);
        ui.strong("Tons vizinhos");
        row(ui, &crate::color::neighbors(self.ramp_base), self.color, &mut pick);
        if let Some(c) = pick {
            // Escolher um tom não recentraliza a rampa: dá para ir e voltar entre os tons.
            self.color = c;
            self.ramp_seen = c;
        }
        if !self.recent.is_empty() {
            ui.strong("Últimas usadas");
            let mut pick = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                for c in &self.recent {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), Sense::click());
                    let selected = *c == self.color;
                    ui.painter().rect(
                        rect,
                        2.0,
                        c32(*c),
                        Stroke::new(if selected { 2.0_f32 } else { 1.0 }, if selected { Color32::WHITE } else { Color32::from_black_alpha(140) }),
                        egui::StrokeKind::Inside,
                    );
                    if resp.clicked() {
                        pick = Some(*c);
                    }
                }
            });
            if let Some(c) = pick {
                self.color = c;
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.strong("Paleta");
            if ui.small_button("+ cor atual").clicked() && !self.doc.palette.contains(&self.color) {
                self.doc.palette.push(self.color);
            }
            ui.label(egui::RichText::new("botão direito remove").weak().small());
        });
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
            for (i, c) in self.doc.palette.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), Sense::click());
                let selected = *c == self.color;
                ui.painter().rect(
                    rect,
                    2.0,
                    c32(*c),
                    Stroke::new(if selected { 2.0_f32 } else { 1.0 }, if selected { Color32::WHITE } else { Color32::from_black_alpha(140) }),
                    egui::StrokeKind::Inside,
                );
                if resp.clicked() {
                    self.color = *c;
                }
                if resp.secondary_clicked() {
                    remove = Some(i);
                }
            }
        });
        if let Some(i) = remove {
            self.doc.palette.remove(i);
        }
    }

    fn objects_ui(&mut self, ui: &mut egui::Ui) {
        let mut clicked = None;
        for i in 0..self.doc.objects.len() {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.doc.objects[i].visible, "").on_hover_text("Visível");
                if let Some((ri, text)) = &mut self.rename {
                    if *ri == i {
                        let r = ui.text_edit_singleline(text);
                        r.request_focus();
                        if r.lost_focus() || ui.input(|inp| inp.key_pressed(Key::Enter)) {
                            if !text.trim().is_empty() {
                                self.doc.objects[i].name = text.trim().to_string();
                            }
                            self.rename = None;
                        }
                        return;
                    }
                }
                let selected = self.sel_mode == SelMode::Object && self.sel.objects.contains(&i);
                let faces = self.doc.objects[i].mesh.faces.len();
                let r = ui.selectable_label(selected, format!("{}  ({faces})", self.doc.objects[i].name));
                if r.double_clicked() {
                    self.rename = Some((i, self.doc.objects[i].name.clone()));
                } else if r.clicked() {
                    clicked = Some((i, ui.input(|inp| inp.modifiers.shift)));
                }
                r.on_hover_text("Clique seleciona · Shift soma · duplo clique renomeia");
            });
        }
        if let Some((i, add)) = clicked {
            if self.sel_mode != SelMode::Object || !add {
                self.sel.clear();
                self.primary = Some(i);
            }
            self.sel_mode = SelMode::Object;
            if add && self.sel.objects.contains(&i) {
                self.sel.objects.remove(&i);
            } else {
                self.sel.objects.insert(i);
            }
            if !self.tool.is_transform() {
                self.tool = Tool::Select;
            }
        }
        if self.doc.objects.is_empty() {
            ui.label(egui::RichText::new("Vazio — use o menu Adicionar.").weak());
        }
    }

    // ---------------------------------------------------------------- janelas

    fn windows(&mut self, ctx: &egui::Context) {
        let mut open = self.show_help;
        egui::Window::new("Atalhos e dicas").open(&mut open).resizable(false).collapsible(false).default_width(620.0).show(ctx, |ui| {
            let rows = [
                ("Câmera", "W A S D: voar · Q / E: descer / subir · Shift: devagar · botão direito + roda: velocidade do voo · botão direito: olhar em volta · Alt+direito: orbitar · meio ou Shift+direito: arrastar a vista · roda: zoom · F: focar na seleção"),
                ("Ferramentas", "C selecionar · G mover · R girar · L escalar (ou Ctrl+1 a 4, como no Roblox Studio) · B pincel · O borracha · K balde · I conta-gotas · T tile · U tile na face"),
                ("Seleção", "1 objeto · 2 face · 3 aresta · 4 vértice · Shift soma · arrastar = caixa · Ctrl+A tudo · Esc limpa"),
                ("Mover", "Setas: um passo de grade · PgUp/PgDn: sobe/desce · Ctrl+R gira 90° · Ctrl+T tomba 90° · Ctrl+D duplica"),
                ("Malha", "Ctrl+E extrudir · Ctrl+Shift+E extrudir e escalar · Ctrl+F criar face · M mesclar · J conectar · N inverter · P separar · Ctrl+J unir · Ctrl+M otimizar · Del apagar"),
                ("Pintura", "Shift+clique: linha reta desde o último pixel · Alt+clique captura cor · X troca as cores · [ ] tamanho · , e . tom mais escuro / mais claro · Espelho X/Y/Z no painel"),
                ("Tiles", "Arraste na textura para escolher o tile · clique no plano para colocar · Z gira · V espelha · Tab eixo · PgUp/PgDn move o plano"),
                ("Geral", "Ctrl+Z desfazer · Ctrl+Shift+Z refazer · Ctrl+S salvar · Ctrl+O abrir · Ctrl+N novo"),
            ];
            let width = (ctx.screen_rect().width() - 80.0).clamp(260.0, 640.0);
            ui.set_width(width);
            egui::Grid::new("help").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                for (k, v) in rows {
                    ui.strong(k);
                    ui.scope(|ui| {
                        ui.set_max_width(width - 110.0);
                        ui.add(egui::Label::new(v).wrap());
                    });
                    ui.end_row();
                }
            });
            ui.separator();
            ui.label("Tamanho do pixel: ao esticar ou escalar, a face ganha pixels novos (na cor predominante dela) em vez de esticar a pintura. O padrão fica em menu Textura, em \"Pixels por unidade\".");
            ui.label("Junção: selecione as peças e use \"Unir objetos\" — sólidos que se tocam ou se atravessam viram um só, o que ficou por dentro some e as faces no mesmo plano são fundidas, sem perder a pintura.");
        });
        self.show_help = open;

        let mut open = self.show_mcp;
        let mut toggle = None;
        egui::Window::new("Conectar uma IA (MCP)").open(&mut open).resizable(false).collapsible(false).default_width(560.0).show(ctx, |ui| {
            let width = (ctx.screen_rect().width() - 80.0).clamp(260.0, 560.0);
            ui.set_width(width);
            let theme = *self.theme();
            ui.add(egui::Label::new("O Arcana 3D tem um servidor MCP embutido: uma IA (Claude Code, Cindy, Cursor e outras) pode criar formas, extrudir, unir, pintar pixel por pixel e tirar capturas do viewport. Você vê tudo acontecer ao vivo e pode desfazer com Ctrl+Z.").wrap());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                kit::status_dot(ui, self.mcp_running());
                match &self.mcp {
                    Some(m) if m.error.is_none() => ui.label(egui::RichText::new(format!("Servidor ligado em {}", crate::mcp::url())).color(theme.accent_text())),
                    Some(m) => ui.colored_label(egui::Color32::from_rgb(230, 120, 90), m.error.clone().unwrap_or_default()),
                    None => ui.label("Servidor desligado"),
                };
            });
            let mut enabled = self.settings.mcp_enabled;
            if ui.checkbox(&mut enabled, "Ligar o servidor ao abrir o programa").changed() {
                toggle = Some(enabled);
            }
            ui.separator();
            let block = |ui: &mut egui::Ui, title: &str, text: &str| {
                ui.strong(title);
                ui.horizontal(|ui| {
                    let mut t = text.to_string();
                    ui.add(egui::TextEdit::multiline(&mut t).code_editor().desired_rows(text.lines().count()).desired_width(width - 80.0).interactive(true));
                    if ui.button("Copiar").clicked() {
                        ui.ctx().copy_text(text.to_string());
                    }
                });
                ui.add_space(4.0);
            };
            block(ui, "Claude Code (abre o app sozinho se estiver fechado)", "claude mcp add arcana3d -- ~/.local/bin/arcana3d mcp");
            block(ui, "Clientes com HTTP (Streamable HTTP)", &crate::mcp::url());
            block(ui, "Clientes com arquivo de configuração (stdio)", "{\n  \"mcpServers\": {\n    \"arcana3d\": { \"command\": \"arcana3d\", \"args\": [\"mcp\"] }\n  }\n}");
            ui.add(egui::Label::new(egui::RichText::new("Só aceita conexões deste computador. A porta pode ser trocada com a variável ARCANA_MCP_PORT.").small().color(theme.weak_text())).wrap());
        });
        self.show_mcp = open;
        if let Some(on) = toggle {
            self.settings.mcp_enabled = on;
            if on && self.mcp.is_none() {
                self.mcp = Some(crate::mcp::Server::start(ctx.clone()));
            } else if on && !self.mcp_running() {
                self.mcp = Some(crate::mcp::Server::start(ctx.clone()));
            }
            if !on {
                self.status = "O servidor da IA para de vez quando o programa for reaberto.".into();
            }
        }

        if let Some(p) = self.confirm {
            let mut choice = None;
            egui::Window::new("Alterações não salvas").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
                ui.label("O modelo atual tem alterações que ainda não foram salvas.");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Salvar e continuar").clicked() {
                        choice = Some(2);
                    }
                    if ui.button("Descartar alterações").clicked() {
                        choice = Some(1);
                    }
                    if ui.button("Cancelar").clicked() {
                        choice = Some(0);
                    }
                });
            });
            match choice {
                Some(0) => self.confirm = None,
                Some(1) => {
                    self.confirm = None;
                    self.run_pending(p, ctx);
                }
                Some(_) => {
                    self.confirm = None;
                    self.save(false);
                    if !self.modified {
                        self.run_pending(p, ctx);
                    }
                }
                None => {}
            }
        }

        if let Some((mut w, mut h)) = self.resize_dialog {
            let mut keep = true;
            let mut apply = false;
            egui::Window::new("Redimensionar textura").collapsible(false).resizable(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Largura");
                    ui.add(egui::DragValue::new(&mut w).range(1..=4096));
                    ui.label("Altura");
                    ui.add(egui::DragValue::new(&mut h).range(1..=4096));
                });
                ui.label(egui::RichText::new("O conteúdo fica no canto superior esquerdo; as UVs não mudam.").weak());
                ui.horizontal(|ui| {
                    apply = ui.button("Aplicar").clicked();
                    if ui.button("Cancelar").clicked() {
                        keep = false;
                    }
                });
            });
            self.resize_dialog = if keep && !apply { Some((w, h)) } else { None };
            if apply {
                self.push_undo();
                self.doc.tex_mut().resize_canvas(w, h);
                self.tex_dirty = true;
                self.tex_fit = true;
                self.say(format!("Textura agora tem {w}×{h} px"));
            }
        }
    }

    // ---------------------------------------------------------------- automação de teste

    /// Executa ações passadas em ARCANA_SCRIPT (usado para testar por captura de tela).
    fn run_script(&mut self) {
        for cmd in std::mem::take(&mut self.script) {
            let (name, arg) = cmd.split_once(':').unwrap_or((cmd.as_str(), ""));
            match name {
                "demo" => self.load_demo(),
                "tool" => {
                    if let Some(t) = Tool::ALL.into_iter().find(|t| t.key().eq_ignore_ascii_case(arg)) {
                        self.set_tool(t);
                    }
                }
                "mode" => self.set_mode(match arg {
                    "face" => SelMode::Face,
                    "edge" => SelMode::Edge,
                    "vertex" => SelMode::Vertex,
                    _ => SelMode::Object,
                }),
                "selall" => self.select_all(),
                "sel" => {
                    for part in arg.split('+') {
                        if let Ok(i) = part.parse::<usize>() {
                            if self.sel.objects.is_empty() {
                                self.primary = Some(i);
                            }
                            self.sel.objects.insert(i);
                        }
                    }
                }
                "face" => {
                    if let Some((o, f)) = arg.split_once('.') {
                        if let (Ok(o), Ok(f)) = (o.parse(), f.parse()) {
                            self.sel.faces.insert((o, f));
                        }
                    }
                }
                "add" => {
                    if let Some(p) = Prim::ALL.into_iter().find(|p| format!("{p:?}").eq_ignore_ascii_case(arg)) {
                        self.add_primitive(p);
                    }
                }
                "move" => {
                    let v: Vec<f32> = arg.split('/').filter_map(|x| x.parse().ok()).collect();
                    if v.len() == 3 {
                        for (o, vs) in self.sel.verts_by_obj(&self.doc, self.sel_mode) {
                            for i in vs {
                                self.doc.objects[o].mesh.verts[i as usize] += Vec3::new(v[0], v[1], v[2]);
                            }
                        }
                    }
                }
                "op" => match arg {
                    "extrude" => self.extrude(),
                    "extrudescale" => self.extrude_and_scale(),
                    "redo" => self.redo(),
                    "weld" => self.weld(),
                    "makeface" => self.make_face(),
                    "merge" => self.merge_center(),
                    "separate" => self.separate(),
                    "split" => self.split_edges(),
                    "autouv" => self.auto_uv_selected(),
                    "duplicate" => self.duplicate_selected(),
                    "inset" => self.inset(),
                    "subdivide" => self.subdivide(),
                    "join" => self.join_objects(),
                    "optimize" => self.optimize_selected(),
                    "mirrorcopy" => self.mirror_copy(0),
                    "rot90" => self.rotate90(1),
                    "union" => self.boolean(BoolOp::Union),
                    "subtract" => self.boolean(BoolOp::Subtract),
                    "intersect" => self.boolean(BoolOp::Intersect),
                    "delete" => self.delete_selected(),
                    "undo" => self.undo(),
                    "frame" => self.frame_view(),
                    _ => {}
                },
                "wire" => self.show_wire = true,
                "clear" => self.sel.clear(),
                "color" => {
                    if let Ok(h) = u32::from_str_radix(arg, 16) {
                        self.color = [(h >> 16) as u8, (h >> 8) as u8, h as u8, 255];
                    }
                }
                "brush" => self.brush = arg.parse().unwrap_or(1),
                "stroke" => {
                    let v: Vec<f32> = arg.split('/').filter_map(|x| x.parse().ok()).collect();
                    if v.len() == 4 {
                        self.test_stroke = Some([v[0], v[1], v[2], v[3]]);
                    }
                }
                "tilesel" => {
                    let v: Vec<i32> = arg.split('/').filter_map(|x| x.parse().ok()).collect();
                    if v.len() == 4 {
                        self.tile_sel = [v[0], v[1], v[2], v[3]];
                    }
                }
                "plane" => {
                    if let Some((a, o)) = arg.split_once('/') {
                        self.plane_axis = a.parse().unwrap_or(1);
                        self.plane_offset = o.parse().unwrap_or(0.0);
                    }
                }
                "help" => self.show_help = true,
                "mcphelp" => self.show_mcp = true,
                "theme" => self.settings.theme = arg.parse().unwrap_or(0),
                "lock" => self.lock_texel = arg != "0",
                "escale" => self.extrude_scale = arg.parse().unwrap_or(1.0),
                "sym" => self.symmetry = ["x", "y", "z"].iter().position(|a| *a == arg),
                "scale" => {
                    let v: Vec<f32> = arg.split('/').filter_map(|x| x.parse().ok()).collect();
                    if v.len() == 3 {
                        self.scale_selection(Vec3::new(v[0], v[1], v[2]));
                    }
                }
                "cam" => {
                    let v: Vec<f32> = arg.split('/').filter_map(|x| x.parse().ok()).collect();
                    if v.len() == 3 {
                        self.cam.yaw = v[0];
                        self.cam.pitch = v[1];
                        self.cam.dist = v[2];
                    }
                }
                _ => {}
            }
        }
    }

    pub fn mcp_running(&self) -> bool {
        self.mcp.as_ref().map_or(false, |m| m.error.is_none())
    }

    fn handle_shot(&mut self, ctx: &egui::Context) {
        if self.handle_mcp_shot(ctx) {
            return;
        }
        let Some(path) = self.shot.clone() else { return };
        ctx.request_repaint();
        if self.shot_frame == 0 && self.input.is_empty() && self.frame_no >= 8 {
            self.shot_frame = self.frame_no + 4;
        }
        if self.frame_no == self.shot_frame {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let image = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = image {
            let r = image::save_buffer(&path, img.as_raw(), img.width() as u32, img.height() as u32, image::ColorType::Rgba8);
            println!("captura: {path} {:?}", r.map_err(|e| e.to_string()));
            self.shot = None;
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn step_label(s: f32) -> String {
    match s {
        x if x == 1.0 => "1 unidade".into(),
        x if x == 0.5 => "1/2".into(),
        x if x == 0.25 => "1/4".into(),
        x if x == 0.125 => "1/8".into(),
        _ => "1/16 (1 px)".into(),
    }
}

impl eframe::App for App {
    /// Entrada roteirizada (ARCANA_INPUT), um evento por quadro — só para testes.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.shot.is_none() && self.input.is_empty() {
            return;
        }
        raw.modifiers = self.input_mods;
        if self.frame_no < 5 {
            return;
        }
        let Some(ev) = self.input.pop_front() else { return };
        let (name, arg) = ev.split_once(':').unwrap_or((ev.as_str(), ""));
        let button = |b: egui::PointerButton, pressed: bool, pos: Pos2, m: egui::Modifiers| egui::Event::PointerButton { pos, button: b, pressed, modifiers: m };
        match name {
            "m" => {
                let v: Vec<f32> = arg.split(',').filter_map(|x| x.parse().ok()).collect();
                if v.len() == 2 {
                    self.input_pos = Pos2::new(v[0], v[1]);
                    raw.events.push(egui::Event::PointerMoved(self.input_pos));
                }
            }
            "d" => raw.events.push(button(egui::PointerButton::Primary, true, self.input_pos, self.input_mods)),
            "u" => raw.events.push(button(egui::PointerButton::Primary, false, self.input_pos, self.input_mods)),
            "rd" => raw.events.push(button(egui::PointerButton::Secondary, true, self.input_pos, self.input_mods)),
            "ru" => raw.events.push(button(egui::PointerButton::Secondary, false, self.input_pos, self.input_mods)),
            "w" => raw.events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, arg.parse().unwrap_or(0.0)), modifiers: self.input_mods }),
            "k" => {
                if let Some(key) = Key::from_name(arg) {
                    raw.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: self.input_mods });
                    raw.events.push(egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: self.input_mods });
                }
            }
            // "s:<comando>": roda um comando de ARCANA_SCRIPT no meio da entrada roteirizada.
            "s" => self.script.push(arg.to_string()),
            "kd" | "ku" => {
                if let Some(key) = Key::from_name(arg) {
                    raw.events.push(egui::Event::Key { key, physical_key: None, pressed: name == "kd", repeat: false, modifiers: self.input_mods });
                }
            }
            "mod" => {
                self.input_mods = match arg {
                    "shift" => egui::Modifiers::SHIFT,
                    "ctrl" => egui::Modifiers::COMMAND | egui::Modifiers::CTRL,
                    "alt" => egui::Modifiers::ALT,
                    _ => egui::Modifiers::NONE,
                };
                raw.modifiers = self.input_mods;
            }
            _ => {}
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.frame_no += 1;
        if self.frame_no >= 3 && !self.script.is_empty() {
            self.run_script();
        }
        self.sel.sanitize(&self.doc);
        if self.primary.map_or(false, |p| p >= self.doc.objects.len()) {
            self.primary = None;
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.modified && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Pending::Quit);
        }
        if self.tex_last_size != (self.doc.tex.w, self.doc.tex.h) {
            self.tex_last_size = (self.doc.tex.w, self.doc.tex.h);
            self.tex_fit = true;
        }
        self.sync_look(ctx);
        self.poll_mcp();
        self.shortcuts(ctx);
        self.fly_camera(ctx);
        self.menu_bar(ctx);
        self.status_bar(ctx);
        self.sel.sanitize(&self.doc);
        self.left_panel(ctx);
        self.sel.sanitize(&self.doc);
        self.right_panel(ctx);
        self.sel.sanitize(&self.doc);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| self.viewport_ui(ui, frame));
        self.windows(ctx);
        if self.gc_pending && matches!(self.drag, Drag::None) {
            self.gc_pending = false;
            if self.doc.gc_allocs() {
                self.tex_dirty = true;
            }
        }

        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "sem título".into());
        let title = format!("{name}{} — Arcana 3D", if self.modified { " •" } else { "" });
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        self.handle_shot(ctx);
    }
}
