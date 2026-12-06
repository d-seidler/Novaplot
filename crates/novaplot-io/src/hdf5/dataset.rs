//! HDF5 datasets and attributes: datatypes, dataspaces, layouts, filters and value decoding.

use std::io::Read;

use super::file::{Cur, File, Msg, R, UNDEF, le};

/// Most decoded bytes of one dataset per byte of file (deflate compresses at most ~1032:1).
const EXPANSION: u64 = 1100;

/// Largest decoded size of one dataset or chunk for a file of `file_len` bytes.
fn max_bytes(file_len: usize) -> u64 {
    (file_len as u64)
        .saturating_mul(EXPANSION)
        .clamp(1 << 20, 1 << 32)
}

/// An HDF5 datatype (the classes this reader distinguishes).
#[derive(Debug, Clone)]
pub(super) enum Dtype {
    /// Fixed-point (also bitfields and enums, as their base integer).
    Int { size: usize, signed: bool, be: bool },
    /// IEEE floating point.
    Float { size: usize, be: bool },
    /// Fixed-length string.
    FixStr { size: usize },
    /// Variable-length string (in the global heap).
    VarStr { size: usize },
    /// Variable-length sequence (in the global heap).
    VarSeq { size: usize, base: Box<Dtype> },
    /// Compound type.
    Compound { size: usize, members: Vec<Member> },
    /// Object reference (an object header address).
    Ref { size: usize },
    /// Anything else (time, opaque, array, region references).
    Other { size: usize, class: u8 },
}

/// A member of a compound type.
#[derive(Debug, Clone)]
pub(super) struct Member {
    /// Member name.
    pub name: String,
    /// Byte offset in the compound element.
    pub offset: usize,
    /// Member type.
    pub dt: Dtype,
}

/// Bytes HDF5 uses for member offsets in version 3 compound types of `size` bytes.
fn offset_bytes(size: usize) -> usize {
    match size {
        0..=0xFF => 1,
        0x100..=0xFFFF => 2,
        0x1_0000..=0xFF_FFFF => 3,
        _ => 4,
    }
}

impl Dtype {
    /// Element size in bytes.
    pub fn size(&self) -> usize {
        match self {
            Dtype::Int { size, .. }
            | Dtype::Float { size, .. }
            | Dtype::FixStr { size }
            | Dtype::VarStr { size }
            | Dtype::VarSeq { size, .. }
            | Dtype::Compound { size, .. }
            | Dtype::Ref { size }
            | Dtype::Other { size, .. } => *size,
        }
    }

