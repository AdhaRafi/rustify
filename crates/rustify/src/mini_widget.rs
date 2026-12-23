use crate::{css, i18n::tr, model::item_title, ui_kit::*, Desk};
use rust_glass::{
    input::Key,
    prelude::*,
    winit::{
        dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
        window::{Window, WindowLevel},
    },
};
use rustify_player::RepeatMode;
use std::time::Duration;

pub const CARD_W: f32 = 312.0;
pub const COMPACT_H: f32 = 202.0;
pub const HOVER_H: f32 = 248.0;
const QUEUE_ROW_H: f32 = 40.0;
const MAX_QUEUE_ROWS: usize = 3;
const COLLAPSE_GRACE_SECS: f64 = 0.34;

#[derive(Default)]
pub struct MiniWidget {
    pub active: bool,
    pub hovered: bool,
    pub queue_open: bool,
    leave_at: Option<f64>,
    trim_at: Option<f64>,
    last_track_uri: String,
    last_target_h: f32,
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

pub fn target_card_height(hovered: bool, queue_open: bool, upcoming_count: usize) -> f32 {
    if !hovered {
        return COMPACT_H;
    }
    if !queue_open {
        return HOVER_H;
    }
    let rows = upcoming_count.min(MAX_QUEUE_ROWS);
    let extra = if rows == 0 {
        36.0
    } else {
        rows as f32 * QUEUE_ROW_H + 10.0
    };
    HOVER_H + extra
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
        self.hovered = false;
        self.queue_open = false;
        self.leave_at = None;
        self.trim_at = Some(0.0);
        self.last_track_uri.clear();
        self.last_target_h = COMPACT_H;
        self.scrubbing = false;

        crate::chrome::set_mini_mode(true);
        w.set_resizable(false);
        w.set_min_inner_size(Some(LogicalSize::new(CARD_W, COMPACT_H)));
        let _ = w.request_inner_size(LogicalSize::new(CARD_W, COMPACT_H));
        w.set_window_level(WindowLevel::AlwaysOnTop);

        if let Some((x, y)) = saved_pos {
            w.set_outer_position(PhysicalPosition::new(x, y));
        } else if let Some(mon) = w.current_monitor().or_else(|| w.primary_monitor()) {
            let scale = mon.scale_factor();
            let area = mon.size();
            let pos = mon.position();
            let mw = (CARD_W as f64 * scale) as i32;
            let mh = (HOVER_H as f64 * scale) as i32;
            let margin = (22.0 * scale) as i32;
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
        self.hovered = false;
        self.queue_open = false;
        self.leave_at = None;
        self.trim_at = None;
        self.last_track_uri.clear();
        self.last_target_h = 0.0;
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

    pub fn sync_hover(
        &mut self,
        pointer_inside: bool,
        now: f64,
        upcoming_count: usize,
        w: Option<&Window>,
    ) -> bool {
        let mut changed = false;
        if pointer_inside || self.scrubbing {
            self.leave_at = None;
            if !self.hovered {
                self.hovered = true;
                changed = true;
            }
        } else if self.hovered {
            let left_since = *self.leave_at.get_or_insert(now);
            if now - left_since >= COLLAPSE_GRACE_SECS {
                self.hovered = false;
                self.queue_open = false;
                self.leave_at = None;
                changed = true;
            }
        }

        let target_h = target_card_height(self.hovered, self.queue_open, upcoming_count);
        if (target_h - self.last_target_h).abs() > 0.5 {
            self.last_target_h = target_h;
            if let Some(win) = w {
                win.set_min_inner_size(Some(LogicalSize::new(CARD_W, target_h)));
                let _ = win.request_inner_size(LogicalSize::new(CARD_W, target_h));
            }
            changed = true;
        }
        changed
    }

    pub fn draw(
        &mut self,
        ctx: &mut Context,
        desk: &mut Desk,
        glow: ImageId,
        window: Option<&Window>,
    ) -> MiniAction {
        let screen = ctx.screen;

        // Keyboard shortcuts while focused
        if ctx.input.take_key(Key::Escape) {
            return MiniAction::RestoreFull;
        }
        if ctx.input.take_key(Key::Space) {
            desk.toggle();
        }

        let track = desk.audio.now_playing.clone();
        let art = track
            .as_ref()
            .map(|t| t.art.clone())
            .filter(|a| !a.sources.is_empty());
        let upcoming = desk.audio.upcoming.clone();
        let upcoming_count = upcoming.len();

        let pointer_inside = ctx.input.pointer.is_some_and(|p| screen.contains(p));
        let hover_changed = self.sync_hover(pointer_inside, ctx.time, upcoming_count, window);

        // Evict offscreen album art on track change & trim Windows working set once
        // the compact GPU swapchain has replaced full-window render targets.
        let cur_uri = track.as_ref().map(|t| t.uri.as_str()).unwrap_or("");
        if cur_uri != self.last_track_uri {
            self.last_track_uri = cur_uri.to_owned();
            if !self.queue_open {
                desk.art.trim_for_mini(ctx, art.as_ref());
            }
            self.trim_at = Some(ctx.time + 0.45);
        }
        if let Some(at) = self.trim_at {
            if at == 0.0 {
                self.trim_at = Some(ctx.time + 0.45);
            } else if ctx.time >= at {
                self.trim_at = None;
                if !self.queue_open {
                    desk.art.trim_for_mini(ctx, art.as_ref());
                }
                crate::native::trim_working_set();
            }
        }

        let cover_color = track
            .as_ref()
            .and_then(|t| t.color.or_else(|| desk.art.color(&t.art)))
            .unwrap_or(0x8056fa);

        // 1. Dark Liquid Glass backdrop (synced with Theme Studio + blurred artwork)
        desk.art
            .wallpaper(ctx, art.as_ref().filter(|_| !desk.extra.plain), glow, cover_color);

        let theme = css::active();
        let acc = accent_color();
        let glass_alpha = (0.62 + theme.glass_tint.unwrap_or(0.22) * 0.24).clamp(0.58, 0.88);
        let bg_top = theme
            .bg_top
            .unwrap_or(Color::hex(0x141522))
            .fade(glass_alpha);
        let bg_bot = theme
            .bg_bottom
            .unwrap_or(Color::hex(0x090a12))
            .fade((glass_alpha + 0.14).min(0.95));
        {
            let mut bg = ctx.background();
            bg.gradient(screen, 0., bg_top, bg_bot, vec2(0.18, 1.0));
            bg.image(
                Rect::from_center_size(
                    vec2(screen.left() + 60.0, screen.top() + 50.0),
                    vec2(220.0, 170.0),
                ),
                0.,
                glow,
                UV,
                acc.fade(0.18),
            );
            bg.gradient(
                rect(screen.left(), screen.top(), screen.width(), 1.5),
                0.,
                Color::white(0.26),
                acc.fade(0.22),
                vec2(1., 0.),
            );
            // Match Windows 11 DWMWCP_ROUND (~8px) so border hugs window corners seamlessly
            bg.stroke(
                screen.shrink(0.5),
                8.,
                1.0,
                theme.surface_border.unwrap_or_else(|| Color::white(0.16)),
            );
        }

        // 2. Compact Music Player Card (@emiralbayrak038) with hover-reveal Up Next drawer
        let mut action = MiniAction::None;
        let playing = desk.audio.is_playing();
        let shuffle = desk.audio.shuffle;
        let repeat = desk.audio.repeat;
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
        let is_liked = track
            .as_ref()
            .is_some_and(|t| desk.likes.contains(&t.uri));

        let total_tracks = desk.audio.context_len.max(upcoming_count + usize::from(track.is_some()));
        let counter_label = if total_tracks > 0 {
            let cur = (desk.audio.context_index + 1).min(total_tracks);
            format!("{cur} / {total_tracks}")
        } else {
            "0 / 0".to_owned()
        };

        let mut want_drag = false;
        let mut do_toggle = false;
        let mut do_prev = false;
        let mut do_next = false;
        let mut do_shuffle = false;
        let mut do_repeat = false;
        let mut do_like = false;
        let mut toggle_queue = false;
        let mut play_queue_idx: Option<usize> = None;
        let mut commit_seek: Option<u64> = None;

        let pad = 15.0;
        let inner_w = (screen.width() - pad * 2.0).max(120.0);

        region(ctx, "mini-card-root", screen, |ui| {
            // === Row 1: Compact Status Bar ===
            let status_y = screen.top() + 11.0;
            {
                let moving = playing && !ui.ctx.theme.reduce_motion && !desk.extra.eco;
                let time = (ui.ctx.time % 3600.0) as f32;
                let mut p = ui.painter();
                for i in 0..4 {
                    let bx = screen.left() + pad + i as f32 * 4.5;
                    let bh = if moving {
                        let wave = (time * 6.5 + i as f32 * 1.15).sin() * 0.5 + 0.5;
                        3.5 + wave * 7.5
                    } else if playing {
                        [4.5, 9.0, 6.5, 8.0][i]
                    } else {
                        2.8
                    };
                    let bar = rect(bx, status_y + 9.5 - bh * 0.5, 2.6, bh);
                    p.fill(bar, Corner::Capsule, acc);
                }
            }
            text(
                ui,
                rect(screen.left() + pad + 23.0, status_y, 110.0, 19.0),
                if playing { tr("PLAYING") } else { tr("PAUSED") },
                10.0,
                Weight::Bold,
                MUTED,
            );

            // Top-right subtle glass actions: minimize to taskbar + expand back to full app
            let expand_r = rect(screen.right() - pad - 21.0, status_y - 1.0, 21.0, 21.0);
            let min_r = rect(expand_r.left() - 24.0, status_y - 1.0, 21.0, 21.0);
            if mini_subtle_btn(
                ui,
                "mini-hide-bar",
                min_r,
                Icon::Minus,
                tr("Minimize to taskbar"),
            ) {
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

            // === Row 2: Compact Hero Track Block (60x60 Rounded Artwork + Title/Artist + Heart & Counter) ===
            let hero_y = screen.top() + 38.0;
            let art_sz = 62.0;
            let art_rect = rect(screen.left() + pad, hero_y, art_sz, art_sz);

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
                p.icon(art_rect.center(), 24.0, Icon::Music, acc.fade(0.8));
            }
            ui.painter()
                .stroke(art_rect, 12., 1.0, Color::white(0.18));

            let (art_r, _) = hit(ui, "mini-art", art_rect, tr("Double-click to open Rustify"));
            if art_r.clicked() {
                if ui.ctx.time - self.last_cover_click < 0.36 {
                    action = MiniAction::RestoreFull;
                }
                self.last_cover_click = ui.ctx.time;
            }

            let info_x = art_rect.right() + 12.0;
            let info_w = (screen.right() - info_x - pad).max(80.0);

            text(
                ui,
                rect(info_x, hero_y + 1.0, info_w, 19.0),
                &title_str,
                14.5,
                Weight::Bold,
                WHITE,
            );
            text(
                ui,
                rect(info_x, hero_y + 20.0, info_w, 16.0),
                &artist_str,
                12.0,
                Weight::Medium,
                MUTED,
            );

            // Heart circle pill + accurate track counter badge
            let heart_r = rect(info_x, hero_y + 39.0, 24.0, 24.0);
            {
                let (hr, hh) = hit(
                    ui,
                    "mini-heart",
                    heart_r,
                    if is_liked {
                        tr("Remove from Liked Songs")
                    } else {
                        tr("Save to Liked Songs")
                    },
                );
                let hd = press(ui, &hr);
                let draw_r = heart_r.shrink(hd * 1.2);
                let mut p = ui.painter();
                let bg_c = if is_liked {
                    PINK.fade(0.18 + 0.10 * hh)
                } else {
                    Color::white(0.08 + 0.10 * hh)
                };
                p.fill(draw_r, Corner::Capsule, bg_c);
                p.stroke(
                    draw_r,
                    Corner::Capsule,
                    1.0,
                    if is_liked {
                        PINK.fade(0.45)
                    } else {
                        Color::white(0.14)
                    },
                );
                p.icon(
                    draw_r.center(),
                    12.5,
                    Icon::Heart,
                    if is_liked {
                        PINK
                    } else {
                        muted_color().lerp(text_color(), hh)
                    },
                );
                if hr.clicked() && track.is_some() {
                    do_like = true;
                }
            }

            let badge_w = (ui.ctx.measure(&counter_label, 10.5, Weight::Semibold).x + 16.0).max(40.0);
            let badge_r = rect(heart_r.right() + 7.0, hero_y + 41.0, badge_w, 20.0);
            {
                let mut p = ui.painter();
                p.fill(badge_r, Corner::Capsule, Color::white(0.09));
                p.stroke(badge_r, Corner::Capsule, 1.0, Color::white(0.13));
            }
            center(
                ui,
                badge_r,
                &counter_label,
                10.5,
                Weight::Semibold,
                MUTED,
            );

            // === Row 3: Scrubbable Progress Bar + Timestamps ===
            let bar_y = screen.top() + 112.0;
            let bar_hit = rect(screen.left() + pad, bar_y, inner_w, 16.0);
            let bar_track = Rect::from_center_size(bar_hit.center(), vec2(inner_w, 4.0));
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
                    5.0
                } else {
                    3.6
                };
                let tr_r = Rect::from_center_size(bar_hit.center(), vec2(inner_w, h_track));
                p.fill(tr_r, Corner::Capsule, Color::white(0.16));
                let fill_w = (inner_w * shown_frac).max(0.0);
                if fill_w > 0.5 {
                    let fill_r = rect(tr_r.left(), tr_r.top(), fill_w, h_track);
                    p.gradient(
                        fill_r,
                        Corner::Capsule,
                        acc.lerp(Color::WHITE, 0.3),
                        Color::WHITE,
                        vec2(1., 0.),
                    );
                }
                let knob_x = tr_r.left() + (inner_w * shown_frac).clamp(4.5, (inner_w - 4.5).max(4.5));
                let knob_sz = if self.scrubbing {
                    11.5
                } else if bar_resp.hovered {
                    10.5
                } else {
                    9.0
                };
                let knob = Rect::from_center_size(vec2(knob_x, tr_r.center().y), Vec2::splat(knob_sz));
                p.shadow(knob, Corner::Capsule, 5., Color::black(0.42));
                p.fill(knob, Corner::Capsule, Color::WHITE);
                p.stroke(knob, Corner::Capsule, 1.0, acc.fade(0.75));
            }

            let elapsed_txt = format_elapsed(pos_ms);
            let remain_txt = format_remaining(pos_ms, duration_ms);
            text(
                ui,
                rect(screen.left() + pad, bar_y + 16.0, 48.0, 13.0),
                &elapsed_txt,
                10.5,
                Weight::Medium,
                MUTED,
            );
            let rem_w = ui.ctx.measure(&remain_txt, 10.5, Weight::Medium).x + 2.0;
            text(
                ui,
                rect(screen.right() - pad - rem_w, bar_y + 16.0, rem_w, 13.0),
                &remain_txt,
                10.5,
                Weight::Medium,
                MUTED,
            );

            // === Row 4: Centered 5-Button Transport Dock ===
            let ctrl_cy = screen.top() + 166.0;
            let cx = screen.center().x;
            let play_orb = Rect::from_center_size(vec2(cx, ctrl_cy), Vec2::splat(40.0));
            let prev_r = Rect::from_center_size(vec2(cx - 54.0, ctrl_cy), Vec2::splat(30.0));
            let next_r = Rect::from_center_size(vec2(cx + 54.0, ctrl_cy), Vec2::splat(30.0));
            let shuf_r = Rect::from_center_size(vec2(cx - 104.0, ctrl_cy), Vec2::splat(30.0));
            let rep_r = Rect::from_center_size(vec2(cx + 104.0, ctrl_cy), Vec2::splat(30.0));

            if icon(ui, "mini-shuffle", shuf_r, Icon::Shuffle, tr("Shuffle"), shuffle) {
                do_shuffle = true;
            }
            if mini_icon_btn(ui, "mini-prev", prev_r, Icon::Backward, tr("Previous"), 16.5) {
                do_prev = true;
            }
            if play(ui, "mini-play-orb", play_orb, playing, desk.audio.audio_loading) {
                do_toggle = true;
            }
            if mini_icon_btn(ui, "mini-next", next_r, Icon::Forward, tr("Next"), 16.5) {
                do_next = true;
            }
            let rep_icon = if repeat == RepeatMode::Track {
                Icon::RepeatOne
            } else {
                Icon::Repeat
            };
            if icon(
                ui,
                "mini-repeat",
                rep_r,
                rep_icon,
                tr("Repeat"),
                repeat != RepeatMode::Off,
            ) {
                do_repeat = true;
            }

            // === Row 5: Hover-Reveal "Up next · N songs" Glass Pill ===
            if screen.height() >= HOVER_H - 12.0 {
                let q_pill = rect(screen.left() + pad, screen.top() + 200.0, inner_w, 34.0);
                let (qr, qh) = hit(ui, "mini-upnext-toggle", q_pill, tr("Up next"));
                let qd = press(ui, &qr);
                let q_draw = q_pill.shrink(qd * 1.0);
                {
                    let mut p = ui.painter();
                    p.gradient(
                        q_draw,
                        11.0,
                        Color::white(0.08 + 0.05 * qh),
                        Color::white(0.04 + 0.04 * qh),
                        vec2(0.2, 1.0),
                    );
                    p.stroke(
                        q_draw,
                        11.0,
                        1.0,
                        if self.queue_open {
                            acc.fade(0.45)
                        } else {
                            Color::white(0.13 + 0.08 * qh)
                        },
                    );
                    p.icon(
                        vec2(q_draw.left() + 16.0, q_draw.center().y),
                        14.0,
                        Icon::MusicQueue,
                        if self.queue_open { acc } else { muted_color() },
                    );
                    p.icon(
                        vec2(q_draw.right() - 16.0, q_draw.center().y),
                        13.0,
                        if self.queue_open {
                            Icon::ChevronUp
                        } else {
                            Icon::ChevronDown
                        },
                        muted_color().lerp(text_color(), qh),
                    );
                }
                let up_lbl = tr("Up next");
                let up_w = ui.ctx.measure(up_lbl, 12.0, Weight::Semibold).x + 2.0;
                text(
                    ui,
                    rect(q_draw.left() + 29.0, q_draw.top(), up_w, q_draw.height()),
                    up_lbl,
                    12.0,
                    Weight::Semibold,
                    WHITE,
                );
                let count_txt = if upcoming_count == 1 {
                    "·  1 song".to_owned()
                } else {
                    format!("·  {upcoming_count} songs")
                };
                text(
                    ui,
                    rect(
                        q_draw.left() + 34.0 + up_w,
                        q_draw.top(),
                        (q_draw.width() - up_w - 64.0).max(40.0),
                        q_draw.height(),
                    ),
                    &count_txt,
                    11.5,
                    Weight::Regular,
                    MUTED,
                );
                if qr.clicked() {
                    toggle_queue = true;
                }

                // Expanded Queue Rows inside the Hover Drawer
                if self.queue_open && screen.height() >= HOVER_H + 24.0 {
                    let list_top = q_pill.bottom() + 6.0;
                    if upcoming.is_empty() {
                        center(
                            ui,
                            rect(screen.left() + pad, list_top, inner_w, 26.0),
                            tr("Queue is empty"),
                            11.5,
                            Weight::Medium,
                            MUTED,
                        );
                    } else {
                        for (idx, item) in upcoming.iter().take(MAX_QUEUE_ROWS).enumerate() {
                            let row_r = rect(
                                screen.left() + pad,
                                list_top + idx as f32 * QUEUE_ROW_H,
                                inner_w,
                                QUEUE_ROW_H - 4.0,
                            );
                            let (rr, rh) = hit(ui, ("mini-q-row", idx), row_r, &item.track.title);
                            if rh > 0.01 {
                                ui.painter().fill(row_r, 9.0, Color::white(0.09 * rh));
                            }
                            let thumb = rect(row_r.left() + 5.0, row_r.center().y - 13.0, 26.0, 26.0);
                            desk.cover(ui, thumb, &item.track.art, false, Icon::Music);

                            let dur_txt = format_elapsed(item.track.duration_ms);
                            let dur_w = ui.ctx.measure(&dur_txt, 10.5, Weight::Regular).x + 6.0;
                            let tx = thumb.right() + 9.0;
                            let tw = (row_r.right() - tx - dur_w - 6.0).max(40.0);
                            text(
                                ui,
                                rect(tx, row_r.top() + 2.0, tw, 16.0),
                                item_title(&item.track.uri, &item.track.title),
                                12.0,
                                Weight::Semibold,
                                WHITE,
                            );
                            text(
                                ui,
                                rect(tx, row_r.top() + 18.0, tw, 14.0),
                                &item.track.artist_names,
                                10.5,
                                Weight::Regular,
                                MUTED,
                            );
                            text(
                                ui,
                                rect(row_r.right() - dur_w - 3.0, row_r.top(), dur_w, row_r.height()),
                                &dur_txt,
                                10.5,
                                Weight::Regular,
                                MUTED,
                            );
                            if rr.clicked() {
                                play_queue_idx = Some(idx);
                            }
                        }
                    }
                }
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
        if do_shuffle {
            desk.toggle_shuffle_active();
        }
        if do_repeat {
            let next_mode = match repeat {
                RepeatMode::Off => RepeatMode::Context,
                RepeatMode::Context => RepeatMode::Track,
                RepeatMode::Track => RepeatMode::Off,
            };
            desk.set_repeat_active(next_mode);
        }
        if do_like {
            if let Some(ref t) = track {
                desk.like(ctx, t);
            }
        }
        if let Some(idx) = play_queue_idx {
            desk.player.play_upcoming(idx);
        }
        if let Some(ms) = commit_seek {
            desk.seek_active(ms);
        }
        if toggle_queue {
            self.queue_open = !self.queue_open;
            let h = target_card_height(self.hovered, self.queue_open, upcoming_count);
            self.last_target_h = h;
            if let Some(win) = window {
                win.set_min_inner_size(Some(LogicalSize::new(CARD_W, h)));
                let _ = win.request_inner_size(LogicalSize::new(CARD_W, h));
            }
            if !self.queue_open {
                desk.art.trim_for_mini(ctx, art.as_ref());
                self.trim_at = Some(ctx.time + 0.35);
            }
            ctx.request_repaint();
        }
        if want_drag {
            if let Some(win) = window {
                let _ = win.drag_window();
            }
        }

        // Low-power adaptive repaint cadence
        if self.scrubbing || hover_changed {
            ctx.request_repaint();
        } else if self.leave_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        } else if playing {
            let delay = if desk.extra.eco || ctx.theme.reduce_motion {
                250
            } else {
                66
            };
            ctx.request_repaint_after(Duration::from_millis(delay));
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
    let draw_r = a.shrink(d * 1.6);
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
    let draw_r = a.shrink(d * 1.1);
    let mut p = ui.painter();
    p.fill(draw_r, Corner::Capsule, Color::white(0.06 + 0.14 * h));
    p.icon(
        draw_r.center(),
        10.5,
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
        assert_eq!(format_remaining(30_000, 217_000), "-3:07");
        assert_eq!(format_remaining(250_000, 217_000), "-0:00");
    }

    #[test]
    fn hover_reveals_up_next_and_collapses_after_grace() {
        let mut w = MiniWidget::default();
        assert_eq!(target_card_height(false, false, 10), COMPACT_H);
        assert!(w.sync_hover(true, 1.0, 10, None));
        assert!(w.hovered);
        assert_eq!(w.last_target_h, HOVER_H);

        // Open queue while hovered
        w.queue_open = true;
        assert!(w.sync_hover(true, 1.05, 10, None));
        assert_eq!(w.last_target_h, HOVER_H + 3.0 * QUEUE_ROW_H + 10.0);

        // Brief mouse leave stays expanded during grace period
        assert!(!w.sync_hover(false, 1.15, 10, None));
        assert!(w.hovered);

        // After grace delay collapses cleanly back to compact height
        assert!(w.sync_hover(false, 1.50, 10, None));
        assert!(!w.hovered);
        assert!(!w.queue_open);
        assert_eq!(w.last_target_h, COMPACT_H);
    }
}
