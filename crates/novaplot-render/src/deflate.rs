//! Small, fast zlib (RFC 1950/1951) encoder for PDF streams.
//!
//! Greedy LZ77 with short hash chains and one dynamic Huffman block per 64 Ki tokens. It
//! compresses typical PDF content streams several times faster than zlib level 6 at a
//! slightly lower ratio.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

const WINDOW: usize = 1 << 15;
const HASH_BITS: u32 = 15;
const MIN_MATCH: usize = 4;
const MAX_MATCH: usize = 258;
/// Candidates visited per position.
const MAX_CHAIN: usize = 6;
/// A match this long is taken without looking further.
const GOOD_MATCH: usize = 32;
const BLOCK_TOKENS: usize = 1 << 16;
const NONE: u32 = u32::MAX;

/// Compresses `data` into a zlib stream (FlateDecode).
pub(crate) fn zlib(data: &[u8]) -> Vec<u8> {
    let mut w = BitWriter {
        out: Vec::with_capacity(data.len() / 3 + 64),
        acc: 0,
        bits: 0,
    };
    // CMF: deflate, 32 KiB window; FLG: fastest level, check bits.
    w.out.extend_from_slice(&[0x78, 0x01]);
    let mut head = vec![NONE; 1 << HASH_BITS];
    let mut prev = vec![NONE; WINDOW];
    let mut tokens: Vec<(u16, u16)> = Vec::with_capacity(BLOCK_TOKENS.min(data.len() + 1));
    let mut i = 0;
    while i < data.len() {
        let (len, dist) = if i + MIN_MATCH <= data.len() {
            let h = hash(data, i);
            let found = longest_match(data, i, head[h], &prev);
            prev[i % WINDOW] = head[h];
            head[h] = i as u32;
            found
        } else {
            (0, 0)
        };
        if len >= MIN_MATCH {
            tokens.push((len as u16, dist as u16));
            for j in i + 1..(i + len).min(data.len().saturating_sub(MIN_MATCH - 1)) {
                let h = hash(data, j);
                prev[j % WINDOW] = head[h];
                head[h] = j as u32;
            }
            i += len;
        } else {
            tokens.push((u16::from(data[i]), 0));
            i += 1;
        }
        if tokens.len() == BLOCK_TOKENS {
            write_block(&mut w, &tokens, false);
            tokens.clear();
        }
    }
    write_block(&mut w, &tokens, true);
    w.flush();
    w.out.extend_from_slice(&adler32(data).to_be_bytes());
    w.out
}

fn hash(data: &[u8], i: usize) -> usize {
    let v = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
    (v.wrapping_mul(0x9E37_79B1) >> (32 - HASH_BITS)) as usize
}

/// Longest earlier match for position `i`, following the chain from `cand`.
fn longest_match(data: &[u8], i: usize, mut cand: u32, prev: &[u32]) -> (usize, usize) {
    let max = (data.len() - i).min(MAX_MATCH);
    let (mut best_len, mut best_dist) = (0, 0);
    for _ in 0..MAX_CHAIN {
        if cand == NONE {
            break;
        }
        let c = cand as usize;
        let dist = i - c;
        if dist > WINDOW - 1 || dist == 0 {
            break;
        }
        // Cheap reject: the byte that would extend the best match must agree.
        if best_len == 0 || data[c + best_len] == data[i + best_len] {
            let len = common_prefix(&data[c..c + max], &data[i..i + max]);
            if len > best_len {
                (best_len, best_dist) = (len, dist);
                if len >= GOOD_MATCH || len == max {
                    break;
                }
            }
        }
        let next = prev[c % WINDOW];
        // Chain entries are older positions; anything else is a stale slot.
        if next == NONE || next as usize >= c {
            break;
        }
        cand = next;
    }
    (best_len, best_dist)
}

fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    let mut n = 0;
    while n + 8 <= a.len() {
        let x = u64::from_le_bytes(a[n..n + 8].try_into().unwrap_or([0; 8]))
            ^ u64::from_le_bytes(b[n..n + 8].try_into().unwrap_or([0; 8]));
        if x != 0 {
            return n + (x.trailing_zeros() / 8) as usize;
        }
        n += 8;
    }
    while n < a.len() && a[n] == b[n] {
        n += 1;
    }
    n
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += u32::from(x);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// Length symbol (257..=285), extra bit count and extra value for a match length 3..=258.
fn length_code(len: usize) -> (usize, u32, u32) {
    if len == 258 {
        return (285, 0, 0);
    }
    let x = len - 3;
    if x < 8 {
        return (257 + x, 0, 0);
    }
    let nbits = usize::BITS - 1 - x.leading_zeros();
    let extra = nbits - 2;
    let code = 257 + 4 * (nbits as usize - 1) + ((x >> extra) & 3);
    let base = ((4 + ((code - 257) & 3)) << extra) + 3;
    (code, extra, (len - base) as u32)
}

