//! Dedicated Liquid Glass Wi-Fi & Bluetooth Popover (`356 x 452` logical px).
//!
//! Opens when clicking the Top Bar Wi-Fi icon — completely separate from Control Center!
//! - Live Wi-Fi status, signal strength bars, 1-click Scan, Connect (saved profiles) / Disconnect
//! - Live paired & connected Bluetooth devices list
//! - Direct shortcuts to native Windows Wi-Fi & Bluetooth settings (`ms-settings:`)

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::NetworkSnapshot;

use crate::storage::UserSettings;

pub const NET_W_LOGICAL: f32 = 356.0;
pub const NET_H_LOGICAL: f32 = 456.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkAction {
    ScanWifi,
    ConnectWifi(usize),
    DisconnectWifi,
    OpenWindowsWifi,
    OpenWindowsBluetooth,
}

#[derive(Debug, Clone)]
pub struct NetHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: NetworkAction,
}

impl NetHit {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct NetworkPopoverState {
    pub snapshot: NetworkSnapshot,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<NetHit>,
}

impl NetworkPopoverState {
    pub fn new() -> Self {
        Self {
            snapshot: NetworkSnapshot::default(),
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(20),
        }
    }

    pub fn refresh(&mut self) {
        self.snapshot = zly_win32::Win32Extras::snapshot_network_and_bluetooth();
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<NetworkAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action.clone())
    }

