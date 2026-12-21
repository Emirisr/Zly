//! Runtime CPUID-dispatched SIMD bitmask pre-filter.
//!
//! Dispatches at runtime to the fastest supported instruction set:
//! - x86_64 AVX-512F: 8 entries (64 bytes = 1 cache line) per single instruction
//! - x86_64 AVX2:     4 entries (32 bytes) per single instruction (2x unrolled = 8/iter)
//! - Fallback:        Tight scalar loop on all other architectures

/// Identifies which SIMD path was executed for telemetry.
#[inline]
pub fn active_simd_backend() -> &'static str {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::arch::is_x86_feature_detected!("avx512f") {
            return "AVX-512F";
        }
        if std::arch::is_x86_feature_detected!("avx2") {
            return "AVX2";
        }
    }
    "Scalar"
}

/// Scans `bitmasks[start..end]` and appends every entry index `i` where
/// `(bitmasks[i] & query_mask) == query_mask` into `out` (zero heap allocation
/// once `out` is warmed up).
#[inline]
pub fn filter_bitmask_range(
    bitmasks: &[u64],
    base_offset: u32,
    query_mask: u64,
    out: &mut Vec<u32>,
) {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::arch::is_x86_feature_detected!("avx512f") {
            // SAFETY: CPUID confirmed AVX-512F support.
            unsafe { filter_bitmask_avx512(bitmasks, base_offset, query_mask, out) };
            return;
        }
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: CPUID confirmed AVX2 support.
            unsafe { filter_bitmask_avx2(bitmasks, base_offset, query_mask, out) };
            return;
        }
    }
    filter_bitmask_scalar(bitmasks, base_offset, query_mask, out);
}

#[inline]
fn filter_bitmask_scalar(bitmasks: &[u64], base_offset: u32, query_mask: u64, out: &mut Vec<u32>) {
    for (i, &m) in bitmasks.iter().enumerate() {
        if (m & query_mask) == query_mask {
            out.push(base_offset + i as u32);
        }
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
unsafe fn filter_bitmask_avx2(
    bitmasks: &[u64],
    base_offset: u32,
    query_mask: u64,
    out: &mut Vec<u32>,
) {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    let qv = _mm256_set1_epi64x(query_mask as i64);
    let ptr = bitmasks.as_ptr();
    let len = bitmasks.len();
    let mut i = 0usize;

    // 2x unrolled = 8 entries (1 full 64-byte cache line) per iteration.
    while i + 8 <= len {
        let v0 = unsafe { _mm256_loadu_si256(ptr.add(i) as *const __m256i) };
        let v1 = unsafe { _mm256_loadu_si256(ptr.add(i + 4) as *const __m256i) };

        let eq0 = _mm256_cmpeq_epi64(_mm256_and_si256(v0, qv), qv);
        let eq1 = _mm256_cmpeq_epi64(_mm256_and_si256(v1, qv), qv);

        let m0 = _mm256_movemask_pd(_mm256_castsi256_pd(eq0)) as u32;
        let m1 = _mm256_movemask_pd(_mm256_castsi256_pd(eq1)) as u32;
        let mut combined = m0 | (m1 << 4);

        while combined != 0 {
            let tz = combined.trailing_zeros();
            out.push(base_offset + i as u32 + tz);
            combined &= combined - 1;
        }
        i += 8;
    }

    while i < len {
        let m = unsafe { *ptr.add(i) };
        if (m & query_mask) == query_mask {
            out.push(base_offset + i as u32);
        }
        i += 1;
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f")]
unsafe fn filter_bitmask_avx512(
    bitmasks: &[u64],
    base_offset: u32,
    query_mask: u64,
    out: &mut Vec<u32>,
) {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    let qv = _mm512_set1_epi64(query_mask as i64);
    let ptr = bitmasks.as_ptr();
    let len = bitmasks.len();
    let mut i = 0usize;

    // 2x unrolled = 16 entries (2 cache lines = 128 bytes) per loop iteration.
    while i + 16 <= len {
        let v0 = unsafe { _mm512_loadu_si512(ptr.add(i) as *const __m512i) };
        let v1 = unsafe { _mm512_loadu_si512(ptr.add(i + 8) as *const __m512i) };

        let m0 = _mm512_cmpeq_epi64_mask(_mm512_and_si512(v0, qv), qv) as u32;
        let m1 = _mm512_cmpeq_epi64_mask(_mm512_and_si512(v1, qv), qv) as u32;
        let mut combined = m0 | (m1 << 8);

        while combined != 0 {
            let tz = combined.trailing_zeros();
            out.push(base_offset + i as u32 + tz);
            combined &= combined - 1;
        }
        i += 16;
    }

    while i < len {
        let m = unsafe { *ptr.add(i) };
        if (m & query_mask) == query_mask {
            out.push(base_offset + i as u32);
        }
        i += 1;
    }
}
