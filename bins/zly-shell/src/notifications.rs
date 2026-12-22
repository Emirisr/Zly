//! Zly Native Liquid Glass Notification Banners + Top Bar Notification Center.
//!
//! Design Philosophy (Linear / Apple Pro Restraint):
//! - Calm TopBar-matched neutral smoked Liquid Glass (`notif_glass_percent`, default 24%) —
//!   ZERO chunky double-bezel pillow boxes, ZERO generic `[Z]` placeholder icons!
//! - Renders each sender application's REAL native 256x256 mipmapped icon (WhatsApp, Discord,
//!   Chrome, Snipping Tool, Teams, Telegram, Steam, etc.) with optional icon-hide & compact modes.
//! - Strict 2-tone typography hierarchy (`#F4F4F5` primary + `#A1A1AA` secondary), subtle 1px
//!   hairline borders, right-to-left draining bottom countdown hairline on live floating banners,
//!   and flat whisper-quiet list rows inside the Notification Center drawer.

use std::time::{Duration, Instant};

use zly_core::spring::{Spring, SpringParams};
use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_win32::{CapturedNotification, Win32Shell};

use crate::icons::AsyncIconLoader;
use crate::storage::{ThemePalette, UserSettings};

pub const NOTIF_W_LOGICAL: f32 = 368.0; // 340px card/panel + 14px clean margin each side
pub const NOTIF_H_LOGICAL: f32 = 468.0; // Fits full Notification Center drawer OR up to 5 stacked banners
const PAD_X: f32 = 14.0;
const PAD_TOP: f32 = 10.0;
const CARD_W: f32 = 340.0;
const CARD_GAP: f32 = 8.0;

// Strict 2-Tone Typography Hierarchy (Visual Craft Standard)
const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0xA1, 0xA1, 0xAA, 0xFF];

pub struct BannerItem {
    pub id: u64,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub icon_key: Option<String>,
    pub time_label: String,
    pub created_at: Instant,
    pub lifetime: Duration,
    pub slide_x: Spring,
    pub opacity: Spring,
    pub dismissing: bool,
}

#[derive(Debug, Clone)]
pub struct StoredNotification {
    pub id: u64,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub icon_key: Option<String>,
    pub time_label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifAction {
    DismissBanner(u64),
    DismissHistory(u64),
    ClearAllHistory,
    ToggleDoNotDisturb,
}

#[derive(Debug, Clone, Copy)]
pub struct NotifHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: NotifAction,
}

impl NotifHit {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct NotificationState {
    /// Live floating toast banners currently visible on screen.
    pub items: Vec<BannerItem>,
    /// Persistent history shown inside Top Bar Notification Center.
    pub history: Vec<StoredNotification>,
    /// Whether the Top Bar Notification Center drawer is currently open.
    pub drawer_open: bool,
    /// When enabled, new notifications still log into Notification Center history silently.
    pub do_not_disturb: bool,
    pub unread_count: usize,
    pub drawer_scale: Spring,
    pub drawer_opacity: Spring,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<NotifHit>,
    next_id: u64,
    last_dedup: Option<(String, Instant)>,
}

impl NotificationState {
    pub fn new() -> Self {
        Self {
            items: Vec::with_capacity(6),
            history: Vec::with_capacity(30),
            drawer_open: false,
            do_not_disturb: false,
            unread_count: 0,
            drawer_scale: Spring::new(1.0, SpringParams::FLUID),
            drawer_opacity: Spring::new(1.0, SpringParams::SNAPPY),
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(16),
            next_id: 1,
            last_dedup: None,
        }
    }

    pub fn open_drawer(&mut self) {
        self.drawer_open = true;
        self.unread_count = 0;
        self.drawer_scale.snap_to(0.96);
        self.drawer_scale.set_target(1.0);
        self.drawer_opacity.snap_to(0.0);
        self.drawer_opacity.set_target(1.0);
    }

    pub fn close_drawer(&mut self) {
        self.drawer_open = false;
    }

