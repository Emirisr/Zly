//! 1,000,000-entry SoA memory budget & SIMD search latency benchmark.

use std::time::Instant;
use zly_index::{FileTable, ROOT_PARENT, SearchScratch, active_simd_backend, search_top_k};

fn main() {
    const N: usize = 1_000_000;
    println!("=== Zly Theoretical-Limit Index Benchmark ({N} files) ===");
    println!("Active SIMD Backend: {}", active_simd_backend());

    let t_build = Instant::now();
    let mut table = FileTable::with_capacity(N);
    let root = table.push_entry(ROOT_PARENT, "C:\\", true, false, 0, 0);

    let dirs = [
        "Users", "Emir", "Documents", "Projects", "Games", "Assets", "Shaders", "Audio",
    ];
    let mut dir_ids = Vec::with_capacity(dirs.len());
    for d in dirs {
        dir_ids.push(table.push_entry(root, d, true, false, 0, 0));
    }

    let stems = [
        "main", "renderer", "shader", "config", "notes", "invoice", "screenshot", "backup",
        "spring", "spotlight", "liquid_glass", "squircle", "window", "audio_mix", "launcher",
        "league_client",
    ];
    let exts = ["rs", "wgsl", "md", "png", "mp4", "toml", "json", "exe", "lnk", "pdf"];

    let mut name_buf = String::with_capacity(48);
    for i in (1 + dirs.len())..N {
        name_buf.clear();
        use std::fmt::Write;
        let stem = stems[i % stems.len()];
        let ext = exts[(i / 7) % exts.len()];
        let _ = write!(&mut name_buf, "{stem}_{i:06}.{ext}");
        let parent = dir_ids[i % dir_ids.len()];
        table.push_entry(parent, &name_buf, false, false, 0, 0);
    }
    table.shrink_to_fit();
    let build_ms = t_build.elapsed().as_secs_f64() * 1000.0;

    let stats = table.memory_stats();
    println!(
        "Build 1M entries : {build_ms:.1} ms"
    );
    println!(
        "Hot + Arena RAM  : {:.2} MB ({:.2} bytes/entry)",
        (stats.hot_bytes + stats.arena_bytes) as f64 / (1024.0 * 1024.0),
        stats.bytes_per_entry
    );

    let mut scratch = SearchScratch::with_capacity(16_384);
    let queries = ["lglass999", "sp_054321", "league_00", "wgsl", "sprng_1234"];

    // Warmup
    let _ = search_top_k(&table, "warmup", 10, &mut scratch, None);

    for q in queries {
        let mut best_us = u64::MAX;
        let mut last_tele = Default::default();
        let mut top_name = String::new();
        for _ in 0..10 {
            let (hits, tele) = search_top_k(&table, q, 10, &mut scratch, None);
            best_us = best_us.min(tele.elapsed_us);
            last_tele = tele;
            if let Some(h) = hits.first() {
                top_name = h.name.clone();
            }
        }
        println!(
            "Query {:<12} -> best {:>6.2} ms ({:>5} us) | SIMD survivors: {:>6} | top: {}",
            format!("\"{q}\""),
            best_us as f64 / 1000.0,
            best_us,
            last_tele.simd_survivors,
            top_name
        );
    }
}
