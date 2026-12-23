use crate::{
    css::CustomTheme,
    i18n::tr,
    ui_kit::*,
};
use rust_glass::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreset {
    #[default]
    Default,
    Emerald,
    Ocean,
    Sakura,
    Sunset,
    Crimson,
    Arctic,
    Catppuccin,
    Obsidian,
}

impl ThemePreset {
    pub const ALL: [Self; 9] = [
        Self::Default,
        Self::Emerald,
        Self::Ocean,
        Self::Sakura,
        Self::Sunset,
        Self::Crimson,
        Self::Arctic,
        Self::Catppuccin,
        Self::Obsidian,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Dynamic Default",
            Self::Emerald => "Emerald Pulse",
            Self::Ocean => "Ocean Cyan",
            Self::Sakura => "Sakura Rose",
            Self::Sunset => "Sunset Amber",
            Self::Crimson => "Crimson Velvet",
            Self::Arctic => "Arctic Frost",
            Self::Catppuccin => "Catppuccin",
            Self::Obsidian => "OLED Obsidian",
        }
    }

    /// `(accent, bg_top, bg_bottom, glow)`
    pub fn palette(self) -> (Color, Color, Color, Color) {
        match self {
            Self::Default => (
                Color::hex(0xc0adff),
                Color::hex(0x211c38),
                Color::hex(0x090911),
                Color::hex(0x8b6dff),
            ),
            Self::Emerald => (
                Color::hex(0x34d399),
                Color::hex(0x0d261f),
                Color::hex(0x060d0b),
                Color::hex(0x10b981),
            ),
            Self::Ocean => (
                Color::hex(0x38bdf8),
                Color::hex(0x0b1f33),
                Color::hex(0x060b14),
                Color::hex(0x0ea5e9),
            ),
            Self::Sakura => (
                Color::hex(0xfb7185),
                Color::hex(0x2b1020),
                Color::hex(0x0d060b),
                Color::hex(0xf43f5e),
            ),
            Self::Sunset => (
                Color::hex(0xfbbf24),
                Color::hex(0x29180b),
                Color::hex(0x0d0905),
                Color::hex(0xf59e0b),
            ),
            Self::Crimson => (
                Color::hex(0xff4d6d),
                Color::hex(0x2d0914),
                Color::hex(0x0b0407),
                Color::hex(0xe11d48),
            ),
            Self::Arctic => (
                Color::hex(0x93c5fd),
                Color::hex(0x142033),
                Color::hex(0x080c14),
                Color::hex(0x60a5fa),
            ),
            Self::Catppuccin => (
                Color::hex(0xcba6f7),
                Color::hex(0x1e1e2e),
                Color::hex(0x11111b),
                Color::hex(0x89b4fa),
            ),
            Self::Obsidian => (
                Color::hex(0xe2e8f0),
                Color::hex(0x090a0f),
                Color::hex(0x030306),
                Color::hex(0x64748b),
            ),
        }
    }

    pub fn default_artwork_blend(self) -> f32 {
        match self {
            Self::Default => 1.0,
            Self::Obsidian => 0.14,
            _ => 0.32,
        }
    }
}

