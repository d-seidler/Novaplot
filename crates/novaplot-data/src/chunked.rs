//! Copy-on-write chunked vector, the storage underneath every column.

use std::ops::Range;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Default number of elements per chunk.
pub const DEFAULT_CHUNK_LEN: usize = 1 << 16;

/// A growable sequence stored as reference-counted chunks.
///
/// Cloning is O(number of chunks) and shares all element storage. A mutation copies only the
/// chunk it touches (if that chunk is shared). This makes undo snapshots and handing data to
/// background analysis jobs cheap, even for columns with millions of rows.
///
/// Indexing methods panic on out-of-bounds indices, like `Vec`. Callers that take user input
/// (e.g. [`crate::Column`]) check bounds first and return errors.
#[derive(Clone, Debug)]
pub struct Chunked<T> {
    chunks: Vec<Arc<Vec<T>>>,
    /// `offsets[k]` is the index of the first element of `chunks[k]`.
    offsets: Vec<usize>,
    len: usize,
    chunk_len: usize,
}

impl<T: Clone> Default for Chunked<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Clone> Chunked<T> {
    /// Directory capacity and the allocations of blocks not yet visited. A new block's
    /// contents may in turn reference other shared allocations (text columns).
    pub(crate) fn storage_bytes(
        &self,
        seen: &mut std::collections::HashSet<usize>,
        mut contents: impl FnMut(&[T], &mut std::collections::HashSet<usize>) -> usize,
    ) -> usize {
        let mut bytes = self.offsets.capacity() * size_of::<usize>()
            + self.chunks.capacity() * size_of::<Arc<Vec<T>>>();
        for chunk in &self.chunks {
            if seen.insert(Arc::as_ptr(chunk) as usize) {
                bytes += size_of::<Vec<T>>()
                    + 2 * size_of::<usize>()
                    + chunk.capacity() * size_of::<T>()
                    + contents(chunk, seen);
            }
        }
        bytes
    }

    /// Creates an empty sequence with the default chunk length.
    pub fn new() -> Self {
        Self::with_chunk_len(DEFAULT_CHUNK_LEN)
    }

    /// Creates an empty sequence with a custom chunk length (mainly for tests).
    ///
    /// # Panics
    /// If `chunk_len` is zero.
    pub fn with_chunk_len(chunk_len: usize) -> Self {
        assert!(chunk_len > 0, "chunk length must be positive");
        Self {
            chunks: Vec::new(),
            offsets: Vec::new(),
            len: 0,
            chunk_len,
        }
    }

    /// Builds a sequence from a vector, splitting it into chunks.
    pub fn from_vec(values: Vec<T>) -> Self {
        Self::from_vec_with_chunk_len(values, DEFAULT_CHUNK_LEN)
    }

    /// Builds a sequence from a vector with a custom chunk length.
    pub fn from_vec_with_chunk_len(values: Vec<T>, chunk_len: usize) -> Self {
        let mut out = Self::with_chunk_len(chunk_len);
        if values.len() <= chunk_len {
            if !values.is_empty() {
                out.len = values.len();
                out.chunks.push(Arc::new(values));
            }
        } else {
            out.len = values.len();
            out.chunks = values
                .chunks(chunk_len)
                .map(|c| Arc::new(c.to_vec()))
                .collect();
        }
        out.rebuild_offsets();
        out
    }

    /// Builds a sequence with the default chunk length from ready chunks, without copying.
    /// Every chunk but the last must be full; empty chunks are dropped.
    pub(crate) fn from_full_chunks(chunks: Vec<Vec<T>>) -> Self {
        let mut out = Self::new();
        let n = chunks.len();
        out.chunks = chunks
            .into_iter()
            .enumerate()
            .inspect(|(k, c)| debug_assert!(*k + 1 == n || c.len() == out.chunk_len))
            .filter(|(_, c)| !c.is_empty())
            .map(|(_, c)| Arc::new(c))
            .collect();
        out.len = out.chunks.iter().map(|c| c.len()).sum();
        out.rebuild_offsets();
        out
    }

    /// Builds a sequence by copying a slice straight into chunks.
    pub fn from_slice(values: &[T]) -> Self {
        let mut out = Self::new();
        out.len = values.len();
        out.chunks = values
            .chunks(out.chunk_len)
            .map(|c| Arc::new(c.to_vec()))
            .collect();
        out.rebuild_offsets();
        out
    }

