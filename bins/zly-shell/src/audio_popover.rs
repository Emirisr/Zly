//! Dedicated Liquid Glass Audio Volume & Per-App Sound Mixer Popover (`364 x 462` logical px).
//!
//! Opens when clicking the Top Bar Speaker icon OR the customizable standalone Volume Mixer icon!
//! - Live Master Volume slider + Mute button
//! - Live Active Output Devices list (Speakers, Headphones, HDMI, etc.)
//! - Live Per-App Volume Mixer (`IAudioSessionManager2`) with real app icons, individual volume
//!   sliders & individual mute buttons!

use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_win32::{AudioAppSession, AudioOutputDevice, Win32Extras, Win32Shell};

use crate::icons::AsyncIconLoader;
use crate::storage::UserSettings;

pub const AUDIO_W_LOGICAL: f32 = 364.0;
pub const AUDIO_H_LOGICAL: f32 = 468.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioAction {
    ToggleMasterMute,
    SetMasterSlider,
    ToggleAppMute(u32),
    SetAppSlider(u32),
    OpenWindowsSound,
    OpenWindowsVolumeMixer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioDragTarget {
    Master,
    App(u32),
}

#[derive(Debug, Clone, Copy)]
pub struct AudioHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: AudioAction,
}

impl AudioHit {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct AudioPopoverState {
    pub master_vol: f32,
    pub master_muted: bool,
    pub outputs: Vec<AudioOutputDevice>,
    pub sessions: Vec<AudioAppSession>,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub dragging: Option<AudioDragTarget>,
    pub master_track: [f32; 4],
    pub app_tracks: Vec<(u32, [f32; 4])>,
    pub hits: Vec<AudioHit>,
}

impl AudioPopoverState {
    pub fn new() -> Self {
        Self {
            master_vol: 0.5,
            master_muted: false,
            outputs: Vec::new(),
            sessions: Vec::new(),
            cursor_log: [-100.0, -100.0],
            hovered: false,
            dragging: None,
            master_track: [0.0; 4],
            app_tracks: Vec::new(),
            hits: Vec::with_capacity(32),
        }
    }

    pub fn refresh(&mut self) {
        let (vol, muted) = Win32Shell::get_master_volume();
        self.master_vol = vol;
        self.master_muted = muted;
        self.outputs = Win32Extras::list_audio_output_devices();
        self.sessions = Win32Extras::list_audio_sessions();
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<AudioAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
    }

    pub fn track_for_pid(&self, pid: u32) -> Option<[f32; 4]> {
        self.app_tracks
            .iter()
            .find(|(p, _)| *p == pid)
            .map(|(_, tr)| *tr)
    }

