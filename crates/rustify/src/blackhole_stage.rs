//! Lightweight "Black Hole Stage" mode: adaptive backdrop, live local clock,
//! 5-card coverflow carousel, smooth Lyric Focus split with kinetic lyrics,
//! and a zero-glass floating PLAYER STYLE popover.
//!
//! Performance contract:
//! - 0 new GPU textures / FBOs (reuses existing `Art` covers, `Art::wallpaper`,
//!   `glow`, and `Movie` NV12 video when in `Cinematic` preset).
//! - 0 `Panel`, `painter.glass()`, or `painter.blur()` passes inside the stage.
//! - Adaptive repaint cadence: 0 Hz extra wakeups when paused/idle, 60 fps only
//!   during active transitions or karaoke sweeps.

use super::*;
use menus::Menu;
use playback::active_line;
use rust_glass::widgets::scroll::{scroll_to, set_scroll_offset};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StagePreset {
    #[default]
    Classic,
    Cinematic,
    Stage,
}

impl StagePreset {
    pub const ALL: [Self; 3] = [Self::Classic, Self::Cinematic, Self::Stage];

    pub fn title(self) -> &'static str {
        match self {
            Self::Classic => tr("Classic"),
            Self::Cinematic => tr("Cinematic"),
            Self::Stage => tr("Stage"),
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Classic => tr("Carousel and clock."),
            Self::Cinematic => tr("Video, cover art, big lyrics."),
            Self::Stage => tr("Big clock, floating controls."),
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Classic => Icon::Layers,
            Self::Cinematic => Icon::Photo,
            Self::Stage => Icon::Clock,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageLayout {
    #[default]
    Standard,
    LyricFocus,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct StageStylePrefs {
    pub enabled: bool,
    pub preset: StagePreset,
    pub layout: StageLayout,
    pub other_songs_dimmed: bool,
    pub show_clock: bool,
}

impl Default for StageStylePrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            preset: StagePreset::Classic,
            layout: StageLayout::Standard,
            other_songs_dimmed: true,
            show_clock: true,
        }
    }
}

/// Curated compact swatches shown in the PLAYER STYLE popover.
const POPOVER_SWATCHES: [(&str, u32); 7] = [
    ("Lavender", 0xc0adff),
    ("Emerald", 0x34d399),
    ("Cyan", 0x38bdf8),
    ("Rose", 0xfb7185),
    ("Crimson", 0xff4d6d),
    ("Amber", 0xfbbf24),
    ("Pearl", 0xf1f5f9),
];

/// Local wall-clock breakdown without external date/time crates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalClock {
    pub year: u16,
    /// 1..=12
    pub month: u8,
    /// 1..=31
    pub day: u8,
    /// 0 = Sunday ..= 6 = Saturday
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl LocalClock {
    pub fn format_date(&self) -> String {
        const DAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
        const MONTHS: [&str; 12] = [
            "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
        ];
        let wd = DAYS[(self.weekday as usize) % 7];
        let mo = MONTHS[self.month.saturating_sub(1).min(11) as usize];
        format!("{wd} {mo} {}", self.day)
    }

    pub fn format_time(&self) -> String {
        format!("{:02}:{:02}", self.hour % 24, self.minute % 60)
    }
}

/// Converts a UNIX timestamp (seconds since 1970-01-01 00:00:00 UTC) into a
/// calendar + clock breakdown using Howard Hinnant's civil-from-days formula.
#[cfg(any(not(windows), test))]
pub fn clock_from_unix_secs(secs: i64) -> LocalClock {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = (rem / 3_600) as u8;
    let minute = ((rem % 3_600) / 60) as u8;
    let second = (rem % 60) as u8;
    // 1970-01-01 was Thursday (4).
    let weekday = (days + 4).rem_euclid(7) as u8;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = (mp + if mp < 10 { 3 } else { -9 }) as u8;
    let year = (y + i64::from(month <= 2)).clamp(0, u16::MAX as i64) as u16;

    LocalClock {
        year,
        month,
        day,
        weekday,
        hour,
        minute,
        second,
    }
}

/// Reads the host local time on Windows via `GetLocalTime` (zero extra crates),
/// falling back to UTC `SystemTime` on non-Windows targets.
pub fn local_clock() -> LocalClock {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct SystemTimeWin {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
        }
        let mut st = SystemTimeWin::default();
        unsafe {
            GetLocalTime(&mut st);
        }
        LocalClock {
            year: st.year,
            month: (st.month as u8).clamp(1, 12),
            day: (st.day as u8).clamp(1, 31),
            weekday: (st.day_of_week % 7) as u8,
            hour: (st.hour % 24) as u8,
            minute: (st.minute % 60) as u8,
            second: (st.second % 60) as u8,
        }
    }
    #[cfg(not(windows))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        clock_from_unix_secs(secs)
    }
}

/// Computed layout for one card in the 5-card coverflow carousel (`-2..=+2`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardSlot {
    pub offset: i8,
    pub rect: Rect,
    pub corner: f32,
    pub alpha: f32,
    pub shade: f32,
    pub interactive: bool,
    pub z_order: u8,
}

fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Computes the 5-card perspective fan in back-to-front draw order:
/// `[-2, +2, -1, +1, 0]`.
pub fn carousel_slots(
    area: Rect,
    lyric_t: f32,
    preset: StagePreset,
    other_songs_dimmed: bool,
    slide_px: f32,
) -> [CardSlot; 5] {
    let lt = lyric_t.clamp(0., 1.);
    let aspect = match preset {
        StagePreset::Cinematic => 0.65,
        StagePreset::Classic | StagePreset::Stage => 0.77,
    };
    let h_frac = match preset {
        StagePreset::Cinematic => 0.88,
        StagePreset::Classic => 0.80,
        StagePreset::Stage => 0.76,
    };
    let base_h = (area.height() * h_frac).clamp(170., 490.);
    let base_w = (base_h * aspect).min(area.width() * 0.42).max(120.);
    let base_h = (base_w / aspect).min(area.height() * 0.92);

    // Gently reduce card size in Lyric Focus when the window is compact so
    // the right-hand kinetic lyrics column always gets generous room.
    let focus_scale = if area.width() < 920. { 0.86 } else { 0.94 };
    let scale0 = lerp_f32(1.0, focus_scale, lt);
    let w0 = base_w * scale0;
    let h0 = base_h * scale0;

    let std_cx = area.center().x;
    let focus_cx = (area.left() + (area.width() * 0.255).max(w0 * 0.56 + 18.))
        .min(area.center().x - w0 * 0.25);
    let cx = lerp_f32(std_cx, focus_cx, lt) + slide_px;
    let cy = area.center().y;

    let make = |offset: i8| -> CardSlot {
        let abs = offset.unsigned_abs();
        let sign = (offset as f32).signum();
        let (scale, step_mul, drop_mul, base_alpha, base_shade, z_order) = match abs {
            0 => (1.00, 0.00, 0.00, 1.00, 0.00, 2),
            1 => (
                0.78,
                0.80,
                0.032,
                0.95,
                if other_songs_dimmed { 0.44 } else { 0.22 },
                1,
            ),
            _ => (
                0.61,
                1.42,
                0.068,
                0.74,
                if other_songs_dimmed { 0.64 } else { 0.42 },
                0,
            ),
        };
        if abs == 0 {
            let r = Rect::from_center_size(vec2(cx, cy), vec2(w0, h0));
            return CardSlot {
                offset: 0,
                rect: r,
                corner: (r.width() * 0.17).min(42.),
                alpha: 1.0,
                shade: 0.0,
                interactive: true,
                z_order,
            };
        }

        // In Lyric Focus, flanking cards softly fan/recede behind the lyrics.
        let spread = lerp_f32(1.0, 1.14, lt);
        let cw = w0 * scale * lerp_f32(1.0, 0.92, lt);
        let ch = h0 * scale * lerp_f32(1.0, 0.92, lt);
        let x = cx + sign * w0 * step_mul * spread;
        let y = cy + h0 * drop_mul;
        let focus_alpha_mul = if other_songs_dimmed {
            lerp_f32(1.0, 0.20, lt)
        } else {
            lerp_f32(1.0, 0.62, lt)
        };
        let focus_shade = if other_songs_dimmed {
            lerp_f32(base_shade, 0.78, lt)
        } else {
            lerp_f32(base_shade, 0.48, lt)
        };
        let r = Rect::from_center_size(vec2(x, y), vec2(cw, ch));
        let interactive = !(offset > 0 && lt > 0.55) && !(other_songs_dimmed && lt > 0.65);
        CardSlot {
            offset,
            rect: r,
            corner: (r.width() * 0.17).min(42.),
            alpha: (base_alpha * focus_alpha_mul).clamp(0.0, 1.0),
            shade: focus_shade.clamp(0.0, 0.9),
            interactive,
            z_order,
        }
    };

    [make(-2), make(2), make(-1), make(1), make(0)]
}

