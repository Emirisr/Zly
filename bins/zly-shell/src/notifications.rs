//! Zly Native TopBar-Harmonized Liquid Glass Notification Banners + Dynamic Notification Center.
//!
//! Design Philosophy (Linear / Apple Pro Restraint):
//! - Shares the exact TopBar gradient smoked-glass language (`ui_kit::PopoverStyle`) & customizable
//!   rim optics (`settings.popover_rim_optics()`) — zero flat monochrome slab!
//! - 100% dynamic Notification Center drawer height strictly matching notification history count
//!   (compact empty state instead of a giant empty box!).
//! - Strict 2-tone typography hierarchy (`#F4F4F5` primary + `#84848E` secondary), real 256x256
//!   sender app icons, and right-to-left draining bottom countdown hairline on live floating banners.

use std::time::{Duration, Instant};

use zly_core::spring::{Spring, SpringParams};
use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_win32::CapturedNotification;

use crate::icons::AsyncIconLoader;
use crate::storage::UserSettings;
use crate::ui_kit::{
    HitBox, POP_TEXT_PRIMARY, POP_TEXT_SECONDARY, PopoverStyle, draw_monolith_sep,
    draw_popover_button, draw_popover_card, draw_popover_divider, draw_popover_shell_rect,
    reset_glass_scene,
};

pub const NOTIF_W_LOGICAL: f32 = 368.0; // 340px card/panel + 14px clean margin each side
pub const NOTIF_H_LOGICAL: f32 = 468.0; // Max logical height ceiling (dynamically shrinks to content!)
const PAD_X: f32 = 14.0;
const PAD_TOP: f32 = 8.0;
const CARD_W: f32 = 340.0;
const CARD_GAP: f32 = 8.0;

pub struct BannerItem {
    pub id: u64,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub icon_key: Option<String>,
    pub primary_id: Option<String>,
    pub launch_arg: Option<String>,
    pub is_protocol_launch: bool,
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
    pub primary_id: Option<String>,
    pub launch_arg: Option<String>,
    pub is_protocol_launch: bool,
    pub time_label: String,
}

#[derive(Debug, Clone)]
pub struct ActivationTarget {
    pub app_name: String,
    pub primary_id: Option<String>,
    pub launch_arg: Option<String>,
    pub is_protocol_launch: bool,
    pub icon_key: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifAction {
    ActivateBanner(u64),
    DismissBanner(u64),
    ActivateHistory(u64),
    DismissHistory(u64),
    ClearAllHistory,
    ToggleDoNotDisturb,
}

pub type NotifHit = HitBox<NotifAction>;

pub struct NotificationState {
    pub items: Vec<BannerItem>,
    pub history: Vec<StoredNotification>,
    pub drawer_open: bool,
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

