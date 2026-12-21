//! Hardware-limit Structure-of-Arrays (SoA) file table with contiguous UTF-8
//! `StringArena`, interned extensions, and 64-bit ASCII presence bitmasks.
//!
//! Target footprint: ~36-40 bytes per file (1,000,000 files in < 40 MB RAM)
//! with zero per-file heap allocations and cold metadata isolated from search paths.

use std::collections::HashMap;

use zly_core::FileFlags;

/// Sentinel parent index for root directories.
pub const ROOT_PARENT: u32 = u32::MAX;

/// Exact byte-level breakdown of the in-memory SoA table.
#[derive(Debug, Clone, Copy, Default)]
pub struct IndexMemoryStats {
    pub entry_count: usize,
    pub hot_bytes: usize,
    pub arena_bytes: usize,
    pub cold_bytes: usize,
    pub total_bytes: usize,
    pub bytes_per_entry: f64,
}

/// Computes a 64-bit ASCII presence bitmask for a file name (or search query).
///
/// Bit mapping:
/// - `0..26`:  `a..=z` (case-insensitive)
/// - `26..36`: `0..=9`
/// - `36..44`: `.`, `_`, `-`, ` `, `+`, `(`, `)`, `[`
/// - `44..64`: fast 20-bit fold for non-ASCII / remaining symbols
#[inline]
pub fn compute_char_bitmask(bytes: &[u8]) -> u64 {
    let mut mask = 0u64;
    for &b in bytes {
        let bit = match b {
            b'a'..=b'z' => (b - b'a') as u32,
            b'A'..=b'Z' => (b - b'A') as u32,
            b'0'..=b'9' => 26 + (b - b'0') as u32,
            b'.' => 36,
            b'_' => 37,
            b'-' => 38,
            b' ' => 39,
            b'+' => 40,
            b'(' => 41,
            b')' => 42,
            b'[' => 43,
            _ => 44 + ((b as u32).wrapping_mul(2654435761) >> 27) % 20,
        };
        mask |= 1u64 << bit;
    }
    mask
}

/// Maps common file extensions to compact `FileFlags` classification bits.
#[inline]
pub fn classify_extension(ext_lower: &str, is_dir: bool, is_hidden: bool) -> FileFlags {
    let mut bits = 0u8;
    if is_dir {
        bits |= FileFlags::IS_DIR;
    }
    if is_hidden {
        bits |= FileFlags::IS_HIDDEN;
    }
    if !is_dir {
        match ext_lower {
            // Only true shortcut launchers (.lnk / .appref-ms) are classified as IS_APP;
            // raw .exe/.msi/.bat/.cmd installers in Downloads must NEVER auto-promote as apps.
            "lnk" | "appref-ms" => bits |= FileFlags::IS_APP,
            "zip" | "7z" | "rar" | "tar" | "gz" | "zst" | "xz" => bits |= FileFlags::IS_ARCHIVE,
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "mp4" | "mkv" | "webm" | "mp3" | "wav"
            | "flac" | "ogg" => bits |= FileFlags::IS_MEDIA,
            "rs" | "toml" | "ts" | "tsx" | "js" | "jsx" | "py" | "java" | "cpp" | "c" | "h"
            | "hpp" | "md" | "json" | "yaml" | "yml" | "wgsl" | "glsl" | "cs" | "go" | "dart" => {
                bits |= FileFlags::IS_CODE
            }
            _ => {}
        }
    }
    FileFlags::new(bits)
}

/// Cache-friendly Structure-of-Arrays (SoA) file index.
///
/// Hot arrays are stored contiguously to maximize L1/L2/L3 cache density during search.
/// Full paths are never duplicated; they are reconstructed lazily on demand only for
/// the final Top-K search results.
#[derive(Debug, Default)]
pub struct FileTable {
    // --- HOT ARRAYS (search path) ---
    pub parent_idx: Vec<u32>,
    pub name_offset: Vec<u32>,
    /// Lower 10 bits: UTF-8 byte length (max 1023). Upper 6 bits: `FileFlags`.
    pub name_len_flags: Vec<u16>,
    pub ext_id: Vec<u16>,
    /// 64-bit character bitmask scanned via AVX-512 / AVX2 SIMD instructions.
    pub char_bitmask: Vec<u64>,
    /// Single contiguous UTF-8 arena holding every filename with zero heap overhead.
    pub string_arena: Vec<u8>,