#[derive(Clone)]
enum SlotAction {
    Previous,
    PlayHistory(Track),
    PlayUpcoming(usize),
}

#[derive(Clone)]
struct SlotTrack {
    track: Track,
    action: SlotAction,
}

/// Computes the lyrics rectangle in `Lyric Focus` mode to the right of the
/// active portrait card.
pub fn lyrics_column_rect(carousel_area: Rect, active_card: Rect) -> Rect {
    let left = (active_card.right() + 30.).min(carousel_area.right() - 180.);
    let right = (carousel_area.right() - 12.).max(left + 120.);
    rect(
        left,
        carousel_area.top() + 4.,
        (right - left).max(120.),
        (carousel_area.height() - 8.).max(120.),
    )
}

/// Draws the stage adaptive backdrop when `mode == 2`. Uses 0 new textures and
/// 0 glass/blur passes.
pub fn paint_stage_backdrop(
    ui: &mut Ui,
    aperture: Rect,
    plain: bool,
    theme: &theme_studio::ThemePrefs,
    accent: Color,
    canvas_light: Option<(Color, Color)>,
    lyric_t: f32,
) {
    let mut p = ui.painter();
    if plain {
        let (bg_top, bg_bot, glow_col) = theme.resolve_background();
        let rich_top = bg_top.lerp(accent, 0.16);
        let rich_bot = bg_bot.lerp(Color::hex(0x05050a), 0.35);
        p.gradient(aperture, 32., rich_top, rich_bot, vec2(0.28, 1.0));
        // Subtle radial warmth using a soft rounded shape shadow (0 textures).
        let orb = Rect::from_center_size(
            vec2(
                aperture.left() + aperture.width() * 0.32,
                aperture.top() + aperture.height() * 0.24,
            ),
            vec2(aperture.width() * 0.42, aperture.height() * 0.34),
        );
        p.shadow(orb, Corner::Capsule, 90., glow_col.fade(0.18));
    } else {
        let (left, right) = canvas_light
            .map(|(l, r)| (l.fade(0.28), r.fade(0.24)))
            .unwrap_or((Color::hex(0x0b0916).fade(0.22), Color::hex(0x06060d).fade(0.46)));
        p.gradient(
            aperture,
            32.,
            left.lerp(Color::hex(0x07060f).fade(0.44), lyric_t),
            right.lerp(Color::hex(0x05050b).fade(0.58), lyric_t),
            vec2(0.85, 0.38),
        );
    }
    p.stroke(aperture, 32., 1., Color::white(0.14));
}

/// Draws the centered uppercase date + large digital clock.
pub fn paint_clock_header(ui: &mut Ui, area: Rect, clock: &LocalClock, preset: StagePreset) {
    let big = preset == StagePreset::Stage;
    let date_h = if big { 20. } else { 18. };
    let time_size = if big { 54. } else { 40. };
    let date_str = clock.format_date();
    let time_str = clock.format_time();

    let date_r = sub(area, 0., 0., area.width(), date_h);
    let time_r = sub(
        area,
        0.,
        date_h - 2.,
        area.width(),
        (area.height() - date_h + 2.).max(32.),
    );
    center(
        ui,
        date_r,
        &date_str,
        if big { 12.5 } else { 11.5 },
        Weight::Semibold,
        Color::white(0.68),
    );
    center(ui, time_r, &time_str, time_size, Weight::Bold, WHITE);
}

/// Zero-glass pill switch used inside the PLAYER STYLE popover (unlike
/// `rust_glass::Toggle`, this performs 0 `painter.glass()` passes).
fn flat_switch(ui: &mut Ui, key: impl std::hash::Hash, area: Rect, on: &mut bool, accent: Color) -> bool {
    let (r, hv) = hit(ui, key, area, "");
    let mut changed = false;
    if r.clicked() {
        *on = !*on;
        changed = true;
    }
    let t = ui
        .ctx
        .animate_bool(r.id.with("sw"), *on, Tuning::SNAP)
        .clamp(0., 1.);
    let track = Rect::from_center_size(area.center(), vec2(44., 24.));
    let knob_d = 18.;
    let pad = 3.;
    let kx = lerp_f32(
        track.left() + pad + knob_d * 0.5,
        track.right() - pad - knob_d * 0.5,
        t,
    );
    let knob = Rect::from_center_size(vec2(kx, track.center().y), vec2(knob_d, knob_d));
    let mut p = ui.painter();
    p.fill(
        track,
        Corner::Capsule,
        Color::white(0.14 + hv * 0.06).lerp(accent.fade(0.88), t),
    );
    p.stroke(
        track,
        Corner::Capsule,
        1.,
        Color::white(0.16).lerp(accent.fade(0.6), t),
    );
    p.shadow(knob, Corner::Capsule, 5., Color::black(0.32));
    p.fill(knob, Corner::Capsule, Color::WHITE);
    changed
}

/// Zero-glass two-option segmented pill bar used inside the PLAYER STYLE popover.
fn flat_segment_pair(
    ui: &mut Ui,
    key: impl std::hash::Hash,
    area: Rect,
    left_label: &str,
    right_label: &str,
    right_active: bool,
    accent: Color,
) -> Option<bool> {
    let id = ui.make_id(key);
    let slide = ui
        .ctx
        .animate_bool(id.with("seg"), right_active, Tuning::SNAP)
        .clamp(0., 1.);
    let half_w = (area.width() - 6.) * 0.5;
    let left_r = rect(area.left() + 3., area.top() + 3., half_w, area.height() - 6.);
    let right_r = rect(
        area.left() + 3. + half_w,
        area.top() + 3.,
        half_w,
        area.height() - 6.,
    );
    let thumb = rect(
        lerp_f32(left_r.left(), right_r.left(), slide),
        left_r.top(),
        half_w,
        left_r.height(),
    );
    {
        let mut p = ui.painter();
        p.fill(area, 12., Color::white(0.07));
        p.stroke(area, 12., 1., Color::white(0.11));
        p.gradient(
            thumb,
            9.5,
            Color::WHITE.lerp(accent, 0.25).fade(0.24),
            accent.fade(0.16),
            vec2(0.1, 1.0),
        );
        p.stroke(thumb, 9.5, 1., accent.fade(0.45));
    }
    let (lr, lh) = hit(ui, id.with("l"), left_r, left_label);
    let (rr, rh) = hit(ui, id.with("r"), right_r, right_label);
    center(
        ui,
        left_r,
        left_label,
        12.5,
        if !right_active {
            Weight::Semibold
        } else {
            Weight::Medium
        },
        if !right_active {
            WHITE
        } else {
            MUTED.lerp(WHITE, lh)
        },
    );
    center(
        ui,
        right_r,
        right_label,
        12.5,
        if right_active {
            Weight::Semibold
        } else {
            Weight::Medium
        },
        if right_active {
            WHITE
        } else {
            MUTED.lerp(WHITE, rh)
        },
    );
    if lr.clicked() && right_active {
        Some(false)
    } else if rr.clicked() && !right_active {
        Some(true)
    } else {
        None
    }
}

