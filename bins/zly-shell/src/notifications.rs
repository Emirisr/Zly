//! Zly Native Liquid Glass macOS Notification Banners + Top Bar Notification Center (`Bildirim Yöneticisi`).
//!
//! - Live floating macOS Liquid Glass banners slide in top-right whenever a notification arrives
//! - Clicking Date & Time on the Top Menu Bar opens Zly's full Liquid Glass Notification Center
//!   showing recent notification history, individual dismiss (`×`), `Clear All`, and `Do Not Disturb`!

use std::time::{Duration, Instant};

use zly_core::spring::{Spring, SpringParams};
use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::{CapturedNotification, Win32Shell};

use crate::storage::UserSettings;

pub const NOTIF_W_LOGICAL: f32 = 388.0; // 348px card/panel + 20px soft shadow each side
pub const NOTIF_H_LOGICAL: f32 = 468.0; // Fits full Notification Center drawer OR 3 stacked live banners
const PAD_X: f32 = 20.0;
const PAD_TOP: f32 = 12.0;
const CARD_W: f32 = 348.0;
const CARD_H: f32 = 78.0;
const CARD_GAP: f32 = 9.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0xA1, 0xA1, 0xAA, 0xFF];
const TEXT_MUTED: [u8; 4] = [0x7E, 0x7E, 0x8A, 0xFF];

