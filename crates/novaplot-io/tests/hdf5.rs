//! HDF5 reader tests. The fixtures are written by a minimal HDF5 writer below, following
//! the "HDF5 File Format Specification Version 3.0": superblock version 0 with symbol-table
//! groups and contiguous / compact datasets, superblock versions 2 and 3 with link messages,
//! dense link storage and chunked datasets (version 1 B-tree, single chunk, implicit and
//! fixed array indices; deflate and shuffle filters), and a MAT v7.3 file.

use std::io::Write;

use novaplot_data::{Column, Value};
mod common;

use novaplot_io::Imported;
use novaplot_io::hdf5::read_hdf5_bytes;
use novaplot_io::matfile::read_mat_bytes;
use novaplot_io::netcdf::read_netcdf_bytes;

const UNDEF: u64 = u64::MAX;
const SIG: &[u8] = b"\x89HDF\r\n\x1a\n";

// ---------------------------------------------------------------------------------------
// Minimal writer
// ---------------------------------------------------------------------------------------

/// Byte builder.
#[derive(Default)]
struct B(Vec<u8>);

impl B {
    fn u8(mut self, x: u8) -> Self {
        self.0.push(x);
        self
    }
    fn u16(mut self, x: u16) -> Self {
        self.0.extend(x.to_le_bytes());
        self
    }
    fn u32(mut self, x: u32) -> Self {
        self.0.extend(x.to_le_bytes());
        self
    }
    fn u64(mut self, x: u64) -> Self {
        self.0.extend(x.to_le_bytes());
        self
    }
    fn bytes(mut self, x: &[u8]) -> Self {
        self.0.extend_from_slice(x);
        self
    }
    fn pad8(mut self) -> Self {
        while !self.0.len().is_multiple_of(8) {
            self.0.push(0);
        }
        self
    }
    fn done(self) -> Vec<u8> {
        self.0
    }
}

fn b() -> B {
    B::default()
}

/// A file under construction: blocks are appended, the superblock is written last.
struct W {
    b: Vec<u8>,
    base: usize,
    version: u8,
}

impl W {
    fn new(version: u8, user_block: &[u8]) -> Self {
        let base = if user_block.is_empty() { 0 } else { 512 };
        let mut b = user_block.to_vec();
        b.resize(base, 0);
        let sb = if version < 2 { 96 } else { 48 };
        b.resize(base + sb, 0);
        W { b, base, version }
    }

    /// Appends a block (8-byte aligned) and returns its address.
    fn put(&mut self, data: &[u8]) -> u64 {
        while !(self.b.len() - self.base).is_multiple_of(8) {
            self.b.push(0);
        }
        let a = (self.b.len() - self.base) as u64;
        self.b.extend_from_slice(data);
        a
    }

    fn finish(mut self, root: u64) -> Vec<u8> {
        let eof = (self.b.len() - self.base) as u64;
        let sb = if self.version < 2 {
            b().bytes(SIG)
                .bytes(&[0, 0, 0, 0, 0, 8, 8, 0])
                .u16(4)
                .u16(16)
                .u32(0)
                .u64(0)
                .u64(UNDEF)
                .u64(eof)
                .u64(UNDEF)
                .u64(0)
                .u64(root)
                .u32(1)
                .u32(0)
                .bytes(&[0; 16])
                .done()
        } else {
            b().bytes(SIG)
                .u8(self.version)
                .u8(8)
                .u8(8)
                .u8(0)
                .u64(0)
                .u64(UNDEF)
                .u64(eof)
                .u64(root)
                .u32(0)
                .done()
        };
        self.b[self.base..self.base + sb.len()].copy_from_slice(&sb);
        self.b
    }

    /// An object header (version 1 for superblock 0, else 2); messages from `cont` on go
    /// into a continuation block.
    fn object(&mut self, msgs: &[(u16, Vec<u8>)], cont: Option<usize>) -> u64 {
        let v1 = self.version < 2;
        let enc = |ms: &[(u16, Vec<u8>)]| {
            let mut out = b();
            for (t, d) in ms {
                if v1 {
                    let d = B(d.clone()).pad8().done();
                    out = out.u16(*t).u16(d.len() as u16).u32(0).bytes(&d);
                } else {
                    out = out.u8(*t as u8).u16(d.len() as u16).u8(0).bytes(d);
                }
            }
            out.done()
        };
        let split = cont.unwrap_or(msgs.len()).min(msgs.len());
        let mut head = msgs[..split].to_vec();
        if split < msgs.len() {
            let tail = enc(&msgs[split..]);
            let blk = if v1 {
                tail
            } else {
                b().bytes(b"OCHK").bytes(&tail).u32(0).done()
            };
            let a = self.put(&blk);
            head.push((0x10, b().u64(a).u64(blk.len() as u64).done()));
        }
        let body = enc(&head);
        let hdr = if v1 {
            b().u8(1)
                .u8(0)
                .u16(head.len() as u16)
                .u32(1)
                .u32(body.len() as u32)
                .u32(0)
                .bytes(&body)
                .done()
        } else {
            b().bytes(b"OHDR")
                .u8(2)
                .u8(0x02)
                .u32(body.len() as u32)
                .bytes(&body)
                .u32(0)
                .done()
        };
        self.put(&hdr)
    }

    /// A dataset object.
    fn dataset(
        &mut self,
        dt: Vec<u8>,
        dims: &[u64],
        layout: Vec<u8>,
        extra: Vec<(u16, Vec<u8>)>,
        cont: Option<usize>,
    ) -> u64 {
        let mut msgs = vec![(1, self.space(dims)), (3, dt), (8, layout)];
        msgs.extend(extra);
        self.object(&msgs, cont)
    }

