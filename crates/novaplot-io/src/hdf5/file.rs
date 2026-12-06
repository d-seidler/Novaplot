//! Low-level HDF5 structures: superblock, object headers, links, heaps and B-trees.
//!
//! Follows the "HDF5 File Format Specification Version 3.0" (The HDF Group). Checksums are
//! not verified. Every address and size is checked against the file length before use, and
//! B-trees, heaps and continuation chains are guarded against cycles.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};

/// Result with a plain error message.
pub(super) type R<T> = Result<T, String>;

/// The undefined address (all bits set).
pub(super) const UNDEF: u64 = u64::MAX;

/// HDF5 format signature.
pub(super) const SIGNATURE: &[u8] = b"\x89HDF\r\n\x1a\n";

/// Most messages read from one object header (continuations included).
const MAX_MESSAGES: usize = 65_536;
/// Deepest nesting of B-tree nodes and fractal heap indirect blocks.
const MAX_DEPTH: usize = 32;
/// Most records read from one B-tree or blocks from one fractal heap.
const MAX_RECORDS: usize = 1 << 22;

/// Little-endian unsigned integer of up to 8 bytes (longer slices: the low 8 bytes).
pub(super) fn le(b: &[u8]) -> u64 {
    b.iter()
        .take(8)
        .rev()
        .fold(0, |a, &x| (a << 8) | u64::from(x))
}

/// Number of bytes HDF5 uses to encode values up to `x` (`H5VM_limit_enc_size`).
fn enc_size(x: u64) -> usize {
    (63 - x.max(1).leading_zeros() as usize) / 8 + 1
}

/// `floor(log2(x))` for `x > 0`.
fn log2(x: u64) -> u64 {
    u64::from(63 - x.max(1).leading_zeros())
}

/// Bounds-checked reader over a byte slice.
#[derive(Clone, Copy)]
pub(super) struct Cur<'a> {
    /// The bytes.
    pub b: &'a [u8],
    /// Read position.
    pub pos: usize,
}

impl<'a> Cur<'a> {
    /// A reader at the start of `b`.
    pub fn new(b: &'a [u8]) -> Self {
        Cur { b, pos: 0 }
    }

    /// The next `n` bytes.
    pub fn bytes(&mut self, n: usize) -> R<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.b.len())
            .ok_or_else(|| "unexpected end of data".to_owned())?;
        let s = &self.b[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    /// Skips `n` bytes.
    pub fn skip(&mut self, n: usize) -> R<()> {
        self.bytes(n).map(drop)
    }

    /// One byte.
    pub fn u8(&mut self) -> R<u8> {
        Ok(self.bytes(1)?[0])
    }

    /// A little-endian `u16`.
    pub fn u16(&mut self) -> R<u16> {
        Ok(le(self.bytes(2)?) as u16)
    }

    /// A little-endian `u32`.
    pub fn u32(&mut self) -> R<u32> {
        Ok(le(self.bytes(4)?) as u32)
    }

    /// A little-endian unsigned integer of `n` bytes.
    pub fn uint(&mut self, n: usize) -> R<u64> {
        Ok(le(self.bytes(n)?))
    }

    /// Checks a 4-byte block signature.
    pub fn sig(&mut self, s: &[u8]) -> R<()> {
        if self.bytes(s.len())? == s {
            Ok(())
        } else {
            Err(format!(
                "missing {} signature",
                String::from_utf8_lossy(s).trim_matches('\0')
            ))
        }
    }

    /// Bytes left.
    pub fn remaining(&self) -> usize {
        self.b.len().saturating_sub(self.pos)
    }

    /// A null-terminated string.
    pub fn cstr(&mut self) -> R<String> {
        let rest = &self.b[self.pos.min(self.b.len())..];
        let n = rest
            .iter()
            .position(|&x| x == 0)
            .ok_or_else(|| "unterminated name".to_owned())?;
        let s = String::from_utf8_lossy(&rest[..n]).into_owned();
        self.pos += n + 1;
        Ok(s)
    }

    /// Skips padding to the next multiple of `a` bytes counted from `from` (at most to the end).
    pub fn align(&mut self, from: usize, a: usize) {
        let used = self.pos.saturating_sub(from) % a;
        if used != 0 {
            self.pos = (self.pos + a - used).min(self.b.len());
        }
    }
}

/// A header message of an object.
#[derive(Clone, Copy)]
pub(super) struct Msg<'a> {
    /// Message type.
    pub ty: u16,
    /// Message flags (bit 1: shared).
    pub flags: u8,
    /// Message body.
    pub data: &'a [u8],
}