/// Renders the compact 1-click `Stage | Album | Lyrics` mode tabs in the top
/// center of `Desk::full` with zero glass passes.
pub fn draw_mode_tabs(ui: &mut Ui, area: Rect, current_mode: usize, accent: Color) -> Option<usize> {
    let tabs = [
        (2usize, tr("Stage")),
        (0usize, tr("Album")),
        (1usize, tr("Lyrics")),
    ];
    let active_idx = tabs
        .iter()
        .position(|(m, _)| *m == current_mode)
        .unwrap_or(0);
    let id = ui.make_id("stage-mode-tabs");
    let anim_x = ui
        .ctx
        .animate(id.with("idx"), active_idx as f32, Tuning::SNAP)
        .clamp(0., 2.);
    let pad = 3.;
    let tab_w = (area.width() - pad * 2.) / 3.;
    let thumb = rect(
        area.left() + pad + anim_x * tab_w,
        area.top() + pad,
        tab_w,
        area.height() - pad * 2.,
    );
    {
        let mut p = ui.painter();
        p.fill(area, Corner::Capsule, Color::black(0.26));
        p.stroke(area, Corner::Capsule, 1., Color::white(0.13));
        p.gradient(
            thumb,
            Corner::Capsule,
            Color::WHITE.lerp(accent, 0.28).fade(0.24),
            accent.fade(0.14),
            vec2(0.1, 1.),
        );
        p.stroke(thumb, Corner::Capsule, 1., Color::white(0.22));
    }
    let mut picked = None;
    for (i, (mode, label)) in tabs.into_iter().enumerate() {
        let r = rect(
            area.left() + pad + i as f32 * tab_w,
            area.top() + pad,
            tab_w,
            area.height() - pad * 2.,
        );
        let on = mode == current_mode;
        let (resp, hv) = hit(ui, id.with(mode), r, label);
        center(
            ui,
            r,
            label,
            13.,
            if on { Weight::Semibold } else { Weight::Medium },
            if on { WHITE } else { MUTED.lerp(WHITE, hv) },
        );
        if resp.clicked() && !on {
            picked = Some(mode);
        }
    }
    picked
}

/// Top-left `PLAYER STYLE` trigger pill button on the stage.
pub fn draw_style_trigger(ui: &mut Ui, area: Rect, open: bool, accent: Color) -> bool {
    let (r, hv) = hit(ui, "bh-style-btn", area, tr("Player style"));
    let d = press(ui, &r);
    let t = ui
        .ctx
        .animate_bool(r.id.with("on"), open, Tuning::SNAP)
        .clamp(0., 1.);
    let b = area.shrink(d * 1.4);
    {
        let mut p = ui.painter();
        p.fill(
            b,
            Corner::Capsule,
            Color::black(0.28).lerp(accent.fade(0.24), t).lerp(Color::white(0.14), hv * 0.4),
        );
        p.stroke(
            b,
            Corner::Capsule,
            1.,
            Color::white(0.15 + hv * 0.12).lerp(accent.fade(0.6), t),
        );
        p.icon(
            vec2(b.left() + 18., b.center().y),
            15.,
            Icon::Sliders,
            WHITE.lerp(accent, t),
        );
    }
    text(
        ui,
        sub(b, 32., 0., (b.width() - 40.).max(20.), b.height()),
        tr("Player style"),
        13.,
        Weight::Semibold,
        WHITE,
    );
    r.clicked()
}

fn line_interval(l: &lyrics::Lyrics, n: usize, duration: u64) -> u64 {
    let x = &l.lines[n];
    let next = l.lines.get(n + 1).map(|p| p.start_ms).unwrap_or(duration);
    x.end_ms
        .filter(|ms| *ms > x.start_ms)
        .unwrap_or(next)
        .min(next)
        .saturating_sub(x.start_ms)
        .max(1)
}

fn kinetic_fill_at(line: &lyrics::LyricLine, now: u64, length: u64) -> impl Fn(usize) -> (f32, f32) {
    let end = line.start_ms.saturating_add(length);
    let cues = &line.syllables;
    let n = cues.partition_point(|cue| cue.start_ms <= now);
    let timed = cues.last().is_some_and(|c| c.start_ms < end);
    let (start, stop, from, until) = if !timed {
        (0, usize::MAX, line.start_ms, end)
    } else if n == 0 {
        (0, usize::MAX, line.start_ms, line.start_ms)
    } else {
        let cue = &cues[n - 1];
        let next = cues.get(n);
        let limit = next.map_or(end, |s| s.start_ms);
        (
            cue.start,
            next.map_or(usize::MAX, |s| s.start),
            cue.start_ms,
            cue.end_ms.unwrap_or(limit).min(limit),
        )
    };
    let duration = until.saturating_sub(from);
    let fraction = if duration == 0 {
        0.
    } else {
        (now.saturating_sub(from) as f32 / (duration.min(6000) as f32 * 0.9)).min(1.)
    };
    let amount = fraction * (1. + 0.30 * fraction * (1. - fraction));
    let envelope = (4. * fraction * (1. - fraction)).powi(2);
    let lift = if timed { 0.085 } else { 0.04 } * envelope;
    move |byte| {
        if byte < start {
            (1., 0.)
        } else if byte >= stop {
            (0., 0.)
        } else {
            (amount, lift)
        }
    }
}

impl Desk {
    /// Resolves nearby tracks for the 4 flanking slots (`-2, -1, +1, +2`).
    fn stage_flanking_tracks(&self, current: &Track, audio: &PlayerState) -> [Option<SlotTrack>; 4] {
        let mut left_prev: Vec<SlotTrack> = Vec::with_capacity(2);
        let mut used_uris: HashSet<&str> = HashSet::new();
        used_uris.insert(&current.uri);

        for t in &self.v.stage.recent_tracks {
            if left_prev.len() >= 2 {
                break;
            }
            if !used_uris.insert(&t.uri) {
                continue;
            }
            let action = if left_prev.is_empty() {
                SlotAction::Previous
            } else {
                SlotAction::PlayHistory(t.clone())
            };
            left_prev.push(SlotTrack {
                track: t.clone(),
                action,
            });
        }

        let mut right_next: Vec<SlotTrack> = Vec::with_capacity(2);
        for (idx, item) in audio.upcoming.iter().enumerate() {
            if right_next.len() >= 2 {
                break;
            }
            if !used_uris.insert(&item.track.uri) {
                continue;
            }
            right_next.push(SlotTrack {
                track: item.track.clone(),
                action: SlotAction::PlayUpcoming(idx),
            });
        }

        // Order returned: [-2, +2, -1, +1] matching `carousel_slots` back-to-front order.
        [
            left_prev.get(1).cloned(),
            right_next.get(1).cloned(),
            left_prev.first().cloned(),
            right_next.first().cloned(),
        ]
    }