    pub fn push(&mut self, notif: CapturedNotification, settings: &UserSettings) -> bool {
        let sig = format!("{}|{}|{}", notif.app_name, notif.title, notif.body);
        if let Some((ref prev, ts)) = self.last_dedup
            && prev == &sig
            && ts.elapsed() < Duration::from_secs(3)
        {
            return false;
        }
        self.last_dedup = Some((sig, Instant::now()));

        let id = self.next_id;
        self.next_id += 1;
        let time_label = Win32Shell::system_status().time_str;
        let icon_key = notif
            .icon_key
            .or_else(|| Win32Shell::resolve_app_icon_key(&notif.app_name));

        // Always record into Notification Center history
        self.history.insert(
            0,
            StoredNotification {
                id,
                app_name: notif.app_name.clone(),
                title: notif.title.clone(),
                body: notif.body.clone(),
                icon_key: icon_key.clone(),
                time_label: time_label.clone(),
            },
        );
        if self.history.len() > 30 {
            self.history.truncate(30);
        }
        if !self.drawer_open {
            self.unread_count = (self.unread_count + 1).min(99);
        }

        // Respect both Do Not Disturb AND the user's "Show Banners on Main Screen" setting!
        if self.do_not_disturb || !settings.notif_show_banners {
            return self.drawer_open;
        }

        let mut slide = Spring::new(72.0, SpringParams::FLUID);
        slide.set_target(0.0);
        let mut opacity = Spring::new(0.0, SpringParams::SNAPPY);
        opacity.set_target(1.0);

        let secs = settings.notif_duration_secs.clamp(3, 12) as u64;
        let max_banners = settings.notif_max_banners.clamp(1, 5) as usize;

        self.items.insert(
            0,
            BannerItem {
                id,
                app_name: notif.app_name,
                title: notif.title,
                body: notif.body,
                icon_key,
                time_label,
                created_at: Instant::now(),
                lifetime: Duration::from_secs(secs),
                slide_x: slide,
                opacity,
                dismissing: false,
            },
        );
        if self.items.len() > max_banners {
            self.items.truncate(max_banners);
        }
        true
    }

    pub fn handle_action(&mut self, act: NotifAction) {
        match act {
            NotifAction::DismissBanner(id) => {
                if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                    item.dismissing = true;
                    item.slide_x.set_target(64.0);
                    item.opacity.set_target(0.0);
                }
            }
            NotifAction::DismissHistory(id) => {
                self.history.retain(|h| h.id != id);
            }
            NotifAction::ClearAllHistory => {
                self.history.clear();
                self.items.clear();
                self.unread_count = 0;
            }
            NotifAction::ToggleDoNotDisturb => {
                self.do_not_disturb = !self.do_not_disturb;
                if self.do_not_disturb {
                    self.items.clear();
                }
            }
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<NotifAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let mut changed = false;
        if self.drawer_open {
            if self.drawer_scale.step(dt) {
                changed = true;
            }
            if self.drawer_opacity.step(dt) {
                changed = true;
            }
        }
        for item in &mut self.items {
            if !item.dismissing {
                if !self.hovered && item.created_at.elapsed() >= item.lifetime {
                    item.dismissing = true;
                    item.slide_x.set_target(64.0);
                    item.opacity.set_target(0.0);
                    changed = true;
                } else if !self.hovered {
                    // Smoothly animate the thin bottom countdown hairline while live
                    changed = true;
                }
            }
            if item.slide_x.step(dt) {
                changed = true;
            }
            if item.opacity.step(dt) {
                changed = true;
            }
        }
        let before = self.items.len();
        self.items
            .retain(|it| !(it.dismissing && it.opacity.value <= 0.04));
        if self.items.len() != before {
            changed = true;
        }
        changed
    }

    pub fn should_be_visible(&self) -> bool {
        self.drawer_open || !self.items.is_empty()
    }

    #[inline]
    fn banner_card_h(settings: &UserSettings) -> f32 {
        if settings.notif_compact_mode {
            54.0
        } else {
            72.0
        }
    }