/// A parsed fractal heap: its parameters and the direct blocks.
pub(super) struct FHeap {
    max_heap_bits: u16,
    start: u64,
    max_direct: u64,
    width: u64,
    filtered: bool,
    max_man: u32,
    /// `(heap offset, file address, size)` of every direct block.
    blocks: Vec<(u64, u64, u64)>,
}

impl FHeap {
    fn off_bytes(&self) -> usize {
        usize::from(self.max_heap_bits).div_ceil(8)
    }
}

/// An open HDF5 file.
pub(super) struct File<'a> {
    /// The whole file.
    pub b: &'a [u8],
    /// Position of the superblock; addresses are relative to it.
    pub base: usize,
    /// Size of offsets (addresses).
    pub so: usize,
    /// Size of lengths.
    pub sl: usize,
    /// Superblock version.
    pub version: u8,
    /// Address of the root group's object header.
    pub root: u64,
    gheaps: RefCell<HashMap<u64, HashMap<u64, &'a [u8]>>>,
}

/// Reads an address of `so` bytes (all bits set: [`UNDEF`]).
fn read_addr(c: &mut Cur, so: usize) -> R<u64> {
    let v = c.uint(so)?;
    let all = if so >= 8 {
        u64::MAX
    } else {
        (1u64 << (8 * so)) - 1
    };
    Ok(if v == all { UNDEF } else { v })
}

impl<'a> File<'a> {
    /// Parses the superblock.
    pub fn open(b: &'a [u8]) -> R<Self> {
        let base = std::iter::successors(Some(0usize), |&o| Some(if o == 0 { 512 } else { o * 2 }))
            .take_while(|&o| o + SIGNATURE.len() <= b.len())
            .find(|&o| &b[o..o + SIGNATURE.len()] == SIGNATURE)
            .ok_or_else(|| "no HDF5 signature".to_owned())?;
        let mut c = Cur {
            b,
            pos: base + SIGNATURE.len(),
        };
        let version = c.u8()?;
        let (so, sl, root);
        match version {
            0 | 1 => {
                c.skip(4)?;
                so = usize::from(c.u8()?);
                sl = usize::from(c.u8()?);
                c.skip(1 + 4 + 4)?;
                if version == 1 {
                    c.skip(4)?;
                }
                check_sizes(so, sl)?;
                // Base, free space, end of file and driver addresses, then the root group's
                // symbol table entry (link name offset, object header address, …).
                c.skip(5 * so)?;
                root = read_addr(&mut c, so)?;
            }
            2 | 3 => {
                so = usize::from(c.u8()?);
                sl = usize::from(c.u8()?);
                c.skip(1)?;
                check_sizes(so, sl)?;
                // Base, superblock extension and end of file addresses.
                c.skip(3 * so)?;
                root = read_addr(&mut c, so)?;
            }
            v => return Err(format!("superblock version {v} is not supported")),
        }
        Ok(File {
            b,
            base,
            so,
            sl,
            version,
            root,
            gheaps: RefCell::new(HashMap::new()),
        })
    }

    /// Reads an address.
    pub fn addr(&self, c: &mut Cur) -> R<u64> {
        read_addr(c, self.so)
    }

    /// Reads a length.
    pub fn len(&self, c: &mut Cur) -> R<u64> {
        c.uint(self.sl)
    }