    /// Main entry point for `mode == 2` inside `Desk::full`.
    pub fn blackhole_stage(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        song: &Track,
        audio: &PlayerState,
        t: f32,
        m: f32,
        f: f32,
    ) {
        let prefs = self.extra.stage_style.clone();
        let accent = accent_color();
        let lyric_focus = prefs.layout == StageLayout::LyricFocus;
        let lyric_t = if self.extra.reduce {
            if lyric_focus { 1. } else { 0. }
        } else {
            ui.ctx
                .animate_bool(
                    Id::new("bh-lyric-focus"),
                    lyric_focus,
                    Tuning::new(0.44, 0.88),
                )
                .clamp(0., 1.)
        };

        let show_clock = prefs.show_clock
            && matches!(prefs.preset, StagePreset::Classic | StagePreset::Stage);
        let clock_h = if !show_clock {
            0.
        } else if prefs.preset == StagePreset::Stage {
            80.
        } else {
            64.
        };
        let controls_h = if prefs.preset == StagePreset::Stage {
            62.
        } else {
            0.
        };

        if show_clock {
            let clock = local_clock();
            let clock_r = rect(area.left(), area.top() - 4., area.width(), clock_h);
            ui.opacity = t * m;
            paint_clock_header(ui, clock_r, &clock, prefs.preset);
        }

        let carousel_area = rect(
            area.left(),
            area.top() + clock_h + if show_clock { 6. } else { 0. },
            area.width(),
            (area.height() - clock_h - controls_h - if show_clock { 6. } else { 0. }).max(180.),
        );

        let slide_px = if f < 1. && !self.extra.reduce {
            self.v.stage.slide_sign() * carousel_area.width() * 0.14 * (1. - f)
        } else {
            0.
        };

        let slots = carousel_slots(
            carousel_area,
            lyric_t,
            prefs.preset,
            prefs.other_songs_dimmed,
            slide_px,
        );
        let flanks = self.stage_flanking_tracks(song, audio);
        let mut clicked_action: Option<SlotAction> = None;

        // Draw back-to-front: -2, +2, -1, +1, then 0 (active card).
        for (i, slot) in slots.iter().enumerate() {
            if slot.offset == 0 {
                continue;
            }
            let Some(flank) = flanks.get(i).and_then(|x| x.as_ref()) else {
                continue;
            };
            if slot.alpha <= 0.015 {
                continue;
            }
            let (clicked, hv) = if slot.interactive {
                let (resp, h) = hit(
                    ui,
                    ("bh-flank", slot.offset, &flank.track.uri),
                    slot.rect,
                    &flank.track.title,
                );
                (resp.clicked(), h)
            } else {
                (false, 0.)
            };
            let draw_r = slot.rect.expand(hv * 5.0);
            let corner = (draw_r.width() * 0.17).min(42.);
            let base_op = ui.opacity;
            ui.opacity = t * m * slot.alpha;
            let shade = (slot.shade * (1. - hv * 0.45)).clamp(0., 0.85);
            self.cover_ex_shaded(ui, draw_r, &flank.track.art, shade);
            {
                let mut p = ui.painter();
                p.stroke(
                    draw_r,
                    corner,
                    1.0,
                    Color::white(0.14 + hv * 0.24),
                );
                if hv > 0.04 {
                    p.gradient(
                        draw_r,
                        corner,
                        Color::black(0.0),
                        Color::black(0.68 * hv),
                        vec2(0., 1.),
                    );
                }
            }
            if hv > 0.08 {
                let pad = 12.;
                let tw = (draw_r.width() - pad * 2.).max(20.);
                ui.opacity = t * m * slot.alpha * hv;
                text(
                    ui,
                    rect(draw_r.left() + pad, draw_r.bottom() - 42., tw, 20.),
                    &flank.track.title,
                    13.5,
                    Weight::Semibold,
                    WHITE,
                );
                text(
                    ui,
                    rect(draw_r.left() + pad, draw_r.bottom() - 23., tw, 16.),
                    &flank.track.artist_names,
                    11.5,
                    Weight::Regular,
                    Color::white(0.75),
                );
            }
            ui.opacity = base_op;
            if clicked {
                clicked_action = Some(flank.action.clone());
            }
        }

        // Draw active center card (index 4).
        let active_slot = slots[4];
        ui.opacity = t * m;
        self.draw_active_stage_card(ui, active_slot.rect, song, audio, prefs.preset, accent);

        // Draw synced kinetic lyrics on the right in Lyric Focus.
        if lyric_t > 0.01 {
            let lrect = lyrics_column_rect(carousel_area, active_slot.rect)
                .translate(vec2((1. - lyric_t) * 28., 0.));
            let base_op = ui.opacity;
            ui.opacity = t * m * lyric_t;
            let pos = self.smooth_position_ms(ui.ctx.time);
            self.draw_kinetic_lyrics(
                ui,
                lrect,
                song,
                pos,
                prefs.preset == StagePreset::Cinematic,
                accent,
            );
            ui.opacity = base_op;
        }

        // Draw floating controls bar in `Stage` preset.
        if prefs.preset == StagePreset::Stage {
            let ctrl_r = Rect::from_center_size(
                vec2(area.center().x, area.bottom() - controls_h * 0.5 + 2.),
                vec2((area.width() - 32.).min(316.), 50.),
            );
            ui.opacity = t * m;
            self.draw_stage_floating_controls(ui, ctrl_r, song, audio, accent);
        }

        if let Some(action) = clicked_action {
            match action {
                SlotAction::Previous => self.skip(-1),
                SlotAction::PlayHistory(track) => {
                    if let Some(id) = self.remote_target().map(str::to_owned) {
                        self.connect.skip(&id, -1);
                    } else {
                        self.player.play_track(track);
                    }
                }
                SlotAction::PlayUpcoming(idx) => {
                    if let Some(id) = self.remote_target().map(str::to_owned) {
                        self.connect.skip(&id, 1);
                    } else {
                        self.player.play_upcoming(idx);
                    }
                }
            }
        }
    }

    fn cover_ex_shaded(&mut self, ui: &mut Ui, r: Rect, art: &ImageSet, shade: f32) {
        self.cover(ui, r, art, false, Icon::Music);
        if shade > 0.002 {
            let corner = (r.width() * 0.17).min(42.);
            ui.painter().fill(r, corner, Color::black(shade));
        }
    }

