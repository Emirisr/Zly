//! Zero-Admin parallel directory scanner populating `FileTable` without UAC,
//! Windows services, or elevated privileges.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rayon::prelude::*;

use crate::table::{FileTable, ROOT_PARENT};

/// Directory names skipped during user-space indexing to keep results clean and fast.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "$RECYCLE.BIN",
    "System Volume Information",
    "__pycache__",
    ".gradle",
    ".cargo",
    ".rustup",
    "target",
    "Cache",
    "Code Cache",
    "GPUCache",
];

#[inline]
fn should_skip_dir(name: &str) -> bool {
    SKIP_DIRS.iter().any(|&s| name.eq_ignore_ascii_case(s))
}

struct ScannedNode {
    parent_local: u32,
    name: String,
    is_dir: bool,
    is_hidden: bool,
}

/// Scans `roots` in parallel across CPU cores (zero Admin required) and merges them
/// into a compact, cache-optimized `FileTable`.
pub fn scan_roots_parallel(roots: &[PathBuf], max_depth: usize) -> FileTable {
    // Scan each root subtree concurrently into local vectors, then merge linearly into SoA.
    let root_results: Vec<(String, Vec<ScannedNode>)> = roots
        .par_iter()
        .filter(|p| p.exists())
        .map(|root| {
            let mut nodes = Vec::with_capacity(4096);
            let root_label = root.to_string_lossy().into_owned();
            // Node 0 is the root itself
            nodes.push(ScannedNode {
                parent_local: ROOT_PARENT,
                name: root_label.clone(),
                is_dir: true,
                is_hidden: false,
            });
            scan_dir_bfs(root, 0, max_depth, &mut nodes);
            (root_label, nodes)
        })
        .collect();

    let total_est: usize = root_results.iter().map(|(_, v)| v.len()).sum();
    let mut table = FileTable::with_capacity(total_est);

    for (_label, nodes) in root_results {
        let base_idx = table.len() as u32;
        for node in nodes {
            let parent = if node.parent_local == ROOT_PARENT {
                ROOT_PARENT
            } else {
                base_idx + node.parent_local
            };
            table.push_entry(parent, &node.name, node.is_dir, node.is_hidden, 0, 0);
        }
    }

    table.shrink_to_fit();
    table
}

fn scan_dir_bfs(root: &Path, root_local_idx: u32, max_depth: usize, out: &mut Vec<ScannedNode>) {
    // Parallelize top-level subdirectories of large roots using Rayon when useful.
    let mut queue: Vec<(PathBuf, u32, usize)> = Vec::with_capacity(512);
    queue.push((root.to_path_buf(), root_local_idx, 0));

    let mut head = 0usize;
    while head < queue.len() {
        let (dir_path, parent_idx, depth) = queue[head].clone();
        head += 1;
        if depth >= max_depth {
            continue;
        }

        let Ok(rd) = fs::read_dir(&dir_path) else {
            continue;
        };

        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            // Never follow symlinks / junction loops
            if ft.is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = ft.is_dir();
            let is_hidden = name.starts_with('.');

            if is_dir && should_skip_dir(&name) {
                continue;
            }

            let local_idx = out.len() as u32;
            out.push(ScannedNode {
                parent_local: parent_idx,
                name,
                is_dir,
                is_hidden,
            });

            if is_dir && depth + 1 < max_depth {
                queue.push((entry.path(), local_idx, depth + 1));
            }
        }
    }
}

/// Convenience helper for inserting a newly created live path into an existing `FileTable`.
pub fn insert_live_path(table: &Mutex<FileTable>, path: &Path) {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return;
    };
    let parent_str = path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let is_dir = path.is_dir();
    let is_hidden = name.starts_with('.');

    if let Ok(mut guard) = table.lock() {
        let parent_idx = if parent_str.is_empty() {
            ROOT_PARENT
        } else {
            guard.push_entry(ROOT_PARENT, &parent_str, true, false, 0, 0)
        };
        guard.push_entry(parent_idx, &name, is_dir, is_hidden, 0, 0);
    }
}