    pub fn push(
        &mut self,
        notif: CapturedNotification,
        settings: &UserSettings,
        time_label: String,
        resolved_icon_key: Option<String>,
    ) -> bool {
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
        let icon_key = notif.icon_key.or(resolved_icon_key);

        self.history.insert(
            0,
            StoredNotification {
                id,
                app_name: notif.app_name.clone(),
                title: notif.title.clone(),
                body: notif.body.clone(),
                icon_key: icon_key.clone(),
                primary_id: notif.primary_id.clone(),
                launch_arg: notif.launch_arg.clone(),
                is_protocol_launch: notif.is_protocol_launch,
                time_label: time_label.clone(),
            },
        );
        if self.history.len() > 30 {
            self.history.truncate(30);
        }
        if !self.drawer_open {
            self.unread_count = (self.unread_count + 1).min(99);
        }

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
                primary_id: notif.primary_id,
                launch_arg: notif.launch_arg,
                is_protocol_launch: notif.is_protocol_launch,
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

    pub fn activation_target_for_banner(&self, id: u64) -> Option<ActivationTarget> {
        self.items.iter().find(|i| i.id == id).map(|i| ActivationTarget {
            app_name: i.app_name.clone(),
            primary_id: i.primary_id.clone(),
            launch_arg: i.launch_arg.clone(),
            is_protocol_launch: i.is_protocol_launch,
            icon_key: i.icon_key.clone(),
        })
    }

    pub fn activation_target_for_history(&self, id: u64) -> Option<ActivationTarget> {
        self.history.iter().find(|h| h.id == id).map(|h| ActivationTarget {
            app_name: h.app_name.clone(),
            primary_id: h.primary_id.clone(),
            launch_arg: h.launch_arg.clone(),
            is_protocol_launch: h.is_protocol_launch,
            icon_key: h.icon_key.clone(),
        })
    }

    pub fn handle_action(&mut self, act: NotifAction) {
        match act {
            NotifAction::ActivateBanner(id) | NotifAction::DismissBanner(id) => {
                if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                    item.dismissing = true;
                    item.slide_x.set_target(64.0);
                    item.opacity.set_target(0.0);
                }
            }
            NotifAction::ActivateHistory(id) => {
                // Keep drawer dismissal smooth & remove activated item from live banners if present
                self.items.retain(|i| i.id != id);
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

    /// Exact dynamic drawer panel height strictly matching notification count (ZERO giant empty box!).
    pub fn drawer_panel_height_log(&self, settings: &UserSettings) -> f32 {
        let compact = settings.notif_compact_mode;
        let inner_h = if compact { 52.0 } else { 66.0 };
        let row_gap = 6.0;
        let max_panel_h = NOTIF_H_LOGICAL - PAD_TOP - 10.0;
        if self.history.is_empty() {
            106.0
        } else {
            let max_rows = ((max_panel_h - 60.0) / (inner_h + row_gap)).floor().max(1.0) as usize;
            let n = self.history.len().min(max_rows);
            (52.0 + n as f32 * inner_h + (n.saturating_sub(1)) as f32 * row_gap + 12.0)
                .min(max_panel_h)
                .ceil()
        }
    }

    /// Dynamic logical window height for both Notification Center drawer AND live floating banners.
    pub fn preferred_window_height_log(&self, settings: &UserSettings) -> f32 {
        if self.drawer_open {
            (PAD_TOP + self.drawer_panel_height_log(settings) + 10.0).ceil()
        } else if self.items.is_empty() {
            120.0
        } else {
            let card_h = Self::banner_card_h(settings);
            (PAD_TOP
                + self.items.len() as f32 * card_h
                + (self.items.len().saturating_sub(1)) as f32 * CARD_GAP
                + 12.0)
                .min(NOTIF_H_LOGICAL)
                .ceil()
        }
    }

    /// Tight physical-pixel hit region so empty space around active banners/drawer NEVER blocks clicks!
    pub fn hit_region_phys(&self, sf: f32, settings: &UserSettings) -> Option<[i32; 4]> {
        if self.drawer_open {
            let ph = self.drawer_panel_height_log(settings);
            return Some([
                ((PAD_X - 2.0) * sf).floor().max(0.0) as i32,
                ((PAD_TOP - 2.0) * sf).floor().max(0.0) as i32,
                ((PAD_X + CARD_W + 2.0) * sf).ceil() as i32,
                ((PAD_TOP + ph + 2.0) * sf).ceil() as i32,
            ]);
        }
        if self.items.is_empty() {
            return Some([0, 0, 1, 1]);
        }
        let card_h = Self::banner_card_h(settings);
        let total_h = PAD_TOP
            + self.items.len() as f32 * card_h
            + (self.items.len().saturating_sub(1)) as f32 * CARD_GAP
            + 12.0;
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
        self.hits.clear();

        let s = scale;
        let glass_mix = settings.notif_glass_mix();
        let total_h = self.preferred_window_height_log(settings);
        let win_anim = if self.drawer_open {
            [self.drawer_scale.value, self.drawer_opacity.value, 0.0, 0.5]
        } else {
            [1.0, 1.0, 0.0, 0.5]
        };

        reset_glass_scene(
            scene,
            scale,
            time_sec,
            self.cursor_log,
            win_anim,
            win_rect_norm,
            glass_mix,
            dcomp_active,
            Some((NOTIF_W_LOGICAL * s, total_h * s)),
        );
        scene.rim_optics = settings.popover_rim_optics();
        let style = PopoverStyle::from_settings(settings, glass_mix);

        if self.drawer_open {
            self.build_notification_center_drawer(
                renderer,
                icon_loader,
                s,
                &style,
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
            let close_hit = NotifHit {
                x: x + CARD_W - 28.0,
                y: y + 4.0,
                w: 22.0,
                h: 22.0,
                action: NotifAction::DismissBanner(item.id),
            };
            let card_hit = NotifHit {
                x,
                y,
                w: CARD_W,
                h: card_h,
                action: NotifAction::ActivateBanner(item.id),
            };
            let card_hov = self.hovered && card_hit.contains(self.cursor_log[0], self.cursor_log[1]);
            let close_hov = self.hovered && close_hit.contains(self.cursor_log[0], self.cursor_log[1]);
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
                &style,
                alpha,
                &item.app_name,
                &item.time_label,
                &item.title,
                &item.body,
                item.icon_key.as_deref(),
                settings.notif_show_app_icon,
                settings.notif_compact_mode,
                card_hov,
                close_hov,
                remaining,
            );
            // Push close button hit box BEFORE card body so clicking `×` dismisses without opening!
            self.hits.push(close_hit);
            self.hits.push(card_hit);
            y += card_h + CARD_GAP;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_notification_center_drawer(
        &mut self,
        renderer: &GlassRenderer,
        icon_loader: &mut AsyncIconLoader,
        s: f32,
        style: &PopoverStyle,
        settings: &UserSettings,
        scene: &mut UiScene,
    ) {
        let px = PAD_X;
        let py = PAD_TOP;
        let pw = CARD_W;
        let ph = self.drawer_panel_height_log(settings);
        let pal = style.pal;

        // Pure calm flat TopBar-matched panel (zero gradients, zero header wash!)
        draw_popover_shell_rect(scene, s, style, px, py, pw, ph, 12.0);

        // Clean Header Row
        scene.quads.push(UiQuad::glyph(
            (px + 14.0) * s,
            (py + 15.0) * s,
            14.0 * s,
            43,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.95),
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Notifications".to_owned(),
                (px + 34.0) * s,
                (py + 13.5) * s,
                120.0 * s,
                13.5 * s,
                18.0 * s,
                POP_TEXT_PRIMARY,
            )
            .bold(),
        );

        let dnd_hit = NotifHit {
            x: px + pw - 144.0,
            y: py + 10.0,
            w: 66.0,
            h: 24.0,
            action: NotifAction::ToggleDoNotDisturb,
        };
        let dnd_hov = self.hovered && dnd_hit.contains(self.cursor_log[0], self.cursor_log[1]);
        draw_popover_button(
            scene,
            s,
            style,
            dnd_hit.x,
            dnd_hit.y,
            dnd_hit.w,
            dnd_hit.h,
            if self.do_not_disturb { "DND On" } else { "DND Off" },
            11.0,
            dnd_hov,
            self.do_not_disturb,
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
        draw_popover_button(
            scene,
            s,
            style,
            clr_hit.x,
            clr_hit.y,
            clr_hit.w,
            clr_hit.h,
            "Clear",
            11.0,
            clr_hov,
            false,
        );
        self.hits.push(clr_hit);

        draw_popover_divider(scene, s, style, px + 14.0, py + 42.0, pw - 28.0);

        if self.history.is_empty() {
            scene.texts.push(
                UiTextRun::single_line(
                    "No recent notifications".to_owned(),
                    px * s,
                    (py + 64.0) * s,
                    pw * s,
                    12.2 * s,
                    16.0 * s,
                    POP_TEXT_SECONDARY,
                )
                .centered(),
            );
            return;
        }

        let compact = settings.notif_compact_mode;
        let inner_w = pw - 22.0;
        let inner_h = if compact { 52.0 } else { 66.0 };
        let row_gap = 6.0;
        let max_rows = ((ph - 58.0) / (inner_h + row_gap)).floor().max(1.0) as usize;
        let mut cy = py + 51.0;

        for (idx, item) in self.history.iter().take(max_rows).enumerate() {
            if idx > 0 {
                draw_monolith_sep(scene, s, style, px + 14.0, cy - row_gap * 0.5, pw - 28.0);
            }
            let close_hit = NotifHit {
                x: px + 11.0 + inner_w - 28.0,
                y: cy + 4.0,
                w: 22.0,
                h: 22.0,
                action: NotifAction::DismissHistory(item.id),
            };
            let hit = NotifHit {
                x: px + 11.0,
                y: cy,
                w: inner_w,
                h: inner_h,
                action: NotifAction::ActivateHistory(item.id),
            };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            let close_hov = self.hovered && close_hit.contains(self.cursor_log[0], self.cursor_log[1]);
            draw_popover_card(scene, s, style, hit.x, hit.y, hit.w, hit.h, 9.0, hov, false);
            draw_notif_content(
                renderer,
                icon_loader,
                scene,
                hit.x,
                hit.y,
                hit.w,
                hit.h,
                s,
                style,
                1.0,
                &item.app_name,
                &item.time_label,
                &item.title,
                &item.body,
                item.icon_key.as_deref(),
                settings.notif_show_app_icon,
                compact,
                hov,
                close_hov,
            );
            self.hits.push(close_hit);
            self.hits.push(hit);
            cy += inner_h + row_gap;
        }
    }
}

/// Renders a sleek TopBar-harmonized vertical-gradient floating notification banner.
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
    style: &PopoverStyle,
    alpha: f32,
    app_name: &str,
    time_label: &str,
    title: &str,
    body: &str,
    icon_key: Option<&str>,
    show_icon: bool,
    compact: bool,
    card_hov: bool,
    close_hov: bool,
    remaining_frac: f32,
) {
    let pal = style.pal;
    let fill_rgb = if card_hov { pal.card } else { pal.surface };
    let border_col = if style.glass_mix > 0.12 {
        srgb_rgba(0xFF, 0xFF, 0xFF, (if card_hov { 0.16 } else { 0.10 }) * alpha)
    } else if card_hov {
        srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], alpha)
    } else {
        srgb_rgba(pal.border[0], pal.border[1], pal.border[2], alpha)
    };

    scene.quads.push(UiQuad::flat_glass_panel(
        x * s,
        y * s,
        w * s,
        h * s,
        12.0 * s,
        srgb_rgba(fill_rgb[0], fill_rgb[1], fill_rgb[2], alpha),
        border_col,
        1.0 * s,
        if style.glass_mix > 0.005 { 1.0 * alpha } else { 0.0 },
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
        style,
        alpha,
        app_name,
        time_label,
        title,
        body,
        icon_key,
        show_icon,
        compact,
        card_hov,
        close_hov,
    );

    // Thin right-to-left draining bottom countdown hairline (pure flat single tone)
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
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.48 * alpha),
            [0.0; 4],
            0.0,
            0.0,
        ));
    }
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
    style: &PopoverStyle,
    alpha: f32,
    app_name: &str,
    time_label: &str,
    title: &str,
    body: &str,
    icon_key: Option<&str>,
    show_icon: bool,
    compact: bool,
    hovered: bool,
    close_hov: bool,
) {
    let pal = style.pal;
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

        if !drew_real_icon {
            scene.quads.push(UiQuad::squircle(
                ix * s,
                iy * s,
                icon_sz * s,
                icon_sz * s,
                icon_rad * s,
                srgb_rgba(
                    pal.card[0],
                    pal.card[1],
                    pal.card[2],
                    if style.glass_mix > 0.15 { 0.65 * alpha } else { 0.96 * alpha },
                ),
                [0.0; 4],
                0.0,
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
                    [
                        POP_TEXT_PRIMARY[0],
                        POP_TEXT_PRIMARY[1],
                        POP_TEXT_PRIMARY[2],
                        (255.0 * alpha) as u8,
                    ],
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
    let p_col = [
        POP_TEXT_PRIMARY[0],
        POP_TEXT_PRIMARY[1],
        POP_TEXT_PRIMARY[2],
        (255.0 * alpha) as u8,
    ];
    let s_col = [
        POP_TEXT_SECONDARY[0],
        POP_TEXT_SECONDARY[1],
        POP_TEXT_SECONDARY[2],
        (255.0 * alpha) as u8,
    ];

    if compact {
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
                if close_hov {
                    srgb_rgba(0xEF, 0x44, 0x44, alpha)
                } else {
                    srgb_rgba(0xA1, 0xA1, 0xAA, 0.95 * alpha)
                },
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
                if close_hov {
                    srgb_rgba(0xEF, 0x44, 0x44, alpha)
                } else {
                    srgb_rgba(0xA1, 0xA1, 0xAA, 0.92 * alpha)
                },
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