    fn draw_active_stage_card(
        &mut self,
        ui: &mut Ui,
        card: Rect,
        song: &Track,
        audio: &PlayerState,
        preset: StagePreset,
        accent: Color,
    ) {
        let playing = audio.is_playing();
        let lift = ui
            .ctx
            .animate_bool(ui.make_id("bh-lift"), playing, Tuning::new(0.45, 0.80))
            .clamp(0., 1.);
        let draw_r = card.scale_from_center(0.975 + lift * 0.025, 0.975 + lift * 0.025);
        let corner = (draw_r.width() * 0.17).min(42.);

        let canvas_ready = preset == StagePreset::Cinematic
            && self.movie.available == Some(true)
            && self.movie.uri == song.uri
            && song.uri.starts_with("spotify:track:")
            && !ui.ctx.software_renderer();
        let video = canvas_ready && !self.movie.frames.is_empty();
        let show_video = ui
            .ctx
            .animate_bool(ui.make_id("bh-film"), video, Tuning::new(0.42, 0.92))
            .clamp(0., 1.);

        // Ambient shadow & subtle accent halo behind active card (0 textures/glass).
        {
            let mut p = ui.painter();
            p.shadow(draw_r, corner, 28., Color::black(0.52));
            p.shadow(draw_r.shrink(4.), corner, 32., accent.fade(0.18));
        }

        if !video || show_video < 0.999 {
            let old_op = ui.opacity;
            if video {
                ui.opacity *= 1. - show_video;
            }
            if song.narration.is_some() {
                dj::artwork(ui, draw_r, audio);
            } else {
                self.cover(ui, draw_r, &song.art, false, Icon::Music);
            }
            ui.opacity = old_op;
        }
        if video {
            let old_op = ui.opacity;
            ui.opacity *= show_video;
            let vid_w = draw_r.width();
            let vid_h = (vid_w * worker::VH as f32 / worker::VW as f32).max(draw_r.height());
            let vid_r = Rect::from_center_size(draw_r.center(), vec2(vid_w, vid_h));
            let mut p = ui.painter();
            let mask = p.add_mask(draw_r, corner, false, Default::default());
            drop(p);
            let old_mask = ui.mask;
            ui.mask = mask;
            self.movie.draw(ui, vid_r, playing);
            ui.mask = old_mask;
            ui.opacity = old_op;
        }

        // Bottom scrim + crisp luminous specular border.
        {
            let mut p = ui.painter();
            p.gradient(
                draw_r,
                corner,
                Color::black(0.0),
                Color::black(0.76),
                vec2(0., 1.),
            );
            p.stroke(
                draw_r,
                corner,
                1.6,
                Color::WHITE.lerp(accent, 0.35).fade(0.52),
            );
            p.stroke(
                draw_r.shrink(1.2),
                (corner - 1.2).max(2.),
                0.85,
                Color::white(0.16),
            );
        }

        // Bottom-left title & artist metadata overlay.
        let pad = 18.;
        let tw = (draw_r.width() - pad * 2.).max(40.);
        let artist_r = rect(draw_r.left() + pad, draw_r.bottom() - 36., tw, 20.);
        let title_r = rect(draw_r.left() + pad, draw_r.bottom() - 64., tw, 28.);
        text(ui, title_r, &song.title, 20., Weight::Bold, WHITE);
        text(
            ui,
            artist_r,
            &song.artist_names,
            13.5,
            Weight::Medium,
            Color::white(0.78),
        );

        // Hover play/pause pill badge top-right + click-to-toggle interaction.
        self.v
            .right_targets
            .push((draw_r, Menu::track(song.clone(), None)));
        let (resp, hv) = hit(ui, "bh-active-card", draw_r, tr("Play or pause"));
        if hv > 0.04 {
            let badge = Rect::from_center_size(
                vec2(draw_r.right() - 26., draw_r.top() + 26.),
                vec2(34., 34.),
            );
            let mut p = ui.painter();
            p.fill(badge, Corner::Capsule, Color::black(0.45 * hv));
            p.stroke(badge, Corner::Capsule, 1., Color::white(0.28 * hv));
            p.icon(
                badge.center(),
                15.,
                if playing { Icon::Pause } else { Icon::Play },
                Color::white(0.95 * hv),
            );
        }
        if resp.clicked() {
            self.toggle();
        }
        if resp.secondary_clicked {
            self.popup(ui.ctx, Menu::track(song.clone(), None));
        }
    }

    /// Floating pill playback controls shown below the carousel in `Stage` preset.
    fn draw_stage_floating_controls(
        &mut self,
        ui: &mut Ui,
        bar: Rect,
        song: &Track,
        audio: &PlayerState,
        accent: Color,
    ) {
        {
            let mut p = ui.painter();
            p.shadow(bar, Corner::Capsule, 18., Color::black(0.42));
            p.gradient(
                bar,
                Corner::Capsule,
                Color::hex(0x1b192b).fade(0.84),
                Color::hex(0x100f1b).fade(0.90),
                vec2(0., 1.),
            );
            p.stroke(bar, Corner::Capsule, 1., Color::white(0.14).lerp(accent.fade(0.35), 0.35));
        }

        let cy = bar.center().y;
        let cx = bar.center().x;

        if icon(
            ui,
            "bh-ctrl-shuf",
            Rect::from_center_size(vec2(cx - 108., cy), vec2(34., 34.)),
            Icon::Shuffle,
            tr("Shuffle"),
            audio.shuffle,
        ) {
            self.toggle_shuffle_active();
        }
        if icon(
            ui,
            "bh-ctrl-prev",
            Rect::from_center_size(vec2(cx - 58., cy), vec2(36., 36.)),
            Icon::Backward,
            tr("Previous"),
            false,
        ) {
            self.skip(-1);
        }
        if play(
            ui,
            "bh-ctrl-play",
            Rect::from_center_size(vec2(cx, cy), vec2(40., 40.)),
            audio.is_playing(),
            audio.audio_loading || self.v.pending_play.is_some(),
        ) {
            self.toggle();
        }
        if icon(
            ui,
            "bh-ctrl-next",
            Rect::from_center_size(vec2(cx + 58., cy), vec2(36., 36.)),
            Icon::Forward,
            tr("Next"),
            false,
        ) {
            self.skip(1);
        }
        let liked = self.saved(&song.uri);
        if !local_files::is_local_uri(&song.uri)
            && song.narration.is_none()
            && icon(
                ui,
                "bh-ctrl-like",
                Rect::from_center_size(vec2(cx + 108., cy), vec2(34., 34.)),
                Icon::Heart,
                tr("Like"),
                liked,
            )
        {
            self.like(ui.ctx, song);
        }
    }