    fn space(&self, dims: &[u64]) -> Vec<u8> {
        let n = dims.len() as u8;
        let mut s = if self.version < 2 {
            b().u8(1).u8(n).u8(0).u8(0).u32(0)
        } else {
            b().u8(2).u8(n).u8(0).u8(u8::from(n > 0))
        };
        for &d in dims {
            s = s.u64(d);
        }
        s.done()
    }

    /// Attribute message (version 1 for superblock 0, else 3).
    fn attr(&self, name: &str, dt: Vec<u8>, dims: &[u64], data: &[u8]) -> (u16, Vec<u8>) {
        let sp = self.space(dims);
        let nlen = name.len() as u16 + 1;
        let m = if self.version < 2 {
            b().u8(1)
                .u8(0)
                .u16(nlen)
                .u16(dt.len() as u16)
                .u16(sp.len() as u16)
                .bytes(name.as_bytes())
                .u8(0)
                .pad8()
                .bytes(&dt)
                .pad8()
                .bytes(&sp)
                .pad8()
                .bytes(data)
                .done()
        } else {
            b().u8(3)
                .u8(0)
                .u16(nlen)
                .u16(dt.len() as u16)
                .u16(sp.len() as u16)
                .u8(0)
                .bytes(name.as_bytes())
                .u8(0)
                .bytes(&dt)
                .bytes(&sp)
                .bytes(data)
                .done()
        };
        (0x0C, m)
    }

    /// A scalar fixed-length string attribute.
    fn str_attr(&self, name: &str, value: &str) -> (u16, Vec<u8>) {
        self.attr(name, t_str(value.len() as u32), &[], value.as_bytes())
    }

    /// Contiguous layout of `data`.
    fn contiguous(&mut self, data: &[u8]) -> Vec<u8> {
        let a = self.put(data);
        b().u8(3).u8(1).u64(a).u64(data.len() as u64).done()
    }

    /// A global heap collection; object `i` gets index `i + 1`.
    fn gheap(&mut self, objects: &[Vec<u8>]) -> u64 {
        let mut body = b();
        for (i, o) in objects.iter().enumerate() {
            body = body
                .u16(i as u16 + 1)
                .u16(1)
                .u32(0)
                .u64(o.len() as u64)
                .bytes(o)
                .pad8();
        }
        let body = body.u16(0).u16(0).u32(0).u64(16).bytes(&[0; 16]).done();
        let blk = b()
            .bytes(b"GCOL")
            .u8(1)
            .bytes(&[0; 3])
            .u64(16 + body.len() as u64)
            .bytes(&body)
            .done();
        self.put(&blk)
    }

    /// Version 3 chunked layout with a version 1 B-tree over `chunks`
    /// (`(offset, stored bytes, filter mask)`).
    fn chunked(
        &mut self,
        dims: &[u64],
        cdims: &[u64],
        es: u32,
        chunks: &[(Vec<u64>, Vec<u8>, u32)],
    ) -> Vec<u8> {
        let addrs: Vec<u64> = chunks.iter().map(|(_, d, _)| self.put(d)).collect();
        let mut node = b()
            .bytes(b"TREE")
            .u8(1)
            .u8(0)
            .u16(chunks.len() as u16)
            .u64(UNDEF)
            .u64(UNDEF);
        for ((off, d, mask), a) in chunks.iter().zip(&addrs) {
            node = node.u32(d.len() as u32).u32(*mask);
            for &o in off {
                node = node.u64(o);
            }
            node = node.u64(0).u64(*a);
        }
        node = node.u32(0).u32(0);
        for &d in dims {
            node = node.u64(d);
        }
        let node = node.u64(0).done();
        let bt = self.put(&node);
        let mut l = b().u8(3).u8(2).u8(dims.len() as u8 + 1).u64(bt);
        for &c in cdims {
            l = l.u32(c as u32);
        }
        l.u32(es).done()
    }

    /// Symbol-table group (superblock 0) with `entries` sorted by name.
    fn stab_group(&mut self, entries: &[(&str, u64)], extra: Vec<(u16, Vec<u8>)>) -> u64 {
        let mut heap = b().u64(0);
        let mut offs = Vec::new();
        for (name, _) in entries {
            offs.push(heap.0.len() as u64);
            heap = heap.bytes(name.as_bytes()).u8(0).pad8();
        }
        let heap = heap.done();
        let data = self.put(&heap);
        let hdr = b()
            .bytes(b"HEAP")
            .u8(0)
            .bytes(&[0; 3])
            .u64(heap.len() as u64)
            .u64(UNDEF)
            .u64(data)
            .done();
        let heap_addr = self.put(&hdr);
        let mut snod = b().bytes(b"SNOD").u8(1).u8(0).u16(entries.len() as u16);
        for ((_, a), off) in entries.iter().zip(&offs) {
            snod = snod.u64(*off).u64(*a).u32(0).u32(0).bytes(&[0; 16]);
        }
        let snod = snod.done();
        let snod_addr = self.put(&snod);
        let tree = b()
            .bytes(b"TREE")
            .u8(0)
            .u8(0)
            .u16(1)
            .u64(UNDEF)
            .u64(UNDEF)
            .u64(0)
            .u64(snod_addr)
            .u64(*offs.last().unwrap_or(&0))
            .done();
        let tree_addr = self.put(&tree);
        let mut msgs = vec![(0x11, b().u64(tree_addr).u64(heap_addr).done())];
        msgs.extend(extra);
        self.object(&msgs, None)
    }

    /// Group with link messages (superblock 2/3).
    fn link_group(&mut self, entries: &[(&str, u64)], extra: Vec<(u16, Vec<u8>)>) -> u64 {
        let mut msgs: Vec<(u16, Vec<u8>)> = entries.iter().map(|(n, a)| (6, link(n, *a))).collect();
        msgs.extend(extra);
        self.object(&msgs, None)
    }

