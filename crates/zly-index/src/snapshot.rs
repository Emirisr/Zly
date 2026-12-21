//! BLAKE3-verified, flat binary `mmap` snapshot for instant cold-start reloads.
//!
//! Layout:
//! - 64-byte header: magic (`ZLYIDX01`), version, entry_count, arena_len, ext_blob_len,
//!   followed by 32-byte BLAKE3 hash of the entire payload section.
//! - Contiguous flat arrays copied/mapped directly without JSON/SQLite parsing.

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::Path;

use memmap2::Mmap;

use crate::table::FileTable;

const MAGIC: &[u8; 8] = b"ZLYIDX01";
const VERSION: u32 = 2;
const HEADER_SIZE: usize = 64;

/// Saves `table` into a compact, BLAKE3-checksummed binary snapshot on disk.
pub fn save_snapshot(table: &FileTable, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create snapshot dir: {e}"))?;
    }

    // Serialize extension table cleanly as [u16 len][utf8 bytes]...
    let mut ext_blob = Vec::with_capacity(table.ext_table.len() * 6);
    for ext in &table.ext_table {
        let b = ext.as_bytes();
        ext_blob.extend_from_slice(&(b.len() as u16).to_le_bytes());
        ext_blob.extend_from_slice(b);
    }

    let n = table.len();
    let mut hasher = blake3::Hasher::new();

    let parent_bytes = cast_u32_bytes(&table.parent_idx);
    let offset_bytes = cast_u32_bytes(&table.name_offset);
    let len_flags_bytes = cast_u16_bytes(&table.name_len_flags);
    let ext_id_bytes = cast_u16_bytes(&table.ext_id);
    let bitmask_bytes = cast_u64_bytes(&table.char_bitmask);

    hasher.update(parent_bytes);
    hasher.update(offset_bytes);
    hasher.update(len_flags_bytes);
    hasher.update(ext_id_bytes);
    hasher.update(bitmask_bytes);
    hasher.update(&table.string_arena);
    hasher.update(&ext_blob);
    let digest = hasher.finalize();

    // Atomic write via temp file + rename so a sudden crash never corrupts the snapshot.
    let tmp_path = path.with_extension("bin.tmp");
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&tmp_path)
        .map_err(|e| format!("open tmp snapshot: {e}"))?;

    let mut w = BufWriter::with_capacity(1 << 20, file);
    let mut header = [0u8; HEADER_SIZE];
    header[0..8].copy_from_slice(MAGIC);
    header[8..12].copy_from_slice(&VERSION.to_le_bytes());
    header[12..20].copy_from_slice(&(n as u64).to_le_bytes());
    header[20..28].copy_from_slice(&(table.string_arena.len() as u64).to_le_bytes());
    header[28..32].copy_from_slice(&(ext_blob.len() as u32).to_le_bytes());
    header[32..64].copy_from_slice(digest.as_bytes());

    w.write_all(&header)
        .and_then(|_| w.write_all(parent_bytes))
        .and_then(|_| w.write_all(offset_bytes))
        .and_then(|_| w.write_all(len_flags_bytes))
        .and_then(|_| w.write_all(ext_id_bytes))
        .and_then(|_| w.write_all(bitmask_bytes))
        .and_then(|_| w.write_all(&table.string_arena))
        .and_then(|_| w.write_all(&ext_blob))
        .and_then(|_| w.flush())
        .map_err(|e| format!("write snapshot: {e}"))?;
    drop(w);

    std::fs::rename(&tmp_path, path).map_err(|e| format!("commit snapshot rename: {e}"))?;
    Ok(())
}