pub const QUICK_SWATCHES: &[(&str, u32)] = &[
    ("Lavender", 0xc0adff),
    ("Emerald", 0x34d399),
    ("Cyan", 0x38bdf8),
    ("Cobalt", 0x60a5fa),
    ("Rose", 0xfb7185),
    ("Crimson", 0xff4d6d),
    ("Orange", 0xfb923c),
    ("Amber", 0xfbbf24),
    ("Pink", 0xf472b6),
    ("Pearl", 0xf1f5f9),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemePrefs {
    pub preset: ThemePreset,
    pub use_custom_accent: bool,
    pub accent_hue: f32,
    pub accent_sat: f32,
    pub accent_val: f32,
    pub tint_background: bool,
    pub artwork_blend: f32,
    pub glass_tint: f32,
    pub glass_blur: f32,
    pub surface_glow: f32,
}

impl Default for ThemePrefs {
    fn default() -> Self {
        let (h, s, v) = ACCENT.to_hsv();
        Self {
            preset: ThemePreset::Default,
            use_custom_accent: false,
            accent_hue: h,
            accent_sat: s,
            accent_val: v,
            tint_background: false,
            artwork_blend: 1.0,
            glass_tint: 0.22,
            glass_blur: 32.0,
            surface_glow: 0.0,
        }
    }
}

impl ThemePrefs {
    pub fn is_stock_default(&self) -> bool {
        self.preset == ThemePreset::Default
            && !self.use_custom_accent
            && !self.tint_background
            && (self.artwork_blend - 1.0).abs() < 0.005
            && (self.glass_tint - 0.22).abs() < 0.005
            && (self.glass_blur - 32.0).abs() < 0.2
            && self.surface_glow < 0.01
    }

    pub fn select_preset(&mut self, preset: ThemePreset) {
        self.preset = preset;
        let (acc, _, _, _) = preset.palette();
        let (h, s, v) = acc.to_hsv();
        self.accent_hue = h;
        self.accent_sat = s;
        self.accent_val = v;
        self.use_custom_accent = false;
        self.tint_background = preset != ThemePreset::Default;
        self.artwork_blend = preset.default_artwork_blend();
        self.surface_glow = if preset == ThemePreset::Default {
            0.0
        } else if preset == ThemePreset::Obsidian {
            0.08
        } else {
            0.22
        };
    }

    pub fn set_custom_color(&mut self, color: Color) {
        let (h, s, v) = color.to_hsv();
        self.accent_hue = h;
        self.accent_sat = s;
        self.accent_val = v;
        self.use_custom_accent = true;
        if !self.tint_background && self.preset == ThemePreset::Default {
            self.tint_background = true;
            self.artwork_blend = 0.38;
            self.surface_glow = 0.2;
        }
    }

    pub fn resolve_accent(&self) -> Color {
        if self.use_custom_accent {
            Color::from_hsv(
                self.accent_hue.rem_euclid(1.0),
                self.accent_sat.clamp(0.0, 1.0),
                self.accent_val.clamp(0.25, 1.0),
            )
        } else {
            self.preset.palette().0
        }
    }

    pub fn resolve_background(&self) -> (Color, Color, Color) {
        let accent = self.resolve_accent();
        if self.use_custom_accent {
            let (h, s, _) = accent.to_hsv();
            let top = Color::from_hsv(h, (s * 0.72).clamp(0.08, 0.72), 0.17);
            let bottom = Color::from_hsv(h, (s * 0.62).clamp(0.05, 0.58), 0.055);
            let glow = Color::from_hsv(h, s.max(0.45), 0.86);
            (top, bottom, glow)
        } else {
            let (_, top, bottom, glow) = self.preset.palette();
            (top, bottom, glow)
        }
    }

    pub fn to_custom_theme(&self) -> CustomTheme {
        if self.is_stock_default() {
            return CustomTheme::default();
        }

        let accent = self.resolve_accent();
        let (bg_top, bg_bottom, glow_col) = self.resolve_background();
        let ink = high_contrast_ink(accent);
        let glow_strength = self.surface_glow.clamp(0.0, 1.0);
        let soft_play_bottom = Color::WHITE.lerp(accent, 0.42);
        let soft_active_bottom = Color::WHITE.lerp(accent, 0.34);

        let mut theme = CustomTheme {
            accent: Some(accent),
            ink: Some(ink),
            play_bg: Some(Color::WHITE),
            play_bg_bottom: Some(soft_play_bottom),
            play_color: Some(ink),
            button_active_bg: Some(Color::WHITE),
            button_active_bg_bottom: Some(soft_active_bottom),
            button_active_color: Some(ink),
            glass_tint: Some(self.glass_tint.clamp(0.05, 0.85)),
            blur: Some(self.glass_blur.clamp(8.0, 48.0)),
            ..CustomTheme::default()
        };

        if self.tint_background {
            theme.bg_top = Some(bg_top);
            theme.bg_bottom = Some(bg_bottom);
            theme.bg_glow = Some(glow_col.fade(0.42));
            theme.wallpaper_opacity = Some(self.artwork_blend.clamp(0.0, 1.0));
        }

        if glow_strength > 0.01 {
            let surf_top = Color::WHITE.lerp(accent, glow_strength * 0.48).fade(0.115);
            let surf_bot = Color::WHITE.lerp(accent, glow_strength * 0.32).fade(0.055);
            let surf_border = Color::WHITE.lerp(accent, glow_strength * 0.65).fade(0.18);
            let btn_bg = Color::WHITE.lerp(accent, glow_strength * 0.35).fade(0.13);
            let btn_hover = accent.fade(0.24 + glow_strength * 0.14);
            theme.surface_bg = Some(surf_top);
            theme.surface_bg_bottom = Some(surf_bot);
            theme.surface_border = Some(surf_border);
            theme.button_bg = Some(btn_bg);
            theme.button_hover_bg = Some(btn_hover);
            theme.button_border = Some(surf_border);
        }

        theme
    }

    pub fn to_css_string(&self) -> String {
        let accent = self.resolve_accent();
        let (bg_top, bg_bottom, glow) = self.resolve_background();
        format!(
            "/* Generated by Rustify Theme Studio ({}) */\n\
:root {{\n\
  --accent: #{:06x};\n\
  --bg-top: #{:06x};\n\
  --bg-bottom: #{:06x};\n\
  --bg-glow: rgba({}, {}, {}, 0.42);\n\
  --wallpaper-opacity: {:.2};\n\
  --glass-tint: {:.2};\n\
  --blur: {:.0}px;\n\
}}\n",
            self.preset.label(),
            accent.to_hex(),
            bg_top.to_hex(),
            bg_bottom.to_hex(),
            (glow.r * 255.0).round() as u8,
            (glow.g * 255.0).round() as u8,
            (glow.b * 255.0).round() as u8,
            self.artwork_blend.clamp(0.0, 1.0),
            self.glass_tint.clamp(0.05, 0.85),
            self.glass_blur.clamp(8.0, 48.0),
        )
    }
}

pub fn high_contrast_ink(accent: Color) -> Color {
    let (h, s, _) = accent.to_hsv();
    Color::from_hsv(h, (s * 0.55).clamp(0.12, 0.55), 0.12)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThemeStudioAction {
    pub changed: bool,
    pub export_css: bool,
}

pub fn draw_theme_studio(ui: &mut Ui, prefs: &mut ThemePrefs) -> ThemeStudioAction {
    let mut act = ThemeStudioAction::default();
    let accent = prefs.resolve_accent();
    let (bg_top, bg_bottom, glow_col) = prefs.resolve_background();
    let hex_label = format!("#{:06X}", accent.to_hex());

    let avail_w = ui.available_width();
    let cols: usize = if avail_w >= 620. {
        3
    } else if avail_w >= 390. {
        2
    } else {
        1
    };
    let preset_rows = ThemePreset::ALL.len().div_ceil(cols);
    let preset_row_h = 56.;
    let preset_gap = 10.;
    let presets_h = preset_rows as f32 * preset_row_h + (preset_rows.saturating_sub(1)) as f32 * preset_gap;

    let card_h = 18.  // top padding
        + 44.         // header + live preview badge
        + 14.         // gap
        + 22.         // presets label
        + 8.
        + presets_h
        + 18.         // gap
        + 22.         // accent color label
        + 8.
        + 36.         // quick swatches row
        + 12.
        + 32.         // rainbow hue slider
        + 10.
        + 32.         // sat slider
        + 10.
        + 32.         // brightness slider
        + 18.         // divider + gap
        + 22.         // glass & background label
        + 8.
        + 36.         // tint background switch row
        + 10.
        + 32.         // artwork blend slider
        + 10.
        + 32.         // glass tint slider
        + 10.
        + 32.         // glass blur slider
        + 10.
        + 32.         // card glow slider
        + 18.         // footer buttons gap
        + 36.         // footer action row
        + 18.;        // bottom padding

    let card = row(ui, card_h);
    surface(ui, card, 22., 0.12);

    let pad = 18.;
    let inner_w = (card.width() - pad * 2.).max(120.);
    let mut y = pad;

    // 1. Header + live theme preview pill
    let head = sub(card, pad, y, inner_w, 44.);
    text(
        ui,
        sub(head, 0., 0., (inner_w - 190.).max(100.), 24.),
        tr("Theme Studio"),
        18.,
        Weight::Bold,
        WHITE,
    );
    text(
        ui,
        sub(head, 0., 23., (inner_w - 190.).max(100.), 20.),
        tr("Pick a Liquid Glass preset or craft your own color palette."),
        13.,
        Weight::Regular,
        MUTED,
    );

    // Miniature live preview pill on right
    let preview = sub(head, inner_w - 172., 4., 172., 36.);
    {
        let mut p = ui.painter();
        p.gradient(preview, Corner::Capsule, bg_top, bg_bottom, vec2(0.2, 1.));
        p.fill(
            Rect::from_center_size(vec2(preview.left() + 20., preview.center().y), vec2(18., 18.)),
            Corner::Capsule,
            accent,
        );
        p.stroke(preview, Corner::Capsule, 1., accent.fade(0.55));
        p.shadow(
            Rect::from_center_size(vec2(preview.left() + 20., preview.center().y), vec2(18., 18.)),
            Corner::Capsule,
            10.,
            glow_col.fade(0.65),
        );
    }
    text(
        ui,
        sub(preview, 36., 0., 80., 36.),
        &hex_label,
        13.,
        Weight::Semibold,
        WHITE,
    );
    let badge_label = if prefs.use_custom_accent {
        tr("Custom")
    } else {
        tr("Preset")
    };
    center(
        ui,
        sub(preview, 114., 8., 50., 20.),
        badge_label,
        11.,
        Weight::Medium,
        MUTED,
    );

    y += 44. + 14.;

    // 2. Curated Theme Presets Grid
    text(
        ui,
        sub(card, pad, y, inner_w, 22.),
        tr("Theme presets"),
        13.5,
        Weight::Semibold,
        MUTED,
    );
    y += 30.;

    let col_w = (inner_w - preset_gap * (cols as f32 - 1.)) / cols as f32;
    for (idx, preset) in ThemePreset::ALL.iter().copied().enumerate() {
        let col = idx % cols;
        let row_i = idx / cols;
        let cell = sub(
            card,
            pad + col as f32 * (col_w + preset_gap),
            y + row_i as f32 * (preset_row_h + preset_gap),
            col_w,
            preset_row_h,
        );
        let selected = prefs.preset == preset && !prefs.use_custom_accent;
        let (r, hv) = hit(ui, ("theme-preset", idx), cell, preset.label());
        let d = press(ui, &r);
        let sel_t = ui
            .ctx
            .animate_bool(r.id.with("sel"), selected, Tuning::SNAP);
        let box_r = cell.shrink(d * 1.5);
        let (p_acc, p_top, p_bot, p_glow) = preset.palette();

        {
            let mut p = ui.painter();
            p.gradient(
                box_r,
                16.,
                p_top.lerp(Color::WHITE, hv * 0.08 + sel_t * 0.06),
                p_bot,
                vec2(0.25, 1.),
            );
            // Soft ambient right-side glow inside preset preview card
            let orb = Rect::from_center_size(
                vec2(box_r.left() + 26., box_r.center().y),
                vec2(26., 26.),
            );
            p.shadow(orb, Corner::Capsule, 12., p_glow.fade(0.55));
            p.gradient(
                orb,
                Corner::Capsule,
                Color::WHITE.lerp(p_acc, 0.55),
                p_acc,
                vec2(0.2, 1.),
            );
            if sel_t > 0.01 {
                p.icon(
                    orb.center(),
                    13.,
                    Icon::Check,
                    high_contrast_ink(p_acc).fade(sel_t),
                );
            }
            p.stroke(
                box_r,
                16.,
                if selected { 1.6 } else { 1.0 },
                Color::white(0.13 + hv * 0.12).lerp(p_acc.fade(0.9), sel_t),
            );
        }

        text(
            ui,
            sub(box_r, 48., 10., (box_r.width() - 56.).max(20.), 20.),
            tr(preset.label()),
            13.5,
            Weight::Semibold,
            WHITE,
        );
        text(
            ui,
            sub(box_r, 48., 30., (box_r.width() - 56.).max(20.), 16.),
            &format!("#{:06X}", p_acc.to_hex()),
            11.,
            Weight::Regular,
            MUTED,
        );

        if r.clicked() {
            prefs.select_preset(preset);
            act.changed = true;
        }
    }

    y += presets_h + 18.;

    // 3. Accent Swatches + Custom Color Picker
    text(
        ui,
        sub(card, pad, y, inner_w, 22.),
        tr("Accent & custom color"),
        13.5,
        Weight::Semibold,
        MUTED,
    );
    y += 30.;

    let sw_row = sub(card, pad, y, inner_w, 36.);
    let sw_count = QUICK_SWATCHES.len();
    let sw_size = 28.;
    let sw_gap = ((inner_w - sw_count as f32 * sw_size) / (sw_count as f32 - 1.).max(1.)).clamp(6., 18.);
    for (i, &(name, hex)) in QUICK_SWATCHES.iter().enumerate() {
        let sx = sw_row.left() + i as f32 * (sw_size + sw_gap);
        if sx + sw_size > sw_row.right() + 1. {
            break;
        }
        let col = Color::hex(hex);
        let rect_s = rect(sx, sw_row.center().y - sw_size * 0.5, sw_size, sw_size);
        let active = accent.to_hex() == hex;
        let (r, hv) = hit(ui, ("theme-swatch", i), rect_s, name);
        let d = press(ui, &r);
        let draw_r = rect_s.expand(hv * 2. - d * 2.);
        {
            let mut p = ui.painter();
            if active || hv > 0.05 {
                p.shadow(draw_r, Corner::Capsule, 10., col.fade(0.6));
            }
            p.fill(draw_r, Corner::Capsule, col);
            p.stroke(
                draw_r,
                Corner::Capsule,
                if active { 2.2 } else { 1.0 },
                if active {
                    Color::WHITE
                } else {
                    Color::white(0.28)
                },
            );
            if active {
                p.icon(draw_r.center(), 13., Icon::Check, high_contrast_ink(col));
            }
        }
        if r.clicked() {
            prefs.set_custom_color(col);
            act.changed = true;
        }
    }
    y += 48.;

    // Rainbow Hue Spectrum Slider
    if draw_hue_bar(ui, sub(card, pad, y, inner_w, 32.), &mut prefs.accent_hue) {
        prefs.use_custom_accent = true;
        if !prefs.tint_background && prefs.preset == ThemePreset::Default {
            prefs.tint_background = true;
            prefs.artwork_blend = 0.38;
        }
        act.changed = true;
    }
    y += 42.;

    // Saturation slider
    if draw_labeled_slider(
        ui,
        "theme-sat",
        sub(card, pad, y, inner_w, 32.),
        tr("Saturation"),
        &format!("{}%", (prefs.accent_sat * 100.).round() as i32),
        &mut prefs.accent_sat,
        0.0..=1.0,
        accent,
    ) {
        prefs.use_custom_accent = true;
        act.changed = true;
    }
    y += 42.;

    // Brightness slider
    if draw_labeled_slider(
        ui,
        "theme-val",
        sub(card, pad, y, inner_w, 32.),
        tr("Brightness"),
        &format!("{}%", (prefs.accent_val * 100.).round() as i32),
        &mut prefs.accent_val,
        0.35..=1.0,
        accent,
    ) {
        prefs.use_custom_accent = true;
        act.changed = true;
    }
    y += 50.;

    // Divider line
    ui.painter().line(
        vec2(card.left() + pad, card.top() + y - 10.),
        vec2(card.right() - pad, card.top() + y - 10.),
        1.,
        Color::white(0.11),
    );

    // 4. Glass & Background Atmosphere Controls
    text(
        ui,
        sub(card, pad, y, inner_w, 22.),
        tr("Glass & backdrop"),
        13.5,
        Weight::Semibold,
        MUTED,
    );
    y += 30.;

    // Toggle: Tint background with theme color
    let bg_row = sub(card, pad, y, inner_w, 36.);
    text(
        ui,
        sub(bg_row, 0., 0., inner_w - 70., 36.),
        tr("Colorize background gradient"),
        14.,
        Weight::Medium,
        WHITE,
    );
    let mut tint_bg = prefs.tint_background;
    if ui
        .in_rect("theme-tint-bg", sub(bg_row, inner_w - 56., 2., 56., 32.), |ui| {
            ui.add(Toggle::new(&mut tint_bg).scale(0.86))
        })
        .changed()
    {
        prefs.tint_background = tint_bg;
        if tint_bg && prefs.artwork_blend > 0.9 {
            prefs.artwork_blend = 0.35;
        }
        act.changed = true;
    }
    y += 46.;

    // Artwork Blend slider
    if draw_labeled_slider(
        ui,
        "theme-art-blend",
        sub(card, pad, y, inner_w, 32.),
        tr("Artwork blend"),
        &format!("{}%", (prefs.artwork_blend * 100.).round() as i32),
        &mut prefs.artwork_blend,
        0.0..=1.0,
        accent,
    ) {
        prefs.tint_background = true;
        act.changed = true;
    }
    y += 42.;

    // Glass Tint slider
    if draw_labeled_slider(
        ui,
        "theme-glass-tint",
        sub(card, pad, y, inner_w, 32.),
        tr("Glass frost"),
        &format!("{}%", (prefs.glass_tint * 100.).round() as i32),
        &mut prefs.glass_tint,
        0.05..=0.80,
        accent,
    ) {
        act.changed = true;
    }
    y += 42.;

    // Glass Blur slider
    if draw_labeled_slider(
        ui,
        "theme-glass-blur",
        sub(card, pad, y, inner_w, 32.),
        tr("Glass blur"),
        &format!("{} px", prefs.glass_blur.round() as i32),
        &mut prefs.glass_blur,
        8.0..=48.0,
        accent,
    ) {
        act.changed = true;
    }
    y += 42.;

    // Card Accent Tint slider
    if draw_labeled_slider(
        ui,
        "theme-surface-glow",
        sub(card, pad, y, inner_w, 32.),
        tr("Card color tint"),
        &format!("{}%", (prefs.surface_glow * 100.).round() as i32),
        &mut prefs.surface_glow,
        0.0..=1.0,
        accent,
    ) {
        act.changed = true;
    }
    y += 50.;

    // 5. Footer actions: Export to custom.css & Reset
    let foot = sub(card, pad, y, inner_w, 36.);
    let exp_w = (ui.ctx.measure(tr("Save to custom.css"), 14., Weight::Semibold).x + 52.).min(inner_w * 0.58);
    if pill(
        ui,
        "theme-export-css",
        sub(foot, 0., 0., exp_w, 36.),
        tr("Save to custom.css"),
        Some(Icon::Pencil),
        false,
    ) {
        act.export_css = true;
    }

    let rst_w = (ui.ctx.measure(tr("Reset theme"), 14., Weight::Semibold).x + 48.).min(inner_w - exp_w - 10.);
    if rst_w > 60.
        && pill(
            ui,
            "theme-reset",
            sub(foot, exp_w + 10., 0., rst_w, 36.),
            tr("Reset theme"),
            Some(Icon::Repeat),
            false,
        )
    {
        *prefs = ThemePrefs::default();
        act.changed = true;
    }

    act
}

fn draw_hue_bar(ui: &mut Ui, area: Rect, hue: &mut f32) -> bool {
    let label_w = (area.width() * 0.28).clamp(88., 150.);
    let val_w = 54.;
    let bar_w = (area.width() - label_w - val_w - 16.).max(60.);
    text(
        ui,
        sub(area, 0., 0., label_w, area.height()),
        tr("Hue"),
        14.,
        Weight::Medium,
        WHITE,
    );

    let track_hit = sub(area, label_w + 8., 2., bar_w, area.height() - 4.);
    let track = Rect::from_center_size(track_hit.center(), vec2(bar_w, 12.));
    let id = ui.make_id("theme-hue-bar");
    let r = ui.interact(id, track_hit, Sense::Drag);
    if r.hovered || r.held {
        ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
    }

    let mut changed = false;
    if (r.pressed || r.held) && ui.ctx.input.pointer.is_some() {
        if let Some(pt) = ui.ctx.input.pointer {
            let next = ((pt.x - track.left()) / track.width().max(1.)).clamp(0.0, 0.999);
            if (next - *hue).abs() > 0.001 {
                *hue = next;
                changed = true;
            }
        }
    }

    let segments = 36usize;
    let seg_w = track.width() / segments as f32;
    let mut p = ui.painter();
    for i in 0..segments {
        let t0 = i as f32 / segments as f32;
        let t1 = (i + 1) as f32 / segments as f32;
        let seg = rect(track.left() + i as f32 * seg_w, track.top(), seg_w + 0.7, track.height());
        let corner = if i == 0 || i + 1 == segments {
            Corner::Radius(6.)
        } else {
            Corner::Radius(0.)
        };
        p.gradient(
            seg,
            corner,
            Color::from_hsv(t0, 0.92, 0.96),
            Color::from_hsv(t1, 0.92, 0.96),
            vec2(1., 0.),
        );
    }
    p.stroke(track, Corner::Capsule, 1., Color::white(0.24));

    let knob_x = track.left() + hue.clamp(0.0, 1.0) * track.width();
    let knob_c = Color::from_hsv(*hue, 0.92, 0.98);
    let knob = Rect::from_center_size(
        vec2(knob_x, track.center().y),
        Vec2::splat(if r.held { 21. } else { 18. }),
    );
    p.shadow(knob, Corner::Capsule, 8., Color::black(0.45));
    p.fill(knob, Corner::Capsule, knob_c);
    p.stroke(knob, Corner::Capsule, 2.2, Color::WHITE);
    drop(p);

    center(
        ui,
        sub(area, area.width() - val_w, 0., val_w, area.height()),
        &format!("{}°", (hue.clamp(0., 1.) * 360.).round() as i32),
        12.5,
        Weight::Semibold,
        MUTED,
    );

    changed
}

#[allow(clippy::too_many_arguments)]
fn draw_labeled_slider(
    ui: &mut Ui,
    id: &str,
    area: Rect,
    label: &str,
    readout: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    tint: Color,
) -> bool {
    let label_w = (area.width() * 0.28).clamp(88., 150.);
    let val_w = 54.;
    let slider_w = (area.width() - label_w - val_w - 16.).max(60.);

    text(
        ui,
        sub(area, 0., 0., label_w, area.height()),
        label,
        14.,
        Weight::Medium,
        WHITE,
    );

    let slider_rect = sub(area, label_w + 8., 0., slider_w, area.height());
    let resp = ui.in_rect(id, slider_rect, |ui| {
        ui.add(
            Slider::new(value, range)
                .width(slider_w)
                .scale(0.76)
                .tint(tint),
        )
    });

    center(
        ui,
        sub(area, area.width() - val_w, 0., val_w, area.height()),
        readout,
        12.5,
        Weight::Semibold,
        MUTED,
    );

    resp.changed()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::css;

    #[test]
    fn stock_default_theme_is_neutral() {
        let prefs = ThemePrefs::default();
        assert!(prefs.is_stock_default());
        assert_eq!(prefs.to_custom_theme(), CustomTheme::default());
    }

    #[test]
    fn selecting_preset_builds_complete_custom_theme() {
        for preset in ThemePreset::ALL {
            let mut prefs = ThemePrefs::default();
            prefs.select_preset(preset);
            let theme = prefs.to_custom_theme();
            if preset == ThemePreset::Default {
                assert_eq!(theme, CustomTheme::default());
            } else {
                assert_eq!(theme.accent, Some(preset.palette().0));
                assert!(theme.bg_top.is_some());
                assert!(theme.bg_bottom.is_some());
                assert!(theme.play_bg_bottom.is_some());
            }
        }
    }

    #[test]
    fn custom_color_and_css_export_round_trip() {
        let mut prefs = ThemePrefs::default();
        prefs.set_custom_color(Color::hex(0x34d399));
        prefs.glass_blur = 38.0;
        prefs.glass_tint = 0.42;

        let css_out = prefs.to_css_string();
        let (parsed, count) = css::parse_css_with_stats(&css_out);
        assert!(count >= 6);
        assert_eq!(parsed.accent, Some(Color::hex(0x34d399)));
        assert_eq!(parsed.blur, Some(38.0));
        assert!((parsed.glass_tint.or(parsed.glass_opacity).unwrap() - 0.42).abs() < 0.01);
    }

    #[test]
    fn theme_studio_renders_and_handles_preset_click() {
        use rust_glass::input::Event::*;
        for width in [960.0_f32, 420.0_f32] {
            let mut prefs = ThemePrefs::default();
            let mut ctx = Context::new();
            ctx.theme.dark = true;
            ctx.begin_frame(vec2(width, 980.0), 1.0, 0.0, &[]);
            region(&mut ctx, "settings-test", rect(16., 16., width - 32., 940.), |ui| {
                let act = draw_theme_studio(ui, &mut prefs);
                assert!(!act.changed);
                assert!(!act.export_css);
            });
            ctx.end_frame();
        }

        // Click the second preset card ("Emerald Pulse") at desktop width
        let mut prefs = ThemePrefs::default();
        let mut ctx = Context::new();
        ctx.theme.dark = true;
        // Card starts at (16, 16), pad=18, presets start at y = 16 + 18 + 44 + 14 + 30 = 122
        // 3 columns across inner_w = 928 - 36 = 892 -> col 1 center around x = 16 + 18 + 290 + 10 + 140 = 474, y = 150
        let click_pos = vec2(474., 150.);
        let mut saw_change = false;
        for (n, ev) in [
            (0, vec![PointerMoved(click_pos)]),
            (1, vec![PointerDown]),
            (2, vec![PointerUp]),
        ] {
            ctx.begin_frame(vec2(960., 980.), 1.0, n as f64 / 60., &ev);
            region(&mut ctx, "settings-click", rect(16., 16., 928., 940.), |ui| {
                let act = draw_theme_studio(ui, &mut prefs);
                if act.changed {
                    saw_change = true;
                }
            });
            ctx.end_frame();
        }
        assert!(saw_change, "clicking Emerald Pulse preset card should trigger theme change");
        assert_eq!(prefs.preset, ThemePreset::Emerald);
    }
}