pub struct BannerItem {
    pub id: u64,
    pub app_name: String,
    pub title: String,
    pub body: String,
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
    /// Persistent history shown inside Top Bar Notification Center (`Bildirim Yöneticisi`).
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
            items: Vec::with_capacity(4),
            history: Vec::with_capacity(24),
            drawer_open: false,
            do_not_disturb: false,
            unread_count: 0,
            drawer_scale: Spring::new(1.0, SpringParams::FLUID),
            drawer_opacity: Spring::new(1.0, SpringParams::SNAPPY),
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(12),
            next_id: 1,
            last_dedup: None,
        }
    }

    pub fn open_drawer(&mut self) {
        self.drawer_open = true;
        self.unread_count = 0;
        self.drawer_scale.snap_to(0.95);
        self.drawer_scale.set_target(1.0);
        self.drawer_opacity.snap_to(0.0);
        self.drawer_opacity.set_target(1.0);
    }

    pub fn close_drawer(&mut self) {
        self.drawer_open = false;
    }

    pub fn push(&mut self, notif: CapturedNotification) -> bool {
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

        // Always record into Notification Center history
        self.history.insert(
            0,
            StoredNotification {
                id,
                app_name: notif.app_name.clone(),
                title: notif.title.clone(),
                body: notif.body.clone(),
                time_label: time_label.clone(),
            },
        );
        if self.history.len() > 24 {
            self.history.truncate(24);
        }
        if !self.drawer_open {
            self.unread_count = (self.unread_count + 1).min(99);
        }

        // If Do Not Disturb is active, don't pop floating banner
        if self.do_not_disturb {
            return self.drawer_open;
        }

        let mut slide = Spring::new(88.0, SpringParams::FLUID);
        slide.set_target(0.0);
        let mut opacity = Spring::new(0.0, SpringParams::SNAPPY);
        opacity.set_target(1.0);

        self.items.insert(
            0,
            BannerItem {
                id,
                app_name: notif.app_name,
                title: notif.title,
                body: notif.body,
                time_label,
                created_at: Instant::now(),
                lifetime: Duration::from_millis(5400),
                slide_x: slide,
                opacity,
                dismissing: false,
            },
        );
        if self.items.len() > 3 {
            self.items.truncate(3);
        }
        true
    }

    pub fn handle_action(&mut self, act: NotifAction) {
        match act {
            NotifAction::DismissBanner(id) => {
                if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                    item.dismissing = true;
                    item.slide_x.set_target(72.0);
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
            if !item.dismissing && !self.hovered && item.created_at.elapsed() >= item.lifetime {
                item.dismissing = true;
                item.slide_x.set_target(72.0);
                item.opacity.set_target(0.0);
                changed = true;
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

    /// Tight physical-pixel hit region so empty space below active banners NEVER blocks clicks!
    pub fn hit_region_phys(&self, sf: f32) -> Option<[i32; 4]> {
        if self.drawer_open {
            return None;
        }
        if self.items.is_empty() {
            return Some([0, 0, 1, 1]);
        }
        let total_h = PAD_TOP
            + self.items.len() as f32 * CARD_H
            + (self.items.len().saturating_sub(1)) as f32 * CARD_GAP
            + 20.0;
        Some([
            0,
            0,
            (NOTIF_W_LOGICAL * sf).ceil() as i32,
            (total_h * sf).ceil() as i32,
        ])
    }

    pub fn build_scene(
        &mut self,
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
        let glass_mix = settings.popover_glass_mix();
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
            self.build_notification_center_drawer(s, glass_mix, pal, scene);
            return;
        }

        let mut y = PAD_TOP;
        for item in &self.items {
            let alpha = item.opacity.value.clamp(0.0, 1.0);
            let x = PAD_X + item.slide_x.value;
            let hit = NotifHit {
                x,
                y,
                w: CARD_W,
                h: CARD_H,
                action: NotifAction::DismissBanner(item.id),
            };
            let card_hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            draw_notif_card(
                scene,
                x,
                y,
                CARD_W,
                CARD_H,
                s,
                glass_mix,
                pal,
                alpha,
                &item.app_name,
                &item.time_label,
                &item.title,
                &item.body,
                card_hov,
            );
            self.hits.push(hit);
            y += CARD_H + CARD_GAP;
        }
    }

    fn build_notification_center_drawer(
        &mut self,
        s: f32,
        glass_mix: f32,
        pal: crate::storage::ThemePalette,
        scene: &mut UiScene,
    ) {
        let px = PAD_X;
        let py = PAD_TOP;
        let pw = CARD_W;
        let ph = NOTIF_H_LOGICAL - PAD_TOP - 18.0;

        // Outer Liquid Glass Notification Center panel
        scene.quads.push(UiQuad::glass_capsule(
            px * s,
            py * s,
            pw * s,
            ph * s,
            16.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));

        // Header Row: "Notifications" + DND pill + Clear All button
        scene.texts.push(
            UiTextRun::single_line(
                "Notifications".to_owned(),
                (px + 16.0) * s,
                (py + 14.0) * s,
                140.0 * s,
                14.0 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );

        let btn_a = if glass_mix > 0.15 { 0.56 } else { 1.0 };
        let btn_bdr = if glass_mix > 0.15 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.14)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
        };

        // Sculpted Rounded-Rectangle Do Not Disturb Button (`6px` radius — NEVER ellipse/capsule!)
        let dnd_hit = NotifHit {
            x: px + pw - 156.0,
            y: py + 10.0,
            w: 74.0,
            h: 26.0,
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
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.34)
            } else if dnd_hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], btn_a)
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], btn_a)
            },
            if self.do_not_disturb {
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.78)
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
                (dnd_hit.y + 5.5) * s,
                dnd_hit.w * s,
                11.2 * s,
                15.0 * s,
                TEXT_PRIMARY,
            )
            .centered(),
        );
        self.hits.push(dnd_hit);

        // Sculpted Rounded-Rectangle Clear All Button (`6px` radius — identical height & calm style!)
        let clr_hit = NotifHit {
            x: px + pw - 74.0,
            y: py + 10.0,
            w: 60.0,
            h: 26.0,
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
                (clr_hit.y + 5.5) * s,
                clr_hit.w * s,
                11.2 * s,
                15.0 * s,
                if clr_hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
            )
            .centered(),
        );
        self.hits.push(clr_hit);

        // Subtle divider
        scene.quads.push(UiQuad::squircle(
            (px + 14.0) * s,
            (py + 44.0) * s,
            (pw - 28.0) * s,
            1.0 * s,
            0.0,
            if glass_mix > 0.12 {
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.12)
            } else {
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
            },
            [0.0; 4],
            0.0,
            0.0,
        ));

        if self.history.is_empty() {
            scene.texts.push(
                UiTextRun::single_line(
                    "No Recent Notifications".to_owned(),
                    px * s,
                    (py + ph * 0.48) * s,
                    pw * s,
                    13.0 * s,
                    17.0 * s,
                    TEXT_MUTED,
                )
                .centered(),
            );
            return;
        }

        let mut cy = py + 54.0;
        let inner_w = pw - 24.0;
        let inner_h = 70.0;
        for item in self.history.iter().take(5) {
            let hit = NotifHit {
                x: px + 12.0,
                y: cy,
                w: inner_w,
                h: inner_h,
                action: NotifAction::DismissHistory(item.id),
            };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            draw_notif_card(
                scene,
                hit.x,
                hit.y,
                hit.w,
                hit.h,
                s,
                glass_mix,
                pal,
                1.0,
                &item.app_name,
                &item.time_label,
                &item.title,
                &item.body,
                hov,
            );
            self.hits.push(hit);
            cy += inner_h + 8.0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_notif_card(
    scene: &mut UiScene,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: f32,
    glass_mix: f32,
    pal: crate::storage::ThemePalette,
    alpha: f32,
    app_name: &str,
    time_label: &str,
    title: &str,
    body: &str,
    card_hov: bool,
) {
    let card_a = if glass_mix > 0.12 { 0.62 * alpha } else { alpha };
    scene.quads.push(UiQuad::glass_capsule(
        x * s,
        y * s,
        w * s,
        h * s,
        14.0 * s,
        srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
        if glass_mix > 0.12 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.14 * alpha)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], alpha)
        },
        1.0 * s,
        if glass_mix > 0.005 { 0.85 } else { 0.0 },
    ));

    let badge_sz = 34.0f32;
    let badge_x = x + 12.0;
    let badge_y = y + (h - badge_sz) * 0.5;
    scene.quads.push(UiQuad::squircle(
        badge_x * s,
        badge_y * s,
        badge_sz * s,
        badge_sz * s,
        9.0 * s,
        srgb_rgba(
            pal.elevated[0],
            pal.elevated[1],
            pal.elevated[2],
            if glass_mix > 0.15 { 0.68 * alpha } else { alpha },
        ),
        srgb_rgba(0xFF, 0xFF, 0xFF, 0.16 * alpha),
        1.0 * s,
        0.0,
    ));
    scene.quads.push(UiQuad::glyph(
        (badge_x + 9.0) * s,
        (badge_y + 9.0) * s,
        16.0 * s,
        15,
        srgb_rgba(0xF4, 0xF4, 0xF5, 0.96 * alpha),
    ));

    let tx = x + 56.0;
    let tw = w - 72.0;

    scene.texts.push(UiTextRun::single_line(
        app_name.to_owned(),
        tx * s,
        (y + 9.0) * s,
        (tw - 40.0) * s,
        10.8 * s,
        14.0 * s,
        [TEXT_MUTED[0], TEXT_MUTED[1], TEXT_MUTED[2], (255.0 * alpha) as u8],
    ));
    scene.texts.push(
        UiTextRun::single_line(
            time_label.to_owned(),
            (x + w - 52.0) * s,
            (y + 9.0) * s,
            38.0 * s,
            10.5 * s,
            14.0 * s,
            [TEXT_MUTED[0], TEXT_MUTED[1], TEXT_MUTED[2], (255.0 * alpha) as u8],
        )
        .right(),
    );

    scene.texts.push(
        UiTextRun::single_line(
            title.to_owned(),
            tx * s,
            (y + 24.5) * s,
            tw * s,
            12.6 * s,
            16.0 * s,
            [TEXT_PRIMARY[0], TEXT_PRIMARY[1], TEXT_PRIMARY[2], (255.0 * alpha) as u8],
        )
        .bold(),
    );

    if !body.is_empty() {
        scene.texts.push(UiTextRun::single_line(
            body.to_owned(),
            tx * s,
            (y + 43.0) * s,
            tw * s,
            11.4 * s,
            15.0 * s,
            [TEXT_SECONDARY[0], TEXT_SECONDARY[1], TEXT_SECONDARY[2], (255.0 * alpha) as u8],
        ));
    }

    if card_hov {
        let cx = x + w - 22.0;
        let cy = y + 6.0;
        scene.quads.push(UiQuad::squircle(
            cx * s,
            cy * s,
            16.0 * s,
            16.0 * s,
            8.0 * s,
            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96),
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.22),
            1.0 * s,
            0.0,
        ));
        scene.quads.push(UiQuad::glyph(
            (cx + 4.0) * s,
            (cy + 4.0) * s,
            8.0 * s,
            8,
            srgb_rgba(0xF4, 0xF4, 0xF5, 0.96),
        ));
    }
}