    /// Short description (`float64`, `int16`, `string`, …).
    pub fn describe(&self) -> String {
        match self {
            Dtype::Int { size, signed, .. } => {
                format!("{}int{}", if *signed { "" } else { "u" }, size * 8)
            }
            Dtype::Float { size, .. } => format!("float{}", size * 8),
            Dtype::FixStr { size } => format!("string[{size}]"),
            Dtype::VarStr { .. } => "string".into(),
            Dtype::VarSeq { base, .. } => format!("vlen {}", base.describe()),
            Dtype::Compound { members, .. } => format!(
                "compound {{{}}}",
                members
                    .iter()
                    .map(|m| format!("{}: {}", m.name, m.dt.describe()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Dtype::Ref { .. } => "reference".into(),
            Dtype::Other { size, class } => {
                let kind = match class {
                    2 => "time",
                    5 => "opaque",
                    7 => "region reference",
                    10 => "array",
                    _ => "unknown type",
                };
                format!("{kind} ({size} bytes)")
            }
        }
    }

    /// Parses a datatype message.
    pub fn parse(c: &mut Cur, depth: usize) -> R<Dtype> {
        if depth > 8 {
            return Err("datatype is nested too deeply".into());
        }
        let b0 = c.u8()?;
        let (class, version) = (b0 & 0x0F, b0 >> 4);
        let bits = c.uint(3)? as u32;
        let size = c.u32()? as usize;
        if size == 0 {
            return Err("datatype of size 0".into());
        }
        Ok(match class {
            0 | 4 => {
                c.skip(4)?;
                Dtype::Int {
                    size,
                    signed: class == 0 && bits & 0x08 != 0,
                    be: bits & 1 != 0,
                }
            }
            1 => {
                c.skip(12)?;
                Dtype::Float {
                    size,
                    be: bits & 1 != 0,
                }
            }
            2 => {
                c.skip(2)?;
                Dtype::Other { size, class }
            }
            3 => Dtype::FixStr { size },
            5 => {
                c.skip((bits & 0xFF) as usize)?;
                Dtype::Other { size, class }
            }
            6 => {
                let mut members = Vec::new();
                for _ in 0..bits & 0xFFFF {
                    let start = c.pos;
                    let name = c.cstr()?;
                    if version < 3 {
                        c.align(start, 8);
                    }
                    let offset = if version < 3 {
                        c.u32()? as usize
                    } else {
                        c.uint(offset_bytes(size))? as usize
                    };
                    if version == 1 {
                        // Dimensionality, reserved, permutation, reserved, dimension sizes.
                        c.skip(28)?;
                    }
                    let dt = Dtype::parse(c, depth + 1)?;
                    members.push(Member { name, offset, dt });
                }
                Dtype::Compound { size, members }
            }
            7 if bits & 0x0F == 0 => Dtype::Ref { size },
            8 => {
                let base = Dtype::parse(c, depth + 1)?;
                let n = (bits & 0xFFFF) as usize;
                for _ in 0..n {
                    let start = c.pos;
                    c.cstr()?;
                    if version < 3 {
                        c.align(start, 8);
                    }
                }
                c.skip(n.saturating_mul(base.size()))?;
                match base {
                    Dtype::Int { signed, be, .. } => Dtype::Int { size, signed, be },
                    _ => Dtype::Other { size, class },
                }
            }
            9 => {
                let base = Dtype::parse(c, depth + 1)?;
                if bits & 0x0F == 1 {
                    Dtype::VarStr { size }
                } else {
                    Dtype::VarSeq {
                        size,
                        base: Box::new(base),
                    }
                }
            }
            10 => {
                let nd = usize::from(c.u8()?);
                if version < 3 {
                    c.skip(3)?;
                }
                c.skip(nd * if version < 3 { 8 } else { 4 })?;
                Dtype::parse(c, depth + 1)?;
                Dtype::Other { size, class }
            }
            _ => Dtype::Other { size, class },
        })
    }
}

/// A dataspace: `dims` is `None` for a null dataspace, empty for a scalar.
#[derive(Debug, Clone)]
pub(super) struct Space {
    /// Current dimensions.
    pub dims: Option<Vec<u64>>,
    /// Maximum dimensions, if given.
    pub max: Option<Vec<u64>>,
}

/// Parses a dataspace message.
pub(super) fn dataspace(f: &File, d: &[u8]) -> R<Space> {
    let mut c = Cur::new(d);
    let v = c.u8()?;
    let rank = usize::from(c.u8()?);
    let flags = c.u8()?;
    let null = match v {
        1 => {
            c.skip(5)?;
            false
        }
        2 => c.u8()? == 2,
        _ => return Err("unknown dataspace version".into()),
    };
    if rank > 32 {
        return Err("dataspace has too many dimensions".into());
    }
    let dims = (0..rank).map(|_| c.uint(f.sl)).collect::<R<Vec<_>>>()?;
    let max = if flags & 1 != 0 {
        Some((0..rank).map(|_| c.uint(f.sl)).collect::<R<Vec<_>>>()?)
    } else {
        None
    };
    Ok(Space {
        dims: (!null).then_some(dims),
        max,
    })
}

/// How the raw data of a dataset is stored.
pub(super) enum Layout<'a> {
    /// In the object header.
    Compact(&'a [u8]),
    /// In one block at an address.
    Contiguous(u64),
    /// In chunks of `dims` elements, found through `index`.
    Chunked { dims: Vec<u64>, index: Index },
    /// A layout or index this reader does not support.
    Unsupported(String),
}

/// A chunk index.
pub(super) enum Index {
    /// Version 1 B-tree (layout versions 1 to 3).
    BTree1(u64),
    /// A single chunk, with its filtered size and filter mask if filtered.
    Single {
        addr: u64,
        size: Option<u64>,
        mask: u32,
    },
    /// Unfiltered chunks stored contiguously in grid order.
    Implicit(u64),
    /// Fixed array of chunk addresses (filtered: sizes and masks) in grid order.
    FixedArray(u64),
}

/// Parses a data layout message.
fn layout<'a>(f: &File<'a>, d: &'a [u8]) -> R<Layout<'a>> {
    let mut c = Cur::new(d);
    let v = c.u8()?;
    if v < 3 {
        let rank = usize::from(c.u8()?);
        let class = c.u8()?;
        c.skip(5)?;
        let addr = if class != 0 { f.addr(&mut c)? } else { UNDEF };
        let dims = (0..rank)
            .map(|_| c.u32().map(u64::from))
            .collect::<R<Vec<_>>>()?;
        return Ok(match class {
            0 => {
                let n = c.u32()? as usize;
                Layout::Compact(c.bytes(n)?)
            }
            1 => Layout::Contiguous(addr),
            2 => Layout::Chunked {
                dims: dims[..rank.saturating_sub(1)].to_vec(),
                index: Index::BTree1(addr),
            },
            _ => return Err("unknown layout class".into()),
        });
    }
    if v > 4 {
        return Err("unknown layout version".into());
    }
    match c.u8()? {
        0 => {
            let n = usize::from(c.u16()?);
            Ok(Layout::Compact(c.bytes(n)?))
        }
        1 => Ok(Layout::Contiguous(f.addr(&mut c)?)),
        2 if v == 3 => {
            let rank = usize::from(c.u8()?);
            let addr = f.addr(&mut c)?;
            let dims = (0..rank)
                .map(|_| c.u32().map(u64::from))
                .collect::<R<Vec<_>>>()?;
            Ok(Layout::Chunked {
                dims: dims[..rank.saturating_sub(1)].to_vec(),
                index: Index::BTree1(addr),
            })
        }
        2 => {
            let flags = c.u8()?;
            let rank = usize::from(c.u8()?);
            let enc = usize::from(c.u8()?);
            if !(1..=8).contains(&enc) {
                return Err("invalid chunk dimension encoding".into());
            }
            let dims = (0..rank).map(|_| c.uint(enc)).collect::<R<Vec<_>>>()?;
            let dims = dims[..rank.saturating_sub(1)].to_vec();
            let index = match c.u8()? {
                1 => {
                    let (size, mask) = if flags & 2 != 0 {
                        (Some(f.len(&mut c)?), c.u32()?)
                    } else {
                        (None, 0)
                    };
                    Index::Single {
                        addr: f.addr(&mut c)?,
                        size,
                        mask,
                    }
                }
                2 => Index::Implicit(f.addr(&mut c)?),
                3 => {
                    c.skip(1)?;
                    Index::FixedArray(f.addr(&mut c)?)
                }
                4 => {
                    return Ok(Layout::Unsupported(
                        "chunk index 'extensible array' is not supported".into(),
                    ));
                }
                5 => {
                    return Ok(Layout::Unsupported(
                        "chunk index 'version 2 B-tree' is not supported".into(),
                    ));
                }
                t => return Err(format!("unknown chunk index type {t}")),
            };
            Ok(Layout::Chunked { dims, index })
        }
        3 => Ok(Layout::Unsupported(
            "virtual datasets are not supported".into(),
        )),
        _ => Err("unknown layout class".into()),
    }
}

/// A filter of a dataset's pipeline.
pub(super) struct Filter {
    id: u16,
    client: Vec<u32>,
}

/// Parses a filter pipeline message.
fn filters(d: &[u8]) -> R<Vec<Filter>> {
    let mut c = Cur::new(d);
    let v = c.u8()?;
    let n = c.u8()?;
    if v == 1 {
        c.skip(6)?;
    }
    let mut out = Vec::new();
    for _ in 0..n {
        let id = c.u16()?;
        let name_len = if v == 1 || id >= 256 {
            usize::from(c.u16()?)
        } else {
            0
        };
        c.skip(2)?;
        let nvals = usize::from(c.u16()?);
        c.skip(if v == 1 {
            name_len.div_ceil(8) * 8
        } else {
            name_len
        })?;
        let client = (0..nvals).map(|_| c.u32()).collect::<R<Vec<_>>>()?;
        if v == 1 && nvals % 2 == 1 {
            c.skip(4)?;
        }
        out.push(Filter { id, client });
    }
    Ok(out)
}

/// Name of a filter ID (registered filters).
fn filter_name(id: u16) -> String {
    match id {
        4 => "szip".into(),
        5 => "nbit".into(),
        6 => "scale-offset".into(),
        32000 => "LZF".into(),
        32001 => "Blosc".into(),
        32004 => "LZ4".into(),
        32008 => "bitshuffle".into(),
        32015 => "Zstandard".into(),
        id => format!("#{id}"),
    }
}

/// Parses a fill value message (type 5, or the old type 4).
fn fill_value(ty: u16, d: &[u8]) -> R<Option<&[u8]>> {
    let mut c = Cur::new(d);
    if ty == 4 {
        let n = c.u32()? as usize;
        return Ok(Some(c.bytes(n)?));
    }
    let v = c.u8()?;
    let present = if v < 3 {
        c.skip(2)?;
        let defined = c.u8()?;
        v == 1 || defined != 0
    } else {
        c.u8()? & 0x20 != 0
    };
    if !present {
        return Ok(None);
    }
    let n = c.u32()? as usize;
    Ok(Some(c.bytes(n)?))
}

/// Everything needed to read a dataset.
pub(super) struct Dataset<'a> {
    /// Element type.
    pub dt: Dtype,
    /// Shape.
    pub space: Space,
    layout: Layout<'a>,
    filters: Vec<Filter>,
    fill: Option<&'a [u8]>,
}

/// Parses the header messages of a dataset.
pub(super) fn dataset<'a>(f: &File<'a>, msgs: &[Msg<'a>]) -> R<Dataset<'a>> {
    let find = |ty: u16| msgs.iter().find(|m| m.ty == ty);
    let dt = find(3).ok_or_else(|| "no datatype".to_owned())?;
    let dt = Dtype::parse(&mut Cur::new(f.body(dt)?), 0)?;
    let space = find(1).ok_or_else(|| "no dataspace".to_owned())?;
    let space = dataspace(f, f.body(space)?)?;
    let layout = layout(f, find(8).ok_or_else(|| "no data layout".to_owned())?.data)?;
    let filters = match find(0x0B) {
        Some(m) => filters(f.body(m)?)?,
        None => Vec::new(),
    };
    let fill = match find(5).or_else(|| find(4)) {
        Some(m) => fill_value(m.ty, f.body(m)?)?,
        None => None,
    };
    Ok(Dataset {
        dt,
        space,
        layout,
        filters,
        fill,
    })
}

/// `total` bytes of the fill value repeated (zeros without one).
fn fill_buffer(fill: Option<&[u8]>, es: usize, total: usize) -> Vec<u8> {
    match fill {
        Some(v) if v.len() == es && v.iter().any(|&b| b != 0) => {
            v.iter().copied().cycle().take(total).collect()
        }
        _ => vec![0; total],
    }
}

/// Reads the raw data of a dataset (row-major, file byte order).
pub(super) fn read_raw(f: &File, ds: &Dataset) -> R<Vec<u8>> {
    let Some(dims) = &ds.space.dims else {
        return Ok(Vec::new());
    };
    let es = ds.dt.size();
    let total = dims
        .iter()
        .try_fold(es as u64, |a, &d| a.checked_mul(d))
        .filter(|&t| t <= max_bytes(f.b.len()))
        .ok_or_else(|| "the dataset is too large".to_owned())? as usize;
    if total == 0 {
        return Ok(Vec::new());
    }
    match &ds.layout {
        Layout::Compact(d) => d
            .get(..total)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| "compact data is shorter than the dataset".into()),
        Layout::Contiguous(addr) if *addr == UNDEF => Ok(fill_buffer(ds.fill, es, total)),
        Layout::Contiguous(addr) => f.slice(*addr, total as u64).map(<[u8]>::to_vec),
        Layout::Chunked { dims: cd, index } => chunked(f, ds, dims, cd, index, total),
        Layout::Unsupported(s) => Err(s.clone()),
    }
}

/// Reads a chunked dataset; unallocated chunks keep the fill value.
fn chunked(
    f: &File,
    ds: &Dataset,
    dims: &[u64],
    cd: &[u64],
    index: &Index,
    total: usize,
) -> R<Vec<u8>> {
    let rank = dims.len();
    if rank == 0 || cd.len() != rank || cd.contains(&0) {
        return Err("invalid chunk dimensions".into());
    }
    let es = ds.dt.size();
    let chunk_bytes = cd
        .iter()
        .try_fold(es as u64, |a, &c| a.checked_mul(c))
        .filter(|&b| b <= max_bytes(f.b.len()))
        .ok_or_else(|| "chunks are too large".to_owned())?;
    // Chunk grid of the fixed array and implicit indices: over the maximum dimensions.
    let grid_dims = match &ds.space.max {
        Some(m) if m.len() == rank && m.iter().zip(dims).all(|(&m, &d)| m >= d && m != UNDEF) => {
            m.clone()
        }
        _ => dims.to_vec(),
    };
    let counts: Vec<u64> = grid_dims
        .iter()
        .zip(cd)
        .map(|(&d, &c)| d.div_ceil(c))
        .collect();
    let grid_offset = |mut i: u64| -> Vec<u64> {
        let mut off = vec![0; rank];
        for k in (0..rank).rev() {
            off[k] = (i % counts[k].max(1)) * cd[k];
            i /= counts[k].max(1);
        }
        off
    };
    let mut out = fill_buffer(ds.fill, es, total);
    let mut put = |off: &[u64], raw: &[u8], mask: u32| -> R<()> {
        let data = unfilter(raw, &ds.filters, mask, chunk_bytes as usize, es)?;
        copy_chunk(&mut out, dims, cd, off, &data, es);
        Ok(())
    };
    match index {
        Index::BTree1(a) if *a != UNDEF => {
            f.btree1(*a, 1, rank, &mut |key, child| {
                let mut k = Cur::new(key);
                let size = k.u32()?;
                let mask = k.u32()?;
                let off = (0..rank).map(|_| k.uint(8)).collect::<R<Vec<_>>>()?;
                put(&off, f.slice(child, u64::from(size))?, mask)
            })?;
        }
        Index::Single { addr, size, mask } if *addr != UNDEF => {
            put(
                &vec![0; rank],
                f.slice(*addr, size.unwrap_or(chunk_bytes))?,
                *mask,
            )?;
        }
        Index::Implicit(a) if *a != UNDEF => {
            let n = counts.iter().try_fold(1u64, |a, &c| a.checked_mul(c));
            let n = n
                .filter(|&n| n.saturating_mul(chunk_bytes) <= f.b.len() as u64)
                .ok_or_else(|| "implicit chunk index is corrupt".to_owned())?;
            for i in 0..n {
                let off = grid_offset(i);
                if off.iter().zip(dims).all(|(o, d)| o < d) {
                    put(&off, f.slice(a + i * chunk_bytes, chunk_bytes)?, 0)?;
                }
            }
        }
        Index::FixedArray(a) if *a != UNDEF => {
            let filtered = !ds.filters.is_empty();
            for (i, (addr, size, mask)) in fixed_array(f, *a)?.into_iter().enumerate() {
                if addr == UNDEF {
                    continue;
                }
                let size = if filtered && size != UNDEF {
                    size
                } else {
                    chunk_bytes
                };
                put(&grid_offset(i as u64), f.slice(addr, size)?, mask)?;
            }
        }
        _ => {}
    }
    Ok(out)
}

/// Entries `(address, filtered size or UNDEF, filter mask)` of a fixed array chunk index.
fn fixed_array(f: &File, addr: u64) -> R<Vec<(u64, u64, u32)>> {
    let mut c = f.at(addr)?;
    c.sig(b"FAHD")?;
    c.skip(1)?;
    let client = c.u8()?;
    let esz = usize::from(c.u8()?);
    let page_bits = c.u8()?;
    let n = f.len(&mut c)?;
    let db = f.addr(&mut c)?;
    if esz < f.so || (client == 1 && esz < f.so + 5) || n > (f.b.len() / esz.max(1)) as u64 {
        return Err("fixed array header is corrupt".into());
    }
    if db == UNDEF {
        return Ok(Vec::new());
    }
    let mut d = f.at(db)?;
    d.sig(b"FADB")?;
    d.skip(2 + f.so)?;
    let page = 1u64 << page_bits.min(32);
    let mut bitmap: &[u8] = &[];
    let paged = n > page;
    if paged {
        bitmap = d.bytes(n.div_ceil(page).div_ceil(8) as usize)?;
        d.skip(4)?;
    }
    let mut out = Vec::new();
    for i in 0..n {
        if paged && i > 0 && i % page == 0 {
            d.skip(4)?;
        }
        let e = d.bytes(esz)?;
        let p = (i / page) as usize;
        if paged && bitmap.get(p / 8).is_none_or(|b| b & (0x80 >> (p % 8)) == 0) {
            out.push((UNDEF, UNDEF, 0));
            continue;
        }
        let mut ec = Cur::new(e);
        let a = f.addr(&mut ec)?;
        let (size, mask) = if client == 1 {
            (ec.uint(esz - f.so - 4)?, ec.u32()?)
        } else {
            (UNDEF, 0)
        };
        out.push((a, size, mask));
    }
    Ok(out)
}

/// Undoes the filters of a chunk (in reverse order, skipping those set in `mask`).
fn unfilter(raw: &[u8], filters: &[Filter], mask: u32, expect: usize, es: usize) -> R<Vec<u8>> {
    let mut data = raw.to_vec();
    for (k, flt) in filters.iter().enumerate().rev() {
        if k < 32 && mask & (1 << k) != 0 {
            continue;
        }
        data = match flt.id {
            1 => {
                let mut out = Vec::with_capacity(expect.min(1 << 24));
                flate2::read::ZlibDecoder::new(data.as_slice())
                    .take(expect as u64 + 1)
                    .read_to_end(&mut out)
                    .map_err(|e| format!("compressed chunk is corrupt ({e})"))?;
                out
            }
            2 => unshuffle(&data, flt.client.first().map_or(es, |&s| s as usize)),
            3 => {
                // Fletcher-32 checksum: removed, not verified.
                data.truncate(data.len().saturating_sub(4));
                data
            }
            id => return Err(format!("filter {} is not supported", filter_name(id))),
        };
    }
    Ok(data)
}

/// Undoes the byte shuffle filter for elements of `es` bytes.
fn unshuffle(d: &[u8], es: usize) -> Vec<u8> {
    let mut out = d.to_vec();
    let n = d.len() / es.max(1);
    if es <= 1 || n == 0 {
        return out;
    }
    for b in 0..es {
        for i in 0..n {
            out[i * es + b] = d[b * n + i];
        }
    }
    out
}

/// Copies the part of a chunk at element offset `off` that lies inside the dataset.
fn copy_chunk(out: &mut [u8], dims: &[u64], cd: &[u64], off: &[u64], data: &[u8], es: usize) {
    let rank = dims.len();
    let mut ext = Vec::with_capacity(rank);
    for k in 0..rank {
        if off[k] >= dims[k] {
            return;
        }
        ext.push((dims[k] - off[k]).min(cd[k]) as usize);
    }
    let mut cs = vec![1usize; rank];
    let mut ds = vec![1usize; rank];
    for k in (0..rank - 1).rev() {
        cs[k] = cs[k + 1] * cd[k + 1] as usize;
        ds[k] = ds[k + 1] * dims[k + 1] as usize;
    }
    let run = ext[rank - 1] * es;
    let mut idx = vec![0usize; rank];
    loop {
        let src = (0..rank).map(|k| idx[k] * cs[k]).sum::<usize>() * es;
        let dst = (0..rank)
            .map(|k| (off[k] as usize + idx[k]) * ds[k])
            .sum::<usize>()
            * es;
        if let (Some(s), Some(d)) = (data.get(src..src + run), out.get_mut(dst..dst + run)) {
            d.copy_from_slice(s);
        }
        let mut k = rank - 1;
        loop {
            if k == 0 {
                return;
            }
            k -= 1;
            idx[k] += 1;
            if idx[k] < ext[k] {
                break;
            }
            idx[k] = 0;
        }
    }
}

/// An attribute.
pub(super) struct Attr<'a> {
    /// Name.
    pub name: String,
    /// Element type.
    pub dt: Dtype,
    /// Number of elements.
    pub n: usize,
    /// Raw data.
    pub data: &'a [u8],
}

/// The attributes of an object (compact and dense storage).
pub(super) fn attributes<'a>(f: &File<'a>, msgs: &[Msg<'a>]) -> R<Vec<Attr<'a>>> {
    let mut out = Vec::new();
    for m in msgs {
        match m.ty {
            0x0C => out.push(attribute(f, f.body(m)?)?),
            0x15 => {
                let mut c = Cur::new(m.data);
                c.u8()?;
                if c.u8()? & 1 != 0 {
                    c.skip(2)?;
                }
                let heap = f.addr(&mut c)?;
                let names = f.addr(&mut c)?;
                if heap != UNDEF && names != UNDEF {
                    let h = f.fheap(heap)?;
                    for rec in f.btree2(names)? {
                        let id = rec
                            .get(..rec.len().saturating_sub(9))
                            .ok_or_else(|| "short attribute record".to_owned())?;
                        out.push(attribute(f, f.fheap_object(&h, id)?)?);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Parses an attribute message.
fn attribute<'a>(f: &File<'a>, d: &'a [u8]) -> R<Attr<'a>> {
    let mut c = Cur::new(d);
    let v = c.u8()?;
    if !(1..=3).contains(&v) {
        return Err("unknown attribute message version".into());
    }
    let flags = c.u8()?;
    let nn = usize::from(c.u16()?);
    let nt = usize::from(c.u16()?);
    let ns = usize::from(c.u16()?);
    if v == 3 {
        c.skip(1)?;
    }
    let pad = |n: usize| if v == 1 { n.div_ceil(8) * 8 } else { n };
    let name = c.bytes(pad(nn))?;
    let name = String::from_utf8_lossy(name.split(|&b| b == 0).next().unwrap_or_default());
    let tb = c.bytes(pad(nt))?;
    let sb = c.bytes(pad(ns))?;
    let dt = if flags & 1 != 0 {
        let target = f.object(f.shared_addr(tb)?)?;
        let m = target
            .iter()
            .find(|m| m.ty == 3)
            .ok_or_else(|| "shared datatype not found".to_owned())?;
        Dtype::parse(&mut Cur::new(m.data), 0)?
    } else {
        Dtype::parse(&mut Cur::new(tb), 0)?
    };
    if flags & 2 != 0 {
        return Err("shared dataspaces are not supported".into());
    }
    let space = dataspace(f, sb)?;
    let n = space.dims.map_or(Some(0), |d| {
        d.iter()
            .try_fold(1usize, |a, &x| a.checked_mul(usize::try_from(x).ok()?))
    });
    let need = n
        .and_then(|n| n.checked_mul(dt.size()))
        .ok_or_else(|| "attribute is too large".to_owned())?;
    let data = c.bytes(need)?;
    Ok(Attr {
        name: name.into_owned(),
        dt,
        n: n.unwrap_or(0),
        data,
    })
}

/// Decoded values of a dataset, attribute or compound member.
#[derive(Debug, Clone)]
pub(super) enum Values {
    /// Floating point (and integers beyond the `i64` range).
    F(Vec<f64>),
    /// Integers.
    I(Vec<i64>),
    /// Strings.
    T(Vec<String>),
}

impl Values {
    /// Number of values.
    pub fn len(&self) -> usize {
        match self {
            Values::F(v) => v.len(),
            Values::I(v) => v.len(),
            Values::T(v) => v.len(),
        }
    }

    /// Value `i` as text.
    pub fn text(&self, i: usize) -> String {
        match self {
            Values::F(v) => v.get(i).map(f64::to_string),
            Values::I(v) => v.get(i).map(i64::to_string),
            Values::T(v) => v.get(i).cloned(),
        }
        .unwrap_or_default()
    }
}

/// Big-endian unsigned integer of up to 8 bytes.
fn be_uint(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0, |a, &x| (a << 8) | u64::from(x))
}

/// IEEE half precision to `f64`.
fn half(h: u16) -> f64 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = i32::from((h >> 10) & 0x1F);
    let frac = f64::from(h & 0x3FF);
    sign * match exp {
        0 => frac * 2f64.powi(-24),
        31 if frac == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        e => (1.0 + frac / 1024.0) * 2f64.powi(e - 15),
    }
}

/// Decodes `n` elements of type `dt` at byte `off` of every `stride` bytes of `raw`.
pub(super) fn decode(
    f: &File,
    dt: &Dtype,
    raw: &[u8],
    n: usize,
    stride: usize,
    off: usize,
) -> R<Values> {
    let size = dt.size();
    let fits = n == 0
        || (n - 1)
            .checked_mul(stride)
            .and_then(|x| x.checked_add(off)?.checked_add(size))
            .is_some_and(|e| e <= raw.len());
    if !fits {
        return Err("data is shorter than its dataspace".into());
    }
    let el = |i: usize| &raw[i * stride + off..i * stride + off + size];
    Ok(match dt {
        Dtype::Int { signed, be, .. } if size <= 8 => {
            let u: Vec<u64> = (0..n)
                .map(|i| if *be { be_uint(el(i)) } else { le(el(i)) })
                .collect();
            if *signed {
                let sh = 64 - 8 * size as u32;
                Values::I(u.iter().map(|&x| ((x << sh) as i64) >> sh).collect())
            } else if u.iter().all(|&x| i64::try_from(x).is_ok()) {
                Values::I(u.iter().map(|&x| x as i64).collect())
            } else {
                Values::F(u.iter().map(|&x| x as f64).collect())
            }
        }
        Dtype::Float { be, .. } if matches!(size, 2 | 4 | 8) => Values::F(
            (0..n)
                .map(|i| {
                    let u = if *be { be_uint(el(i)) } else { le(el(i)) };
                    match size {
                        2 => half(u as u16),
                        4 => f64::from(f32::from_bits(u as u32)),
                        _ => f64::from_bits(u),
                    }
                })
                .collect(),
        ),
        Dtype::FixStr { .. } => Values::T(
            (0..n)
                .map(|i| {
                    let b = el(i);
                    let b = b.split(|&x| x == 0).next().unwrap_or_default();
                    String::from_utf8_lossy(b).trim_end().to_owned()
                })
                .collect(),
        ),
        Dtype::VarStr { .. } if size >= 8 + f.so => Values::T(
            (0..n)
                .map(|i| {
                    let (len, obj) = vlen(f, el(i))?;
                    let b = obj.get(..len).unwrap_or(obj);
                    let b = b.split(|&x| x == 0).next().unwrap_or_default();
                    Ok(String::from_utf8_lossy(b).into_owned())
                })
                .collect::<R<Vec<_>>>()?,
        ),
        _ => return Err(format!("{} values are not supported", dt.describe())),
    })
}

/// A variable-length element: `(length, heap object)` (empty for a null element).
fn vlen<'a>(f: &File<'a>, e: &[u8]) -> R<(usize, &'a [u8])> {
    let mut c = Cur::new(e);
    let len = c.u32()? as usize;
    let addr = f.addr(&mut c)?;
    let idx = u64::from(c.u32()?);
    if len == 0 || addr == UNDEF || addr == 0 {
        return Ok((0, &[]));
    }
    Ok((len, f.global(addr, idx)?))
}

/// Decodes `n` variable-length sequences of object references (`DIMENSION_LIST`).
pub(super) fn references(f: &File, dt: &Dtype, raw: &[u8], n: usize) -> R<Vec<Vec<u64>>> {
    let Dtype::VarSeq { size, base } = dt else {
        return Err("not a sequence of references".into());
    };
    let Dtype::Ref { size: rs } = **base else {
        return Err("not a sequence of references".into());
    };
    if *size < 8 + f.so || rs != f.so {
        return Err("unsupported reference type".into());
    }
    (0..n)
        .map(|i| {
            let e = raw
                .get(i * size..(i + 1) * size)
                .ok_or_else(|| "attribute data is truncated".to_owned())?;
            let (len, obj) = vlen(f, e)?;
            Ok(obj
                .chunks_exact(rs)
                .take(len)
                .map(|r| f.addr(&mut Cur::new(r)).unwrap_or(UNDEF))
                .collect())
        })
        .collect()
}