    /// A reader at file address `addr`.
    pub fn at(&self, addr: u64) -> R<Cur<'a>> {
        if addr == UNDEF {
            return Err("undefined address".into());
        }
        let pos = usize::try_from(addr)
            .ok()
            .and_then(|a| a.checked_add(self.base))
            .filter(|&p| p < self.b.len())
            .ok_or_else(|| format!("address {addr} is beyond the end of the file"))?;
        Ok(Cur { b: self.b, pos })
    }

    /// The `n` bytes at file address `addr`.
    pub fn slice(&self, addr: u64, n: u64) -> R<&'a [u8]> {
        let n = usize::try_from(n).map_err(|_| "block is too large".to_owned())?;
        if n == 0 {
            return Ok(&[]);
        }
        self.at(addr)?
            .bytes(n)
            .map_err(|_| format!("block at {addr} extends beyond the end of the file"))
    }

    /// The header messages of the object at `addr` (version 1 or 2 object header, with
    /// continuation blocks; continuation messages themselves are not returned).
    pub fn object(&self, addr: u64) -> R<Vec<Msg<'a>>> {
        let mut c = self.at(addr)?;
        let v2 = c.b[c.pos..].starts_with(b"OHDR");
        let mut tracked = false;
        let mut queue = VecDeque::new();
        if v2 {
            c.skip(4)?;
            if c.u8()? != 2 {
                return Err("unknown object header version".into());
            }
            let flags = c.u8()?;
            if flags & 0x20 != 0 {
                c.skip(16)?;
            }
            if flags & 0x10 != 0 {
                c.skip(4)?;
            }
            tracked = flags & 0x04 != 0;
            let n = c.uint(1 << (flags & 3))?;
            let n = usize::try_from(n).map_err(|_| "object header is too large".to_owned())?;
            queue.push_back(c.bytes(n)?);
        } else {
            if c.u8()? != 1 {
                return Err(format!("no object header at address {addr}"));
            }
            c.skip(3 + 4)?;
            let size = c.u32()? as usize;
            c.skip(4)?;
            queue.push_back(c.bytes(size)?);
        }
        let hdr = match (v2, tracked) {
            (true, false) => 4,
            (true, true) => 6,
            (false, _) => 8,
        };
        let mut msgs = Vec::new();
        let mut seen = HashSet::new();
        while let Some(block) = queue.pop_front() {
            let mut m = Cur::new(block);
            while m.remaining() >= hdr {
                let (ty, size, flags) = if v2 {
                    let ty = u16::from(m.u8()?);
                    let size = m.u16()?;
                    let flags = m.u8()?;
                    if tracked {
                        m.skip(2)?;
                    }
                    (ty, size, flags)
                } else {
                    let ty = m.u16()?;
                    let size = m.u16()?;
                    let flags = m.u8()?;
                    m.skip(3)?;
                    (ty, size, flags)
                };
                let Ok(data) = m.bytes(usize::from(size)) else {
                    break;
                };
                if !v2 {
                    m.align(0, 8);
                }
                if ty == 0x10 {
                    let mut d = Cur::new(data);
                    let a = self.addr(&mut d)?;
                    let n = self.len(&mut d)?;
                    if seen.len() < 4096 && seen.insert(a) {
                        let blk = self.slice(a, n)?;
                        if v2 {
                            if blk.len() < 8 || !blk.starts_with(b"OCHK") {
                                return Err("missing OCHK signature".into());
                            }
                            queue.push_back(&blk[4..blk.len() - 4]);
                        } else {
                            queue.push_back(blk);
                        }
                    }
                } else {
                    msgs.push(Msg { ty, flags, data });
                    if msgs.len() > MAX_MESSAGES {
                        return Err("too many header messages".into());
                    }
                }
            }
        }
        Ok(msgs)
    }

    /// The address of the object header a shared message points to.
    pub fn shared_addr(&self, d: &[u8]) -> R<u64> {
        let mut c = Cur::new(d);
        let v = c.u8()?;
        let ty = c.u8()?;
        match v {
            1 => c.skip(6)?,
            2 => {}
            3 if ty == 2 => {}
            3 => return Err("messages in the shared message heap are not supported".into()),
            _ => return Err("unknown shared message version".into()),
        }
        self.addr(&mut c)
    }

    /// The body of `msg`, following a shared-message reference to another object header.
    pub fn body(&self, msg: &Msg<'a>) -> R<&'a [u8]> {
        if msg.flags & 0x02 == 0 {
            return Ok(msg.data);
        }
        let target = self.object(self.shared_addr(msg.data)?)?;
        target
            .iter()
            .find(|m| m.ty == msg.ty && m.flags & 0x02 == 0)
            .map(|m| m.data)
            .ok_or_else(|| "shared message not found".to_owned())
    }

    /// The hard links of a group: `(name, object header address)`. Symbol-table groups and
    /// dense groups are listed by name, compact groups in creation order. Soft and external
    /// links are not followed.
    pub fn links(&self, msgs: &[Msg<'a>]) -> R<Vec<(String, u64)>> {
        let mut out = Vec::new();
        for m in msgs {
            match m.ty {
                0x11 => {
                    let mut c = Cur::new(m.data);
                    let bt = self.addr(&mut c)?;
                    let heap = self.addr(&mut c)?;
                    self.symbol_table(bt, heap, &mut out)?;
                }
                0x06 => out.extend(self.link(m.data)?),
                0x02 => {
                    let mut c = Cur::new(m.data);
                    c.u8()?;
                    if c.u8()? & 1 != 0 {
                        c.skip(8)?;
                    }
                    let heap = self.addr(&mut c)?;
                    let names = self.addr(&mut c)?;
                    if heap != UNDEF && names != UNDEF {
                        let h = self.fheap(heap)?;
                        let mut dense = Vec::new();
                        for rec in self.btree2(names)? {
                            let id = rec.get(4..).ok_or_else(|| "short link record".to_owned())?;
                            dense.extend(self.link(self.fheap_object(&h, id)?)?);
                        }
                        dense.sort();
                        out.extend(dense);
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// A link message: `Some((name, address))` for a hard link.
    fn link(&self, d: &[u8]) -> R<Option<(String, u64)>> {
        let mut c = Cur::new(d);
        if c.u8()? != 1 {
            return Err("unknown link message version".into());
        }
        let flags = c.u8()?;
        let ty = if flags & 0x08 != 0 { c.u8()? } else { 0 };
        if flags & 0x04 != 0 {
            c.skip(8)?;
        }
        if flags & 0x10 != 0 {
            c.skip(1)?;
        }
        let n = c.uint(1 << (flags & 3))?;
        let n = usize::try_from(n).map_err(|_| "link name is too long".to_owned())?;
        let name = String::from_utf8_lossy(c.bytes(n)?).into_owned();
        if ty != 0 {
            return Ok(None);
        }
        Ok(Some((name, self.addr(&mut c)?)))
    }

    /// Lists a symbol-table group (version 1 B-tree of symbol nodes, names in a local heap).
    fn symbol_table(&self, btree: u64, heap: u64, out: &mut Vec<(String, u64)>) -> R<()> {
        let mut h = self.at(heap)?;
        h.sig(b"HEAP")?;
        h.skip(4)?;
        let size = self.len(&mut h)?;
        self.len(&mut h)?;
        let data = self.addr(&mut h)?;
        let names = self.slice(data, size)?;
        let mut nodes = Vec::new();
        self.btree1(btree, 0, 0, &mut |_, child| {
            nodes.push(child);
            Ok(())
        })?;
        for node in nodes {
            let mut c = self.at(node)?;
            c.sig(b"SNOD")?;
            c.skip(2)?;
            let n = c.u16()?;
            for _ in 0..n {
                let name_off = c.uint(self.so)?;
                let obj = self.addr(&mut c)?;
                c.skip(24)?;
                let pos = usize::try_from(name_off).unwrap_or(usize::MAX);
                let name = Cur { b: names, pos }.cstr()?;
                out.push((name, obj));
            }
            if out.len() > MAX_RECORDS {
                return Err("too many links".into());
            }
        }
        Ok(())
    }

    /// Visits the leaf entries of a version 1 B-tree of node type `ty` (0: group nodes,
    /// 1: raw data chunks of a dataset of rank `rank`): `f(key, child)`.
    pub fn btree1(
        &self,
        addr: u64,
        ty: u8,
        rank: usize,
        f: &mut dyn FnMut(&'a [u8], u64) -> R<()>,
    ) -> R<()> {
        let mut seen = HashSet::new();
        self.btree1_node(addr, ty, rank, f, &mut seen, 0)
    }

    fn btree1_node(
        &self,
        addr: u64,
        ty: u8,
        rank: usize,
        f: &mut dyn FnMut(&'a [u8], u64) -> R<()>,
        seen: &mut HashSet<u64>,
        depth: usize,
    ) -> R<()> {
        if depth > MAX_DEPTH || !seen.insert(addr) || seen.len() > MAX_RECORDS {
            return Err("B-tree is corrupt".into());
        }
        let mut c = self.at(addr)?;
        c.sig(b"TREE")?;
        if c.u8()? != ty {
            return Err("unexpected B-tree node type".into());
        }
        let level = c.u8()?;
        let n = c.u16()?;
        c.skip(2 * self.so)?;
        let ksize = if ty == 0 { self.sl } else { 8 + 8 * (rank + 1) };
        for _ in 0..n {
            let key = c.bytes(ksize)?;
            let child = self.addr(&mut c)?;
            if level > 0 {
                self.btree1_node(child, ty, rank, f, seen, depth + 1)?;
            } else {
                f(key, child)?;
            }
        }
        Ok(())
    }

    /// Parses a fractal heap header and finds its direct blocks.
    pub fn fheap(&self, addr: u64) -> R<FHeap> {
        let mut c = self.at(addr)?;
        c.sig(b"FRHP")?;
        c.skip(1 + 2)?;
        let filter_len = c.u16()?;
        c.skip(1)?;
        let max_man = c.u32()?;
        c.skip(self.sl + self.so + self.sl + self.so + 8 * self.sl)?;
        let width = u64::from(c.u16()?);
        let start = self.len(&mut c)?;
        let max_direct = self.len(&mut c)?;
        let max_heap_bits = c.u16()?;
        c.skip(2)?;
        let root = self.addr(&mut c)?;
        let rows = c.u16()?;
        if !width.is_power_of_two()
            || !start.is_power_of_two()
            || !max_direct.is_power_of_two()
            || max_direct < start
            || !(1..=64).contains(&max_heap_bits)
        {
            return Err("fractal heap header is corrupt".into());
        }
        let mut h = FHeap {
            max_heap_bits,
            start,
            max_direct,
            width,
            filtered: filter_len > 0,
            max_man,
            blocks: Vec::new(),
        };
        if root != UNDEF {
            if rows == 0 {
                let d = self.dblock(&h, root, start)?;
                h.blocks.push(d);
            } else {
                self.iblock(&mut h, root, u64::from(rows), 0)?;
            }
        }
        Ok(h)
    }

    /// `(heap offset, address, size)` of a fractal heap direct block.
    fn dblock(&self, h: &FHeap, addr: u64, size: u64) -> R<(u64, u64, u64)> {
        let mut c = self.at(addr)?;
        c.sig(b"FHDB")?;
        c.skip(1 + self.so)?;
        Ok((c.uint(h.off_bytes())?, addr, size))
    }

    /// Collects the direct blocks below a fractal heap indirect block with `rows` rows.
    fn iblock(&self, h: &mut FHeap, addr: u64, rows: u64, depth: usize) -> R<()> {
        if depth > MAX_DEPTH {
            return Err("fractal heap is corrupt".into());
        }
        let mut c = self.at(addr)?;
        c.sig(b"FHIB")?;
        c.skip(1 + self.so + h.off_bytes())?;
        let max_drows = log2(h.max_direct) - log2(h.start) + 2;
        for r in 0..rows {
            let row_size = if r == 0 {
                Some(h.start)
            } else {
                u32::try_from(r - 1)
                    .ok()
                    .and_then(|s| 1u64.checked_shl(s))
                    .and_then(|m| h.start.checked_mul(m))
            }
            .ok_or_else(|| "fractal heap is corrupt".to_owned())?;
            for _ in 0..h.width {
                let a = self.addr(&mut c)?;
                if r < max_drows {
                    if h.filtered {
                        c.skip(self.sl + 4)?;
                    }
                    if a != UNDEF {
                        let d = self.dblock(h, a, row_size)?;
                        h.blocks.push(d);
                    }
                } else if a != UNDEF {
                    let child_rows = (log2(row_size) + 1)
                        .checked_sub(log2(h.start.saturating_mul(h.width)))
                        .ok_or_else(|| "fractal heap is corrupt".to_owned())?;
                    self.iblock(h, a, child_rows, depth + 1)?;
                }
                if h.blocks.len() > MAX_RECORDS {
                    return Err("fractal heap is too large".into());
                }
            }
        }
        Ok(())
    }

    /// The object with heap ID `id` in fractal heap `h` (managed and tiny objects).
    pub fn fheap_object(&self, h: &FHeap, id: &'a [u8]) -> R<&'a [u8]> {
        let first = *id.first().ok_or_else(|| "empty heap ID".to_owned())?;
        match (first >> 4) & 3 {
            0 => {
                if h.filtered {
                    return Err("compressed fractal heaps are not supported".into());
                }
                let mut c = Cur::new(&id[1..]);
                let off = c.uint(h.off_bytes())?;
                let len = c.uint(enc_size(h.max_direct).min(enc_size(u64::from(h.max_man))))?;
                let &(bo, addr, _) = h
                    .blocks
                    .iter()
                    .find(|&&(bo, _, size)| off >= bo && off - bo < size)
                    .ok_or_else(|| "fractal heap object not found".to_owned())?;
                let at = addr
                    .checked_add(off - bo)
                    .ok_or_else(|| "fractal heap object not found".to_owned())?;
                self.slice(at, len)
            }
            2 => {
                let n = usize::from(first & 0x0F) + 1;
                id.get(1..1 + n)
                    .ok_or_else(|| "tiny heap object is truncated".to_owned())
            }
            _ => Err("huge objects in fractal heaps are not supported".into()),
        }
    }

    /// All records of a version 2 B-tree, in no particular order.
    pub fn btree2(&self, addr: u64) -> R<Vec<&'a [u8]>> {
        let mut c = self.at(addr)?;
        c.sig(b"BTHD")?;
        c.skip(2)?;
        let node_size = u64::from(c.u32()?);
        let rec = u64::from(c.u16()?);
        let depth = usize::from(c.u16()?);
        c.skip(2)?;
        let root = self.addr(&mut c)?;
        let root_n = u64::from(c.u16()?);
        if rec == 0 || depth > 16 || node_size < 16 + rec {
            return Err("version 2 B-tree header is corrupt".into());
        }
        // Maximum (cumulative) record counts per depth and their encoded sizes (H5B2__hdr_init).
        let leaf_max = (node_size - 10) / rec;
        let nrec_size = enc_size(leaf_max);
        let mut cum: Vec<(u64, usize)> = vec![(leaf_max, 0)];
        for d in 1..=depth {
            let ptr = (self.so + nrec_size + if d > 1 { cum[d - 1].1 } else { 0 }) as u64;
            let max = node_size.saturating_sub(10 + ptr) / (rec + ptr);
            let total = (max + 1).saturating_mul(cum[d - 1].0).saturating_add(max);
            cum.push((total, enc_size(total)));
        }
        let mut out = Vec::new();
        if root != UNDEF {
            let mut seen = HashSet::new();
            let p = Bt2 {
                rec: rec as usize,
                max_n: node_size / rec,
                nrec_size,
                cum: &cum,
            };
            self.btree2_node(&p, root, root_n, depth, &mut out, &mut seen)?;
        }
        Ok(out)
    }

    fn btree2_node(
        &self,
        p: &Bt2,
        addr: u64,
        n: u64,
        depth: usize,
        out: &mut Vec<&'a [u8]>,
        seen: &mut HashSet<u64>,
    ) -> R<()> {
        if n > p.max_n || !seen.insert(addr) || out.len() > MAX_RECORDS {
            return Err("version 2 B-tree is corrupt".into());
        }
        let mut c = self.at(addr)?;
        c.sig(if depth == 0 { b"BTLF" } else { b"BTIN" })?;
        c.skip(2)?;
        for _ in 0..n {
            out.push(c.bytes(p.rec)?);
        }
        if depth > 0 {
            for _ in 0..=n {
                let a = self.addr(&mut c)?;
                let cn = c.uint(p.nrec_size)?;
                if depth > 1 {
                    c.skip(p.cum[depth - 1].1)?;
                }
                self.btree2_node(p, a, cn, depth - 1, out, seen)?;
            }
        }
        Ok(())
    }

    /// Object `idx` of the global heap collection at `addr`.
    pub fn global(&self, addr: u64, idx: u64) -> R<&'a [u8]> {
        if !self.gheaps.borrow().contains_key(&addr) {
            let mut c = self.at(addr)?;
            let start = c.pos;
            c.sig(b"GCOL")?;
            c.skip(4)?;
            let size = usize::try_from(self.len(&mut c)?).unwrap_or(usize::MAX);
            let end = start.saturating_add(size).min(self.b.len());
            let mut c = Cur {
                b: &self.b[..end],
                pos: c.pos,
            };
            let mut objects = HashMap::new();
            while c.remaining() >= 8 + self.sl {
                let id = c.u16()?;
                c.skip(6)?;
                let n = usize::try_from(self.len(&mut c)?).unwrap_or(usize::MAX);
                if id == 0 {
                    break;
                }
                let Ok(data) = c.bytes(n) else {
                    break;
                };
                c.align(start, 8);
                objects.insert(u64::from(id), data);
            }
            self.gheaps.borrow_mut().insert(addr, objects);
        }
        self.gheaps
            .borrow()
            .get(&addr)
            .and_then(|m| m.get(&idx).copied())
            .ok_or_else(|| format!("global heap object {idx} not found"))
    }
}

/// Parameters of a version 2 B-tree walk.
struct Bt2<'c> {
    rec: usize,
    max_n: u64,
    nrec_size: usize,
    cum: &'c [(u64, usize)],
}

/// Checks the sizes of offsets and lengths from the superblock.
fn check_sizes(so: usize, sl: usize) -> R<()> {
    if (1..=8).contains(&so) && (1..=8).contains(&sl) {
        Ok(())
    } else {
        Err(format!(
            "unsupported sizes of offsets ({so}) and lengths ({sl})"
        ))
    }
}