    /// Tight physical-pixel hit region so empty space below active banners NEVER blocks clicks!
    pub fn hit_region_phys(&self, sf: f32, settings: &UserSettings) -> Option<[i32; 4]> {
        if self.drawer_open {
            return None;
        }
        if self.items.is_empty() {
            return Some([0, 0, 1, 1]);
        }
        let card_h = Self::banner_card_h(settings);
        let total_h = PAD_TOP
            + self.items.len() as f32 * card_h
            + (self.items.len().saturating_sub(1)) as f32 * CARD_GAP
            + 14.0;
        Some([
            0,
            0,
            (NOTIF_W_LOGICAL * sf).ceil() as i32,
            (total_h * sf).ceil() as i32,
        ])
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_scene(
        &mut self,
        renderer: &GlassRenderer,
        icon_loader: &mut AsyncIconLoader,
        scale: f32,
        settings: &UserSettings,
        win_rect_norm: [f32; 4],
        dcomp_active: bool,
        time_sec: f32,
        scene: &mut UiScene,
    ) {
        scene.quads.clear();
        scene.icon_sprites.clear();
        scene.preview_sprite = None;
        scene.genie_sprite = None;
        scene.texts.clear();
        scene.caret = None;
        self.hits.clear();

        let s = scale;
        let glass_mix = settings.notif_glass_mix();
        let pal = settings.palette();

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = if self.drawer_open {
            [self.drawer_scale.value, self.drawer_opacity.value, 0.0, 0.5]
        } else {
            [1.0, 1.0, 0.0, 0.5]
        };
        scene.win_rect_norm = win_rect_norm;
        scene.glass_mode = if glass_mix > 0.005 { 1 } else { 0 };
        scene.glass_mix = glass_mix;
        scene.clear_color = if dcomp_active {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.0056, 0.0056, 0.0070, 1.0]
        };

        if !dcomp_active {
            scene.quads.push(UiQuad::backdrop_preview(
                NOTIF_W_LOGICAL * s,
                NOTIF_H_LOGICAL * s,
            ));
        }

        if self.drawer_open {
            self.build_notification_center_drawer(
                renderer,
                icon_loader,
                s,
                glass_mix,
                pal,
                settings,
                scene,
            );
            return;
        }

        let card_h = Self::banner_card_h(settings);
        let mut y = PAD_TOP;
        for item in &self.items {
            let alpha = item.opacity.value.clamp(0.0, 1.0);
            let x = PAD_X + item.slide_x.value;
            let hit = NotifHit {
                x,
                y,
                w: CARD_W,
                h: card_h,
                action: NotifAction::DismissBanner(item.id),
            };
            let card_hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            let remaining = if item.dismissing {
                0.0
            } else {
                let total = item.lifetime.as_secs_f32().max(0.1);
                let elapsed = item.created_at.elapsed().as_secs_f32();
                (1.0 - elapsed / total).clamp(0.0, 1.0)
            };
            draw_floating_banner(
                renderer,
                icon_loader,
                scene,
                x,
                y,
                CARD_W,
                card_h,
                s,
                glass_mix,
                pal,
                alpha,
                &item.app_name,
                &item.time_label,
                &item.title,
                &item.body,
                item.icon_key.as_deref(),
                settings.notif_show_app_icon,
                settings.notif_compact_mode,
                card_hov,
                remaining,
            );
            self.hits.push(hit);
            y += card_h + CARD_GAP;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_notification_center_drawer(
        &mut self,
        renderer: &GlassRenderer,
        icon_loader: &mut AsyncIconLoader,
        s: f32,
        glass_mix: f32,
        pal: ThemePalette,
        settings: &UserSettings,
        scene: &mut UiScene,
    ) {
        let px = PAD_X;
        let py = PAD_TOP;
        let pw = CARD_W;
        let ph = NOTIF_H_LOGICAL - PAD_TOP - 14.0;

        // Calm TopBar-toned Liquid Glass panel (`UiQuad::squircle`, ZERO thick 3D Dock bevel!)
        let panel_border = if glass_mix > 0.12 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.11)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
        };
        scene.quads.push(UiQuad::squircle(
            px * s,
            py * s,
            pw * s,
            ph * s,
            14.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            panel_border,
            1.0 * s,
            if glass_mix > 0.005 { 0.88 } else { 0.0 },
        ));

        // Clean Header Row: "Notifications" + equal-height calm DND & Clear buttons
        scene.texts.push(
            UiTextRun::single_line(
                "Notifications".to_owned(),
                (px + 14.0) * s,
                (py + 13.5) * s,
                136.0 * s,
                13.5 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );

        let btn_a = if glass_mix > 0.15 { 0.48 } else { 0.96 };
        let btn_bdr = if glass_mix > 0.15 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.10)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
        };