/// Distance symbol (0..=29), extra bit count and extra value for a distance 1..=32768.
fn dist_code(dist: usize) -> (usize, u32, u32) {
    let x = dist - 1;
    if x < 4 {
        return (x, 0, 0);
    }
    let nbits = usize::BITS - 1 - x.leading_zeros();
    let extra = nbits - 1;
    let code = 2 * nbits as usize + ((x >> extra) & 1);
    let base = ((2 + (code & 1)) << extra) + 1;
    (code, extra, (dist - base) as u32)
}

fn write_block(w: &mut BitWriter, tokens: &[(u16, u16)], last: bool) {
    let mut lit_freq = [0u32; 286];
    let mut dist_freq = [0u32; 30];
    for &(v, d) in tokens {
        if d == 0 {
            lit_freq[v as usize] += 1;
        } else {
            lit_freq[length_code(v as usize).0] += 1;
            dist_freq[dist_code(d as usize).0] += 1;
        }
    }
    lit_freq[256] = 1;
    let lit_len = code_lengths(&lit_freq, 15);
    let dist_len = code_lengths(&dist_freq, 15);
    let lit_codes = canonical_codes(&lit_len);
    let dist_codes = canonical_codes(&dist_len);

    let hlit = 257.max(lit_len.iter().rposition(|&l| l > 0).map_or(0, |p| p + 1));
    let hdist = 1.max(dist_len.iter().rposition(|&l| l > 0).map_or(0, |p| p + 1));
    let mut all = lit_len[..hlit].to_vec();
    all.extend_from_slice(&dist_len[..hdist]);
    let rle = run_lengths(&all);
    let mut cl_freq = [0u32; 19];
    for &(sym, _) in &rle {
        cl_freq[sym as usize] += 1;
    }
    let cl_len = code_lengths(&cl_freq, 7);
    let cl_codes = canonical_codes(&cl_len);
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hclen = 4.max(
        ORDER
            .iter()
            .rposition(|&s| cl_len[s] > 0)
            .map_or(0, |p| p + 1),
    );

    w.put(u32::from(last), 1);
    w.put(2, 2);
    w.put((hlit - 257) as u32, 5);
    w.put((hdist - 1) as u32, 5);
    w.put((hclen - 4) as u32, 4);
    for &s in &ORDER[..hclen] {
        w.put(u32::from(cl_len[s]), 3);
    }
    for &(sym, extra) in &rle {
        let s = sym as usize;
        w.put(cl_codes[s], u32::from(cl_len[s]));
        match sym {
            16 => w.put(u32::from(extra), 2),
            17 => w.put(u32::from(extra), 3),
            18 => w.put(u32::from(extra), 7),
            _ => {}
        }
    }
    for &(v, d) in tokens {
        if d == 0 {
            let s = v as usize;
            w.put(lit_codes[s], u32::from(lit_len[s]));
        } else {
            let (code, extra, value) = length_code(v as usize);
            w.put(lit_codes[code], u32::from(lit_len[code]));
            w.put(value, extra);
            let (code, extra, value) = dist_code(d as usize);
            w.put(dist_codes[code], u32::from(dist_len[code]));
            w.put(value, extra);
        }
    }
    w.put(lit_codes[256], u32::from(lit_len[256]));
}

/// Code-length alphabet encoding of `lens`: (symbol, extra value) pairs.
fn run_lengths(lens: &[u8]) -> Vec<(u8, u8)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lens.len() {
        let v = lens[i];
        let run = lens[i..].iter().take_while(|&&l| l == v).count();
        let mut left = run;
        if v == 0 {
            while left >= 11 {
                let n = left.min(138);
                out.push((18, (n - 11) as u8));
                left -= n;
            }
            if left >= 3 {
                out.push((17, (left - 3) as u8));
                left = 0;
            }
        } else {
            out.push((v, 0));
            left -= 1;
            while left >= 3 {
                let n = left.min(6);
                out.push((16, (n - 3) as u8));
                left -= n;
            }
        }
        out.extend(std::iter::repeat_n((v, 0), left));
        i += run;
    }
    out
}

/// Huffman code lengths of at most `limit` bits; at least two symbols get a code so that
/// the code is complete.
fn code_lengths(freq: &[u32], limit: u8) -> Vec<u8> {
    let mut f: Vec<u64> = freq.iter().map(|&x| u64::from(x)).collect();
    let mut used = f.iter().filter(|&&x| x > 0).count();
    for slot in f.iter_mut() {
        if used >= 2 {
            break;
        }
        if *slot == 0 {
            *slot = 1;
            used += 1;
        }
    }
    loop {
        let syms: Vec<usize> = (0..f.len()).filter(|&i| f[i] > 0).collect();
        let n = syms.len();
        let mut parent = vec![0usize; 2 * n - 1];
        let mut heap: BinaryHeap<Reverse<(u64, usize)>> = syms
            .iter()
            .enumerate()
            .map(|(k, &s)| Reverse((f[s], k)))
            .collect();
        let mut next = n;
        while heap.len() > 1 {
            let (Some(Reverse((wa, a))), Some(Reverse((wb, b)))) = (heap.pop(), heap.pop()) else {
                break;
            };
            parent[a] = next;
            parent[b] = next;
            heap.push(Reverse((wa + wb, next)));
            next += 1;
        }
        let root = next - 1;
        let mut depth = vec![0u8; next];
        for k in (0..root).rev() {
            depth[k] = depth[parent[k]] + 1;
        }
        if depth[..n].iter().all(|&d| d <= limit) {
            let mut lens = vec![0u8; f.len()];
            for (k, &s) in syms.iter().enumerate() {
                lens[s] = depth[k];
            }
            return lens;
        }
        // Flatten the distribution and retry.
        for x in f.iter_mut().filter(|x| **x > 0) {
            *x = x.div_ceil(2);
        }
    }
}