    // --- INTERNED EXTENSIONS ---
    pub ext_table: Vec<String>,
    pub(crate) ext_lookup: HashMap<String, u16>,

    // --- COLD ARRAYS (never touched during search) ---
    pub sizes: Vec<u64>,
    pub mtimes: Vec<i64>,
}

impl FileTable {
    pub fn with_capacity(entries: usize) -> Self {
        let mut t = Self {
            parent_idx: Vec::with_capacity(entries),
            name_offset: Vec::with_capacity(entries),
            name_len_flags: Vec::with_capacity(entries),
            ext_id: Vec::with_capacity(entries),
            char_bitmask: Vec::with_capacity(entries),
            string_arena: Vec::with_capacity(entries.saturating_mul(18)),
            ext_table: vec![String::new()], // ExtId 0 = no extension
            ext_lookup: HashMap::with_capacity(256),
            sizes: Vec::with_capacity(entries),
            mtimes: Vec::with_capacity(entries),
        };
        t.ext_lookup.insert(String::new(), 0);
        t
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.parent_idx.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.parent_idx.is_empty()
    }

    /// Interns a lowercase extension string into a compact 16-bit `ExtId`.
    #[inline]
    pub fn intern_ext(&mut self, ext_lower: &str) -> u16 {
        if ext_lower.is_empty() {
            return 0;
        }
        if let Some(&id) = self.ext_lookup.get(ext_lower) {
            return id;
        }
        if self.ext_table.len() >= u16::MAX as usize {
            return 0;
        }
        let id = self.ext_table.len() as u16;
        let owned = ext_lower.to_owned();
        self.ext_table.push(owned.clone());
        self.ext_lookup.insert(owned, id);
        id
    }

    /// Rebuilds the internal `ext_lookup` map after loading from a binary snapshot.
    pub(crate) fn rebuild_ext_lookup(&mut self) {
        self.ext_lookup.clear();
        for (i, ext) in self.ext_table.iter().enumerate() {
            self.ext_lookup.insert(ext.clone(), i as u16);
        }
    }

    /// Appends an entry into the SoA table and returns its dense `u32` index.
    #[inline]
    pub fn push_entry(
        &mut self,
        parent: u32,
        name: &str,
        is_dir: bool,
        is_hidden: bool,
        size: u64,
        mtime: i64,
    ) -> u32 {
        let idx = self.parent_idx.len() as u32;
        let bytes = name.as_bytes();
        // Clamp length to 10-bit field (1023 bytes; Windows MAX_PATH component is 255).
        let clamped_len = bytes.len().min(1023);
        let safe_str = std::str::from_utf8(&bytes[..clamped_len]).unwrap_or_else(|e| {
            std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or("")
        });
        let safe_bytes = safe_str.as_bytes();

        let ext_lower_buf;
        let (ext_id, flags) = if is_dir {
            (0u16, classify_extension("", true, is_hidden))
        } else if let Some(dot) = safe_str.rfind('.') {
            if dot > 0 && dot + 1 < safe_str.len() && (safe_str.len() - dot - 1) <= 16 {
                ext_lower_buf = safe_str[dot + 1..].to_ascii_lowercase();
                let flags = classify_extension(&ext_lower_buf, false, is_hidden);
                let id = self.intern_ext(&ext_lower_buf);
                (id, flags)
            } else {
                (0u16, classify_extension("", false, is_hidden))
            }
        } else {
            (0u16, classify_extension("", false, is_hidden))
        };

        let offset = self.string_arena.len() as u32;
        self.string_arena.extend_from_slice(safe_bytes);

        let packed = (safe_bytes.len() as u16 & 0x03FF) | ((flags.0 as u16) << 10);

        self.parent_idx.push(parent);
        self.name_offset.push(offset);
        self.name_len_flags.push(packed);
        self.ext_id.push(ext_id);
        self.char_bitmask.push(compute_char_bitmask(safe_bytes));
        self.sizes.push(size);
        self.mtimes.push(mtime);

        idx
    }