        let dnd_hit = NotifHit {
            x: px + pw - 144.0,
            y: py + 10.0,
            w: 66.0,
            h: 24.0,
            action: NotifAction::ToggleDoNotDisturb,
        };
        let dnd_hov = self.hovered && dnd_hit.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            dnd_hit.x * s,
            dnd_hit.y * s,
            dnd_hit.w * s,
            dnd_hit.h * s,
            6.0 * s,
            if self.do_not_disturb {
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.24)
            } else if dnd_hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], btn_a)
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], btn_a)
            },
            if self.do_not_disturb {
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.65)
            } else {
                btn_bdr
            },
            1.0 * s,
            0.0,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                if self.do_not_disturb { "DND On" } else { "DND Off" }.to_owned(),
                dnd_hit.x * s,
                (dnd_hit.y + 4.5) * s,
                dnd_hit.w * s,
                11.0 * s,
                15.0 * s,
                if self.do_not_disturb || dnd_hov {
                    TEXT_PRIMARY
                } else {
                    TEXT_SECONDARY
                },
            )
            .centered(),
        );
        self.hits.push(dnd_hit);

        let clr_hit = NotifHit {
            x: px + pw - 72.0,
            y: py + 10.0,
            w: 58.0,
            h: 24.0,
            action: NotifAction::ClearAllHistory,
        };
        let clr_hov = self.hovered && clr_hit.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            clr_hit.x * s,
            clr_hit.y * s,
            clr_hit.w * s,
            clr_hit.h * s,
            6.0 * s,
            if clr_hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], btn_a)
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], btn_a)
            },
            btn_bdr,
            1.0 * s,
            0.0,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Clear".to_owned(),
                clr_hit.x * s,
                (clr_hit.y + 4.5) * s,
                clr_hit.w * s,
                11.0 * s,
                15.0 * s,
                if clr_hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
            )
            .centered(),
        );
        self.hits.push(clr_hit);

        // Whisper-quiet 1px divider
        scene.quads.push(UiQuad::squircle(
            (px + 12.0) * s,
            (py + 43.0) * s,
            (pw - 24.0) * s,
            1.0 * s,
            0.0,
            if glass_mix > 0.12 {
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.08)
            } else {
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.85)
            },
            [0.0; 4],
            0.0,
            0.0,
        ));

        if self.history.is_empty() {
            scene.texts.push(
                UiTextRun::single_line(
                    "No recent notifications".to_owned(),
                    px * s,
                    (py + ph * 0.48) * s,
                    pw * s,
                    12.5 * s,
                    16.0 * s,
                    TEXT_SECONDARY,
                )
                .centered(),
            );
            return;
        }

        let compact = settings.notif_compact_mode;
        let inner_w = pw - 20.0;
        let inner_h = if compact { 52.0 } else { 66.0 };
        let row_gap = 6.0;
        let max_rows = ((ph - 58.0) / (inner_h + row_gap)).floor().max(1.0) as usize;
        let mut cy = py + 52.0;

        for item in self.history.iter().take(max_rows) {
            let hit = NotifHit {
                x: px + 10.0,
                y: cy,
                w: inner_w,
                h: inner_h,
                action: NotifAction::DismissHistory(item.id),
            };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            draw_drawer_row(
                renderer,
                icon_loader,
                scene,
                hit.x,
                hit.y,
                hit.w,
                hit.h,
                s,
                glass_mix,
                pal,
                &item.app_name,
                &item.time_label,
                &item.title,
                &item.body,
                item.icon_key.as_deref(),
                settings.notif_show_app_icon,
                compact,
                hov,
            );
            self.hits.push(hit);
            cy += inner_h + row_gap;
        }
    }
}

