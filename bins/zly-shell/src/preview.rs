//! Live Quick Look content inspector: reads folder summaries, code/text previews,
//! and human-readable file metadata instantaneously without blocking UI fluidity.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct QuickLookInfo {
    pub path: String,
    pub display_name: String,
    pub kind_label: String,
    pub size_label: String,
    pub location_label: String,
    pub is_dir: bool,
    pub is_text_preview: bool,
    /// Multi-line text snippet (for code/text/markdown files) or child listing (for folders).
    pub body_preview: String,
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

/// Converts verbose Windows paths like `C:\Users\<user>\AppData\Roaming\Microsoft\Windows\Start Menu\Programs`
/// into crisp, human-readable location labels (`Start Menu`, `Desktop`, `~/Documents/Zly`).
pub fn prettify_location(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    if lower.contains(r"start menu\programs") {
        if let Some(idx) = lower.find(r"start menu\programs") {
            let tail = path[idx + r"start menu\programs".len()..].trim_start_matches('\\');
            if tail.is_empty() {
                return "Start Menu".to_owned();
            }
            return format!("Start Menu › {tail}");
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE")
        && path.len() >= profile.len()
        && path[..profile.len()].eq_ignore_ascii_case(&profile)
    {
        let rest = path[profile.len()..].trim_start_matches('\\');
        if rest.is_empty() {
            return "Home".to_owned();
        }
        return rest.replace('\\', " › ");
    }
    if path.is_empty() {
        return "This PC".to_owned();
    }
    path.replace('\\', " › ")
}

pub fn is_text_ext(ext_lower: &str) -> bool {
    matches!(
        ext_lower,
        "rs" | "toml"
            | "md"
            | "txt"
            | "json"
            | "yaml"
            | "yml"
            | "wgsl"
            | "glsl"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "py"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "java"
            | "cs"
            | "go"
            | "html"
            | "css"
            | "xml"
            | "ini"
            | "cfg"
            | "log"
            | "ps1"
            | "sh"
            | "gitignore"
            | "lock"
    )
}

pub fn inspect_path(path: &Path, display_name: &str, ext_lower: &str) -> QuickLookInfo {
    let full = path.to_string_lossy().into_owned();
    let parent = path
        .parent()
        .map(|p| prettify_location(&p.to_string_lossy()))
        .unwrap_or_else(|| "This PC".to_owned());

    let meta = fs::metadata(path).ok();
    let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());

    if is_dir {
        let mut dir_count = 0usize;
        let mut file_count = 0usize;
        let mut preview_lines = Vec::with_capacity(10);
        if let Ok(rd) = fs::read_dir(path) {
            for entry in rd.flatten() {
                let d = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                if d {
                    dir_count += 1;
                } else {
                    file_count += 1;
                }
                if preview_lines.len() < 10 {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let prefix = if d { "▸ " } else { "  " };
                    preview_lines.push(format!("{prefix}{name}"));
                }
            }
        }
        let total = dir_count + file_count;
        let summary = format!("{dir_count} folders · {file_count} files");
        let body = if preview_lines.is_empty() {
            "Empty folder".to_owned()
        } else {
            let mut s = preview_lines.join("\n");
            if total > preview_lines.len() {
                s.push_str(&format!("\n+ {} more items", total - preview_lines.len()));
            }
            s
        };

        return QuickLookInfo {
            path: full,
            display_name: display_name.to_owned(),
            kind_label: "Folder".to_owned(),
            size_label: summary,
            location_label: parent,
            is_dir: true,
            is_text_preview: true,
            body_preview: body,
        };
    }

    let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let kind_label = if ext_lower == "lnk" {
        "Application".to_owned()
    } else if ext_lower.is_empty() {
        "File".to_owned()
    } else {
        format!("{} File", ext_lower.to_ascii_uppercase())
    };

    let mut is_text_preview = false;
    let mut body_preview = String::new();

    if is_text_ext(ext_lower) || (ext_lower.is_empty() && size_bytes > 0 && size_bytes < 64 * 1024) {
        if let Ok(mut f) = File::open(path) {
            let mut buf = [0u8; 1600];
            if let Ok(n) = f.read(&mut buf)
                && n > 0
                && !buf[..n].contains(&0)
            {
                let text = String::from_utf8_lossy(&buf[..n]);
                let lines: Vec<String> = text
                    .lines()
                    .take(15)
                    .map(|l| l.replace('\t', "  "))
                    .collect();
                if !lines.is_empty() {
                    is_text_preview = true;
                    body_preview = lines.join("\n");
                }
            }
        }
    }

    QuickLookInfo {
        path: full,
        display_name: display_name.to_owned(),
        kind_label,
        size_label: format_bytes(size_bytes),
        location_label: parent,
        is_dir: false,
        is_text_preview,
        body_preview,
    }
}