    /// Group with dense link storage: fractal heap (root direct block) and v2 B-tree.
    fn dense_group(&mut self, entries: &[(&str, u64)]) -> u64 {
        let mut block = b().bytes(b"FHDB").u8(0).u64(0).u32(0);
        let mut ids = Vec::new();
        for (n, a) in entries {
            let l = link(n, *a);
            let off = block.0.len() as u32;
            ids.push(b().u8(0).u32(off).u16(l.len() as u16).done());
            block = block.bytes(&l);
        }
        let mut block = block.done();
        block.resize(512, 0);
        let dblock = self.put(&block);
        let heap = b()
            .bytes(b"FRHP")
            .u8(0)
            .u16(7)
            .u16(0)
            .u8(0)
            .u32(4096)
            .u64(0)
            .u64(UNDEF)
            .u64(0)
            .u64(UNDEF)
            .bytes(&[0; 64])
            .u16(4)
            .u64(512)
            .u64(65536)
            .u16(32)
            .u16(1)
            .u64(dblock)
            .u16(0)
            .u32(0)
            .done();
        let heap = self.put(&heap);
        let mut leaf = b().bytes(b"BTLF").u8(0).u8(5);
        for id in &ids {
            leaf = leaf.u32(0).bytes(id);
        }
        let leaf = self.put(&leaf.u32(0).done());
        let hdr = b()
            .bytes(b"BTHD")
            .u8(0)
            .u8(5)
            .u32(512)
            .u16(11)
            .u16(0)
            .u8(100)
            .u8(40)
            .u64(leaf)
            .u16(entries.len() as u16)
            .u64(entries.len() as u64)
            .u32(0)
            .done();
        let bt = self.put(&hdr);
        self.object(&[(2, b().u8(0).u8(0).u64(heap).u64(bt).done())], None)
    }
}

fn link(name: &str, addr: u64) -> Vec<u8> {
    b().u8(1)
        .u8(0)
        .u8(name.len() as u8)
        .bytes(name.as_bytes())
        .u64(addr)
        .done()
}

fn t_int(size: u32, signed: bool, be: bool) -> Vec<u8> {
    b().u8(0x10)
        .u8(u8::from(be) | if signed { 0x08 } else { 0 })
        .u16(0)
        .u32(size)
        .u16(0)
        .u16(size as u16 * 8)
        .done()
}

fn t_float(size: u32, be: bool) -> Vec<u8> {
    let (e, m, bias) = if size == 4 {
        (8, 23, 127)
    } else {
        (11, 52, 1023)
    };
    b().u8(0x11)
        .u8(u8::from(be) | 0x20)
        .u8(size as u8 * 8 - 1)
        .u8(0)
        .u32(size)
        .u16(0)
        .u16(size as u16 * 8)
        .u8(m)
        .u8(e)
        .u8(0)
        .u8(m)
        .u32(bias)
        .done()
}

fn t_str(size: u32) -> Vec<u8> {
    b().u8(0x13).u16(0).u8(0).u32(size).done()
}

fn t_vstr() -> Vec<u8> {
    b().u8(0x19)
        .u8(1)
        .u16(0)
        .u32(16)
        .bytes(&t_int(1, false, false))
        .done()
}

fn t_vref() -> Vec<u8> {
    let r = b().u8(0x17).u16(0).u8(0).u32(8).done();
    b().u8(0x19).u16(0).u8(0).u32(16).bytes(&r).done()
}

/// Version 1 enum over int16 (names padded to 8 bytes).
fn t_enum(names: &[(&str, i16)]) -> Vec<u8> {
    let mut t = b()
        .u8(0x18)
        .u16(names.len() as u16)
        .u8(0)
        .u32(2)
        .bytes(&t_int(2, true, false));
    for (n, _) in names {
        t = B(t.bytes(n.as_bytes()).u8(0).done()).pad8();
    }
    for (_, v) in names {
        t = t.bytes(&v.to_le_bytes());
    }
    t.done()
}

/// Compound type, version 1 (padded names, 28 bytes of array fields) or 3.
fn t_compound(version: u8, size: u32, members: &[(&str, u32, Vec<u8>)]) -> Vec<u8> {
    let mut t = b()
        .u8(0x06 | (version << 4))
        .u16(members.len() as u16)
        .u8(0)
        .u32(size);
    for (n, off, dt) in members {
        if version == 1 {
            let mut name = b().bytes(n.as_bytes()).u8(0).pad8().done();
            t = t
                .bytes(&std::mem::take(&mut name))
                .u32(*off)
                .bytes(&[0; 28])
                .bytes(dt);
        } else {
            t = t.bytes(n.as_bytes()).u8(0).u8(*off as u8).bytes(dt);
        }
    }
    t.done()
}

/// A variable-length element pointing at object `idx` of heap `heap`.
fn vlen(len: u32, heap: u64, idx: u32) -> Vec<u8> {
    b().u32(len).u64(heap).u32(idx).done()
}