/// Renders a sleek, calm TopBar-toned Liquid Glass floating banner on the main screen.
#[allow(clippy::too_many_arguments)]
fn draw_floating_banner(
    renderer: &GlassRenderer,
    icon_loader: &mut AsyncIconLoader,
    scene: &mut UiScene,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: f32,
    glass_mix: f32,
    pal: ThemePalette,
    alpha: f32,
    app_name: &str,
    time_label: &str,
    title: &str,
    body: &str,
    icon_key: Option<&str>,
    show_icon: bool,
    compact: bool,
    card_hov: bool,
    remaining_frac: f32,
) {
    let base_rgb = if card_hov { pal.card } else { pal.surface };
    let border_col = if glass_mix > 0.12 {
        srgb_rgba(0xFF, 0xFF, 0xFF, (if card_hov { 0.15 } else { 0.09 }) * alpha)
    } else if card_hov {
        srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], alpha)
    } else {
        srgb_rgba(pal.border[0], pal.border[1], pal.border[2], alpha)
    };

    // Ultra-calm TopBar-matched Liquid Glass squircle (`n = 4.2`, restrained rim — zero glossy double-bevel!)
    scene.quads.push(UiQuad::squircle(
        x * s,
        y * s,
        w * s,
        h * s,
        12.0 * s,
        srgb_rgba(base_rgb[0], base_rgb[1], base_rgb[2], alpha),
        border_col,
        1.0 * s,
        if glass_mix > 0.005 { 0.56 * alpha } else { 0.0 },
    ));

    draw_notif_content(
        renderer,
        icon_loader,
        scene,
        x,
        y,
        w,
        h,
        s,
        glass_mix,
        pal,
        alpha,
        app_name,
        time_label,
        title,
        body,
        icon_key,
        show_icon,
        compact,
        card_hov,
    );

    // Subtle right-to-left draining bottom countdown hairline (1.5px, cleanly inset from rim)
    if remaining_frac > 0.01 {
        let bar_max_w = (w - 32.0).max(1.0);
        let bar_w = bar_max_w * remaining_frac;
        let bar_x = x + 16.0;
        let bar_y = y + h - 3.5;
        scene.quads.push(UiQuad::squircle(
            bar_x * s,
            bar_y * s,
            bar_w * s,
            1.5 * s,
            0.75 * s,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.42 * alpha),
            [0.0; 4],
            0.0,
            0.0,
        ));
    }
}