    /// Returns the raw filename slice directly from the contiguous `StringArena` (zero alloc).
    #[inline]
    pub fn name_str(&self, idx: u32) -> &str {
        let i = idx as usize;
        let off = self.name_offset[i] as usize;
        let len = (self.name_len_flags[i] & 0x03FF) as usize;
        // SAFETY: only valid UTF-8 slices are ever pushed into `string_arena`.
        unsafe { std::str::from_utf8_unchecked(&self.string_arena[off..off + len]) }
    }

    /// Returns the packed `FileFlags` for entry `idx`.
    #[inline]
    pub fn flags(&self, idx: u32) -> FileFlags {
        FileFlags::new((self.name_len_flags[idx as usize] >> 10) as u8)
    }

    /// Returns the interned lowercase extension string for entry `idx`.
    #[inline]
    pub fn extension_str(&self, idx: u32) -> &str {
        let id = self.ext_id[idx as usize] as usize;
        self.ext_table.get(id).map(String::as_str).unwrap_or("")
    }

    /// Reconstructs the full path lazily by walking the compact `parent_idx` chain.
    pub fn reconstruct_path(&self, idx: u32) -> (String, String) {
        let mut chain: [u32; 64] = [0; 64];
        let mut depth = 0usize;
        let mut cur = idx;

        while cur != ROOT_PARENT && depth < chain.len() {
            chain[depth] = cur;
            depth += 1;
            let next = self.parent_idx[cur as usize];
            if next == cur {
                break;
            }
            cur = next;
        }

        let mut parent_path = String::with_capacity(64);
        // Walk from root down to immediate parent (skip chain[0] which is `idx` itself).
        for step in (1..depth).rev() {
            let part = self.name_str(chain[step]);
            if !parent_path.is_empty() && !parent_path.ends_with('\\') && !parent_path.ends_with('/') {
                parent_path.push('\\');
            }
            parent_path.push_str(part);
        }

        let mut full_path = String::with_capacity(parent_path.len() + 1 + self.name_str(idx).len());
        if !parent_path.is_empty() {
            full_path.push_str(&parent_path);
            if !full_path.ends_with('\\') && !full_path.ends_with('/') {
                full_path.push('\\');
            }
        }
        full_path.push_str(self.name_str(idx));

        (parent_path, full_path)
    }

    /// Releases excess capacity after initial bulk indexing to minimize resident RAM.
    pub fn shrink_to_fit(&mut self) {
        self.parent_idx.shrink_to_fit();
        self.name_offset.shrink_to_fit();
        self.name_len_flags.shrink_to_fit();
        self.ext_id.shrink_to_fit();
        self.char_bitmask.shrink_to_fit();
        self.string_arena.shrink_to_fit();
        self.sizes.shrink_to_fit();
        self.mtimes.shrink_to_fit();
    }

    /// Measures exact memory usage of hot search arrays, string arena, and cold arrays.
    pub fn memory_stats(&self) -> IndexMemoryStats {
        let n = self.len();
        let hot_bytes = self.parent_idx.len() * 4
            + self.name_offset.len() * 4
            + self.name_len_flags.len() * 2
            + self.ext_id.len() * 2
            + self.char_bitmask.len() * 8;
        let arena_bytes = self.string_arena.len();
        let cold_bytes = self.sizes.len() * 8 + self.mtimes.len() * 8;
        let total_bytes = hot_bytes + arena_bytes + cold_bytes;
        let bytes_per_entry = if n == 0 {
            0.0
        } else {
            (hot_bytes + arena_bytes) as f64 / n as f64
        };
        IndexMemoryStats {
            entry_count: n,
            hot_bytes,
            arena_bytes,
            cold_bytes,
            total_bytes,
            bytes_per_entry,
        }
    }
}