fn f64s(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn deflate(d: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(d).unwrap();
    e.finish().unwrap()
}

fn shuffle(d: &[u8], es: usize) -> Vec<u8> {
    let n = d.len() / es;
    let mut out = vec![0; d.len()];
    for i in 0..n {
        for k in 0..es {
            out[k * n + i] = d[i * es + k];
        }
    }
    out
}

/// Filter pipeline message, version 2.
fn pipeline(filters: &[(u16, &[u32])]) -> (u16, Vec<u8>) {
    let mut p = b().u8(2).u8(filters.len() as u8);
    for (id, vals) in filters {
        p = p.u16(*id).u16(0).u16(vals.len() as u16);
        for &v in *vals {
            p = p.u32(v);
        }
    }
    (0x0B, p.done())
}

/// Fill value message, version 3.
fn fill(value: &[u8]) -> (u16, Vec<u8>) {
    (
        5,
        b().u8(3)
            .u8(0x22)
            .u32(value.len() as u32)
            .bytes(value)
            .done(),
    )
}

// ---------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------

/// Superblock 0: symbol-table groups, contiguous and compact datasets of every datatype.
fn fixture_v0() -> Vec<u8> {
    let mut w = W::new(0, &[]);
    let heap = w.gheap(&[
        b"alpha".to_vec(),
        "δ".as_bytes().to_vec(),
        b"gamma".to_vec(),
        b"test".to_vec(),
    ]);

    let comp_t = t_compound(
        1,
        16,
        &[
            ("a", 0, t_float(8, false)),
            ("b", 8, t_int(4, true, false)),
            ("s", 12, t_str(4)),
        ],
    );
    let mut comp = Vec::new();
    for (k, s) in ["w", "xx", "yyy", "zzzz"].iter().enumerate() {
        comp.extend((k as f64 + 0.5).to_le_bytes());
        comp.extend((-(k as i32) - 1).to_le_bytes());
        let mut s = s.as_bytes().to_vec();
        s.resize(4, 0);
        comp.extend(s);
    }
    let l = w.contiguous(&comp);
    let comp = w.dataset(comp_t, &[4], l, vec![], None);

    let l = w.contiguous(&[0, 0, 1, 0, 1, 0, 0, 0]);
    let en = w.dataset(t_enum(&[("A", 0), ("B", 1)]), &[4], l, vec![], None);

    let d: Vec<u8> = [1.5f32, -2.25, 3.0, 1e-3]
        .iter()
        .flat_map(|x| x.to_be_bytes())
        .collect();
    let l = w.contiguous(&d);
    let f32be = w.dataset(t_float(4, true), &[4], l, vec![], None);

    let d: Vec<u8> = [-100_000i32, 2, 3, 4]
        .iter()
        .flat_map(|x| x.to_be_bytes())
        .collect();
    let l = w.contiguous(&d);
    let i32be = w.dataset(t_int(4, true, true), &[4], l, vec![], None);

    let d: Vec<u8> = [-(1i64 << 40), 0, 1, i64::MAX]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let l = w.contiguous(&d);
    let i64_ = w.dataset(t_int(8, true, false), &[4], l, vec![], None);

    let l = w.contiguous(&[0xFF, 2, 0x80, 0x7F]);
    let i8_ = w.dataset(t_int(1, true, false), &[4], l, vec![], None);

    let l = w.contiguous(b"ab\0\0\0cde\0\0f\0\0\0\0ghijk");
    let names = w.dataset(t_str(5), &[4], l, vec![], None);

    let units = w.str_attr("units", "V");
    let l = w.contiguous(&42f64.to_le_bytes());
    let scalar = w.dataset(t_float(8, false), &[], l, vec![units], None);

    let d: Vec<u8> = [0u16, 1, 65535, 256]
        .iter()
        .flat_map(|x| x.to_be_bytes())
        .collect();
    let l = w.contiguous(&d);
    let u16be = w.dataset(t_int(2, false, true), &[4], l, vec![], None);

    let d: Vec<u8> = [0u64, 1, 2, u64::MAX]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let l = w.contiguous(&d);
    let u64_ = w.dataset(t_int(8, false, false), &[4], l, vec![], None);

    let l = w.contiguous(&[0, 1, 254, 255]);
    let u8_ = w.dataset(t_int(1, false, false), &[4], l, vec![], None);

    let d = [
        vlen(5, heap, 1),
        vlen(0, 0, 0),
        vlen(5, heap, 3),
        vlen(2, heap, 2),
    ]
    .concat();
    let l = w.contiguous(&d);
    let vstr = w.dataset(t_vstr(), &[4], l, vec![], None);

    // x: attributes, with part of its header in a continuation block.
    let attrs = vec![
        w.str_attr("units", "s"),
        w.str_attr("long_name", "Time"),
        w.attr("gain", t_float(8, false), &[], &2.5f64.to_le_bytes()),
    ];
    let l = w.contiguous(&f64s(&[0.0, 1.0, 2.0, 3.0]));
    let x = w.dataset(t_float(8, false), &[4], l, attrs, Some(2));

    // Subgroup: a 3 × 2 matrix and a compact vector.
    let l = w.contiguous(&f64s(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]));
    let m = w.dataset(t_float(8, false), &[3, 2], l, vec![], None);
    let compact = b().u8(3).u8(0).u16(3).bytes(&[7, 8, 9]).done();
    let y = w.dataset(t_int(1, false, false), &[3], compact, vec![], None);
    let gattr = w.str_attr("location", "lab 2");
    let sub = w.stab_group(&[("m", m), ("y", y)], vec![gattr]);

    let root_attrs = vec![
        w.str_attr("title", "demo file"),
        w.attr("creator", t_vstr(), &[], &vlen(4, heap, 4)),
    ];
    let root = w.stab_group(
        &[
            ("comp", comp),
            ("en", en),
            ("f32be", f32be),
            ("i32be", i32be),
            ("i64", i64_),
            ("i8", i8_),
            ("names", names),
            ("scalar", scalar),
            ("sub", sub),
            ("u16be", u16be),
            ("u64", u64_),
            ("u8", u8_),
            ("vstr", vstr),
            ("x", x),
        ],
        root_attrs,
    );
    w.finish(root)
}

