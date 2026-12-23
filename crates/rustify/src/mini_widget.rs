use crate::{css, i18n::tr, model::item_title, ui_kit::*, Desk};
use rust_glass::{
    input::Key,
    prelude::*,
    winit::{
        dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
        window::{Window, WindowLevel},
    },
};
use std::time::Duration;

pub const COMPACT_W: f32 = 348.0;
pub const COMPACT_H: f32 = 72.0;
pub const EXPANDED_W: f32 = 348.0;
pub const EXPANDED_H: f32 = 148.0;
const COLLAPSE_GRACE_SECS: f64 = 0.34;

#[derive(Default)]
pub struct MiniWidget {
    pub active: bool,
    pub expanded: bool,
    pub animating: bool,
    leave_at: Option<f64>,
    trim_at: Option<f64>,
    last_track_uri: String,
    scrubbing: bool,
    scrub_value: f32,
    last_cover_click: f64,
    saved_size: Option<PhysicalSize<u32>>,
    saved_pos: Option<PhysicalPosition<i32>>,
    saved_max: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MiniAction {
    #[default]
    None,
    RestoreFull,
    MinimizeTaskbar,
}

impl MiniWidget {
    pub fn enter(&mut self, w: &Window, saved_pos: Option<(i32, i32)>) {
        if self.active {
            return;
        }
        self.saved_max = w.is_maximized();
        if self.saved_max {
            w.set_maximized(false);
        }
        self.saved_size = Some(w.inner_size());
        self.saved_pos = w.outer_position().ok();

        self.active = true;
        self.expanded = false;
        self.animating = false;
        self.leave_at = None;
        self.trim_at = Some(0.0);
        self.last_track_uri.clear();
        self.scrubbing = false;

        crate::chrome::set_mini_mode(true);
        w.set_resizable(false);
        w.set_min_inner_size(Some(LogicalSize::new(COMPACT_W, COMPACT_H)));
        let _ = w.request_inner_size(LogicalSize::new(COMPACT_W, COMPACT_H));
        w.set_window_level(WindowLevel::AlwaysOnTop);

        if let Some((x, y)) = saved_pos {
            w.set_outer_position(PhysicalPosition::new(x, y));
        } else if let Some(mon) = w.current_monitor().or_else(|| w.primary_monitor()) {
            let scale = mon.scale_factor();
            let area = mon.size();
            let pos = mon.position();
            let mw = (COMPACT_W as f64 * scale) as i32;
            let mh = (EXPANDED_H as f64 * scale) as i32;
            let margin = (24.0 * scale) as i32;
            let x = pos.x + (area.width as i32 - mw - margin).max(margin);
            let y = pos.y + (area.height as i32 - mh - (56.0 * scale) as i32).max(margin);
            w.set_outer_position(PhysicalPosition::new(x, y));
        }
        w.set_visible(true);
        w.set_minimized(false);
        w.request_redraw();
    }

    pub fn exit(&mut self, w: &Window) -> Option<(i32, i32)> {
        if !self.active {
            return None;
        }
        let last_pos = w.outer_position().ok().map(|p| (p.x, p.y));
        self.active = false;
        self.expanded = false;
        self.animating = false;
        self.leave_at = None;
        self.trim_at = None;
        self.last_track_uri.clear();
        self.scrubbing = false;

        crate::chrome::set_mini_mode(false);
        w.set_window_level(WindowLevel::Normal);
        w.set_resizable(true);
        w.set_min_inner_size(Some(LogicalSize::new(760.0, 540.0)));
        if let Some(size) = self.saved_size.take() {
            let _ = w.request_inner_size(size);
        } else {
            let _ = w.request_inner_size(LogicalSize::new(1340.0, 844.0));
        }
        if let Some(pos) = self.saved_pos.take() {
            w.set_outer_position(pos);
        }
        if self.saved_max {
            w.set_maximized(true);
        }
        w.set_visible(true);
        w.set_minimized(false);
        w.focus_window();
        w.request_redraw();
        last_pos
    }