    /// Creates a sequence of `n` copies of `value`.
    pub fn filled(value: T, n: usize) -> Self {
        Self::from_vec(vec![value; n])
    }

    /// Number of elements.
    pub fn len(&self) -> usize {
        self.len
    }

    /// `true` if there are no elements.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the element at `index`, or `None` if out of bounds.
    pub fn get(&self, index: usize) -> Option<&T> {
        if index >= self.len {
            return None;
        }
        let (k, j) = self.locate(index);
        Some(&self.chunks[k][j])
    }

    /// Replaces the element at `index`.
    ///
    /// # Panics
    /// If `index >= len`.
    pub fn set(&mut self, index: usize, value: T) {
        assert!(
            index < self.len,
            "index {index} out of bounds ({})",
            self.len
        );
        let (k, j) = self.locate(index);
        Arc::make_mut(&mut self.chunks[k])[j] = value;
    }

    /// Appends an element.
    pub fn push(&mut self, value: T) {
        match self.chunks.last_mut() {
            Some(last) if last.len() < self.chunk_len => Arc::make_mut(last).push(value),
            _ => {
                self.offsets.push(self.len);
                let mut chunk = Vec::with_capacity(self.chunk_len.min(1024));
                chunk.push(value);
                self.chunks.push(Arc::new(chunk));
            }
        }
        self.len += 1;
    }

    /// Inserts an element at `index`, shifting later elements.
    ///
    /// # Panics
    /// If `index > len`.
    pub fn insert(&mut self, index: usize, value: T) {
        assert!(
            index <= self.len,
            "index {index} out of bounds ({})",
            self.len
        );
        if index == self.len {
            self.push(value);
            return;
        }
        let (k, j) = self.locate(index);
        let chunk = Arc::make_mut(&mut self.chunks[k]);
        chunk.insert(j, value);
        if chunk.len() > 2 * self.chunk_len {
            let tail = chunk.split_off(chunk.len() / 2);
            self.chunks.insert(k + 1, Arc::new(tail));
            self.offsets.insert(k + 1, 0);
        }
        self.len += 1;
        self.rebuild_offsets_from(k);
    }

    /// Removes and returns the element at `index`, shifting later elements.
    ///
    /// # Panics
    /// If `index >= len`.
    pub fn remove(&mut self, index: usize) -> T {
        assert!(
            index < self.len,
            "index {index} out of bounds ({})",
            self.len
        );
        let (k, j) = self.locate(index);
        let chunk = Arc::make_mut(&mut self.chunks[k]);
        let value = chunk.remove(j);
        if chunk.is_empty() {
            self.chunks.remove(k);
            self.offsets.remove(k);
        }
        self.len -= 1;
        self.rebuild_offsets_from(k.min(self.chunks.len()));
        value
    }

    /// Shortens the sequence to `new_len` elements. Does nothing if already shorter.
    pub fn truncate(&mut self, new_len: usize) {
        if new_len >= self.len {
            return;
        }
        if new_len == 0 {
            self.chunks.clear();
            self.offsets.clear();
            self.len = 0;
            return;
        }
        let (k, j) = self.locate(new_len);
        self.chunks.truncate(k + 1);
        self.offsets.truncate(k + 1);
        if j == 0 {
            self.chunks.pop();
            self.offsets.pop();
        } else {
            Arc::make_mut(&mut self.chunks[k]).truncate(j);
        }
        self.len = new_len;
    }

    /// Resizes to `new_len`, padding with `fill` if growing.
    pub fn resize(&mut self, new_len: usize, fill: T) {
        if new_len <= self.len {
            self.truncate(new_len);
        } else {
            for _ in self.len..new_len {
                self.push(fill.clone());
            }
        }
    }

    /// Returns a new sequence with the elements in `range`.
    ///
    /// Chunks that lie fully inside the range are shared, not copied.
    ///
    /// # Panics
    /// If the range is out of bounds or decreasing.
    pub fn slice(&self, range: Range<usize>) -> Self {
        assert!(
            range.start <= range.end && range.end <= self.len,
            "slice {range:?} out of bounds ({})",
            self.len
        );
        let mut out = Self::with_chunk_len(self.chunk_len);
        for (k, chunk) in self.chunks.iter().enumerate() {
            let start = self.offsets[k];
            let end = start + chunk.len();
            if end <= range.start || start >= range.end {
                continue;
            }
            if start >= range.start && end <= range.end {
                out.chunks.push(Arc::clone(chunk));
            } else {
                let a = range.start.max(start) - start;
                let b = range.end.min(end) - start;
                out.chunks.push(Arc::new(chunk[a..b].to_vec()));
            }
        }
        out.len = range.end - range.start;
        out.rebuild_offsets();
        out
    }