    /// Expressive mixed-typography synced kinetic lyrics for `Lyric Focus` mode.
    fn draw_kinetic_lyrics(
        &mut self,
        ui: &mut Ui,
        a: Rect,
        song: &Track,
        pos: u64,
        cinematic: bool,
        accent: Color,
    ) {
        let key = Route::Lyrics(song.uri.clone());
        if song.uri.starts_with("spotify:track:") {
            self.ensure(&key);
        }
        let page = self.pages.get(&key).cloned();
        let Some(Page::Lyrics(l)) = page.as_deref() else {
            if self.loading.contains_key(&key) {
                spinner(ui, a.center(), 1.);
                return;
            }
            center(ui, a, tr("Lyrics unavailable"), 20., Weight::Bold, WHITE);
            if song.uri.starts_with("spotify:track:")
                && pill(
                    ui,
                    "bh-lyrics-retry",
                    Rect::from_center_size(a.center() + vec2(0., 48.), vec2(112., 36.)),
                    tr("Retry"),
                    Some(Icon::Repeat),
                    false,
                )
            {
                self.reload(key);
            }
            return;
        };
        if l.lines.is_empty() {
            center(ui, a, tr("Instrumental"), 21., Weight::Bold, MUTED);
            return;
        }

        let now = pos.saturating_add_signed(self.extra.offset as i64);
        let active = active_line(l, now);
        let size_mul = [0.86, 1.0, 1.15][self.extra.lyric_size.min(2)];
        let base_active = (a.width() * if cinematic { 0.068 } else { 0.058 }).clamp(26., 46.) * size_mul;
        let base_inactive = (base_active * 0.72).clamp(18., 32.);
        let wrap = (a.width() - 26.).max(100.);
        let align = if l.is_rtl {
            TextAlign::Right
        } else {
            TextAlign::Left
        };
        let active_style = TextStyle::new(base_active)
            .weight(Weight::Bold)
            .wrap(wrap)
            .align(align);
        let inactive_style = TextStyle::new(base_inactive)
            .weight(Weight::Semibold)
            .wrap(wrap)
            .align(align);

        let b = rect(a.left(), a.top(), a.width(), (a.height() - 26.).max(80.));
        let provider = l
            .provider_display_name
            .as_deref()
            .or(l.provider.as_deref())
            .unwrap_or(tr("Lyrics"));
        text(
            ui,
            rect(b.left() + 14., b.bottom() + 4., b.width() - 14., 20.),
            provider,
            11.5,
            Weight::Medium,
            Color::white(0.42),
        );

        ui.in_rect(("bh-verse", &song.uri, cinematic), b, |ui| {
            let id = ui.make_id((
                "bh-metric",
                wrap.to_bits(),
                base_active.to_bits(),
                l.lines.len(),
            ));
            let pad = base_inactive * 0.82;
            let heights: Rc<Vec<f32>> = ui.ctx.try_get(id).unwrap_or_else(|| {
                let v = Rc::new(
                    l.lines
                        .iter()
                        .map(|line| {
                            let h_act = ui.layout_text(&line.words, &active_style).size.y;
                            h_act.max(base_active) + pad
                        })
                        .collect::<Vec<_>>(),
                );
                ui.ctx.set(id, v.clone());
                v
            });
            let lead = if l.sync_type == "UNSYNCED" {
                8.
            } else {
                (b.height() - heights[0]).max(0.) * 0.42
            };
            let tail = if l.sync_type == "UNSYNCED" {
                12.
            } else {
                (b.height() - heights.last().copied().unwrap_or(40.)).max(0.) * 0.55
            };
            let manual = ui.make_id("bh-manual");
            if ui.ctx.input.scroll.y != 0. && ui.ctx.input.pointer.is_some_and(|p| b.contains(p)) {
                ui.ctx.set(manual, ui.ctx.time + 3.);
            }
            let resume = ui.ctx.try_get::<f64>(manual).unwrap_or(0.);
            let n = active.unwrap_or(0);
            let last = ui.ctx.try_get::<usize>(id.with("last"));
            let follow = l.sync_type != "UNSYNCED"
                && ui.ctx.time >= resume
                && (last != Some(n) || resume > 0.);
            let fade = (b.height() * 0.18).min(base_active * 2.2);

            ScrollArea::new()
                .id("bh-lines")
                .height(b.height())
                .fade(fade, fade)
                .show(ui, |ui| {
                    ui.spacing = 0.;
                    ui.space(lead);
                    for (i, line) in l.lines.iter().enumerate() {
                        let r = row(ui, heights[i]);
                        if !ui.clip.intersects(&r) {
                            continue;
                        }
                        let (resp, h) = hit(ui, ("bh-line", i), r, &line.words);
                        if resp.clicked() && l.sync_type != "UNSYNCED" {
                            self.seek_active(
                                line.start_ms
                                    .saturating_add_signed(-(self.extra.offset as i64)),
                            );
                            ui.ctx.set(manual, 0.01f64);
                        }
                        let on = active == Some(i);
                        let lit = ui
                            .ctx
                            .animate_bool(id.with(("lit", i)), on, Tuning::new(0.38, 0.86))
                            .clamp(0., 1.);
                        let words = if line.words.trim().is_empty() {
                            "•  •  •"
                        } else {
                            &line.words
                        };
                        let use_big = on || lit > 0.35;
                        let style = if use_big { &active_style } else { &inactive_style };
                        let layout = ui.layout_text(words, style);

                        let x = if l.is_rtl {
                            b.right() - 12. - layout.size.x
                        } else {
                            b.left() + 14.
                        };
                        let at = vec2(x, r.center().y - layout.size.y * 0.5);
                        let origin = vec2(if l.is_rtl { b.right() - 12. } else { b.left() + 14. }, r.center().y);

                        // Subtle accent indicator bar beside the active line.
                        if lit > 0.04 {
                            let bar_x = if l.is_rtl { b.right() - 4. } else { b.left() + 2. };
                            let bar_h = (layout.size.y * 0.72).clamp(16., r.height() - 10.) * lit;
                            let bar = Rect::from_center_size(
                                vec2(bar_x, r.center().y),
                                vec2(3.5, bar_h),
                            );
                            ui.painter().fill(bar, Corner::Capsule, accent.fade(0.9 * lit));
                        }

                        let scale = if self.extra.reduce {
                            1.0
                        } else if use_big {
                            0.94 + lit * 0.08
                        } else {
                            1.0 + h * 0.025
                        };

                        let shade = if l.sync_type == "UNSYNCED" {
                            WHITE
                        } else {
                            let dist = active.map_or(1, |a_idx| i.abs_diff(a_idx));
                            let is_past = active.is_some_and(|a_idx| i < a_idx);
                            let dim = match dist {
                                0 => 0.45,
                                1 if !is_past => 0.52,
                                1 => 0.34,
                                2 => 0.28,
                                _ => 0.18,
                            };
                            WHITE.lerp(accent, 0.14).fade(dim).lerp(WHITE, h * 0.28)
                        };

                        let sweep = on && !self.extra.no_sweep && !self.extra.reduce;
                        if sweep {
                            let length = line_interval(l, i, song.duration_ms);
                            ui.painter().text_scaled_fill(
                                at,
                                &layout,
                                [shade, Color::WHITE],
                                scale,
                                origin,
                                kinetic_fill_at(line, now, length),
                            );
                            if self.audio.is_playing() && now.saturating_sub(line.start_ms) < length
                            {
                                ui.ctx.request_repaint_after(Duration::from_millis(
                                    if self.extra.eco { 33 } else { 16 },
                                ));
                            }
                        } else {
                            let color = shade.lerp(Color::WHITE, lit.max(h * 0.45));
                            ui.painter().text_scaled(at, &layout, color, scale, origin);
                        }
                    }
                    ui.space(tail);
                });

            if follow {
                let y = (lead + heights[..n].iter().sum::<f32>() + (heights[n] - b.height()) * 0.44)
                    .max(0.);
                if last.is_none() {
                    set_scroll_offset(ui, "bh-lines", vec2(0., y));
                    ui.ctx.request_repaint();
                } else {
                    scroll_to(ui, "bh-lines", vec2(0., y));
                }
                ui.ctx.set(id.with("last"), n);
                ui.ctx.set(manual, 0f64);
            }
        });
    }