/// Superblock 2 or 3: link messages, dense links, chunked datasets with filters.
fn fixture_v2(version: u8) -> Vec<u8> {
    let mut w = W::new(version, &[]);

    // time: 10 doubles in chunks of 5, deflate; a dimension scale.
    let t: Vec<f64> = (0..10).map(|i| f64::from(i) * 0.5).collect();
    let chunks: Vec<_> = (0..2)
        .map(|k| (vec![k * 5], deflate(&f64s(&t[k as usize * 5..][..5])), 0))
        .collect();
    let l = w.chunked(&[10], &[5], 8, &chunks);
    let extra = vec![
        pipeline(&[(1, &[6])]),
        w.str_attr("CLASS", "DIMENSION_SCALE"),
        w.str_attr("NAME", "time"),
    ];
    let time = w.dataset(t_float(8, false), &[10], l, extra, None);

    // temp: 10 floats in chunks of 4 (shuffle + deflate); chunk 1 never written (fill 7.5),
    // chunk 2 partial.
    let enc = |v: &[f32]| {
        let raw: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
        deflate(&shuffle(&raw, 4))
    };
    let chunks = vec![
        (vec![0], enc(&[0.0, 1.0, 2.0, 3.0]), 0),
        (vec![8], enc(&[8.0, 9.0, -1.0, -1.0]), 0),
    ];
    let l = w.chunked(&[10], &[4], 4, &chunks);
    let dl = w.gheap(&[time.to_le_bytes().to_vec()]);
    let extra = vec![
        pipeline(&[(2, &[4]), (1, &[6])]),
        fill(&7.5f32.to_le_bytes()),
        w.str_attr("units", "K"),
        w.str_attr("long_name", "Temperature"),
        w.attr("DIMENSION_LIST", t_vref(), &[1], &vlen(1, dl, 1)),
    ];
    let temp = w.dataset(t_float(4, false), &[10], l, extra, Some(3));

    // grid: 5 × 3 int16 in 2 × 2 chunks; chunk (4, 2) never written (fill 0).
    let g = |r: u64, c: u64| (10 * r + c) as i16;
    let mut chunks = Vec::new();
    for r0 in [0u64, 2, 4] {
        for c0 in [0u64, 2] {
            if (r0, c0) == (4, 2) {
                continue;
            }
            let mut raw = Vec::new();
            for r in r0..r0 + 2 {
                for c in c0..c0 + 2 {
                    raw.extend(g(r, c).to_le_bytes());
                }
            }
            chunks.push((vec![r0, c0], deflate(&raw), 0));
        }
    }
    let l = w.chunked(&[5, 3], &[2, 2], 2, &chunks);
    let grid = w.dataset(
        t_int(2, true, false),
        &[5, 3],
        l,
        vec![pipeline(&[(1, &[4])])],
        None,
    );

    // single: layout 4, one filtered chunk of big-endian u32.
    let raw: Vec<u8> = [5u32, 6, 7].iter().flat_map(|x| x.to_be_bytes()).collect();
    let z = deflate(&raw);
    let a = w.put(&z);
    let l = b()
        .u8(4)
        .u8(2)
        .u8(2)
        .u8(2)
        .u8(8)
        .u64(3)
        .u64(4)
        .u8(1)
        .u64(z.len() as u64)
        .u32(0)
        .u64(a)
        .done();
    let single = w.dataset(
        t_int(4, false, true),
        &[3],
        l,
        vec![pipeline(&[(1, &[4])])],
        None,
    );

    // implicit: 6 int32 in chunks of 4, stored back to back.
    let mut raw: Vec<u8> = (1..=6i32).flat_map(|x| x.to_le_bytes()).collect();
    raw.resize(32, 0);
    let a = w.put(&raw);
    let l = b()
        .u8(4)
        .u8(2)
        .u8(0)
        .u8(2)
        .u8(8)
        .u64(4)
        .u64(4)
        .u8(2)
        .u64(a)
        .done();
    let implicit = w.dataset(t_int(4, true, false), &[6], l, vec![], None);

    // farray: 5 doubles in chunks of 2 through a fixed array; chunk 1 missing (fill -1).
    let c0 = w.put(&f64s(&[1.0, 2.0]));
    let c2 = w.put(&f64s(&[5.0, 0.0]));
    let db = w.put(
        &b().bytes(b"FADB")
            .u8(0)
            .u8(0)
            .u64(0)
            .u64(c0)
            .u64(UNDEF)
            .u64(c2)
            .u32(0)
            .done(),
    );
    let fa = w.put(
        &b().bytes(b"FAHD")
            .u8(0)
            .u8(0)
            .u8(8)
            .u8(10)
            .u64(3)
            .u64(db)
            .u32(0)
            .done(),
    );
    let l = b()
        .u8(4)
        .u8(2)
        .u8(0)
        .u8(2)
        .u8(8)
        .u64(2)
        .u64(8)
        .u8(3)
        .u8(10)
        .u64(fa)
        .done();
    let farray = w.dataset(
        t_float(8, false),
        &[5],
        l,
        vec![fill(&(-1f64).to_le_bytes())],
        None,
    );

    // A NetCDF dimension without a variable.
    let name = w.str_attr(
        "NAME",
        "This is a netCDF dimension but not a netCDF variable.         3",
    );
    let nodim = w.dataset(
        t_float(4, false),
        &[3],
        b().u8(3).u8(1).u64(UNDEF).u64(12).done(),
        vec![name],
        None,
    );

    // A compound with a version 3 datatype, a scalar and a dense group.
    let ct = t_compound(
        3,
        12,
        &[
            ("p", 0, t_float(8, false)),
            ("q", 8, t_int(4, false, false)),
        ],
    );
    let mut cd = Vec::new();
    for k in 0..3u32 {
        cd.extend(f64::from(k).to_le_bytes());
        cd.extend((k * 100).to_le_bytes());
    }
    let compact = b().u8(3).u8(0).u16(cd.len() as u16).bytes(&cd).done();
    let rec = w.dataset(ct, &[3], compact, vec![], None);
    let units = w.str_attr("units", "mV");
    let scal = w.dataset(
        t_int(2, true, false),
        &[],
        b().u8(3).u8(0).u16(2).bytes(&(-7i16).to_le_bytes()).done(),
        vec![units],
        None,
    );
    let la = b().u8(3).u8(0).u16(16).bytes(&f64s(&[1.0, 2.0])).done();
    let da = w.dataset(t_float(8, false), &[2], la, vec![], None);
    let lb = b().u8(3).u8(0).u16(2).bytes(&[3, 4]).done();
    let db_ = w.dataset(t_int(1, true, false), &[2], lb, vec![], None);
    let dense = w.dense_group(&[("b", db_), ("a", da)]);

    let props = w.str_attr("_NCProperties", "version=2");
    let root = w.link_group(
        &[
            ("temp", temp),
            ("time", time),
            ("grid", grid),
            ("single", single),
            ("implicit", implicit),
            ("farray", farray),
            ("nodim", nodim),
            ("rec", rec),
            ("scal", scal),
            ("dense", dense),
        ],
        vec![props],
    );
    w.finish(root)
}

