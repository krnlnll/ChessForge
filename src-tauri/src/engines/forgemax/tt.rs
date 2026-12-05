//! The transposition table shared by every search thread: 4-entry buckets of
//! 16 bytes each, written without locks (the key is stored XOR the data, so a torn
//! write reads as a miss), replaced by depth and age.
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};

pub const BOUND_NONE: u8 = 0;
pub const BOUND_UPPER: u8 = 1;
pub const BOUND_LOWER: u8 = 2;
pub const BOUND_EXACT: u8 = 3;

#[derive(Clone, Copy, Default, Debug)]
pub struct Entry {
    pub mv: u16,
    pub score: i16,
    pub eval: i16,
    pub depth: u8,
    pub bound: u8,
    pub age: u8,
}

impl Entry {
    fn pack(self) -> u64 {
        self.mv as u64 | (self.score as u16 as u64) << 16 | (self.eval as u16 as u64) << 32 | (self.depth as u64) << 48 | ((self.bound & 3) as u64) << 56 | ((self.age & 63) as u64) << 58
    }
    fn unpack(d: u64) -> Entry {
        Entry { mv: d as u16, score: (d >> 16) as u16 as i16, eval: (d >> 32) as u16 as i16, depth: (d >> 48) as u8, bound: ((d >> 56) & 3) as u8, age: ((d >> 58) & 63) as u8 }
    }
}

#[repr(align(64))]
#[derive(Default)]
struct Bucket([(AtomicU64, AtomicU64); 4]);

pub struct Tt {
    buckets: Vec<Bucket>,
    age: AtomicU8,
}

impl Tt {
    pub fn new(mb: usize) -> Tt {
        let n = (mb.max(1) * 1024 * 1024 / 64).max(1024);
        let mut buckets = Vec::with_capacity(n);
        buckets.resize_with(n, Bucket::default);
        Tt { buckets, age: AtomicU8::new(0) }
    }

    pub fn mb(&self) -> usize {
        self.buckets.len() * 64 / (1024 * 1024)
    }

    pub fn clear(&self) {
        for b in &self.buckets {
            for (k, d) in &b.0 {
                k.store(0, Ordering::Relaxed);
                d.store(0, Ordering::Relaxed);
            }
        }
        self.age.store(0, Ordering::Relaxed);
    }

    /// A new search: older entries become cheaper to replace.
    pub fn new_search(&self) {
        self.age.store((self.age.load(Ordering::Relaxed) + 1) & 63, Ordering::Relaxed);
    }

    #[inline(always)]
    fn bucket(&self, key: u64) -> &Bucket {
        &self.buckets[((key as u128 * self.buckets.len() as u128) >> 64) as usize]
    }

    pub fn prefetch(&self, key: u64) {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            // SAFETY: a prefetch hint only; the pointer is in bounds of the table.
            std::arch::x86_64::_mm_prefetch(self.bucket(key) as *const Bucket as *const i8, std::arch::x86_64::_MM_HINT_T0);
        }
        #[cfg(not(target_arch = "x86_64"))]
        let _ = key;
    }

    #[inline]
    pub fn probe(&self, key: u64) -> Option<Entry> {
        for (k, d) in &self.bucket(key).0 {
            let data = d.load(Ordering::Relaxed);
            if k.load(Ordering::Relaxed) ^ data == key && data != 0 {
                return Some(Entry::unpack(data));
            }
        }
        None
    }

    #[inline]
    pub fn store(&self, key: u64, mv: u16, score: i32, eval: i32, depth: i32, bound: u8) {
        let age = self.age.load(Ordering::Relaxed);
        let b = self.bucket(key);
        let mut slot = 0;
        let mut worst = i32::MAX;
        for (i, (k, d)) in b.0.iter().enumerate() {
            let data = d.load(Ordering::Relaxed);
            let e = Entry::unpack(data);
            if data == 0 || k.load(Ordering::Relaxed) ^ data == key {
                // Same position: keep the old move when the new one has none, and do
                // not let a shallow non-exact result replace a deeper one.
                if data != 0 && bound != BOUND_EXACT && depth + 4 < e.depth as i32 && e.age == age {
                    return;
                }
                let mv = if mv == 0 && data != 0 { e.mv } else { mv };
                let new = Entry { mv, score: score as i16, eval: eval as i16, depth: depth.clamp(0, 255) as u8, bound, age }.pack();
                d.store(new, Ordering::Relaxed);
                k.store(key ^ new, Ordering::Relaxed);
                return;
            }
            let staleness = ((age as i32 - e.age as i32) & 63) * 8;
            let value = e.depth as i32 - staleness;
            if value < worst {
                worst = value;
                slot = i;
            }
        }
        let new = Entry { mv, score: score as i16, eval: eval as i16, depth: depth.clamp(0, 255) as u8, bound, age }.pack();
        b.0[slot].1.store(new, Ordering::Relaxed);
        b.0[slot].0.store(key ^ new, Ordering::Relaxed);
    }

    /// Permille of the first 1000 buckets' entries written in this search.
    pub fn hashfull(&self) -> u32 {
        let age = self.age.load(Ordering::Relaxed);
        let n = self.buckets.len().min(250);
        let mut used = 0;
        for b in &self.buckets[..n] {
            for (_, d) in &b.0 {
                let data = d.load(Ordering::Relaxed);
                if data != 0 && Entry::unpack(data).age == age {
                    used += 1;
                }
            }
        }
        (used * 1000 / (n * 4)) as u32
    }
}