    pub fn sync_hover(&mut self, pointer_inside: bool, now: f64, w: Option<&Window>) -> bool {
        let mut resized = false;
        if pointer_inside || self.scrubbing {
            self.leave_at = None;
            if !self.expanded {
                self.expanded = true;
                if let Some(win) = w {
                    let _ = win.request_inner_size(LogicalSize::new(EXPANDED_W, EXPANDED_H));
                }
                resized = true;
            }
        } else if self.expanded {
            let left_since = *self.leave_at.get_or_insert(now);
            if now - left_since >= COLLAPSE_GRACE_SECS {
                self.expanded = false;
                self.leave_at = None;
                if let Some(win) = w {
                    let _ = win.request_inner_size(LogicalSize::new(COMPACT_W, COMPACT_H));
                }
                resized = true;
            }
        }
        resized
    }

    pub fn draw(
        &mut self,
        ctx: &mut Context,
        desk: &mut Desk,
        glow: ImageId,
        window: Option<&Window>,
    ) -> MiniAction {
        let screen = ctx.screen;
        let pointer_inside = ctx.input.pointer.is_some_and(|p| screen.contains(p));
        let resized = self.sync_hover(pointer_inside, ctx.time, window);

        // Escape restores full window immediately
        if ctx.input.take_key(Key::Escape) {
            return MiniAction::RestoreFull;
        }
        if ctx.input.take_key(Key::Space) {
            desk.toggle();
        }

        let morph = ctx
            .animate_bool(
                Id::new("mini-widget-expand"),
                self.expanded,
                Tuning::new(0.24, 0.92),
            )
            .clamp(0.0, 1.0);
        self.animating = resized || (morph > 0.01 && morph < 0.99);

        let track = desk.audio.now_playing.clone();
        let art = track
            .as_ref()
            .map(|t| t.art.clone())
            .filter(|a| !a.sources.is_empty());

        // Evict old artwork on track change & trim Windows working set once the small
        // swapchain has replaced full-window GPU render targets.
        let cur_uri = track.as_ref().map(|t| t.uri.as_str()).unwrap_or("");
        if cur_uri != self.last_track_uri {
            self.last_track_uri = cur_uri.to_owned();
            desk.art.trim_for_mini(ctx, art.as_ref());
            self.trim_at = Some(ctx.time + 0.45);
        }
        if let Some(at) = self.trim_at {
            if at == 0.0 {
                self.trim_at = Some(ctx.time + 0.45);
            } else if ctx.time >= at {
                self.trim_at = None;
                desk.art.trim_for_mini(ctx, art.as_ref());
                crate::native::trim_working_set();
            }
        }
        let cover_color = track
            .as_ref()
            .and_then(|t| t.color.or_else(|| desk.art.color(&t.art)))
            .unwrap_or(0x8056fa);

        // 1. Lightweight Liquid Glass backdrop (artwork blur + frosted dark glass veil + hairline rim)
        desk.art
            .wallpaper(ctx, art.as_ref().filter(|_| !desk.extra.plain), glow, cover_color);

        let theme = css::active();
        let acc = accent_color();
        let glass_alpha = (0.58 + theme.glass_tint.unwrap_or(0.22) * 0.25).clamp(0.55, 0.86);
        {
            let mut bg = ctx.background();
            bg.gradient(
                screen,
                0.,
                Color::hex(0x11121d).fade(glass_alpha),
                Color::hex(0x090a12).fade((glass_alpha + 0.12).min(0.94)),
                vec2(0.15, 1.0),
            );
            // Subtle top specular glass reflection + crisp border
            bg.gradient(
                rect(screen.left(), screen.top(), screen.width(), 1.5),
                0.,
                Color::white(0.26),
                acc.fade(0.22),
                vec2(1., 0.),
            );
            bg.stroke(
                screen.shrink(0.5),
                12.,
                1.0,
                theme
                    .surface_border
                    .unwrap_or_else(|| Color::white(0.16)),
            );
        }

        // 2. Interactive foreground layout
        let mut action = MiniAction::None;
        let playing = desk.audio.is_playing();
        let duration_ms = desk.audio.duration_ms.max(1);
        let pos_ms = if self.scrubbing {
            (self.scrub_value as f64 * duration_ms as f64) as u64
        } else {
            desk.audio.position_ms.min(duration_ms)
        };
        let progress_frac = (pos_ms as f32 / duration_ms as f32).clamp(0.0, 1.0);
        let title_str = track
            .as_ref()
            .map(|t| item_title(&t.uri, &t.title).to_owned())
            .unwrap_or_else(|| tr("Nothing playing").to_owned());
        let artist_str = track
            .as_ref()
            .map(|t| t.artist_names.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| tr("Rustify").to_owned());

        let is_tall = screen.height() >= 105.0;
        let t = if is_tall { morph } else { 0.0 };

        let mut want_drag = false;
        let mut do_toggle = false;
        let mut do_prev = false;
        let mut do_next = false;
        let mut commit_seek: Option<u64> = None;

        region(ctx, "mini-widget-root", screen, |ui| {
            let pad = 12.0 + 3.0 * t;
            let art_sz = (48.0 + 68.0 * t).min(screen.height() - pad * 2.0).max(40.0);
            let art_rect = rect(
                screen.left() + pad,
                screen.center().y - art_sz * 0.5,
                art_sz,
                art_sz,
            );

            // Album artwork (double-click restores full window)
            if let Some(ref art_set) = art {
                desk.cover(ui, art_rect, art_set, false, Icon::Music);
            } else {
                let mut p = ui.painter();
                p.gradient(
                    art_rect,
                    12.,
                    Color::hex(0x28243d),
                    Color::hex(0x141222),
                    vec2(0.3, 1.),
                );
                p.icon(art_rect.center(), art_sz * 0.42, Icon::Music, acc.fade(0.8));
            }
            let (art_r, _) = hit(ui, "mini-art", art_rect, tr("Double-click to open Rustify"));
            if art_r.clicked() {
                if ui.ctx.time - self.last_cover_click < 0.36 {
                    action = MiniAction::RestoreFull;
                }
                self.last_cover_click = ui.ctx.time;
            }

            let right_x = art_rect.right() + 13.0;
            let right_w = (screen.right() - right_x - pad).max(80.0);

            if !is_tall {
                // === COMPACT PILL STATE (matches 00:00 reference frame) ===
                let btn_sz = 32.0;
                let btn_gap = 4.0;
                let controls_w = btn_sz * 2.0 + btn_gap;
                let text_w = (right_w - controls_w - 8.0).max(40.0);
                let cy = screen.center().y;

                text(
                    ui,
                    rect(right_x, cy - 20.0, text_w, 21.0),
                    &title_str,
                    14.5,
                    Weight::Bold,
                    WHITE,
                );
                text(
                    ui,
                    rect(right_x, cy + 1.0, text_w, 18.0),
                    &artist_str,
                    12.5,
                    Weight::Medium,
                    MUTED,
                );

                let play_r = rect(
                    screen.right() - pad - controls_w,
                    cy - btn_sz * 0.5,
                    btn_sz,
                    btn_sz,
                );
                let next_r = rect(
                    play_r.right() + btn_gap,
                    cy - btn_sz * 0.5,
                    btn_sz,
                    btn_sz,
                );

                if mini_icon_btn(
                    ui,
                    "mini-play-compact",
                    play_r,
                    if playing { Icon::Pause } else { Icon::Play },
                    if playing { tr("Pause") } else { tr("Play") },
                    20.0,
                ) {
                    do_toggle = true;
                }
                if mini_icon_btn(ui, "mini-next-compact", next_r, Icon::Forward, tr("Next"), 18.0) {
                    do_next = true;
                }
            } else {
                // === EXPANDED CARD STATE (matches 00:01–00:02 reference frames) ===
                let util_w = 48.0;
                let title_w = (right_w - util_w - 4.0).max(50.0);

                // Title & artist at top-right
                text(
                    ui,
                    rect(right_x, screen.top() + 15.0, title_w, 22.0),
                    &title_str,
                    15.0,
                    Weight::Bold,
                    WHITE,
                );
                text(
                    ui,
                    rect(right_x, screen.top() + 36.0, title_w, 18.0),
                    &artist_str,
                    12.5,
                    Weight::Medium,
                    MUTED,
                );

                // Subtle top-right actions: minimize to taskbar + expand back to full app
                let expand_r = rect(screen.right() - pad - 22.0, screen.top() + 13.0, 22.0, 22.0);
                let min_r = rect(expand_r.left() - 24.0, screen.top() + 13.0, 22.0, 22.0);
                if mini_subtle_btn(ui, "mini-hide-bar", min_r, Icon::Minus, tr("Minimize to taskbar"))
                {
                    action = MiniAction::MinimizeTaskbar;
                }
                if mini_subtle_btn(
                    ui,
                    "mini-restore-full",
                    expand_r,
                    Icon::ArrowsOut,
                    tr("Expand Rustify"),
                ) {
                    action = MiniAction::RestoreFull;
                }

                // Middle transport controls: Previous · Pause/Play · Next
                let ctrl_y = screen.top() + 62.0;
                let prev_r = rect(right_x + 2.0, ctrl_y, 34.0, 34.0);
                let play_r = rect(right_x + right_w * 0.5 - 18.0, ctrl_y - 1.0, 36.0, 36.0);
                let next_r = rect(right_x + right_w - 36.0, ctrl_y, 34.0, 34.0);

                if mini_icon_btn(ui, "mini-prev", prev_r, Icon::Backward, tr("Previous"), 19.0) {
                    do_prev = true;
                }
                if mini_icon_btn(
                    ui,
                    "mini-play-exp",
                    play_r,
                    if playing { Icon::Pause } else { Icon::Play },
                    if playing { tr("Pause") } else { tr("Play") },
                    23.0,
                ) {
                    do_toggle = true;
                }
                if mini_icon_btn(ui, "mini-next-exp", next_r, Icon::Forward, tr("Next"), 19.0) {
                    do_next = true;
                }

                // Bottom interactive progress scrub bar + elapsed / negative remaining
                let bar_hit = rect(right_x, screen.bottom() - 36.0, right_w, 16.0);
                let bar_track = Rect::from_center_size(bar_hit.center(), vec2(right_w, 4.5));
                let bar_id = ui.make_id("mini-seek-bar");
                let bar_resp = ui.interact(bar_id, bar_hit, Sense::Drag);
                if bar_resp.hovered || bar_resp.held {
                    ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
                }
                if bar_resp.pressed || bar_resp.held {
                    if let Some(pt) = ui.ctx.input.pointer {
                        self.scrubbing = true;
                        self.scrub_value =
                            ((pt.x - bar_track.left()) / bar_track.width().max(1.0)).clamp(0.0, 1.0);
                    }
                } else if self.scrubbing {
                    self.scrubbing = false;
                    commit_seek = Some((self.scrub_value as f64 * duration_ms as f64) as u64);
                }

                let shown_frac = if self.scrubbing {
                    self.scrub_value
                } else {
                    progress_frac
                };
                {
                    let mut p = ui.painter();
                    let h_track = if bar_resp.hovered || self.scrubbing {
                        6.0
                    } else {
                        4.5
                    };
                    let tr_r = Rect::from_center_size(bar_hit.center(), vec2(right_w, h_track));
                    p.fill(tr_r, Corner::Capsule, Color::white(0.18));
                    let fill_w = (right_w * shown_frac).max(if shown_frac > 0.005 { h_track } else { 0.0 });
                    if fill_w > 0.5 {
                        let fill_r = rect(tr_r.left(), tr_r.top(), fill_w, h_track);
                        p.gradient(
                            fill_r,
                            Corner::Capsule,
                            Color::WHITE.lerp(acc, 0.25),
                            Color::WHITE,
                            vec2(1., 0.),
                        );
                    }
                }

                let elapsed_txt = format_elapsed(pos_ms);
                let remain_txt = format_remaining(pos_ms, duration_ms);
                text(
                    ui,
                    rect(right_x, screen.bottom() - 20.0, 56.0, 14.0),
                    &elapsed_txt,
                    11.0,
                    Weight::Medium,
                    MUTED,
                );
                let rem_w = ui.ctx.measure(&remain_txt, 11.0, Weight::Medium).x + 2.0;
                text(
                    ui,
                    rect(right_x + right_w - rem_w, screen.bottom() - 20.0, rem_w, 14.0),
                    &remain_txt,
                    11.0,
                    Weight::Medium,
                    MUTED,
                );
            }

            // Drag widget smoothly from any empty background surface
            if ui.ctx.input.pressed
                && !ui.ctx.any_active()
                && ui.ctx.input.pointer.is_some_and(|p| screen.contains(p))
            {
                want_drag = true;
            }
        });

        if do_toggle {
            desk.toggle();
        }
        if do_prev {
            desk.skip(-1);
        }
        if do_next {
            desk.skip(1);
        }
        if let Some(ms) = commit_seek {
            desk.seek_active(ms);
        }
        if want_drag {
            if let Some(win) = window {
                let _ = win.drag_window();
            }
        }

        // Low-power adaptive repaint cadence:
        // - Active hover animation / grace timer / scrubbing -> smooth 60fps
        // - Expanded & playing -> 250ms (4fps) for smooth timer/progress
        // - Compact & idle -> 500ms (2fps) near-zero CPU/GPU
        if self.animating || self.scrubbing {
            ctx.request_repaint();
        } else if self.leave_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        } else if is_tall && playing {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }

        action
    }
}

fn mini_icon_btn(
    ui: &mut Ui,
    key: &'static str,
    a: Rect,
    kind: Icon,
    label: &str,
    icon_size: f32,
) -> bool {
    let (r, h) = hit(ui, key, a, label);
    let d = press(ui, &r);
    let draw_r = a.shrink(d * 1.8);
    let mut p = ui.painter();
    if h > 0.01 {
        p.fill(draw_r, Corner::Capsule, Color::white(0.13 * h));
    }
    p.icon(
        draw_r.center(),
        icon_size * (1.0 - d * 0.08),
        kind,
        text_color().fade(0.88 + 0.12 * h),
    );
    r.clicked()
}

fn mini_subtle_btn(ui: &mut Ui, key: &'static str, a: Rect, kind: Icon, label: &str) -> bool {
    let (r, h) = hit(ui, key, a, label);
    let d = press(ui, &r);
    let draw_r = a.shrink(d * 1.2);
    let mut p = ui.painter();
    p.fill(draw_r, Corner::Capsule, Color::white(0.06 + 0.14 * h));
    p.icon(
        draw_r.center(),
        11.5,
        kind,
        muted_color().lerp(text_color(), h),
    );
    r.clicked()
}

pub fn format_elapsed(ms: u64) -> String {
    let secs = ms / 1000;
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}

pub fn format_remaining(pos_ms: u64, duration_ms: u64) -> String {
    let rem_secs = duration_ms.saturating_sub(pos_ms) / 1000;
    let m = rem_secs / 60;
    let s = rem_secs % 60;
    format!("-{m}:{s:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_elapsed_and_negative_remaining_times() {
        assert_eq!(format_elapsed(30_000), "0:30");
        assert_eq!(format_remaining(30_000, 139_000), "-1:49");
        assert_eq!(format_remaining(150_000, 139_000), "-0:00");
    }

    #[test]
    fn hover_state_expands_immediately_and_collapses_after_grace() {
        let mut w = MiniWidget::default();
        assert!(!w.expanded);
        assert!(w.sync_hover(true, 1.0, None));
        assert!(w.expanded);

        // Leaving briefly should NOT collapse before grace period
        assert!(!w.sync_hover(false, 1.10, None));
        assert!(w.expanded);
        assert!(!w.sync_hover(false, 1.30, None));
        assert!(w.expanded);

        // After COLLAPSE_GRACE_SECS it collapses cleanly
        assert!(w.sync_hover(false, 1.50, None));
        assert!(!w.expanded);
    }
}