    pub fn build_scene(
        &mut self,
        scale: f32,
        settings: &UserSettings,
        win_rect_norm: [f32; 4],
        dcomp_active: bool,
        time_sec: f32,
        anim_scale: f32,
        anim_opacity: f32,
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
        let w = NET_W_LOGICAL * s;
        let h = NET_H_LOGICAL * s;
        let glass_mix = settings.popover_glass_mix();
        let pal = settings.palette();
        let card_a = 1.0 - glass_mix * 0.56;
        let bdr = if glass_mix > 0.15 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.14)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
        };

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = [anim_scale, anim_opacity, 0.0, 0.0];
        scene.win_rect_norm = win_rect_norm;
        scene.glass_mode = if glass_mix > 0.005 { 1 } else { 0 };
        scene.glass_mix = glass_mix;
        scene.clear_color = if dcomp_active {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.0056, 0.0056, 0.0070, 1.0]
        };

        if !dcomp_active {
            scene.quads.push(UiQuad::backdrop_preview(w, h));
        }

        // Main panel
        scene.quads.push(UiQuad::squircle(
            0.0,
            0.0,
            w,
            h,
            14.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));

        let pad = 14.0f32;
        let inner_w = NET_W_LOGICAL - pad * 2.0;
        let mut y = 14.0f32;

        // Header: Wi-Fi + Scan Button (sculpted 6px rounded rectangle)
        scene.quads.push(UiQuad::glyph(
            pad * s,
            (y + 2.0) * s,
            15.0 * s,
            16,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0),
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Wi-Fi & Bluetooth".to_owned(),
                (pad + 22.0) * s,
                y * s,
                180.0 * s,
                13.5 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );

        let scan_hit = NetHit {
            x: NET_W_LOGICAL - pad - 62.0,
            y: y - 3.0,
            w: 62.0,
            h: 24.0,
            action: NetworkAction::ScanWifi,
        };
        let scan_hov = self.hovered && scan_hit.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            scan_hit.x * s,
            scan_hit.y * s,
            scan_hit.w * s,
            scan_hit.h * s,
            6.0 * s,
            if scan_hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], (card_a + 0.16).min(1.0))
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
            },
            bdr,
            1.0 * s,
            0.0,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Scan".to_owned(),
                scan_hit.x * s,
                (scan_hit.y + 4.5) * s,
                scan_hit.w * s,
                11.2 * s,
                15.0 * s,
                TEXT_PRIMARY,
            )
            .centered(),
        );
        self.hits.push(scan_hit);
        y += 28.0;

        // Active Wi-Fi status banner
        let conn_h = 46.0f32;
        scene.quads.push(UiQuad::squircle(
            pad * s,
            y * s,
            inner_w * s,
            conn_h * s,
            8.0 * s,
            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
            if self.snapshot.connected_ssid.is_some() {
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.55)
            } else {
                bdr
            },
            1.0 * s,
            0.0,
        ));
        if let Some(ref ssid) = self.snapshot.connected_ssid {
            scene.texts.push(
                UiTextRun::single_line(
                    ssid.clone(),
                    (pad + 12.0) * s,
                    (y + 7.0) * s,
                    (inner_w - 110.0) * s,
                    12.5 * s,
                    16.0 * s,
                    TEXT_PRIMARY,
                )
                .bold(),
            );
            scene.texts.push(UiTextRun::single_line(
                format!("Connected · Signal {}%", self.snapshot.connected_signal),
                (pad + 12.0) * s,
                (y + 24.5) * s,
                (inner_w - 110.0) * s,
                10.8 * s,
                14.0 * s,
                TEXT_SECONDARY,
            ));
            let disc_hit = NetHit {
                x: pad + inner_w - 86.0,
                y: y + 10.0,
                w: 76.0,
                h: 26.0,
                action: NetworkAction::DisconnectWifi,
            };
            let dh = self.hovered && disc_hit.contains(self.cursor_log[0], self.cursor_log[1]);
            scene.quads.push(UiQuad::squircle(
                disc_hit.x * s,
                disc_hit.y * s,
                disc_hit.w * s,
                disc_hit.h * s,
                6.0 * s,
                if dh {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.95)
                } else {
                    srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], card_a)
                },
                bdr,
                1.0 * s,
                0.0,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    "Disconnect".to_owned(),
                    disc_hit.x * s,
                    (disc_hit.y + 5.5) * s,
                    disc_hit.w * s,
                    10.8 * s,
                    14.0 * s,
                    TEXT_PRIMARY,
                )
                .centered(),
            );
            self.hits.push(disc_hit);
        } else {
            scene.texts.push(UiTextRun::single_line(
                if self.snapshot.wifi_available {
                    "Wi-Fi Not Connected".to_owned()
                } else {
                    "Ethernet / No Wi-Fi Adapter".to_owned()
                },
                (pad + 12.0) * s,
                (y + 15.0) * s,
                (inner_w - 24.0) * s,
                12.2 * s,
                16.0 * s,
                TEXT_SECONDARY,
            ));
        }
        y += conn_h + 10.0;

        // Available Wi-Fi Networks List (up to 5 nearby networks)
        scene.texts.push(UiTextRun::single_line(
            "AVAILABLE NETWORKS".to_owned(),
            (pad + 2.0) * s,
            y * s,
            200.0 * s,
            10.0 * s,
            13.0 * s,
            TEXT_SECONDARY,
        ));
        y += 16.0;

        let shown_nets = self.snapshot.networks.iter().enumerate().take(5);
        let mut net_count = 0usize;
        for (idx, net) in shown_nets {
            net_count += 1;
            let row_h = 31.0f32;
            let hit = NetHit {
                x: pad,
                y,
                w: inner_w,
                h: row_h,
                action: NetworkAction::ConnectWifi(idx),
            };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            scene.quads.push(UiQuad::squircle(
                hit.x * s,
                hit.y * s,
                hit.w * s,
                hit.h * s,
                7.0 * s,
                if hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], (card_a + 0.16).min(1.0))
                } else if net.is_connected {
                    srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], card_a)
                } else {
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a * 0.85)
                },
                if net.is_connected {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.50)
                } else {
                    bdr
                },
                1.0 * s,
                0.0,
            ));
            scene.quads.push(UiQuad::glyph(
                (hit.x + 10.0) * s,
                (hit.y + 8.0) * s,
                14.0 * s,
                16,
                if net.is_connected {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0)
                } else {
                    srgb_rgba(0xD4, 0xD4, 0xDC, 0.85)
                },
            ));
            scene.texts.push(UiTextRun::single_line(
                net.ssid.clone(),
                (hit.x + 30.0) * s,
                (hit.y + 7.5) * s,
                (hit.w - 118.0) * s,
                12.0 * s,
                16.0 * s,
                TEXT_PRIMARY,
            ));
            let meta = if net.is_connected {
                format!("{}% · On", net.signal_quality)
            } else if net.has_profile {
                format!("{}% · Saved", net.signal_quality)
            } else if net.is_secured {
                format!("{}% · Lock", net.signal_quality)
            } else {
                format!("{}%", net.signal_quality)
            };
            scene.texts.push(
                UiTextRun::single_line(
                    meta,
                    (hit.x + hit.w - 88.0) * s,
                    (hit.y + 8.0) * s,
                    78.0 * s,
                    10.8 * s,
                    15.0 * s,
                    TEXT_SECONDARY,
                )
                .right(),
            );
            self.hits.push(hit);
            y += row_h + 4.0;
        }
        if net_count == 0 {
            scene.texts.push(UiTextRun::single_line(
                "No nearby Wi-Fi networks detected".to_owned(),
                (pad + 6.0) * s,
                (y + 4.0) * s,
                inner_w * s,
                11.5 * s,
                15.0 * s,
                TEXT_SECONDARY,
            ));
            y += 28.0;
        }

        y += 8.0;
        // Bluetooth Devices Section
        scene.quads.push(UiQuad::glyph(
            (pad + 1.0) * s,
            (y - 1.0) * s,
            13.0 * s,
            27,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.95),
        ));
        scene.texts.push(UiTextRun::single_line(
            if self.snapshot.bt_available {
                "BLUETOOTH DEVICES".to_owned()
            } else {
                "BLUETOOTH (OFF / UNAVAILABLE)".to_owned()
            },
            (pad + 18.0) * s,
            y * s,
            240.0 * s,
            10.0 * s,
            13.0 * s,
            TEXT_SECONDARY,
        ));
        y += 17.0;

        let max_bt_y = NET_H_LOGICAL - 56.0;
        let mut bt_drawn = 0usize;
        for dev in self.snapshot.bt_devices.iter().take(3) {
            if y + 28.0 > max_bt_y {
                break;
            }
            bt_drawn += 1;
            scene.quads.push(UiQuad::squircle(
                pad * s,
                y * s,
                inner_w * s,
                27.0 * s,
                6.0 * s,
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a * 0.85),
                bdr,
                1.0 * s,
                0.0,
            ));
            scene.texts.push(UiTextRun::single_line(
                dev.name.clone(),
                (pad + 10.0) * s,
                (y + 6.0) * s,
                (inner_w - 94.0) * s,
                11.8 * s,
                15.0 * s,
                TEXT_PRIMARY,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    if dev.connected { "Connected" } else { "Paired" }.to_owned(),
                    (pad + inner_w - 84.0) * s,
                    (y + 6.5) * s,
                    74.0 * s,
                    10.8 * s,
                    14.0 * s,
                    if dev.connected { TEXT_PRIMARY } else { TEXT_SECONDARY },
                )
                .right(),
            );
            y += 31.0;
        }
        if bt_drawn == 0 && y + 22.0 <= max_bt_y {
            scene.texts.push(UiTextRun::single_line(
                "No paired Bluetooth devices".to_owned(),
                (pad + 6.0) * s,
                (y + 2.0) * s,
                inner_w * s,
                11.2 * s,
                15.0 * s,
                TEXT_SECONDARY,
            ));
        }

        // Bottom 2-column native Windows settings footer (sculpted 6px rounded rects!)
        let btn_y = NET_H_LOGICAL - 42.0;
        let btn_gap = 8.0f32;
        let btn_w = (inner_w - btn_gap) * 0.5;
        let btn_h = 28.0f32;
        for (i, (label, act)) in [
            ("Wi-Fi Settings", NetworkAction::OpenWindowsWifi),
            ("Bluetooth Settings", NetworkAction::OpenWindowsBluetooth),
        ]
        .into_iter()
        .enumerate()
        {
            let bx = pad + i as f32 * (btn_w + btn_gap);
            let hit = NetHit {
                x: bx,
                y: btn_y,
                w: btn_w,
                h: btn_h,
                action: act,
            };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            scene.quads.push(UiQuad::squircle(
                bx * s,
                btn_y * s,
                btn_w * s,
                btn_h * s,
                6.0 * s,
                if hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], (card_a + 0.16).min(1.0))
                } else {
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
                },
                bdr,
                1.0 * s,
                0.0,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    label.to_owned(),
                    bx * s,
                    (btn_y + 6.5) * s,
                    btn_w * s,
                    11.5 * s,
                    15.0 * s,
                    TEXT_PRIMARY,
                )
                .centered(),
            );
            self.hits.push(hit);
        }
    }
}