/// A MAT v7.3 file: 512-byte MATLAB header as user block, then HDF5.
fn fixture_mat() -> Vec<u8> {
    let mut hdr = b"MATLAB 7.3 MAT-file, Platform: GLNXA64, HDF5 schema 1.00 .".to_vec();
    hdr.resize(116, b' ');
    hdr.extend([0; 8]);
    hdr.extend([0x00, 0x02]);
    hdr.extend(b"IM");
    let mut w = W::new(0, &hdr);
    let class = |w: &W, c: &str| w.str_attr("MATLAB_class", c);
    // A = [1 2 3; 4 5 6] (column-major: 1 4 2 5 3 6), HDF5 dims reversed.
    let l = w.contiguous(&f64s(&[1.0, 4.0, 2.0, 5.0, 3.0, 6.0]));
    let ca = class(&w, "double");
    let a = w.dataset(t_float(8, false), &[3, 2], l, vec![ca], None);
    let l = w.contiguous(&[b'h', 0, b'i', 0]);
    let cs = class(&w, "char");
    let s = w.dataset(t_int(2, false, false), &[2, 1], l, vec![cs], None);
    let l = w.contiguous(&f64s(&[1.0, 2.0, 3.0, 4.0]));
    let cv = class(&w, "double");
    let v = w.dataset(t_float(8, false), &[4, 1], l, vec![cv], None);
    let root = w.stab_group(&[("A", a), ("s", s), ("v", v)], vec![]);
    w.finish(root)
}

// ---------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------

fn col<'a>(t: &'a Imported, long: &str) -> &'a Column {
    t.columns
        .iter()
        .find(|c| c.meta.long_name == long)
        .unwrap_or_else(|| {
            panic!(
                "no column {long}: {:?}",
                t.columns
                    .iter()
                    .map(|c| &c.meta.long_name)
                    .collect::<Vec<_>>()
            )
        })
}

fn texts(c: &Column) -> Vec<String> {
    (0..c.len())
        .map(|i| match c.get(i).unwrap() {
            Value::Text(s) => s.to_string(),
            v => panic!("not text: {v:?}"),
        })
        .collect()
}

fn meta<'a>(t: &'a Imported, key: &str) -> &'a str {
    t.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("no metadata {key}: {:?}", t.metadata))
}

// ---------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------