    /// Appends all elements of `other`, sharing its chunks.
    ///
    /// A chunk that fits into the last chunk is merged into it instead when that copies
    /// little or nothing shared (one of them is small, or both are owned only here). Without
    /// this, every row insert or delete in the middle ([`splice`](Self::splice)) left two
    /// more chunks behind, and after thousands of edits snapshots and edits slowed down.
    pub fn append(&mut self, other: Self) {
        let small = (self.chunk_len / 4).max(1);
        for chunk in other.chunks {
            if chunk.is_empty() {
                continue;
            }
            if let Some(last) = self.chunks.last_mut()
                && last.len() + chunk.len() <= self.chunk_len
                && (Arc::strong_count(last) == 1 || last.len() < small)
                && (Arc::strong_count(&chunk) == 1 || chunk.len() < small)
            {
                Arc::make_mut(last).extend_from_slice(&chunk);
                self.len += chunk.len();
                continue;
            }
            self.offsets.push(self.len);
            self.len += chunk.len();
            self.chunks.push(chunk);
        }
    }

    /// Replaces the elements in `range` with `replacement`.
    ///
    /// Untouched chunks before and after the range stay shared.
    ///
    /// # Panics
    /// If the range is out of bounds or decreasing.
    pub fn splice(&mut self, range: Range<usize>, replacement: Self) {
        let tail = self.slice(range.end..self.len);
        self.truncate(range.start);
        self.append(replacement);
        self.append(tail);
    }

    /// Iterates over all elements in order.
    pub fn iter(&self) -> impl Iterator<Item = &T> + '_ {
        self.chunks.iter().flat_map(|c| c.iter())
    }

    /// Iterates over the underlying chunks as slices.
    pub fn chunks(&self) -> impl Iterator<Item = &[T]> + '_ {
        self.chunks.iter().map(|c| c.as_slice())
    }

    /// Copies all elements into a contiguous vector.
    pub fn to_vec(&self) -> Vec<T> {
        let mut out = Vec::with_capacity(self.len);
        for c in &self.chunks {
            out.extend_from_slice(c);
        }
        out
    }

    /// Applies `f` to every element in place (copying shared chunks first).
    pub fn map_in_place(&mut self, mut f: impl FnMut(&mut T)) {
        for c in &mut self.chunks {
            Arc::make_mut(c).iter_mut().for_each(&mut f);
        }
    }

    /// Sets every element in `range` (clamped to the length) to `value` and returns how many
    /// changed. Chunks without a change are not copied.
    pub fn fill_range(&mut self, range: Range<usize>, value: T) -> usize
    where
        T: PartialEq,
    {
        let mut changed = 0;
        for (k, chunk) in self.chunks.iter_mut().enumerate() {
            let start = self.offsets[k];
            let (a, b) = (
                range.start.max(start) - start,
                range.end.min(start + chunk.len()).saturating_sub(start),
            );
            if a >= b {
                continue;
            }
            let n = chunk[a..b].iter().filter(|v| **v != value).count();
            if n > 0 {
                changed += n;
                Arc::make_mut(chunk)[a..b].fill(value.clone());
            }
        }
        changed
    }

    /// Number of chunks whose storage is shared with `other` (for memory accounting and tests).
    pub fn shared_chunks_with(&self, other: &Self) -> usize {
        self.chunks
            .iter()
            .filter(|a| other.chunks.iter().any(|b| Arc::ptr_eq(a, b)))
            .count()
    }

    /// Compares with `other` element by element and calls `differ(i)` for every index `i`
    /// where `eq` is false; stops and returns `false` as soon as `differ` does. Only the
    /// common prefix is compared (callers check the lengths).
    ///
    /// Storage shared with `other` at the same position is skipped without looking at it
    /// (`eq` must be reflexive), so comparing with a lightly edited clone costs only the
    /// edited chunks. Different chunking is handled; the elements are then compared.
    pub(crate) fn all_eq_by(
        &self,
        other: &Self,
        eq: impl Fn(&T, &T) -> bool,
        mut differ: impl FnMut(usize) -> bool,
    ) -> bool {
        let len = self.len.min(other.len);
        let (mut ka, mut ja, mut kb, mut jb, mut i) = (0, 0, 0, 0, 0);
        while i < len {
            let (ca, cb) = (&self.chunks[ka], &other.chunks[kb]);
            let n = (ca.len() - ja).min(cb.len() - jb);
            if !(ja == jb && Arc::ptr_eq(ca, cb)) {
                let pairs = ca[ja..ja + n].iter().zip(&cb[jb..jb + n]);
                for (d, (x, y)) in pairs.enumerate() {
                    if !eq(x, y) && !differ(i + d) {
                        return false;
                    }
                }
            }
            i += n;
            ja += n;
            jb += n;
            if ja == ca.len() {
                ka += 1;
                ja = 0;
            }
            if jb == cb.len() {
                kb += 1;
                jb = 0;
            }
        }
        true
    }

    /// Lets every chunk whose elements equal (by `eq`) the chunk at the same position in
    /// `other` share that chunk's storage. A recomputed sequence that changed in a few places
    /// then costs almost no memory next to `other` (e.g. in undo snapshots), and comparing the
    /// two skips the shared chunks. Only chunks whose boundaries line up are considered; the
    /// contents never change.
    pub fn share_equal_chunks(&mut self, other: &Self, eq: impl Fn(&T, &T) -> bool) {
        for (k, chunk) in self.chunks.iter_mut().enumerate() {
            let Some(theirs) = other.chunks.get(k) else {
                break;
            };
            if self.offsets[k] == other.offsets[k]
                && chunk.len() == theirs.len()
                && !Arc::ptr_eq(chunk, theirs)
                && chunk.iter().zip(theirs.iter()).all(|(a, b)| eq(a, b))
            {
                *chunk = Arc::clone(theirs);
            }
        }
    }

    fn locate(&self, index: usize) -> (usize, usize) {
        let k = self.offsets.partition_point(|&o| o <= index) - 1;
        (k, index - self.offsets[k])
    }

    fn rebuild_offsets(&mut self) {
        self.rebuild_offsets_from(0);
    }

    fn rebuild_offsets_from(&mut self, from: usize) {
        self.offsets.resize(self.chunks.len(), 0);
        let mut acc = if from == 0 {
            0
        } else {
            self.offsets[from - 1] + self.chunks[from - 1].len()
        };
        for k in from..self.chunks.len() {
            self.offsets[k] = acc;
            acc += self.chunks[k].len();
        }
        debug_assert_eq!(acc, self.len);
    }
}

