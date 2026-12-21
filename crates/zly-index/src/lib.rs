//! Zly hardware-limit file index & SIMD fuzzy search engine.

pub mod scanner;
pub mod search;
pub mod simd;
pub mod snapshot;
pub mod table;

pub use scanner::scan_roots_parallel;
pub use search::{SearchScratch, fuzzy_score, search_top_k};
pub use simd::active_simd_backend;
pub use snapshot::{load_snapshot, save_snapshot};
pub use table::{FileTable, IndexMemoryStats, ROOT_PARENT, compute_char_bitmask};

#[cfg(test)]
mod tests {
    use super::*;
    use zly_core::GenerationCounter;

    #[test]
    fn soa_table_search_and_snapshot_roundtrip() {
        let mut table = FileTable::with_capacity(128);
        let root = table.push_entry(ROOT_PARENT, r"C:\Users\Emir\Desktop", true, false, 0, 0);
        let proj = table.push_entry(root, "Zly", true, false, 0, 0);
        let _f1 = table.push_entry(proj, "liquid_glass_shader.wgsl", false, false, 4096, 0);
        let _f2 = table.push_entry(proj, "LeagueOfLegends.lnk", false, false, 1024, 0);
        let _f3 = table.push_entry(proj, "Cargo.toml", false, false, 512, 0);

        let mut scratch = SearchScratch::with_capacity(64);
        let gen_counter = GenerationCounter::new();
        let token = gen_counter.next();
        let (hits, tele) = search_top_k(&table, "lgsh", 5, &mut scratch, Some((&gen_counter, token)));

        assert!(!tele.cancelled);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "liquid_glass_shader.wgsl");
        assert_eq!(hits[0].extension, "wgsl");
        assert_eq!(
            hits[0].full_path,
            r"C:\Users\Emir\Desktop\Zly\liquid_glass_shader.wgsl"
        );

        // Snapshot roundtrip with BLAKE3 integrity verification
        let tmp = std::env::temp_dir().join("zly_test_snapshot.bin");
        save_snapshot(&table, &tmp).expect("save snapshot");
        let loaded = load_snapshot(&tmp).expect("load snapshot");
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(loaded.len(), table.len());
        let (hits2, _) = search_top_k(&loaded, "league", 5, &mut scratch, None);
        assert_eq!(hits2[0].name, "LeagueOfLegends.lnk");
        assert!(hits2[0].flags.is_app());
    }

    #[test]
    fn bitmask_avx_matches_scalar_exactly() {
        let mut table = FileTable::with_capacity(10_000);
        let root = table.push_entry(ROOT_PARENT, "C:\\", true, false, 0, 0);
        for i in 0..9_999 {
            let name = format!("file_{i:05}_zly_test_{}.rs", i % 97);
            table.push_entry(root, &name, false, false, 0, 0);
        }
        let q_mask = compute_char_bitmask(b"zly_042");
        let mut simd_out = Vec::new();
        simd::filter_bitmask_range(&table.char_bitmask, 0, q_mask, &mut simd_out);

        let scalar_out: Vec<u32> = table
            .char_bitmask
            .iter()
            .enumerate()
            .filter_map(|(i, &m)| ((m & q_mask) == q_mask).then_some(i as u32))
            .collect();

        assert_eq!(simd_out, scalar_out);
        assert!(!simd_out.is_empty());
    }
}