#[test]
fn superblock_0_symbol_tables_and_all_datatypes() {
    let f = fixture_v0();
    let t = read_hdf5_bytes(&f, "t").unwrap();
    let names: Vec<&str> = t.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["t", "t - sub", "t - sub/m", "t - Contents"]);
    assert!(t[0].warnings.is_empty(), "{:?}", t[0].warnings);

    let r = &t[0];
    let longs: Vec<&str> = r
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(
        longs,
        [
            "comp.a", "comp.b", "comp.s", "en", "f32be", "i32be", "i64", "i8", "names", "u16be",
            "u64", "u8", "vstr", "Time"
        ]
    );
    assert_eq!(col(r, "comp.a").to_f64_vec(), [0.5, 1.5, 2.5, 3.5]);
    assert_eq!(col(r, "comp.b").to_f64_vec(), [-1.0, -2.0, -3.0, -4.0]);
    assert_eq!(texts(col(r, "comp.s")), ["w", "xx", "yyy", "zzzz"]);
    assert_eq!(col(r, "en").to_f64_vec(), [0.0, 1.0, 1.0, 0.0]);
    assert_eq!(
        col(r, "f32be").to_f64_vec(),
        [1.5, -2.25, 3.0, f64::from(1e-3f32)]
    );
    assert_eq!(col(r, "i32be").to_f64_vec(), [-100_000.0, 2.0, 3.0, 4.0]);
    assert_eq!(col(r, "i64").get(3).unwrap(), Value::I64(i64::MAX));
    assert_eq!(col(r, "i64").get(0).unwrap(), Value::I64(-(1 << 40)));
    assert_eq!(col(r, "i8").to_f64_vec(), [-1.0, 2.0, -128.0, 127.0]);
    assert_eq!(texts(col(r, "names")), ["ab", "cde", "f", "ghijk"]);
    assert_eq!(col(r, "u16be").to_f64_vec(), [0.0, 1.0, 65535.0, 256.0]);
    // u64 beyond the i64 range: a float column.
    assert_eq!(col(r, "u64").to_f64_vec(), [0.0, 1.0, 2.0, u64::MAX as f64]);
    assert_eq!(col(r, "u8").to_f64_vec(), [0.0, 1.0, 254.0, 255.0]);
    assert_eq!(texts(col(r, "vstr")), ["alpha", "", "gamma", "δ"]);
    let x = col(r, "Time");
    assert_eq!(x.to_f64_vec(), [0.0, 1.0, 2.0, 3.0]);
    assert_eq!(x.meta.units, "s");
    assert_eq!(x.meta.comments, "x");
    assert_eq!(
        x.meta.user_params.get("gain").map(String::as_str),
        Some("2.5")
    );
    assert_eq!(meta(r, "scalar"), "42 V");
    assert_eq!(meta(r, "title"), "demo file");
    assert_eq!(meta(r, "creator"), "test");
    assert_eq!(meta(r, "format"), "HDF5");

    let sub = &t[1];
    assert_eq!(col(sub, "y").to_f64_vec(), [7.0, 8.0, 9.0]);
    assert_eq!(meta(sub, "location"), "lab 2");
    let m = &t[2];
    assert_eq!(m.columns.len(), 3);
    assert_eq!(m.columns[0].to_f64_vec(), [0.0, 1.0, 2.0]);
    assert_eq!(col(m, "m[0]").to_f64_vec(), [1.0, 3.0, 5.0]);
    assert_eq!(col(m, "m[1]").to_f64_vec(), [2.0, 4.0, 6.0]);

    let c = &t[3];
    assert_eq!(texts(col(c, "Path"))[0], "/comp");
    let paths = texts(col(c, "Path"));
    let k = paths.iter().position(|p| p == "/sub/m").unwrap();
    assert_eq!(texts(col(c, "Shape"))[k], "3 × 2");
    assert_eq!(texts(col(c, "Type"))[k], "float64");
    let k = paths.iter().position(|p| p == "/scalar").unwrap();
    assert_eq!(texts(col(c, "Shape"))[k], "scalar");
    assert_eq!(texts(col(c, "Value"))[k], "42");
    let k = paths.iter().position(|p| p == "/comp").unwrap();
    assert_eq!(
        texts(col(c, "Type"))[k],
        "compound {a: float64, b: int32, s: string[4]}"
    );
}

fn check_v2(t: &[Imported]) {
    let names: Vec<&str> = t.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "t (10 rows)",
            "t (3 rows)",
            "t (6 rows)",
            "t (5 rows)",
            "t - grid",
            "t - dense",
            "t - Contents"
        ]
    );
    assert!(t[0].warnings.is_empty(), "{:?}", t[0].warnings);
    let s = &t[0];
    // The dimension scale comes first although it was linked second.
    assert_eq!(s.columns[0].meta.long_name, "time");
    assert_eq!(
        s.columns[0].to_f64_vec(),
        (0..10).map(|i| f64::from(i) * 0.5).collect::<Vec<_>>()
    );
    let temp = col(s, "Temperature");
    assert_eq!(temp.meta.units, "K");
    assert_eq!(temp.meta.comments, "temp");
    assert_eq!(
        temp.to_f64_vec(),
        [0.0, 1.0, 2.0, 3.0, 7.5, 7.5, 7.5, 7.5, 8.0, 9.0]
    );
    assert!(!temp.meta.user_params.contains_key("DIMENSION_LIST"));
    assert_eq!(meta(s, "scal"), "-7 mV");
    assert_eq!(meta(s, "format"), "NetCDF-4 (HDF5)");

    let s3 = &t[1];
    assert_eq!(col(s3, "single").to_f64_vec(), [5.0, 6.0, 7.0]);
    assert_eq!(col(s3, "rec.p").to_f64_vec(), [0.0, 1.0, 2.0]);
    assert_eq!(col(s3, "rec.q").to_f64_vec(), [0.0, 100.0, 200.0]);
    assert_eq!(
        col(&t[2], "implicit").to_f64_vec(),
        [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
    );
    assert_eq!(
        col(&t[3], "farray").to_f64_vec(),
        [1.0, 2.0, -1.0, -1.0, 5.0]
    );

    let g = &t[4];
    assert_eq!(g.columns.len(), 4);
    assert_eq!(g.columns[0].meta.long_name, "row");
    for j in 0..3 {
        let want: Vec<f64> = (0..5)
            .map(|r| {
                if (r, j) == (4, 2) {
                    0.0
                } else {
                    f64::from(10 * r + j)
                }
            })
            .collect();
        assert_eq!(g.columns[j as usize + 1].to_f64_vec(), want, "column {j}");
    }

    let d = &t[5];
    let longs: Vec<&str> = d
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(longs, ["a", "b"]);
    assert_eq!(col(d, "a").to_f64_vec(), [1.0, 2.0]);
    assert_eq!(col(d, "b").to_f64_vec(), [3.0, 4.0]);

    let paths = texts(col(&t[6], "Path"));
    assert!(paths.contains(&"/nodim".to_owned()));
    assert!(paths.contains(&"/dense/a".to_owned()));
}

#[test]
fn superblock_2_and_3_links_chunks_filters_and_fill_values() {
    for version in [2, 3] {
        let f = fixture_v2(version);
        check_v2(&read_hdf5_bytes(&f, "t").unwrap());
    }
}

#[test]
fn netcdf4_is_read_through_the_netcdf_reader() {
    let f = fixture_v2(2);
    check_v2(&read_netcdf_bytes(&f, "t").unwrap());
}