/// Memory-maps and BLAKE3-verifies a snapshot into a ready-to-search `FileTable`.
pub fn load_snapshot(path: &Path) -> Result<FileTable, String> {
    let file = File::open(path).map_err(|e| format!("open snapshot: {e}"))?;
    // SAFETY: snapshot file is replaced atomically via rename, never mutated in-place.
    let mmap = unsafe { Mmap::map(&file) }.map_err(|e| format!("mmap snapshot: {e}"))?;
    let data = &mmap[..];
    if data.len() < HEADER_SIZE {
        return Err("snapshot truncated".into());
    }
    if &data[0..8] != MAGIC {
        return Err("invalid snapshot magic".into());
    }
    let version = u32::from_le_bytes(data[8..12].try_into().unwrap());
    if version != VERSION {
        return Err(format!("unsupported snapshot version {version}"));
    }

    let n = u64::from_le_bytes(data[12..20].try_into().unwrap()) as usize;
    let arena_len = u64::from_le_bytes(data[20..28].try_into().unwrap()) as usize;
    let ext_blob_len = u32::from_le_bytes(data[28..32].try_into().unwrap()) as usize;
    let expected_hash = &data[32..64];

    let payload = &data[HEADER_SIZE..];
    let expected_payload_len = n
        .checked_mul(4 + 4 + 2 + 2 + 8)
        .and_then(|v| v.checked_add(arena_len))
        .and_then(|v| v.checked_add(ext_blob_len))
        .ok_or_else(|| "snapshot size overflow".to_owned())?;
    if payload.len() != expected_payload_len {
        return Err("snapshot length mismatch".into());
    }

    // Verify full cryptographic integrity before trusting any byte.
    let actual_hash = blake3::hash(payload);
    if actual_hash.as_bytes() != expected_hash {
        return Err("snapshot BLAKE3 integrity mismatch".into());
    }

    let mut cur = 0usize;
    let take = |cur: &mut usize, len: usize| -> &[u8] {
        let s = &payload[*cur..*cur + len];
        *cur += len;
        s
    };

    let parent_idx = read_u32_vec(take(&mut cur, n * 4));
    let name_offset = read_u32_vec(take(&mut cur, n * 4));
    let name_len_flags = read_u16_vec(take(&mut cur, n * 2));
    let ext_id = read_u16_vec(take(&mut cur, n * 2));
    let char_bitmask = read_u64_vec(take(&mut cur, n * 8));
    let string_arena = take(&mut cur, arena_len).to_vec();
    let ext_blob = take(&mut cur, ext_blob_len);

    // Validate UTF-8 once on load so `name_str` stays sound.
    if std::str::from_utf8(&string_arena).is_err() {
        return Err("corrupt UTF-8 in snapshot arena".into());
    }

    let mut ext_table = Vec::with_capacity(64);
    let mut ec = 0usize;
    while ec + 2 <= ext_blob.len() {
        let len = u16::from_le_bytes([ext_blob[ec], ext_blob[ec + 1]]) as usize;
        ec += 2;
        if ec + len > ext_blob.len() {
            return Err("corrupt extension table".into());
        }
        let s = std::str::from_utf8(&ext_blob[ec..ec + len])
            .map_err(|_| "invalid UTF-8 extension".to_owned())?;
        ext_table.push(s.to_owned());
        ec += len;
    }

    let mut table = FileTable {
        parent_idx,
        name_offset,
        name_len_flags,
        ext_id,
        char_bitmask,
        string_arena,
        ext_table,
        sizes: vec![0; n],
        mtimes: vec![0; n],
        ..FileTable::default()
    };
    table.rebuild_ext_lookup();
    Ok(table)
}

#[inline]
fn cast_u32_bytes(v: &[u32]) -> &[u8] {
    // Little-endian target (Windows x86_64/ARM64).
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

#[inline]
fn cast_u16_bytes(v: &[u16]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

#[inline]
fn cast_u64_bytes(v: &[u64]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

fn read_u32_vec(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn read_u16_vec(bytes: &[u8]) -> Vec<u16> {
    bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect()
}

fn read_u64_vec(bytes: &[u8]) -> Vec<u64> {
    bytes
        .chunks_exact(8)
        .map(|c| u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
        .collect()
}