    /// Floating `PLAYER STYLE` popover card (top-left, zero `Panel`/`glass()`).
    pub fn blackhole_style_popover(
        &mut self,
        ctx: &mut Context,
        anchor: Rect,
        stage_area: Rect,
    ) {
        let open = self.v.expanded && self.v.stage.mode == 2 && self.v.stage.style_open;
        let pop_t = ctx
            .animate_bool(Id::new("bh-style-pop"), open, Tuning::SMOOTH)
            .clamp(0., 1.);
        if pop_t <= 0.002 {
            return;
        }

        let pw = 316.;
        let ph = 424.;
        let px = anchor
            .left()
            .clamp(stage_area.left() + 8., (stage_area.right() - pw - 8.).max(stage_area.left() + 8.));
        let py = (anchor.bottom() + 8.)
            .min((ctx.screen.bottom() - ph - 12.).max(stage_area.top() + 8.));
        let slide_y = (1. - pop_t) * -10.;
        let card = rect(px, py + slide_y, pw, ph);

        // Dismiss on outside click.
        if open
            && ctx.input.pressed
            && ctx
                .input
                .pointer
                .is_some_and(|pt| !card.contains(pt) && !anchor.contains(pt))
        {
            self.v.stage.style_open = false;
            ctx.request_repaint();
            return;
        }

        let accent = accent_color();
        let id = Id::new("bh-style-popover");
        let layer = ctx.layer(id, Order::Popover);
        let mut ui = Ui::new(ctx, layer, id, card);
        let ui = &mut ui;
        ui.opacity = pop_t;
        ui.interact(id.with("shield"), card, Sense::Hover);

        // Popover background (0 glass passes).
        {
            let mut p = ui.painter();
            p.shadow(card, 22., 26., Color::black(0.56));
            p.gradient(
                card,
                22.,
                Color::hex(0x181628).fade(0.95),
                Color::hex(0x0d0c18).fade(0.97),
                vec2(0.15, 1.0),
            );
            p.stroke(card, 22., 1.0, Color::white(0.17));
        }

        let pad = 14.;
        let iw = pw - pad * 2.;
        let mut y = pad;
        let mut changed = false;

        // 1. Header
        text(
            ui,
            sub(card, pad, y, iw - 32., 20.),
            tr("PLAYER STYLE"),
            11.,
            Weight::Bold,
            accent,
        );
        if icon(
            ui,
            "bh-pop-close",
            sub(card, pw - pad - 24., y - 3., 24., 24.),
            Icon::Close,
            tr("Close"),
            false,
        ) {
            self.v.stage.style_open = false;
        }
        y += 24.;

        // 2. 3 Presets: Classic, Cinematic, Stage
        for preset in StagePreset::ALL {
            let row_r = sub(card, pad, y, iw, 42.);
            let selected = self.extra.stage_style.preset == preset;
            let (r, hv) = hit(ui, ("bh-preset", preset), row_r, preset.title());
            let sel = ui
                .ctx
                .animate_bool(r.id.with("sel"), selected, Tuning::SNAP)
                .clamp(0., 1.);
            {
                let mut p = ui.painter();
                p.fill(
                    row_r,
                    13.,
                    Color::white(0.05 + hv * 0.05).lerp(accent.fade(0.20), sel),
                );
                p.stroke(
                    row_r,
                    13.,
                    if selected { 1.3 } else { 1.0 },
                    Color::white(0.09 + hv * 0.08).lerp(accent.fade(0.68), sel),
                );
                p.icon(
                    vec2(row_r.left() + 21., row_r.center().y),
                    16.,
                    preset.icon(),
                    MUTED.lerp(accent, sel.max(hv * 0.5)),
                );
                if sel > 0.05 {
                    p.icon(
                        vec2(row_r.right() - 17., row_r.center().y),
                        13.5,
                        Icon::Check,
                        accent.fade(sel),
                    );
                }
            }
            text(
                ui,
                sub(row_r, 40., 4., iw - 70., 17.),
                preset.title(),
                13.,
                Weight::Semibold,
                WHITE,
            );
            text(
                ui,
                sub(row_r, 40., 22., iw - 70., 15.),
                preset.subtitle(),
                11.,
                Weight::Regular,
                MUTED,
            );
            if r.clicked() && !selected {
                self.extra.stage_style.preset = preset;
                changed = true;
            }
            y += 47.;
        }

        // Divider
        y += 2.;
        ui.painter().line(
            vec2(card.left() + pad, card.top() + y),
            vec2(card.right() - pad, card.top() + y),
            1.,
            Color::white(0.10),
        );
        y += 8.;

        // 3. Layout: Standard | Lyric Focus
        text(
            ui,
            sub(card, pad, y, iw, 16.),
            tr("Layout"),
            11.,
            Weight::Semibold,
            MUTED,
        );
        y += 18.;
        if let Some(is_lyric) = flat_segment_pair(
            ui,
            "bh-layout-seg",
            sub(card, pad, y, iw, 30.),
            tr("Standard"),
            tr("Lyric Focus"),
            self.extra.stage_style.layout == StageLayout::LyricFocus,
            accent,
        ) {
            self.extra.stage_style.layout = if is_lyric {
                StageLayout::LyricFocus
            } else {
                StageLayout::Standard
            };
            changed = true;
        }
        y += 36.;

        // 4. Other songs: Shown | Dimmed
        text(
            ui,
            sub(card, pad, y, iw, 16.),
            tr("Other songs"),
            11.,
            Weight::Semibold,
            MUTED,
        );
        y += 18.;
        if let Some(dimmed) = flat_segment_pair(
            ui,
            "bh-other-seg",
            sub(card, pad, y, iw, 30.),
            tr("Shown"),
            tr("Dimmed"),
            self.extra.stage_style.other_songs_dimmed,
            accent,
        ) {
            self.extra.stage_style.other_songs_dimmed = dimmed;
            changed = true;
        }
        y += 36.;

        // 5. Colour theme: Auto + circular swatches wired to `self.extra.theme`
        text(
            ui,
            sub(card, pad, y, iw, 16.),
            tr("Colour theme"),
            11.,
            Weight::Semibold,
            MUTED,
        );
        y += 20.;
        let sw_y = card.top() + y;
        let auto_r = rect(card.left() + pad, sw_y, 48., 26.);
        let is_auto = self.extra.theme.is_stock_default();
        let (ar, ah) = hit(ui, "bh-theme-auto", auto_r, tr("Auto"));
        {
            let mut p = ui.painter();
            p.fill(
                auto_r,
                Corner::Capsule,
                if is_auto {
                    accent.fade(0.24)
                } else {
                    Color::white(0.08 + ah * 0.08)
                },
            );
            p.stroke(
                auto_r,
                Corner::Capsule,
                if is_auto { 1.4 } else { 1.0 },
                if is_auto {
                    accent.fade(0.85)
                } else {
                    Color::white(0.18)
                },
            );
        }
        center(
            ui,
            auto_r,
            tr("Auto"),
            11.5,
            Weight::Semibold,
            if is_auto { WHITE } else { MUTED.lerp(WHITE, ah) },
        );
        if ar.clicked() && !is_auto {
            self.extra.theme = theme_studio::ThemePrefs::default();
            changed = true;
        }

        let current_hex = self.extra.theme.resolve_accent().to_hex();
        let sw_start_x = auto_r.right() + 10.;
        let sw_size = 24.;
        let sw_gap = ((card.right() - pad - sw_start_x - POPOVER_SWATCHES.len() as f32 * sw_size)
            / (POPOVER_SWATCHES.len() - 1) as f32)
            .clamp(5., 12.);
        for (i, &(name, hex)) in POPOVER_SWATCHES.iter().enumerate() {
            let sx = sw_start_x + i as f32 * (sw_size + sw_gap);
            let sr = rect(sx, sw_y + 1., sw_size, sw_size);
            let col = Color::hex(hex);
            let active = !is_auto && current_hex == hex;
            let (r, hv) = hit(ui, ("bh-sw", i), sr, name);
            let draw_r = sr.expand(hv * 1.5);
            {
                let mut p = ui.painter();
                p.fill(draw_r, Corner::Capsule, col);
                p.stroke(
                    draw_r,
                    Corner::Capsule,
                    if active { 2.0 } else { 1.0 },
                    if active {
                        Color::WHITE
                    } else {
                        Color::white(0.25)
                    },
                );
                if active {
                    p.icon(
                        draw_r.center(),
                        11.,
                        Icon::Check,
                        theme_studio::high_contrast_ink(col),
                    );
                }
            }
            if r.clicked() {
                self.extra.theme.set_custom_color(col);
                changed = true;
            }
        }
        y += 34.;

        // 6. Album photo backdrop toggle (wired to `!self.extra.plain`)
        let row_bg = sub(card, pad, y, iw, 26.);
        text(
            ui,
            sub(row_bg, 0., 0., iw - 54., 26.),
            tr("Album photo backdrop"),
            12.5,
            Weight::Medium,
            WHITE,
        );
        let mut backdrop_on = !self.extra.plain;
        if flat_switch(
            ui,
            "bh-backdrop-sw",
            sub(row_bg, iw - 48., 0., 48., 26.),
            &mut backdrop_on,
            accent,
        ) {
            self.extra.plain = !backdrop_on;
            changed = true;
        }
        y += 30.;

        // 7. Show clock toggle
        let row_clk = sub(card, pad, y, iw, 26.);
        text(
            ui,
            sub(row_clk, 0., 0., iw - 54., 26.),
            tr("Show clock"),
            12.5,
            Weight::Medium,
            WHITE,
        );
        let mut show_clk = self.extra.stage_style.show_clock;
        if flat_switch(
            ui,
            "bh-clock-sw",
            sub(row_clk, iw - 48., 0., 48., 26.),
            &mut show_clk,
            accent,
        ) {
            self.extra.stage_style.show_clock = show_clk;
            changed = true;
        }

        if changed {
            self.save();
            ui.ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_formatting_and_unix_conversion() {
        // 2026-12-24 21:40:00 UTC -> Thursday Dec 24
        let c = clock_from_unix_secs(1_798_148_400);
        assert_eq!(c.year, 2026);
        assert_eq!(c.month, 12);
        assert_eq!(c.day, 24);
        assert_eq!(c.weekday, 4); // Thursday
        assert_eq!(c.hour, 21);
        assert_eq!(c.minute, 40);
        assert_eq!(c.format_date(), "THU DEC 24");
        assert_eq!(c.format_time(), "21:40");

        // 2024-02-29 00:05:30 UTC -> leap day Thursday Feb 29
        let leap = clock_from_unix_secs(1_709_165_130);
        assert_eq!(leap.year, 2024);
        assert_eq!(leap.month, 2);
        assert_eq!(leap.day, 29);
        assert_eq!(leap.format_date(), "THU FEB 29");
        assert_eq!(leap.format_time(), "00:05");

        // Host local_clock sanity bounds
        let now = local_clock();
        assert!((1..=12).contains(&now.month));
        assert!((1..=31).contains(&now.day));
        assert!(now.weekday < 7);
        assert!(now.hour < 24);
        assert!(now.minute < 60);
        assert_eq!(now.format_time().len(), 5);
    }

    #[test]
    fn carousel_geometry_standard_and_lyric_focus() {
        let area = rect(0., 0., 1200., 620.);
        let std_slots = carousel_slots(area, 0.0, StagePreset::Classic, true, 0.0);

        // Back-to-front ordering: -2, +2, -1, +1, 0
        let offsets: Vec<i8> = std_slots.iter().map(|s| s.offset).collect();
        assert_eq!(offsets, vec![-2, 2, -1, 1, 0]);

        let far_l = std_slots[0];
        let far_r = std_slots[1];
        let near_l = std_slots[2];
        let near_r = std_slots[3];
        let active = std_slots[4];

        // Symmetry around center in Standard mode
        assert!((active.rect.center().x - area.center().x).abs() < 0.5);
        assert!(
            ((near_l.rect.center().x - area.center().x)
                + (near_r.rect.center().x - area.center().x))
                .abs()
                < 0.5
        );
        assert!(
            ((far_l.rect.center().x - area.center().x)
                + (far_r.rect.center().x - area.center().x))
                .abs()
                < 0.5
        );

        // Perspective depth: active > near > far
        assert!(active.rect.width() > near_l.rect.width());
        assert!(near_l.rect.width() > far_l.rect.width());
        assert!(active.z_order > near_l.z_order && near_l.z_order > far_l.z_order);
        assert!(far_l.shade > near_l.shade && near_l.shade > active.shade);
        assert!(std_slots.iter().all(|s| s.interactive));

        // Lyric Focus: active card shifts cleanly to left half, right flanks non-interactive
        let focus_dim = carousel_slots(area, 1.0, StagePreset::Classic, true, 0.0);
        let focus_shown = carousel_slots(area, 1.0, StagePreset::Classic, false, 0.0);
        assert!(focus_dim[4].rect.center().x < area.center().x - 100.);
        assert!(!focus_dim[3].interactive); // +1 hidden behind lyrics
        assert!(focus_dim[2].alpha < focus_shown[2].alpha);

        // Lyrics column sits cleanly to the right of the shifted active card
        let lcol = lyrics_column_rect(area, focus_dim[4].rect);
        assert!(lcol.left() > focus_dim[4].rect.right());
        assert!(lcol.width() >= 300.);
    }

    #[test]
    fn stage_style_prefs_defaults_and_serde() {
        let def = StageStylePrefs::default();
        assert!(def.enabled);
        assert_eq!(def.preset, StagePreset::Classic);
        assert_eq!(def.layout, StageLayout::Standard);
        assert!(def.other_songs_dimmed);
        assert!(def.show_clock);

        // Empty JSON deserializes safely to defaults for existing configs
        let from_empty: StageStylePrefs = serde_json::from_str("{}").unwrap();
        assert_eq!(from_empty, def);

        // Full roundtrip
        let custom = StageStylePrefs {
            enabled: false,
            preset: StagePreset::Cinematic,
            layout: StageLayout::LyricFocus,
            other_songs_dimmed: false,
            show_clock: false,
        };
        let json = serde_json::to_string(&custom).unwrap();
        let back: StageStylePrefs = serde_json::from_str(&json).unwrap();
        assert_eq!(back, custom);
    }

    #[test]
    fn headless_frame_render_check() {
        let mut ctx = Context::new();
        ctx.theme.dark = true;
        let screen = vec2(1280., 800.);
        let theme = theme_studio::ThemePrefs::default();
        let clock = clock_from_unix_secs(1_798_148_400);

        for (step, (preset, lyric_t, plain)) in [
            (StagePreset::Classic, 0.0_f32, false),
            (StagePreset::Cinematic, 0.5_f32, true),
            (StagePreset::Stage, 1.0_f32, false),
        ]
        .into_iter()
        .enumerate()
        {
            ctx.begin_frame(screen, 1.0, (step as f64 + 1.0) * 0.016, &[]);
            let area = rect(16., 42., 1248., 640.);
            let id = Id::new("bh-headless-stage");
            let layer = ctx.layer(id, Order::Window);
            let mut ui = Ui::new(&mut ctx, layer, id, area);

            paint_stage_backdrop(&mut ui, area, plain, &theme, ACCENT, None, lyric_t);
            let tabs_r = Rect::from_center_size(vec2(area.center().x, area.top() + 32.), vec2(216., 36.));
            let _ = draw_mode_tabs(&mut ui, tabs_r, 2, ACCENT);
            let trig_r = rect(area.left() + 60., area.top() + 14., 124., 36.);
            let _ = draw_style_trigger(&mut ui, trig_r, step == 1, ACCENT);
            paint_clock_header(&mut ui, rect(area.left(), area.top() + 58., area.width(), 64.), &clock, preset);

            let carousel_area = rect(area.left() + 18., area.top() + 128., area.width() - 36., area.height() - 148.);
            let slots = carousel_slots(carousel_area, lyric_t, preset, true, 0.0);
            for s in &slots {
                ui.painter().fill(s.rect, s.corner, Color::hex(0x232038).fade(s.alpha));
                ui.painter().stroke(s.rect, s.corner, 1.2, Color::white(0.2 * s.alpha));
            }

            let mut sw_val = !plain;
            let _ = flat_switch(&mut ui, "test-sw", rect(40., 40., 48., 28.), &mut sw_val, ACCENT);
            let _ = flat_segment_pair(
                &mut ui,
                "test-seg",
                rect(40., 80., 200., 32.),
                "Standard",
                "Lyric Focus",
                lyric_t > 0.5,
                ACCENT,
            );

            ctx.end_frame();
            assert_eq!(ctx.frame, (step + 1) as u64);
        }
    }
}