    pub fn slider_frac(track: [f32; 4], lx: f32) -> f32 {
        if track[2] <= 1.0 {
            return 0.0;
        }
        ((lx - track[0]) / track[2]).clamp(0.0, 1.0)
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
        self.app_tracks.clear();

        let s = scale;
        let w = AUDIO_W_LOGICAL * s;
        let h = AUDIO_H_LOGICAL * s;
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

        // Outer Liquid Glass Panel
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
        let inner_w = AUDIO_W_LOGICAL - pad * 2.0;
        let mut y = 14.0f32;

        // Title
        scene.quads.push(UiQuad::glyph(
            pad * s,
            (y + 2.0) * s,
            15.0 * s,
            24,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0),
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Sound & Volume Mixer".to_owned(),
                (pad + 22.0) * s,
                y * s,
                210.0 * s,
                13.5 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );
        y += 28.0;

        // 1. Master Volume Card
        let m_h = 62.0f32;
        scene.quads.push(UiQuad::squircle(
            pad * s,
            y * s,
            inner_w * s,
            m_h * s,
            8.0 * s,
            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
            bdr,
            1.0 * s,
            0.0,
        ));
        let mute_hit = AudioHit {
            x: pad + 10.0,
            y: y + 8.0,
            w: 24.0,
            h: 22.0,
            action: AudioAction::ToggleMasterMute,
        };
        scene.quads.push(UiQuad::glyph(
            (mute_hit.x + 4.0) * s,
            (mute_hit.y + 3.0) * s,
            15.0 * s,
            if self.master_muted || self.master_vol < 0.01 { 18 } else { 17 },
            if self.master_muted {
                srgb_rgba(0xF0, 0x71, 0x78, 0.95)
            } else {
                srgb_rgba(0xF4, 0xF4, 0xF5, 0.96)
            },
        ));
        self.hits.push(mute_hit);

        let active_out_name = self
            .outputs
            .iter()
            .find(|o| o.is_default)
            .map(|o| o.name.clone())
            .unwrap_or_else(|| "Master Output".to_owned());
        scene.texts.push(
            UiTextRun::single_line(
                active_out_name,
                (pad + 38.0) * s,
                (y + 10.0) * s,
                (inner_w - 102.0) * s,
                12.0 * s,
                16.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );
        scene.texts.push(
            UiTextRun::single_line(
                if self.master_muted {
                    "Muted".to_owned()
                } else {
                    format!("{}%", (self.master_vol * 100.0).round() as u8)
                },
                (pad + inner_w - 64.0) * s,
                (y + 10.0) * s,
                52.0 * s,
                11.8 * s,
                16.0 * s,
                TEXT_SECONDARY,
            )
            .right(),
        );

        // Master slider track
        let tx = pad + 12.0;
        let ty = y + 40.0;
        let tw = inner_w - 24.0;
        let th = 6.0;
        draw_slider_bar(
            scene,
            s,
            pal,
            tx,
            ty,
            tw,
            th,
            if self.master_muted { 0.0 } else { self.master_vol },
        );
        self.master_track = [tx, ty, tw, th];
        self.hits.push(AudioHit {
            x: tx - 4.0,
            y: ty - 10.0,
            w: tw + 8.0,
            h: th + 20.0,
            action: AudioAction::SetMasterSlider,
        });
        y += m_h + 12.0;

        // 2. Per-App Volume Mixer (`IAudioSessionManager2`)
        scene.texts.push(UiTextRun::single_line(
            "APP VOLUME MIXER".to_owned(),
            (pad + 2.0) * s,
            y * s,
            200.0 * s,
            10.0 * s,
            13.0 * s,
            TEXT_SECONDARY,
        ));
        y += 17.0;

        let max_apps_y = AUDIO_H_LOGICAL - 56.0;
        if self.sessions.is_empty() {
            scene.texts.push(UiTextRun::single_line(
                "No active audio streams right now".to_owned(),
                (pad + 6.0) * s,
                (y + 8.0) * s,
                inner_w * s,
                11.8 * s,
                16.0 * s,
                TEXT_SECONDARY,
            ));
        } else {
            for sess in self.sessions.iter().take(5) {
                let row_h = 54.0f32;
                if y + row_h > max_apps_y {
                    break;
                }
                scene.quads.push(UiQuad::squircle(
                    pad * s,
                    y * s,
                    inner_w * s,
                    row_h * s,
                    8.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a * 0.90),
                    bdr,
                    1.0 * s,
                    0.0,
                ));

                // Real 256x256 App Icon (or fallback vector glyph)
                let ix = pad + 10.0;
                let iy = y + 8.0;
                let isz = 22.0f32;
                if !sess.exe_path.is_empty() {
                    if let Some(slot) = renderer.get_icon(&sess.exe_path) {
                        scene.icon_sprites.push(UiSprite {
                            rect: [ix * s, iy * s, isz * s, isz * s],
                            uv_rect: slot.uv_rect,
                            clip_rect: FULL_CLIP,
                            params: [5.0 * s, 1.0, 0.0, 0.0],
                        });
                    } else {
                        icon_loader.request_icon(&sess.exe_path);
                        scene.quads.push(UiQuad::glyph(
                            (ix + 4.0) * s,
                            (iy + 4.0) * s,
                            14.0 * s,
                            17,
                            srgb_rgba(0xD4, 0xD4, 0xDC, 0.90),
                        ));
                    }
                } else {
                    scene.quads.push(UiQuad::glyph(
                        (ix + 4.0) * s,
                        (iy + 4.0) * s,
                        14.0 * s,
                        17,
                        srgb_rgba(0xD4, 0xD4, 0xDC, 0.90),
                    ));
                }

                scene.texts.push(UiTextRun::single_line(
                    sess.app_name.clone(),
                    (pad + 38.0) * s,
                    (y + 10.0) * s,
                    (inner_w - 116.0) * s,
                    12.0 * s,
                    15.0 * s,
                    TEXT_PRIMARY,
                ));

                // Per-app mute toggle button
                let amute = AudioHit {
                    x: pad + inner_w - 72.0,
                    y: y + 6.0,
                    w: 22.0,
                    h: 22.0,
                    action: AudioAction::ToggleAppMute(sess.pid),
                };
                scene.quads.push(UiQuad::glyph(
                    (amute.x + 4.0) * s,
                    (amute.y + 4.0) * s,
                    13.0 * s,
                    if sess.muted || sess.volume < 0.01 { 18 } else { 17 },
                    if sess.muted {
                        srgb_rgba(0xF0, 0x71, 0x78, 0.95)
                    } else {
                        srgb_rgba(0xA1, 0xA1, 0xAA, 0.90)
                    },
                ));
                self.hits.push(amute);

                scene.texts.push(
                    UiTextRun::single_line(
                        if sess.muted {
                            "Mute".to_owned()
                        } else {
                            format!("{}%", (sess.volume * 100.0).round() as u8)
                        },
                        (pad + inner_w - 48.0) * s,
                        (y + 10.0) * s,
                        38.0 * s,
                        11.0 * s,
                        15.0 * s,
                        TEXT_SECONDARY,
                    )
                    .right(),
                );

                // Per-app volume slider
                let atx = pad + 12.0;
                let aty = y + 36.0;
                let atw = inner_w - 24.0;
                let ath = 5.5;
                draw_slider_bar(
                    scene,
                    s,
                    pal,
                    atx,
                    aty,
                    atw,
                    ath,
                    if sess.muted { 0.0 } else { sess.volume },
                );
                self.app_tracks.push((sess.pid, [atx, aty, atw, ath]));
                self.hits.push(AudioHit {
                    x: atx - 4.0,
                    y: aty - 9.0,
                    w: atw + 8.0,
                    h: ath + 18.0,
                    action: AudioAction::SetAppSlider(sess.pid),
                });

                y += row_h + 6.0;
            }
        }

        // Bottom 2-column Native Windows Sound Shortcuts
        let btn_y = AUDIO_H_LOGICAL - 42.0;
        let btn_gap = 8.0f32;
        let btn_w = (inner_w - btn_gap) * 0.5;
        let btn_h = 28.0f32;
        for (i, (label, act)) in [
            ("Output Devices", AudioAction::OpenWindowsSound),
            ("Windows Mixer", AudioAction::OpenWindowsVolumeMixer),
        ]
        .into_iter()
        .enumerate()
        {
            let bx = pad + i as f32 * (btn_w + btn_gap);
            let hit = AudioHit {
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

fn draw_slider_bar(
    scene: &mut UiScene,
    s: f32,
    pal: crate::storage::ThemePalette,
    tx: f32,
    ty: f32,
    tw: f32,
    th: f32,
    frac: f32,
) {
    scene.quads.push(UiQuad::squircle(
        tx * s,
        ty * s,
        tw * s,
        th * s,
        3.0 * s,
        srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 1.0),
        srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
        1.0 * s,
        0.0,
    ));
    let f = frac.clamp(0.0, 1.0);
    let fw = (tw * f).clamp(0.0, tw);
    if fw > 1.0 {
        scene.quads.push(UiQuad::squircle(
            tx * s,
            ty * s,
            fw * s,
            th * s,
            3.0 * s,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90),
            [0.0; 4],
            0.0,
            0.0,
        ));
    }
    let knob = 12.0f32;
    let kx = tx + (tw - knob) * f;
    let ky = ty + (th - knob) * 0.5;
    scene.quads.push(UiQuad::squircle(
        kx * s,
        ky * s,
        knob * s,
        knob * s,
        6.0 * s,
        srgb_rgba(0xF4, 0xF4, 0xF8, 1.0),
        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90),
        1.2 * s,
        0.0,
    ));
}
