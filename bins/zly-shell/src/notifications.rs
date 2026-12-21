//! Zly Native Liquid Glass macOS Notification Banner Stack (Top-Right under Top Menu Bar).
//!
//! Replaces Windows 11's clunky gray-bordered toast notification boxes with smooth spring-animated,
//! 3D Liquid Glass macOS banners obeying `Popovers & Menus Glass` (100% solid opaque at 0% Matte!).

use std::time::{Duration, Instant};

use zly_core::spring::{Spring, SpringParams};
use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::CapturedNotification;

use crate::storage::UserSettings;

pub const NOTIF_W_LOGICAL: f32 = 388.0; // 348px card + 20px soft shadow each side
pub const NOTIF_H_LOGICAL: f32 = 306.0; // Up to 3 stacked Liquid Glass banners
const PAD_X: f32 = 20.0;
const PAD_TOP: f32 = 12.0;
const CARD_W: f32 = 348.0;
const CARD_H: f32 = 82.0;
const CARD_GAP: f32 = 10.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0xA1, 0xA1, 0xAA, 0xFF];
const TEXT_MUTED: [u8; 4] = [0x7E, 0x7E, 0x8A, 0xFF];

pub struct BannerItem {
    pub id: u64,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub created_at: Instant,
    pub lifetime: Duration,
    pub slide_x: Spring,
    pub opacity: Spring,
    pub dismissing: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct BannerHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub id: u64,
}

impl BannerHit {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct NotificationState {
    pub items: Vec<BannerItem>,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<BannerHit>,
    next_id: u64,
    last_dedup: Option<(String, Instant)>,
}

impl NotificationState {
    pub fn new() -> Self {
        Self {
            items: Vec::with_capacity(4),
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(4),
            next_id: 1,
            last_dedup: None,
        }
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

        let mut slide = Spring::new(88.0, SpringParams::FLUID);
        slide.set_target(0.0);
        let mut opacity = Spring::new(0.0, SpringParams::SNAPPY);
        opacity.set_target(1.0);

        let id = self.next_id;
        self.next_id += 1;

        self.items.insert(
            0,
            BannerItem {
                id,
                app_name: notif.app_name,
                title: notif.title,
                body: notif.body,
                created_at: Instant::now(),
                lifetime: Duration::from_millis(5600),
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

    pub fn dismiss(&mut self, id: u64) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.dismissing = true;
            item.slide_x.set_target(72.0);
            item.opacity.set_target(0.0);
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<u64> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.id)
    }

    /// Returns true while any banner is animating or waiting to auto-dismiss.
    pub fn tick(&mut self, dt: f32) -> bool {
        let mut changed = false;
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

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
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
        scene.win_anim = [1.0, 1.0, 0.0, 0.5];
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

        let mut y = PAD_TOP;
        for item in &self.items {
            let alpha = item.opacity.value.clamp(0.0, 1.0);
            let x = PAD_X + item.slide_x.value;
            let hit = BannerHit {
                x,
                y,
                w: CARD_W,
                h: CARD_H,
                id: item.id,
            };
            let card_hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);

            // 3D Sculpted Liquid Glass macOS Notification Banner Card!
            scene.quads.push(UiQuad::glass_capsule(
                x * s,
                y * s,
                CARD_W * s,
                CARD_H * s,
                16.0 * s,
                srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], alpha),
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], alpha),
                1.0 * s,
                if glass_mix > 0.005 { 1.0 } else { 0.0 },
            ));

            // Sleek macOS App Icon Badge on the left
            let badge_x = x + 13.0;
            let badge_y = y + (CARD_H - 38.0) * 0.5;
            scene.quads.push(UiQuad::squircle(
                badge_x * s,
                badge_y * s,
                38.0 * s,
                38.0 * s,
                10.0 * s,
                srgb_rgba(
                    pal.elevated[0],
                    pal.elevated[1],
                    pal.elevated[2],
                    if glass_mix > 0.15 { 0.65 * alpha } else { alpha },
                ),
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.16 * alpha),
                1.0 * s,
                0.0,
            ));
            scene.quads.push(UiQuad::glyph(
                (badge_x + 10.0) * s,
                (badge_y + 10.0) * s,
                18.0 * s,
                15,
                srgb_rgba(0xF4, 0xF4, 0xF5, 0.96 * alpha),
            ));

            let tx = x + 62.0;
            let tw = CARD_W - 84.0;

            // Top micro-row: App Name (left) + "now" (right)
            scene.texts.push(UiTextRun::single_line(
                item.app_name.clone(),
                tx * s,
                (y + 11.0) * s,
                (tw - 38.0) * s,
                11.0 * s,
                14.0 * s,
                [
                    TEXT_MUTED[0],
                    TEXT_MUTED[1],
                    TEXT_MUTED[2],
                    (255.0 * alpha) as u8,
                ],
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    "now".to_owned(),
                    (x + CARD_W - 52.0) * s,
                    (y + 11.0) * s,
                    38.0 * s,
                    10.5 * s,
                    14.0 * s,
                    [
                        TEXT_MUTED[0],
                        TEXT_MUTED[1],
                        TEXT_MUTED[2],
                        (255.0 * alpha) as u8,
                    ],
                )
                .right(),
            );

            // Bold Primary Title
            scene.texts.push(
                UiTextRun::single_line(
                    item.title.clone(),
                    tx * s,
                    (y + 27.5) * s,
                    tw * s,
                    13.0 * s,
                    17.0 * s,
                    [
                        TEXT_PRIMARY[0],
                        TEXT_PRIMARY[1],
                        TEXT_PRIMARY[2],
                        (255.0 * alpha) as u8,
                    ],
                )
                .bold(),
            );

            // Secondary Body Line
            if !item.body.is_empty() {
                scene.texts.push(UiTextRun::single_line(
                    item.body.clone(),
                    tx * s,
                    (y + 47.5) * s,
                    tw * s,
                    11.8 * s,
                    15.5 * s,
                    [
                        TEXT_SECONDARY[0],
                        TEXT_SECONDARY[1],
                        TEXT_SECONDARY[2],
                        (255.0 * alpha) as u8,
                    ],
                ));
            }

            // macOS top-left circular close (`×`) badge on hover!
            if card_hov {
                let cx = x - 6.0;
                let cy = y - 6.0;
                scene.quads.push(UiQuad::squircle(
                    cx * s,
                    cy * s,
                    20.0 * s,
                    20.0 * s,
                    10.0 * s,
                    srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96),
                    srgb_rgba(0xFF, 0xFF, 0xFF, 0.24),
                    1.0 * s,
                    0.0,
                ));
                scene.quads.push(UiQuad::glyph(
                    (cx + 5.5) * s,
                    (cy + 5.5) * s,
                    9.0 * s,
                    8,
                    srgb_rgba(0xF4, 0xF4, 0xF5, 0.96),
                ));
            }

            self.hits.push(hit);
            y += CARD_H + CARD_GAP;
        }
    }
}