#[test]
fn mat_v73_is_transposed_and_decodes_char_arrays() {
    let f = fixture_mat();
    let t = read_hdf5_bytes(&f, "m").unwrap();
    let names: Vec<&str> = t.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["m", "m - A", "m - Contents"]);
    assert_eq!(meta(&t[0], "format"), "MATLAB 7.3 (HDF5)");
    assert_eq!(meta(&t[0], "s"), "hi");
    assert_eq!(col(&t[0], "v").to_f64_vec(), [1.0, 2.0, 3.0, 4.0]);
    let a = &t[1];
    assert_eq!(a.columns.len(), 4);
    assert_eq!(a.columns[1].to_f64_vec(), [1.0, 4.0]);
    assert_eq!(a.columns[2].to_f64_vec(), [2.0, 5.0]);
    assert_eq!(a.columns[3].to_f64_vec(), [3.0, 6.0]);
    assert!(!a.columns[1].meta.user_params.contains_key("MATLAB_class"));
    let shapes = texts(col(&t[2], "Shape"));
    assert_eq!(shapes[0], "2 × 3");

    // The MAT-file reader gives the first table.
    let first = read_mat_bytes(&f, "m").unwrap();
    assert_eq!(first.name, "m");
    assert_eq!(first.columns[0].to_f64_vec(), [1.0, 2.0, 3.0, 4.0]);
}

#[test]
fn import_dispatches_by_extension_and_signature() {
    let dir = std::env::temp_dir().join(format!("novaplot-hdf5-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (file, bytes, first) in [
        ("a.h5", fixture_v0(), "a"),
        ("b.hdf5", fixture_v0(), "b"),
        ("c.he5", fixture_v0(), "c"),
        ("d.nc", fixture_v2(2), "d (10 rows)"),
        ("e.mat", fixture_mat(), "e"),
    ] {
        let p = dir.join(file);
        std::fs::write(&p, &bytes).unwrap();
        assert!(novaplot_io::accepts_path(&p));
        assert!(!novaplot_io::is_delimited_text(&p));
        let t = novaplot_io::import_all(&p).unwrap();
        assert_eq!(t[0].name, first);
        assert_eq!(t[0].source.as_deref(), Some(p.as_path()));
        assert!(t.last().unwrap().name.ends_with("Contents"));
    }
    // Not HDF5: a clear error.
    let p = dir.join("x.h5");
    std::fs::write(&p, b"plain text").unwrap();
    let e = novaplot_io::import_all(&p).unwrap_err().to_string();
    assert!(e.contains("no HDF5 signature"), "{e}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn signature_after_a_user_block_is_found() {
    let mut f = vec![0u8; 1024];
    f.extend(fixture_v2(2));
    let t = read_hdf5_bytes(&f, "t").unwrap();
    assert_eq!(t[0].columns.len(), 2);
}

#[test]
fn unsupported_filters_and_oversized_data_give_warnings() {
    // Replace the deflate filter ID of `time` by szip (4): the dataset is skipped.
    let mut f = fixture_v2(2);
    let pat = [1u8, 0, 0, 0, 1, 0, 6, 0, 0, 0];
    let k = f.windows(pat.len()).position(|w| w == pat).unwrap();
    f[k..k + 2].copy_from_slice(&4u16.to_le_bytes());
    let t = read_hdf5_bytes(&f, "t").unwrap();
    assert!(
        t[0].warnings
            .iter()
            .any(|w| w.contains("/time") && w.contains("szip")),
        "{:?}",
        t[0].warnings
    );

    // A dataspace claiming 2^40 elements is refused instead of allocated.
    let mut f = fixture_v0();
    let pat = [1u8, 1, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0];
    let k = f.windows(pat.len()).position(|w| w == pat).unwrap();
    f[k + 8..k + 16].copy_from_slice(&(1u64 << 40).to_le_bytes());
    let t = read_hdf5_bytes(&f, "t").unwrap();
    assert!(
        t[0].warnings
            .iter()
            .any(|w| w.contains("too large") || w.contains("beyond")),
        "{:?}",
        t[0].warnings
    );
}

#[test]
fn truncated_files_give_errors_or_fewer_data() {
    for f in [fixture_v0(), fixture_v2(3), fixture_mat()] {
        let full: usize = read_hdf5_bytes(&f, "t")
            .unwrap()
            .iter()
            .map(|t| t.columns.len())
            .sum();
        for n in 0..f.len() {
            if let Ok(t) = read_hdf5_bytes(&f[..n], "t") {
                let cols: usize = t.iter().map(|t| t.columns.len()).sum();
                assert!(cols <= full, "prefix {n}: {cols} > {full}");
            }
        }
    }
}

#[test]
fn huge_lengths_and_cuts_do_not_panic() {
    for f in [fixture_v0(), fixture_v2(2), fixture_v2(3), fixture_mat()] {
        common::assert_no_panic("hdf5", &f, |b| {
            let _ = read_hdf5_bytes(b, "t");
        });
    }
}

#[test]
fn corrupt_bytes_do_not_panic() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for (fi, f) in [fixture_v0(), fixture_v2(2), fixture_mat()]
        .iter()
        .enumerate()
    {
        for it in 0..3000 {
            let mut g = f.clone();
            let mut flips = Vec::new();
            for _ in 0..1 + next() % 4 {
                let k = (next() % g.len() as u64) as usize;
                let x = (next() % 255 + 1) as u8;
                g[k] ^= x;
                flips.push((k, f[k], x));
            }
            let t0 = std::time::Instant::now();
            let _ = read_hdf5_bytes(&g, "t");
            // Corrupt counts must not make the reader spin (a shuffle element size of 1.6e9
            // once took a minute).
            let dt = t0.elapsed().as_secs_f64();
            assert!(
                dt < 5.0,
                "fixture {fi}, iteration {it}: {dt} s, flips {flips:?}"
            );
        }
    }
}
