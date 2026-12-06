//! Interface themes (dark, in the spirit of Blender) and saved preferences.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy)]
pub struct Theme {
    /// English display name.
    pub name: &'static str,
    /// Brazilian Portuguese display name.
    pub name_pt: &'static str,
    /// Background of the side panels.
    pub panel: [u8; 3],
    /// Menu bar, status bar and tool strip.
    pub header: [u8; 3],
    /// Cards inside the panels.
    pub card: [u8; 3],
    /// Text fields, lists and the texture editor background.
    pub field: [u8; 3],
    pub widget: [u8; 3],
    pub widget_hover: [u8; 3],
    pub accent: [u8; 3],
    pub text: [u8; 3],
    /// 3D viewport background (top and bottom, for a subtle gradient).
    pub viewport_top: [u8; 3],
    #[allow(dead_code)]
    pub viewport_bottom: [u8; 3],
    pub grid: [u8; 3],
}

pub const THEMES: [Theme; 5] = [
    Theme {
        name: "Blender Dark",
        name_pt: "Blender Escuro",
        panel: [48, 48, 48],
        header: [35, 35, 35],
        card: [56, 56, 56],
        field: [29, 29, 29],
        widget: [84, 84, 84],
        widget_hover: [101, 101, 101],
        accent: [71, 114, 179],
        text: [230, 230, 230],
        viewport_top: [61, 61, 61],
        viewport_bottom: [48, 48, 48],
        grid: [104, 104, 104],
    },
    Theme {
        name: "Blender Graphite",
        name_pt: "Blender Grafite",
        panel: [36, 36, 38],
        header: [26, 26, 28],
        card: [44, 44, 47],
        field: [20, 20, 22],
        widget: [64, 64, 68],
        widget_hover: [80, 80, 86],
        accent: [86, 128, 194],
        text: [222, 222, 226],
        viewport_top: [44, 44, 46],
        viewport_bottom: [32, 32, 34],
        grid: [88, 88, 92],
    },
    Theme {
        name: "Midnight",
        name_pt: "Meia-noite",
        panel: [26, 29, 38],
        header: [19, 21, 28],
        card: [33, 37, 48],
        field: [15, 17, 23],
        widget: [46, 52, 68],
        widget_hover: [60, 68, 88],
        accent: [92, 141, 239],
        text: [220, 226, 240],
        viewport_top: [30, 34, 46],
        viewport_bottom: [17, 19, 27],
        grid: [86, 96, 122],
    },
    Theme {
        name: "Arcana",
        name_pt: "Arcana",
        panel: [30, 31, 40],
        header: [22, 23, 30],
        card: [38, 39, 51],
        field: [17, 18, 24],
        widget: [55, 56, 74],
        widget_hover: [70, 72, 95],
        accent: [214, 120, 40],
        text: [228, 226, 236],
        viewport_top: [33, 34, 46],
        viewport_bottom: [22, 23, 31],
        grid: [92, 94, 120],
    },
    Theme {
        name: "Forest",
        name_pt: "Floresta",
        panel: [30, 35, 33],
        header: [22, 26, 24],
        card: [37, 43, 41],
        field: [17, 20, 19],
        widget: [52, 62, 58],
        widget_hover: [66, 79, 74],
        accent: [76, 175, 122],
        text: [224, 232, 228],
        viewport_top: [36, 42, 40],
        viewport_bottom: [24, 28, 27],
        grid: [86, 100, 95],
    },
];

pub fn c(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]))
}

impl Theme {
    pub fn get(i: usize) -> &'static Theme {
        &THEMES[i.min(THEMES.len() - 1)]
    }

    /// Name shown in the interface, in the current language.
    pub fn display_name(&self) -> &'static str {
        tr!(self.name, self.name_pt)
    }

    pub fn weak_text(&self) -> Color32 {
        mix(self.text, self.panel, 0.42)
    }

    /// Lighter accent color, for text on top of the panel background.
    pub fn accent_text(&self) -> Color32 {
        mix(self.accent, [255, 255, 255], 0.35)
    }

    /// Applies the theme and the modern style (rounded corners, more breathing room).
    pub fn apply(&self, ctx: &egui::Context) {
        let mut v = egui::Visuals::dark();
        let text = c(self.text);
        v.override_text_color = None;
        v.panel_fill = c(self.panel);
        v.window_fill = c(self.card);
        v.extreme_bg_color = c(self.field);
        v.faint_bg_color = c(self.card);
        v.code_bg_color = c(self.field);
        v.hyperlink_color = self.accent_text();
        v.window_stroke = Stroke::new(1.0_f32, mix(self.card, [0, 0, 0], 0.45));
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(8);
        v.window_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(110) };
        v.popup_shadow = Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(100) };
        v.selection.bg_fill = c(self.accent);
        v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        v.slider_trailing_fill = true;
        v.striped = false;

        let w = &mut v.widgets;
        let radius = CornerRadius::same(6);
        w.noninteractive.bg_fill = c(self.panel);
        w.noninteractive.weak_bg_fill = c(self.panel);
        w.noninteractive.bg_stroke = Stroke::new(1.0_f32, mix(self.panel, [0, 0, 0], 0.35));
        w.noninteractive.fg_stroke = Stroke::new(1.0_f32, text);
        w.noninteractive.corner_radius = radius;
        for (state, fill, stroke_t) in [
            (&mut w.inactive, c(self.widget), 0.0),
            (&mut w.hovered, c(self.widget_hover), 0.25),
            (&mut w.active, mix(self.widget_hover, self.accent, 0.35), 0.5),
            (&mut w.open, c(self.widget_hover), 0.25),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = if stroke_t > 0.0 { Stroke::new(1.0_f32, mix(self.widget_hover, [255, 255, 255], stroke_t * 0.4)) } else { Stroke::NONE };
            state.fg_stroke = Stroke::new(1.0_f32, text);
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
        ctx.set_visuals(v);

        ctx.style_mut(|s| {
            s.spacing.item_spacing = egui::vec2(6.0, 6.0);
            s.spacing.button_padding = egui::vec2(9.0, 4.0);
            s.spacing.interact_size = egui::vec2(36.0, 24.0);
            s.spacing.window_margin = Margin::same(12);
            s.spacing.menu_margin = Margin::same(8);
            s.spacing.indent = 16.0;
            s.spacing.slider_rail_height = 6.0;
            s.text_styles = [
                (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
                (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
                (TextStyle::Button, FontId::new(13.5, FontFamily::Proportional)),
                (TextStyle::Heading, FontId::new(17.0, FontFamily::Proportional)),
                (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
            ]
            .into();
        });
    }
}

/// Preferences that persist between program launches.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: usize,
    pub ui_scale: f32,
    pub fly_speed: f32,
    pub rmb_orbit: bool,
    pub lock_texel: bool,
    pub mcp_enabled: bool,
    /// Interface language code ("en" or "pt-BR").
    #[serde(default = "default_language")]
    pub language: String,
}

fn default_language() -> String {
    "en".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: 0, ui_scale: 1.0, fly_speed: 6.0, rmb_orbit: false, lock_texel: true, mcp_enabled: true, language: default_language() }
    }
}

fn settings_path() -> Option<std::path::PathBuf> {
    // %APPDATA% on Windows, $XDG_CONFIG_HOME or ~/.config on Linux and macOS.
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(std::path::PathBuf::from)
    } else {
        None
    }
    .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from))
    .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    Some(base.join("arcana3d").join("settings.json"))
}

impl Settings {
    pub fn load() -> Settings {
        settings_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        if let Some(p) = settings_path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(s) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(p, s);
            }
        }
    }
}
