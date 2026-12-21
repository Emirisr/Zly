//! OS-agnostic core primitives for Zly: analytical interruptible spring physics,
//! shared index/search types, and lock-free search cancellation tokens.

pub mod math;
pub mod spring;

use std::sync::atomic::{AtomicU64, Ordering};

/// Compact 6-bit file attribute flags packed into the upper bits of `name_len_flags: u16`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileFlags(pub u8);

impl FileFlags {
    pub const NONE: u8 = 0;
    pub const IS_DIR: u8 = 1 << 0;
    pub const IS_HIDDEN: u8 = 1 << 1;
    pub const IS_APP: u8 = 1 << 2; // .exe / .lnk / .appref-ms
    pub const IS_ARCHIVE: u8 = 1 << 3;
    pub const IS_MEDIA: u8 = 1 << 4;
    pub const IS_CODE: u8 = 1 << 5;

    #[inline]
    pub const fn new(bits: u8) -> Self {
        Self(bits & 0x3F)
    }

    #[inline]
    pub const fn is_dir(self) -> bool {
        (self.0 & Self::IS_DIR) != 0
    }

    #[inline]
    pub const fn is_app(self) -> bool {
        (self.0 & Self::IS_APP) != 0
    }

    #[inline]
    pub const fn is_hidden(self) -> bool {
        (self.0 & Self::IS_HIDDEN) != 0
    }
}

/// Lock-free monotonic generation counter used to abort stale searches within microseconds.
#[derive(Debug, Default)]
pub struct GenerationCounter {
    inner: AtomicU64,
}

impl GenerationCounter {
    #[inline]
    pub const fn new() -> Self {
        Self {
            inner: AtomicU64::new(0),
        }
    }

    /// Advances the generation and returns the newly minted token.
    #[inline]
    pub fn next(&self) -> u64 {
        self.inner.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Reads the latest active generation.
    #[inline]
    pub fn current(&self) -> u64 {
        self.inner.load(Ordering::Acquire)
    }

    /// Returns `true` if a newer query has superseded `token`.
    #[inline]
    pub fn is_stale(&self, token: u64) -> bool {
        self.inner.load(Ordering::Acquire) != token
    }
}

/// A single ranked search result returned to the Spotlight or File Explorer UI.
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub entry_idx: u32,
    pub score: i32,
    pub name: String,
    pub parent_path: String,
    pub full_path: String,
    pub extension: String,
    pub flags: FileFlags,
}

/// Telemetry from a search execution.
#[derive(Debug, Clone, Copy, Default)]
pub struct SearchTelemetry {
    pub total_entries: usize,
    pub simd_survivors: usize,
    pub elapsed_us: u64,
    pub simd_backend: &'static str,
    pub cancelled: bool,
}

/// Runtime configuration for Zly Phase 1.
#[derive(Debug, Clone)]
pub struct ZlyConfig {
    /// Safe preview mode: never hides native taskbar or modifies desktop layers.
    pub safe_preview: bool,
    /// Automatically frame irregular app icons in Liquid Glass squircles.
    pub squircle_icon_jail: bool,
    /// Maximum results displayed in Spotlight.
    pub max_spotlight_results: usize,
}

impl Default for ZlyConfig {
    fn default() -> Self {
        Self {
            safe_preview: true,
            squircle_icon_jail: true,
            max_spotlight_results: 8,
        }
    }
}
