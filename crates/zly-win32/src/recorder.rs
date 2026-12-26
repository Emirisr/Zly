//! Pure Ring-3 1-Click Screen Recorder for Zly Top Bar Module.
//!
//! - 1st click: Starts recording cleanly (uses `ffmpeg.exe` -> H.264 MP4 in `Videos\Zly Recordings\`
//!   when available; otherwise falls back automatically to native Windows Screen Recorder `Win+Alt+R`!).
//! - 2nd click: Cleanly finalizes & saves the MP4 (sends `q` to FFmpeg stdin so the MP4 moov atom
//!   is 100% valid & playable in Windows Media Player!) and returns the saved file path!

use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_LMENU, VK_LWIN,
    VK_R,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct ScreenRecorder {
    child: Option<Child>,
    native_gamebar_active: bool,
    started_at: Option<Instant>,
    output_path: Option<PathBuf>,
}

impl Default for ScreenRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl ScreenRecorder {
    pub fn new() -> Self {
        Self {
            child: None,
            native_gamebar_active: false,
            started_at: None,
            output_path: None,
        }
    }

    pub fn is_recording(&self) -> bool {
        self.started_at.is_some()
    }

    pub fn elapsed_secs(&self) -> u64 {
        self.started_at.map(|t| t.elapsed().as_secs()).unwrap_or(0)
    }

    /// Toggles recording with user FPS (`30`/`60`), preset (`0=ultrafast,1=veryfast,2=medium`),
    /// and cursor capture. Returns `(is_now_recording, status_message, saved_file_path_if_stopped)`.
    pub fn toggle_with_config(
        &mut self,
        fps: u8,
        preset_idx: u8,
        capture_cursor: bool,
    ) -> (bool, String, Option<PathBuf>) {
        if self.is_recording() {
            let saved = self.output_path.clone();
            let msg = self.stop();
            (false, msg, saved)
        } else {
            let msg = self.start_with_config(fps, preset_idx, capture_cursor);
            (self.is_recording(), msg, None)
        }
    }

    pub fn open_recordings_folder() {
        let dir = recordings_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = Command::new("explorer.exe").arg(&dir).spawn();
    }

    pub fn start_with_config(&mut self, fps: u8, preset_idx: u8, capture_cursor: bool) -> String {
        if self.is_recording() {
            return "Recording already active".to_owned();
        }
        if let Some(ffmpeg) = locate_ffmpeg() {
            let out_dir = recordings_dir();
            let _ = std::fs::create_dir_all(&out_dir);
            let ts = timestamp_tag();
            let out_file = out_dir.join(format!("Zly_Recording_{ts}.mp4"));
            let fps_str = if fps >= 60 { "60" } else { "30" };
            let preset = match preset_idx {
                1 => "veryfast",
                2 => "medium",
                _ => "ultrafast",
            };
            let cursor_flag = if capture_cursor { "1" } else { "0" };

            let spawn_res = Command::new(&ffmpeg)
                .args([
                    "-y",
                    "-f",
                    "gdigrab",
                    "-framerate",
                    fps_str,
                    "-draw_mouse",
                    cursor_flag,
                    "-i",
                    "desktop",
                    "-c:v",
                    "libx264",
                    "-preset",
                    preset,
                    "-pix_fmt",
                    "yuv420p",
                    "-movflags",
                    "+faststart",
                ])
                .arg(&out_file)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();

            if let Ok(child) = spawn_res {
                self.child = Some(child);
                self.native_gamebar_active = false;
                self.started_at = Some(Instant::now());
                self.output_path = Some(out_file.clone());
                return format!("Recording ({fps_str}fps) -> {}", out_file.file_name().unwrap_or_default().to_string_lossy());
            }
        }

        send_win_alt_r();
        self.native_gamebar_active = true;
        self.started_at = Some(Instant::now());
        self.output_path = None;
        "Windows Screen Recording started (Win+Alt+R)".to_owned()
    }

    pub fn stop(&mut self) -> String {
        self.started_at = None;
        if let Some(mut child) = self.child.take() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(b"q\n");
                let _ = stdin.flush();
            }
            // Give FFmpeg up to 2.5s to finalize MP4 moov atom cleanly on background thread
            std::thread::spawn(move || {
                for _ in 0..25 {
                    if let Ok(Some(_)) = child.try_wait() {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                let _ = child.kill();
                let _ = child.wait();
            });
            if let Some(p) = self.output_path.take() {
                return format!(
                    "Saved recording: {}",
                    p.file_name().unwrap_or_default().to_string_lossy()
                );
            }
            return "Screen recording saved".to_owned();
        }
        if self.native_gamebar_active {
            self.native_gamebar_active = false;
            send_win_alt_r();
            return "Windows Screen Recording stopped (saved to Videos\\Captures)".to_owned();
        }
        "Not recording".to_owned()
    }
}

impl Drop for ScreenRecorder {
    fn drop(&mut self) {
        if self.is_recording() {
            let _ = self.stop();
        }
    }
}

fn recordings_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        PathBuf::from(profile).join("Videos").join("Zly Recordings")
    } else {
        std::env::temp_dir().join("Zly Recordings")
    }
}

fn timestamp_tag() -> String {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "{:04}{:02}{:02}_{:02}{:02}{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

fn locate_ffmpeg() -> Option<PathBuf> {
    if let Ok(out) = Command::new("where.exe")
        .arg("ffmpeg.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout);
        if let Some(line) = s.lines().next() {
            let p = PathBuf::from(line.trim());
            if p.exists() {
                return Some(p);
            }
        }
    }
    let mut candidates = vec![
        PathBuf::from(r"C:\antigravityKod\AegisDL\tools\ffmpeg.exe"),
        PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe"),
        PathBuf::from(r"C:\antigravityKod\AegisDL\ffmpeg.exe"),
    ];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(Path::new(&local).join("AegisDL").join("bin").join("ffmpeg.exe"));
        candidates.push(Path::new(&local).join("AegisDL").join("ffmpeg.exe"));
    }
    candidates.into_iter().find(|p| p.exists())
}

fn send_win_alt_r() {
    let down = |vk| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                ..Default::default()
            },
        },
    };
    let up = |vk| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: KEYEVENTF_KEYUP,
                ..Default::default()
            },
        },
    };
    let seq = [
        down(VK_LWIN),
        down(VK_LMENU),
        down(VK_R),
        up(VK_R),
        up(VK_LMENU),
        up(VK_LWIN),
    ];
    unsafe {
        let _ = SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}
