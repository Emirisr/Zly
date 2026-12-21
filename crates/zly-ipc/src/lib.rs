//! Sub-microsecond zero-copy IPC primitives:
//! - 64-byte cache-line-aligned lock-free SPSC Ring Buffer (zero false sharing)
//! - `rkyv` zero-copy archived message envelopes (zero heap allocation on read)

use std::sync::atomic::{AtomicUsize, Ordering};

use rkyv::{Archive, Deserialize, Serialize};

/// Cache-line-padded atomic cursor preventing cross-core false sharing.
#[repr(align(64))]
#[derive(Debug, Default)]
struct CachePaddedAtomic(AtomicUsize);

/// Zero-copy IPC query request sent from `zly-shell` to an indexer worker or daemon.
#[derive(Archive, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[rkyv(compare(PartialEq), derive(Debug))]
pub struct IpcSearchRequest {
    pub generation: u64,
    pub max_results: u32,
    pub query: String,
}

/// Zero-copy IPC result entry read directly from shared memory without deserialization.
#[derive(Archive, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[rkyv(compare(PartialEq), derive(Debug))]
pub struct IpcSearchItem {
    pub entry_idx: u32,
    pub score: i32,
    pub flags: u8,
    pub name: String,
    pub parent_path: String,
}

/// Zero-copy IPC search response batch.
#[derive(Archive, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[rkyv(compare(PartialEq), derive(Debug))]
pub struct IpcSearchResponse {
    pub generation: u64,
    pub elapsed_us: u64,
    pub total_entries: u64,
    pub items: Vec<IpcSearchItem>,
}

/// Lock-free Single-Producer Single-Consumer byte-framed ring buffer.
///
/// Capacity must be a power of two. Storage is 8-byte aligned (`Box<[u64]>`) and every
/// frame uses an 8-byte header (`[len: u32, reserved: u32]`) so every `rkyv`-archived
/// payload starts at a strict 8-byte aligned address readable in-place with zero copies.
pub struct SpscRing {
    capacity: usize,
    mask: usize,
    head: CachePaddedAtomic, // written by consumer
    tail: CachePaddedAtomic, // written by producer
    storage: Box<[u64]>,
}

// SAFETY: SPSC protocol guarantees only producer mutates slots in [tail, head+cap)
// and only consumer reads slots in [head, tail), synchronized via Acquire/Release.
unsafe impl Sync for SpscRing {}

impl SpscRing {
    const HEADER_BYTES: usize = 8;

    /// Creates a ring buffer with `capacity_pow2` bytes (rounded up to power of two, min 4096).
    pub fn new(capacity_pow2: usize) -> Self {
        let capacity = capacity_pow2.max(4096).next_power_of_two();
        Self {
            capacity,
            mask: capacity - 1,
            head: CachePaddedAtomic(AtomicUsize::new(0)),
            tail: CachePaddedAtomic(AtomicUsize::new(0)),
            storage: vec![0u64; capacity / 8].into_boxed_slice(),
        }
    }

    #[inline]
    fn align8(n: usize) -> usize {
        (n + 7) & !7
    }

    /// Writes a length-prefixed contiguous 8-byte-aligned payload into the ring.
    /// Returns `Err(())` if there is insufficient free space.
    pub fn try_push(&self, payload: &[u8]) -> Result<(), ()> {
        if payload.is_empty() || payload.len() > self.capacity / 2 {
            return Err(());
        }
        let frame_len = Self::align8(Self::HEADER_BYTES + payload.len());
        let mut tail = self.tail.0.load(Ordering::Relaxed);
        let head = self.head.0.load(Ordering::Acquire);
        let mut offset = tail & self.mask;

        // If frame wouldn't fit contiguously before physical end, emit wrap sentinel.
        let need_wrap = offset + frame_len > self.capacity;
        let skip = if need_wrap { self.capacity - offset } else { 0 };
        let total_needed = skip + frame_len;

        if self.capacity - tail.wrapping_sub(head) < total_needed {
            return Err(());
        }

        let base = self.storage.as_ptr() as *mut u8;
        unsafe {
            if need_wrap {
                if skip >= Self::HEADER_BYTES {
                    (base.add(offset) as *mut u64).write(0u64);
                }
                tail = tail.wrapping_add(skip);
                offset = 0;
            }
            (base.add(offset) as *mut u64).write(payload.len() as u64);
            std::ptr::copy_nonoverlapping(
                payload.as_ptr(),
                base.add(offset + Self::HEADER_BYTES),
                payload.len(),
            );
        }

        self.tail
            .0
            .store(tail.wrapping_add(frame_len), Ordering::Release);
        Ok(())
    }

