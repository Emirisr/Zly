//! Pure read-only measurement & timestamp trace logger (`--diag`).
//! Writes zero-logic-impact checkpoints (`t0, t1, t2...`) to `%LOCALAPPDATA%\Zly\diag_trace.log`.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use zly_win32::Win32Shell;

static ENABLED: AtomicBool = AtomicBool::new(false);
static START: OnceLock<Instant> = OnceLock::new();
static FILE: OnceLock<Mutex<Option<File>>> = OnceLock::new();
static LAST_ICONS: OnceLock<Mutex<HashMap<String, (i32, i32)>>> = OnceLock::new();

pub fn log_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("Zly").join("diag_trace.log")
    } else {
        std::env::temp_dir().join("zly_diag_trace.log")
    }
}

pub fn init(enabled: bool) {
    ENABLED.store(enabled, Ordering::Release);
    let _ = START.set(Instant::now());
    if !enabled {
        return;
    }
    let p = log_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&p)
        .ok();
    let _ = FILE.set(Mutex::new(f));
    let _ = LAST_ICONS.set(Mutex::new(HashMap::new()));
    log("DIAG_START", &format!("log_file={}", p.display()));
}

#[inline]
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

#[inline]
pub fn now_ms() -> f64 {
    START
        .get()
        .map(|t| t.elapsed().as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

pub fn log(event: &str, details: &str) {
    if !is_enabled() {
        return;
    }
    let ms = now_ms();
    if let Some(m) = FILE.get()
        && let Ok(mut g) = m.lock()
        && let Some(ref mut f) = *g
    {
        let _ = writeln!(f, "[{ms:9.3}ms] {event:<26} | {details}");
        let _ = f.flush();
    }
}

/// Captures live `MonitorMetrics` (`rcMonitor` + `rcWork`) AND every Desktop icon `(x, y)` via
/// `IFolderView`, logging exact deltas whenever ANY icon moved since the previous checkpoint!
pub fn log_desktop_checkpoint(tag: &str) {
    if !is_enabled() {
        return;
    }
    let t0 = Instant::now();
    let m = Win32Shell::primary_monitor_metrics();
    let icons = Win32Shell::snapshot_desktop_icon_positions();
    let query_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let mut moved: Vec<String> = Vec::new();
    let mut is_first = false;
    if let Some(map_lock) = LAST_ICONS.get()
        && let Ok(mut prev) = map_lock.lock()
    {
        if prev.is_empty() {
            is_first = true;
            for (name, x, y) in &icons {
                prev.insert(name.clone(), (*x, *y));
            }
        } else {
            for (name, x, y) in &icons {
                if let Some(&(px, py)) = prev.get(name) {
                    if px != *x || py != *y {
                        moved.push(format!("{name}:({px},{py})->({x},{y})"));
                        prev.insert(name.clone(), (*x, *y));
                    }
                } else {
                    prev.insert(name.clone(), (*x, *y));
                }
            }
        }
    }

    let icons_summary = if is_first {
        let all: Vec<String> = icons
            .iter()
            .map(|(n, x, y)| format!("{n}@({x},{y})"))
            .collect();
        format!("baseline[{}]={}", icons.len(), all.join(", "))
    } else if moved.is_empty() {
        format!("moved=0 (total={})", icons.len())
    } else {
        format!("MOVED[{}]={}", moved.len(), moved.join("; "))
    };

    log(
        tag,
        &format!(
            "mon=({},{},{}x{}) work=({},{},{}x{}) query={query_ms:.2}ms | {icons_summary}",
            m.mon_x, m.mon_y, m.mon_w, m.mon_h, m.work_x, m.work_y, m.work_w, m.work_h
        ),
    );
}