impl<T: Clone + PartialEq> PartialEq for Chunked<T> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().eq(other.iter())
    }
}

impl<T: Clone> FromIterator<T> for Chunked<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Self::from_vec(iter.into_iter().collect())
    }
}

impl<T: Clone + Serialize> Serialize for Chunked<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

impl<'de, T: Clone + Deserialize<'de>> Deserialize<'de> for Chunked<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Vec::<T>::deserialize(deserializer).map(Self::from_vec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[derive(Debug, Clone)]
    enum Op {
        Push(i32),
        Insert(usize, i32),
        Remove(usize),
        Set(usize, i32),
        Truncate(usize),
        Splice(usize, usize, Vec<i32>),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            (
                any::<usize>(),
                any::<usize>(),
                prop::collection::vec(any::<i32>(), 0..12)
            )
                .prop_map(|(a, b, v)| Op::Splice(a, b, v)),
            any::<i32>().prop_map(Op::Push),
            (any::<usize>(), any::<i32>()).prop_map(|(i, v)| Op::Insert(i, v)),
            any::<usize>().prop_map(Op::Remove),
            (any::<usize>(), any::<i32>()).prop_map(|(i, v)| Op::Set(i, v)),
            any::<usize>().prop_map(Op::Truncate),
        ]
    }

    fn apply(c: &mut Chunked<i32>, m: &mut Vec<i32>, op: &Op) {
        match *op {
            Op::Push(v) => {
                c.push(v);
                m.push(v);
            }
            Op::Insert(i, v) => {
                let i = i % (m.len() + 1);
                c.insert(i, v);
                m.insert(i, v);
            }
            Op::Remove(i) if !m.is_empty() => {
                let i = i % m.len();
                assert_eq!(c.remove(i), m.remove(i));
            }
            Op::Set(i, v) if !m.is_empty() => {
                let i = i % m.len();
                c.set(i, v);
                m[i] = v;
            }
            Op::Truncate(n) if !m.is_empty() => {
                let n = n % (m.len() + 1);
                c.truncate(n);
                m.truncate(n);
            }
            Op::Splice(a, b, ref v) => {
                let (a, b) = (a % (m.len() + 1), b % (m.len() + 1));
                let (a, b) = (a.min(b), a.max(b));
                c.splice(a..b, Chunked::from_vec_with_chunk_len(v.clone(), 4));
                m.splice(a..b, v.iter().copied());
            }
            _ => {}
        }
    }

    proptest! {
        #[test]
        fn behaves_like_vec(init in prop::collection::vec(any::<i32>(), 0..40), ops in prop::collection::vec(op(), 0..200)) {
            let mut c = Chunked::from_vec_with_chunk_len(init.clone(), 4);
            let mut m = init;
            for o in &ops {
                apply(&mut c, &mut m, o);
                prop_assert_eq!(c.len(), m.len());
            }
            prop_assert_eq!(c.to_vec(), m.clone());
            for (i, v) in m.iter().enumerate() {
                prop_assert_eq!(c.get(i), Some(v));
            }
            prop_assert_eq!(c.get(m.len()), None);
        }

        #[test]
        fn clone_is_isolated(init in prop::collection::vec(any::<i32>(), 0..40), ops in prop::collection::vec(op(), 0..100)) {
            let original = Chunked::from_vec_with_chunk_len(init.clone(), 4);
            let mut copy = original.clone();
            let mut m = init.clone();
            for o in &ops {
                apply(&mut copy, &mut m, o);
            }
            prop_assert_eq!(original.to_vec(), init);
            prop_assert_eq!(copy.to_vec(), m);
        }

        #[test]
        fn slice_matches_vec(init in prop::collection::vec(any::<i32>(), 0..60), a in 0usize..61, b in 0usize..61) {
            let c = Chunked::from_vec_with_chunk_len(init.clone(), 7);
            let (a, b) = (a.min(init.len()), b.min(init.len()));
            let (a, b) = (a.min(b), a.max(b));
            prop_assert_eq!(c.slice(a..b).to_vec(), init[a..b].to_vec());
        }
    }

    #[test]
    fn mutation_copies_only_touched_chunk() {
        let original = Chunked::from_vec_with_chunk_len((0..100).collect::<Vec<i32>>(), 10);
        let mut copy = original.clone();
        assert_eq!(copy.shared_chunks_with(&original), 10);
        copy.set(55, -1);
        assert_eq!(copy.shared_chunks_with(&original), 9);
        assert_eq!(original.get(55), Some(&55));
    }

    #[test]
    fn slice_shares_inner_chunks() {
        let c = Chunked::from_vec_with_chunk_len((0..100).collect::<Vec<i32>>(), 10);
        let s = c.slice(5..95);
        assert_eq!(s.shared_chunks_with(&c), 8);
    }

    /// Thousands of single-element splices (row inserts and deletes) keep the number of
    /// chunks near `len / chunk_len` instead of adding two chunks per edit, while a snapshot
    /// taken before the edits keeps most chunks shared.
    #[test]
    fn many_splices_do_not_fragment() {
        let n = 10_000;
        let mut c = Chunked::from_vec_with_chunk_len((0..n).collect::<Vec<i64>>(), 100);
        let mut model: Vec<i64> = (0..n).collect();
        let mut state = 7u64;
        for k in 0..4000 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let at = (state >> 33) as usize % model.len();
            if k % 2 == 0 {
                c.splice(at..at, Chunked::filled(-1, 1));
                model.insert(at, -1);
            } else {
                c.splice(at..at + 1, Chunked::new());
                model.remove(at);
            }
        }
        assert_eq!(c.to_vec(), model);
        assert!(
            c.chunks().count() <= 2 * n as usize / 100 + 2,
            "{}",
            c.chunks().count()
        );

        let snapshot = c.clone();
        c.splice(5000..5000, Chunked::filled(-2, 1));
        let shared = c.shared_chunks_with(&snapshot);
        assert!(shared + 3 >= snapshot.chunks().count() / 2, "{shared}");
    }

    #[test]
    fn serde_roundtrip() {
        let c: Chunked<f64> = (0..10).map(f64::from).collect();
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(json, "[0.0,1.0,2.0,3.0,4.0,5.0,6.0,7.0,8.0,9.0]");
        assert_eq!(serde_json::from_str::<Chunked<f64>>(&json).unwrap(), c);
    }
}