/// Canonical codes for `lens`, bit-reversed for LSB-first output.
fn canonical_codes(lens: &[u8]) -> Vec<u32> {
    let mut count = [0u32; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut next = [0u32; 16];
    let mut code = 0;
    for bits in 1..16 {
        code = (code + count[bits - 1]) << 1;
        next[bits] = code;
    }
    lens.iter()
        .map(|&l| {
            if l == 0 {
                return 0;
            }
            let c = next[l as usize];
            next[l as usize] += 1;
            c.reverse_bits() >> (32 - u32::from(l))
        })
        .collect()
}

struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    bits: u32,
}

impl BitWriter {
    /// Appends the low `n` bits of `v` (n ≤ 16), least significant first.
    #[inline]
    fn put(&mut self, v: u32, n: u32) {
        self.acc |= u64::from(v) << self.bits;
        self.bits += n;
        if self.bits >= 32 {
            self.out.extend_from_slice(&(self.acc as u32).to_le_bytes());
            self.acc >>= 32;
            self.bits -= 32;
        }
    }

    fn flush(&mut self) {
        while self.bits > 0 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.bits = self.bits.saturating_sub(8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_and_distance_codes_match_rfc1951() {
        assert_eq!(length_code(3), (257, 0, 0));
        assert_eq!(length_code(10), (264, 0, 0));
        assert_eq!(length_code(12), (265, 1, 1));
        assert_eq!(length_code(13), (266, 1, 0));
        assert_eq!(length_code(227), (284, 5, 0));
        assert_eq!(length_code(257), (284, 5, 30));
        assert_eq!(length_code(258), (285, 0, 0));
        assert_eq!(dist_code(1), (0, 0, 0));
        assert_eq!(dist_code(4), (3, 0, 0));
        assert_eq!(dist_code(6), (4, 1, 1));
        assert_eq!(dist_code(7), (5, 1, 0));
        assert_eq!(dist_code(24577), (29, 13, 0));
        assert_eq!(dist_code(32768), (29, 13, 8191));
    }

    fn inflate(z: &[u8]) -> Vec<u8> {
        let mut dict = lopdf::Dictionary::new();
        dict.set("Filter", lopdf::Object::Name(b"FlateDecode".to_vec()));
        lopdf::Stream::new(dict, z.to_vec())
            .decompressed_content()
            .expect("valid zlib stream")
    }

    #[test]
    fn round_trips() {
        let mut seed = 1u64;
        let mut random = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as u8
        };
        let noise: Vec<u8> = (0..200_000).map(|_| random()).collect();
        let mut content = Vec::new();
        for i in 0..150_000u64 {
            content.extend_from_slice(
                format!("{} {} l\n", i * 3 % 43_200, i * 7919 % 28_800).as_bytes(),
            );
        }
        let cases: Vec<Vec<u8>> = vec![
            Vec::new(),
            b"a".to_vec(),
            b"abcd".to_vec(),
            vec![0; 300_000],
            b"abc".repeat(100_000),
            noise,
            content,
        ];
        for data in cases {
            let z = zlib(&data);
            assert_eq!(&z[..2], &[0x78, 0x01]);
            assert_eq!(inflate(&z), data, "length {}", data.len());
        }
    }

    #[test]
    fn adler32_reference() {
        // Known value from RFC 1950 implementations.
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(b""), 1);
    }

    #[test]
    fn code_lengths_respect_limit_and_kraft() {
        // Fibonacci frequencies force a deep tree.
        let mut freq = vec![1u32, 1];
        while freq.len() < 30 {
            let n = freq.len();
            freq.push(freq[n - 1] + freq[n - 2]);
        }
        let lens = code_lengths(&freq, 15);
        assert!(lens.iter().all(|&l| (1..=15).contains(&l)));
        let kraft: f64 = lens.iter().map(|&l| 0.5f64.powi(i32::from(l))).sum();
        assert!((kraft - 1.0).abs() < 1e-12, "complete code, sum {kraft}");
        assert_eq!(code_lengths(&[0, 0, 5], 7), vec![1, 0, 1]);
        assert_eq!(code_lengths(&[0, 0, 0], 7), vec![1, 1, 0]);
    }
}
