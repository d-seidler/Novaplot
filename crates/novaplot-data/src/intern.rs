//! Building large text columns: equal values share one `Arc<str>` (interning), and blocks
//! of chunks are built in parallel.
//!
//! Interning pays off for labels, sample names and dates written as text, where few
//! distinct values repeat many times: one allocation per distinct value instead of one per
//! cell. For mostly distinct values it only costs time, so a block stops interning as soon as
//! more than half of its values so far were new.

use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

use crate::{Chunked, DEFAULT_CHUNK_LEN};

/// Rows below which a block is not worth a thread of its own.
const PARALLEL_MIN_ROWS: usize = 50_000;

/// Values after which a block first checks whether interning pays off; then again every
/// time the count doubles.
const FIRST_CHECK: usize = 1024;

/// A fast, non-cryptographic hasher (the multiply-rotate scheme of rustc's `FxHasher`);
/// the keys are cell texts, not attacker-chosen in a way that matters for a local import.
#[derive(Default)]
struct FxHasher(u64);

const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

impl FxHasher {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(SEED);
    }
}

impl Hasher for FxHasher {
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for &w in words {
            self.add(u64::from_le_bytes(w));
        }
        if !rest.is_empty() {
            let mut word = [0u8; 8];
            word[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(word));
        }
    }

    fn write_u8(&mut self, i: u8) {
        self.add(u64::from(i));
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// Hands out shared `Arc<str>`s for repeated values while that pays off.
struct Interner {
    set: HashSet<Arc<str>, BuildHasherDefault<FxHasher>>,
    /// Values looked up so far, and when to check the payoff next.
    seen: usize,
    next_check: usize,
    active: bool,
}

impl Interner {
    fn new() -> Self {
        Self {
            set: HashSet::default(),
            seen: 0,
            next_check: FIRST_CHECK,
            active: true,
        }
    }

    /// `s` as an `Arc<str>`; `prev` is the previous cell, so runs of equal values skip
    /// the hash lookup (also once interning has stopped).
    fn intern(&mut self, s: &str, prev: Option<&Arc<str>>) -> Arc<str> {
        if let Some(prev) = prev
            && **prev == *s
        {
            return prev.clone();
        }
        if !self.active {
            return Arc::from(s);
        }
        self.seen += 1;
        let out = match self.set.get(s) {
            Some(a) => a.clone(),
            None => {
                let a: Arc<str> = Arc::from(s);
                self.set.insert(a.clone());
                a
            }
        };
        if self.seen == self.next_check {
            self.next_check *= 2;
            if self.set.len() * 2 > self.seen {
                // Mostly distinct values: stop paying for the lookups.
                self.active = false;
                self.set = HashSet::default();
            }
        }
        out
    }
}

/// Chunked text storage of the values `get(0)`, …, `get(len - 1)`, with the default chunk
/// length. Equal values share one allocation where that pays off; large inputs are built
/// in parallel, one block of whole chunks per thread.
pub(crate) fn interned_text<'a>(
    len: usize,
    get: impl Fn(usize) -> &'a str + Sync,
) -> Chunked<Arc<str>> {
    let n_chunks = len.div_ceil(DEFAULT_CHUNK_LEN);
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(len / PARALLEL_MIN_ROWS)
        .clamp(1, n_chunks.max(1));
    let per_block = n_chunks.div_ceil(threads).max(1) * DEFAULT_CHUNK_LEN;

    // One block of rows, split into chunks.
    let block = |start: usize| -> Vec<Vec<Arc<str>>> {
        let end = (start + per_block).min(len);
        let mut interner = Interner::new();
        (start..end)
            .step_by(DEFAULT_CHUNK_LEN)
            .map(|c| {
                let rows = c..(c + DEFAULT_CHUNK_LEN).min(end);
                let mut chunk: Vec<Arc<str>> = Vec::with_capacity(rows.len());
                for i in rows {
                    let s = interner.intern(get(i), chunk.last());
                    chunk.push(s);
                }
                chunk
            })
            .collect()
    };

    let starts: Vec<usize> = (0..len).step_by(per_block).collect();
    let chunks: Vec<Vec<Arc<str>>> = if starts.len() <= 1 {
        starts.into_iter().flat_map(block).collect()
    } else {
        std::thread::scope(|s| {
            let handles: Vec<_> = starts
                .iter()
                .map(|&start| s.spawn(move || block(start)))
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .collect()
        })
    };
    Chunked::from_full_chunks(chunks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(values: &[String]) -> Chunked<Arc<str>> {
        interned_text(values.len(), |i| values[i].as_str())
    }

    #[test]
    fn same_values_in_and_out() {
        let values: Vec<String> = ["", "a", "", "äöü", "日本語", "a", "a", " ", "emoji 🎉", ""]
            .into_iter()
            .map(String::from)
            .collect();
        let c = build(&values);
        assert_eq!(c.len(), values.len());
        assert!(c.iter().map(|s| &**s).eq(values.iter().map(String::as_str)));
        assert!(Arc::ptr_eq(c.get(1).unwrap(), c.get(5).unwrap()));
        assert!(Arc::ptr_eq(c.get(0).unwrap(), c.get(9).unwrap()));
    }

    #[test]
    fn empty_input() {
        assert_eq!(build(&[]).len(), 0);
    }

    #[test]
    fn from_str_slice_matches_from_text() {
        use crate::Column;
        let values: Vec<String> = (0..100_000)
            .map(|i| match i % 4 {
                0 => String::new(),
                1 => format!("ß{i}"),
                _ => "wiederholt ✓".to_owned(),
            })
            .collect();
        assert_eq!(
            Column::from_str_slice(&values),
            Column::from_text(values.iter().map(String::as_str))
        );
    }

    #[test]
    fn large_inputs_across_chunks_and_threads() {
        let n = 3 * DEFAULT_CHUNK_LEN + 17;
        // Few distinct values: shared within each block.
        let few: Vec<String> = (0..n).map(|i| format!("ü{}", i % 7)).collect();
        let c = build(&few);
        assert_eq!(c.len(), n);
        assert!(c.iter().map(|s| &**s).eq(few.iter().map(String::as_str)));
        let ptrs: HashSet<*const u8> = c.iter().map(|s| Arc::as_ptr(s).cast::<u8>()).collect();
        assert!(ptrs.len() <= 7 * c.chunks().count(), "{}", ptrs.len());
        // All distinct: interning stops, the values are still right.
        let all: Vec<String> = (0..n).map(|i| format!("{i}-é")).collect();
        let c = build(&all);
        assert!(c.iter().map(|s| &**s).eq(all.iter().map(String::as_str)));
    }

    #[test]
    fn interning_stops_for_distinct_values() {
        let mut interner = Interner::new();
        for i in 0..4 * FIRST_CHECK {
            assert_eq!(&*interner.intern(&i.to_string(), None), i.to_string());
        }
        assert!(!interner.active);
        assert!(interner.set.is_empty());
        let mut interner = Interner::new();
        for i in 0..4 * FIRST_CHECK {
            interner.intern(&(i % 100).to_string(), None);
        }
        assert!(interner.active);
    }
}
