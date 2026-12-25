//! Dedicated TopBar-Harmonized Audio Volume & Per-App Sound Mixer Popover (`364px` wide, dynamic height).
//!
//! Opens when clicking the Top Bar Speaker icon OR the customizable standalone Volume Mixer icon!
//! - Live Master Volume slider + Mute button
//! - Live Per-App Volume Mixer (`IAudioSessionManager2`) with real app icons, individual volume
//!   sliders & individual mute buttons
//! - 100% dynamic downward flow: footer buttons follow directly below the active stream list
//!   with ZERO fixed bottom gaps!

use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_win32::{AudioAppSession, AudioOutputDevice, Win32Extras, Win32Shell};

use crate::icons::AsyncIconLoader;
use crate::storage::UserSettings;
use crate::ui_kit::{
    HitBox, POP_TEXT_DANGER, POP_TEXT_PRIMARY, POP_TEXT_SECONDARY, begin_topbar_popover,
    draw_monolith_sep, draw_popover_bar, draw_popover_button, draw_popover_card,
    draw_popover_divider, slider_frac as kit_slider_frac,
};

pub const AUDIO_W_LOGICAL: f32 = 364.0;
pub const AUDIO_H_LOGICAL: f32 = 468.0;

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

pub type AudioHit = HitBox<AudioAction>;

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
        kit_slider_frac(track, lx)
    }

    /// Computes exact dynamic height strictly from live active sessions -> ZERO fixed dead gap!
    pub fn preferred_height_log(&self) -> f32 {
        let mut h = 14.0 + 30.0; // Top pad + header + divider
        h += 62.0 + 12.0; // Master volume card
        h += 17.0; // "APP VOLUME MIXER" section title
        let visible_sessions = self.sessions.len().min(6);
        if visible_sessions == 0 {
            h += 28.0; // Compact empty message
        } else {
            h += visible_sessions as f32 * 54.0 + (visible_sessions.saturating_sub(1)) as f32 * 6.0;
        }
        h += 12.0 + 28.0 + 14.0; // Gap + dynamic footer buttons + bottom pad
        h.clamp(192.0, AUDIO_H_LOGICAL).ceil()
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
        self.hits.clear();
        self.app_tracks.clear();

        let s = scale;
        let total_h = self.preferred_height_log();
        let glass_mix = settings.popover_glass_mix();
        let style = begin_topbar_popover(
            scene,
            scale,
            time_sec,
            self.cursor_log,
            [anim_scale, anim_opacity, 0.0, 0.0],
            win_rect_norm,
            settings,
            glass_mix,
            dcomp_active,
            AUDIO_W_LOGICAL,
            total_h,
        );
        let pal = style.pal;

        let pad = 14.0f32;
        let inner_w = AUDIO_W_LOGICAL - pad * 2.0;
        let mut y = 14.0f32;

        // Header
        scene.quads.push(UiQuad::glyph(
            pad * s,
            (y + 2.0) * s,
            15.0 * s,
            24,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.95),
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Sound & Volume Mixer".to_owned(),
                (pad + 22.0) * s,
                y * s,
                220.0 * s,
                13.5 * s,
                18.0 * s,
                POP_TEXT_PRIMARY,
            )
            .bold(),
        );
        y += 24.0;
        draw_popover_divider(scene, s, &style, pad, y, inner_w);
        y += 6.0;

        // 1. Master Volume Card
        let m_h = 62.0f32;
        draw_popover_card(scene, s, &style, pad, y, inner_w, m_h, 9.0, false, false);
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
                srgb_rgba(POP_TEXT_DANGER[0], POP_TEXT_DANGER[1], POP_TEXT_DANGER[2], 0.96)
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
                POP_TEXT_PRIMARY,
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
                POP_TEXT_SECONDARY,
            )
            .right(),
        );

        let tx = pad + 12.0;
        let ty = y + 40.0;
        let tw = inner_w - 24.0;
        let th = 6.0;
        draw_popover_bar(
            scene,
            s,
            &style,
            tx,
            ty,
            tw,
            th,
            if self.master_muted { 0.0 } else { self.master_vol },
            false,
            true,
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
        draw_monolith_sep(scene, s, &style, pad, y - 6.0, inner_w);

        // 2. Per-App Volume Mixer (`IAudioSessionManager2`)
        scene.texts.push(UiTextRun::single_line(
            "APP VOLUME MIXER".to_owned(),
            (pad + 2.0) * s,
            y * s,
            200.0 * s,
            10.0 * s,
            13.0 * s,
            POP_TEXT_SECONDARY,
        ));
        y += 17.0;

        let max_sessions = self.sessions.len().min(6);
        if max_sessions == 0 {
            scene.texts.push(UiTextRun::single_line(
                "No active audio streams right now".to_owned(),
                (pad + 4.0) * s,
                (y + 4.0) * s,
                (inner_w - 8.0) * s,
                11.8 * s,
                16.0 * s,
                POP_TEXT_SECONDARY,
            ));
            y += 28.0;
        } else {
            for (idx, sess) in self.sessions.iter().take(max_sessions).enumerate() {
                let row_h = 54.0f32;
                draw_popover_card(scene, s, &style, pad, y, inner_w, row_h, 9.0, false, false);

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
                    POP_TEXT_PRIMARY,
                ));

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
                        srgb_rgba(POP_TEXT_DANGER[0], POP_TEXT_DANGER[1], POP_TEXT_DANGER[2], 0.95)
                    } else {
                        srgb_rgba(0x84, 0x84, 0x8E, 0.95)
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
                        POP_TEXT_SECONDARY,
                    )
                    .right(),
                );

                let atx = pad + 12.0;
                let aty = y + 36.0;
                let atw = inner_w - 24.0;
                let ath = 5.5;
                draw_popover_bar(
                    scene,
                    s,
                    &style,
                    atx,
                    aty,
                    atw,
                    ath,
                    if sess.muted { 0.0 } else { sess.volume },
                    false,
                    true,
                );
                self.app_tracks.push((sess.pid, [atx, aty, atw, ath]));
                self.hits.push(AudioHit {
                    x: atx - 4.0,
                    y: aty - 9.0,
                    w: atw + 8.0,
                    h: ath + 18.0,
                    action: AudioAction::SetAppSlider(sess.pid),
                });

                y += row_h;
                if idx + 1 < max_sessions {
                    y += 6.0;
                }
            }
        }

        // Dynamic Bottom 2-column Native Windows Sound Shortcuts (flows strictly after content!)
        y += 12.0;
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
                y,
                w: btn_w,
                h: btn_h,
                action: act,
            };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            draw_popover_button(scene, s, &style, bx, y, btn_w, btn_h, label, 11.5, hov, false);
            self.hits.push(hit);
        }
    }
}