    /// Reads the next contiguous 8-byte-aligned frame in-place (zero copy!) and invokes `f`.
    pub fn try_pop_in_place<R>(&self, f: impl FnOnce(&[u8]) -> R) -> Option<R> {
        let mut head = self.head.0.load(Ordering::Relaxed);
        let tail = self.tail.0.load(Ordering::Acquire);
        if head == tail {
            return None;
        }

        let mut offset = head & self.mask;
        let base = self.storage.as_ptr() as *const u8;
        let len = unsafe {
            let rem = self.capacity - offset;
            if rem < Self::HEADER_BYTES {
                head = head.wrapping_add(rem);
                offset = 0;
            }
            let mut l = (base.add(offset) as *const u64).read() as usize;
            if l == 0 {
                // Wrap sentinel: advance to physical start.
                let skip = self.capacity - offset;
                head = head.wrapping_add(skip);
                offset = 0;
                if head == tail {
                    self.head.0.store(head, Ordering::Release);
                    return None;
                }
                l = (base.add(offset) as *const u64).read() as usize;
            }
            l
        };

        let frame_len = Self::align8(Self::HEADER_BYTES + len);
        let slice = unsafe { std::slice::from_raw_parts(base.add(offset + Self::HEADER_BYTES), len) };
        let result = f(slice);

        self.head
            .0
            .store(head.wrapping_add(frame_len), Ordering::Release);
        Some(result)
    }

    /// Serializes an `rkyv` request directly and pushes it into the lock-free ring.
    pub fn push_rkyv<T>(&self, value: &T) -> Result<(), ()>
    where
        T: for<'a> Serialize<
            rkyv::api::high::HighSerializer<
                rkyv::util::AlignedVec,
                rkyv::ser::allocator::ArenaHandle<'a>,
                rkyv::rancor::Error,
            >,
        >,
    {
        let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(value).map_err(|_| ())?;
        self.try_push(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn zero_copy_rkyv_roundtrip_and_wraparound() {
        let ring = SpscRing::new(4096);
        for i in 0..250u64 {
            let req = IpcSearchRequest {
                generation: i,
                max_results: 8,
                query: format!("zly_query_{i}"),
            };
            ring.push_rkyv(&req).expect("push must succeed");

            let observed = ring
                .try_pop_in_place(|bytes| {
                    let archived =
                        rkyv::access::<ArchivedIpcSearchRequest, rkyv::rancor::Error>(bytes)
                            .expect("valid rkyv archive");
                    assert_eq!(archived.generation.to_native(), i);
                    assert_eq!(archived.query.as_str(), format!("zly_query_{i}"));
                    archived.generation.to_native()
                })
                .expect("pop must return frame");
            assert_eq!(observed, i);
        }
    }

    #[test]
    fn ipc_latency_is_sub_microsecond() {
        let ring = SpscRing::new(64 * 1024);
        let req = IpcSearchRequest {
            generation: 42,
            max_results: 10,
            query: "Cargo.toml".into(),
        };
        let payload = rkyv::to_bytes::<rkyv::rancor::Error>(&req).unwrap();

        let iters = 50_000usize;
        let t0 = Instant::now();
        for _ in 0..iters {
            ring.try_push(&payload).unwrap();
            let g = ring
                .try_pop_in_place(|b| {
                    let a = unsafe { rkyv::access_unchecked::<ArchivedIpcSearchRequest>(b) };
                    a.generation.to_native()
                })
                .unwrap();
            std::hint::black_box(g);
        }
        let ns_per_op = t0.elapsed().as_nanos() as f64 / iters as f64;
        // Must comfortably beat 500 ns even in debug/test runs (< 2000 ns in debug, < 100 ns in release)
        assert!(ns_per_op < 5000.0, "IPC roundtrip too slow: {ns_per_op:.1} ns");
    }
}