/// Renders a flat, whisper-quiet list item inside the Notification Center drawer (ZERO double-bezel!).
#[allow(clippy::too_many_arguments)]
fn draw_drawer_row(
    renderer: &GlassRenderer,
    icon_loader: &mut AsyncIconLoader,
    scene: &mut UiScene,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: f32,
    glass_mix: f32,
    pal: ThemePalette,
    app_name: &str,
    time_label: &str,
    title: &str,
    body: &str,
    icon_key: Option<&str>,
    show_icon: bool,
    compact: bool,
    row_hov: bool,
) {
    // Soft flat card fill inside the glass panel — never nested double-bevel glass!
    let fill = if row_hov {
        srgb_rgba(
            pal.hover[0],
            pal.hover[1],
            pal.hover[2],
            if glass_mix > 0.12 { 0.46 } else { 0.96 },
        )
    } else {
        srgb_rgba(
            pal.card[0],
            pal.card[1],
            pal.card[2],
            if glass_mix > 0.12 { 0.34 } else { 0.82 },
        )
    };
    let border = if glass_mix > 0.12 {
        srgb_rgba(0xFF, 0xFF, 0xFF, if row_hov { 0.13 } else { 0.06 })
    } else if row_hov {
        srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
    } else {
        srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.72)
    };

    scene.quads.push(UiQuad::squircle(
        x * s,
        y * s,
        w * s,
        h * s,
        9.0 * s,
        fill,
        border,
        1.0 * s,
        0.0,
    ));

    draw_notif_content(
        renderer,
        icon_loader,
        scene,
        x,
        y,
        w,
        h,
        s,
        glass_mix,
        pal,
        1.0,
        app_name,
        time_label,
        title,
        body,
        icon_key,
        show_icon,
        compact,
        row_hov,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_notif_content(
    renderer: &GlassRenderer,
    icon_loader: &mut AsyncIconLoader,
    scene: &mut UiScene,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: f32,
    glass_mix: f32,
    pal: ThemePalette,
    alpha: f32,
    app_name: &str,
    time_label: &str,
    title: &str,
    body: &str,
    icon_key: Option<&str>,
    show_icon: bool,
    compact: bool,
    hovered: bool,
) {
    let tx = if show_icon {
        let icon_sz = if compact { 24.0f32 } else { 30.0f32 };
        let ix = x + 12.0;
        let iy = y + (h - icon_sz) * 0.5;
        let icon_rad = icon_sz * 0.24;

        let mut drew_real_icon = false;
        if let Some(key) = icon_key {
            if let Some(slot) = renderer.get_icon(key) {
                scene.icon_sprites.push(UiSprite {
                    rect: [ix * s, iy * s, icon_sz * s, icon_sz * s],
                    uv_rect: slot.uv_rect,
                    clip_rect: FULL_CLIP,
                    params: [icon_rad * s, alpha, 0.0, 0.0],
                });
                drew_real_icon = true;
            } else {
                icon_loader.request_icon(key);
            }
        }

        // Clean neutral initial fallback ONLY when an app truly has no icon on disk (ZERO Z logo!)
        if !drew_real_icon {
            scene.quads.push(UiQuad::squircle(
                ix * s,
                iy * s,
                icon_sz * s,
                icon_sz * s,
                icon_rad * s,
                srgb_rgba(
                    pal.elevated[0],
                    pal.elevated[1],
                    pal.elevated[2],
                    if glass_mix > 0.15 { 0.55 * alpha } else { 0.92 * alpha },
                ),
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.08 * alpha),
                1.0 * s,
                0.0,
            ));
            let initial = app_name
                .chars()
                .find(|c| c.is_alphanumeric())
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "•".to_owned());
            let init_fs = if compact { 11.5 } else { 13.0 };
            scene.texts.push(
                UiTextRun::single_line(
                    initial,
                    ix * s,
                    (iy + (icon_sz - init_fs - 3.0) * 0.5) * s,
                    icon_sz * s,
                    init_fs * s,
                    (init_fs + 3.0) * s,
                    [TEXT_PRIMARY[0], TEXT_PRIMARY[1], TEXT_PRIMARY[2], (255.0 * alpha) as u8],
                )
                .bold()
                .centered(),
            );
        }

        ix + icon_sz + 11.0
    } else {
        x + 14.0
    };

    let right_pad = 14.0;
    let tw = (x + w - tx - right_pad).max(80.0);
    let p_col = [TEXT_PRIMARY[0], TEXT_PRIMARY[1], TEXT_PRIMARY[2], (255.0 * alpha) as u8];
    let s_col = [TEXT_SECONDARY[0], TEXT_SECONDARY[1], TEXT_SECONDARY[2], (255.0 * alpha) as u8];

    if compact {
        // Ultra-clean 2-line compact toast: `Title` + right timestamp/`×`, and `Body` below
        let row1_y = if body.is_empty() { y + (h - 16.0) * 0.5 } else { y + 9.5 };
        scene.texts.push(
            UiTextRun::single_line(
                title.to_owned(),
                tx * s,
                row1_y * s,
                (tw - 42.0).max(40.0) * s,
                12.2 * s,
                16.0 * s,
                p_col,
            )
            .bold(),
        );
        if hovered {
            scene.quads.push(UiQuad::glyph(
                (x + w - 21.0) * s,
                (row1_y + 3.5) * s,
                8.5 * s,
                8,
                srgb_rgba(0xA1, 0xA1, 0xAA, 0.95 * alpha),
            ));
        } else {
            scene.texts.push(
                UiTextRun::single_line(
                    time_label.to_owned(),
                    (x + w - 50.0) * s,
                    (row1_y + 1.0) * s,
                    36.0 * s,
                    10.5 * s,
                    14.0 * s,
                    s_col,
                )
                .right(),
            );
        }
        if !body.is_empty() {
            scene.texts.push(UiTextRun::single_line(
                body.to_owned(),
                tx * s,
                (y + 28.5) * s,
                tw * s,
                11.2 * s,
                15.0 * s,
                s_col,
            ));
        }
    } else {
        // Standard calm 3-line layout with generous breathing room & strict 2-tone contrast
        let top_y = y + 8.5;
        scene.texts.push(UiTextRun::single_line(
            app_name.to_owned(),
            tx * s,
            top_y * s,
            (tw - 42.0).max(40.0) * s,
            10.6 * s,
            14.0 * s,
            s_col,
        ));
        if hovered {
            scene.quads.push(UiQuad::glyph(
                (x + w - 21.0) * s,
                (top_y + 2.5) * s,
                8.5 * s,
                8,
                srgb_rgba(0xF4, 0xF4, 0xF5, 0.90 * alpha),
            ));
        } else {
            scene.texts.push(
                UiTextRun::single_line(
                    time_label.to_owned(),
                    (x + w - 50.0) * s,
                    top_y * s,
                    36.0 * s,
                    10.6 * s,
                    14.0 * s,
                    s_col,
                )
                .right(),
            );
        }

        scene.texts.push(
            UiTextRun::single_line(
                title.to_owned(),
                tx * s,
                (y + 24.5) * s,
                tw * s,
                12.5 * s,
                16.0 * s,
                p_col,
            )
            .bold(),
        );

        if !body.is_empty() {
            scene.texts.push(UiTextRun::single_line(
                body.to_owned(),
                tx * s,
                (y + 42.5) * s,
                tw * s,
                11.4 * s,
                15.0 * s,
                s_col,
            ));
        }
    }
}
