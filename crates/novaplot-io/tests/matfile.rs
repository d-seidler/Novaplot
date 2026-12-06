//! MATLAB MAT-file (Level 5) import (WP-408).
//!
//! Files are built with a minimal writer following "MAT-File Format" (The MathWorks), plus
//! one hand-assembled fixture.

use std::io::Write as _;

use novaplot_data::{Column, ColumnData, Value};
mod common;

use novaplot_data::ColumnRole;
use novaplot_io::matfile::{
    MatImportOptions, MatVarKind, XChoice, catalog_mat_bytes, propose_layout, read_mat_bytes,
    read_mat_bytes_with,
};
use novaplot_io::{Imported, import_all};

// Data types and classes from the format description (Tables 1-1 and 1-3).
const MI_INT8: u32 = 1;
const MI_UINT8: u32 = 2;
const MI_INT16: u32 = 3;
const MI_UINT16: u32 = 4;
const MI_INT32: u32 = 5;
const MI_UINT32: u32 = 6;
const MI_SINGLE: u32 = 7;
const MI_DOUBLE: u32 = 9;
const MI_INT64: u32 = 12;
const MI_UINT64: u32 = 13;
const MI_MATRIX: u32 = 14;
const MI_COMPRESSED: u32 = 15;
const MI_UTF8: u32 = 16;

const MX_CELL: u32 = 1;
const MX_STRUCT: u32 = 2;
const MX_CHAR: u32 = 4;
const MX_SPARSE: u32 = 5;
const MX_DOUBLE: u32 = 6;
const MX_SINGLE: u32 = 7;
const MX_INT8: u32 = 8;
const MX_UINT8: u32 = 9;
const MX_INT16: u32 = 10;
const MX_UINT16: u32 = 11;
const MX_INT32: u32 = 12;
const MX_UINT32: u32 = 13;
const MX_INT64: u32 = 14;
const MX_UINT64: u32 = 15;

const COMPLEX: u32 = 0x0800;
const LOGICAL: u32 = 0x0200;

/// Minimal MAT-file writer in either byte order.
#[derive(Clone, Copy)]
struct W {
    be: bool,
}

impl W {
    fn u32(self, v: u32) -> [u8; 4] {
        if self.be {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    }

    /// A data element in the normal format, padded to 8 bytes.
    fn el(self, ty: u32, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(self.u32(ty));
        out.extend(self.u32(body.len() as u32));
        out.extend(body);
        out.resize(out.len().next_multiple_of(8), 0);
        out
    }

    /// A small data element (≤ 4 bytes of data packed into the tag).
    fn small(self, ty: u32, body: &[u8]) -> Vec<u8> {
        assert!(body.len() <= 4);
        let mut out = Vec::new();
        out.extend(self.u32((body.len() as u32) << 16 | ty));
        out.extend(body);
        out.resize(8, 0);
        out
    }

    /// Values converted to the storage type `ty`.
    fn nums(self, ty: u32, v: &[f64]) -> Vec<u8> {
        let mut out = Vec::new();
        for &x in v {
            macro_rules! put {
                ($t:ty) => {
                    out.extend(if self.be {
                        (x as $t).to_be_bytes()
                    } else {
                        (x as $t).to_le_bytes()
                    })
                };
            }
            match ty {
                MI_INT8 => put!(i8),
                MI_UINT8 | MI_UTF8 => put!(u8),
                MI_INT16 => put!(i16),
                MI_UINT16 => put!(u16),
                MI_INT32 => put!(i32),
                MI_UINT32 => put!(u32),
                MI_SINGLE => put!(f32),
                MI_DOUBLE => put!(f64),
                MI_INT64 => put!(i64),
                MI_UINT64 => put!(u64),
                _ => unreachable!(),
            }
        }
        out
    }

    /// An `miMATRIX` element: flags, dimensions, name and the given sub-elements.
    fn matrix(self, name: &str, flags: u32, dims: &[i32], parts: &[Vec<u8>]) -> Vec<u8> {
        let mut body = self.el(MI_UINT32, &[self.u32(flags), [0; 4]].concat());
        let dims: Vec<u8> = dims.iter().flat_map(|&d| self.u32(d as u32)).collect();
        body.extend(self.el(MI_INT32, &dims));
        if name.len() <= 4 && !name.is_empty() {
            body.extend(self.small(MI_INT8, name.as_bytes()));
        } else {
            body.extend(self.el(MI_INT8, name.as_bytes()));
        }
        for p in parts {
            body.extend(p);
        }
        self.el(MI_MATRIX, &body)
    }

    fn numeric(self, name: &str, class: u32, ty: u32, dims: &[i32], v: &[f64]) -> Vec<u8> {
        self.matrix(name, class, dims, &[self.el(ty, &self.nums(ty, v))])
    }

    fn char(self, name: &str, dims: &[i32], text: &str) -> Vec<u8> {
        let codes: Vec<f64> = text.chars().map(|c| f64::from(c as u32)).collect();
        self.numeric(name, MX_CHAR, MI_UINT16, dims, &codes)
    }

    /// The 128-byte header followed by `elements`.
    fn file(self, elements: &[Vec<u8>]) -> Vec<u8> {
        let mut out =
            format!("MATLAB 5.0 MAT-file, Platform: test, Created on: {}", 0).into_bytes();
        out.resize(116, b' ');
        out.extend([0; 8]);
        if self.be {
            out.extend([0x01, 0x00]);
            out.extend(b"MI");
        } else {
            out.extend([0x00, 0x01]);
            out.extend(b"IM");
        }
        for e in elements {
            out.extend(e);
        }
        out
    }
}

const LE: W = W { be: false };
const BE: W = W { be: true };

fn read(bytes: &[u8]) -> Imported {
    read_mat_bytes(bytes, "test").unwrap()
}

fn col<'a>(imp: &'a Imported, long: &str) -> &'a Column {
    imp.columns
        .iter()
        .find(|c| c.meta.long_name == long)
        .unwrap_or_else(|| panic!("no column {long}"))
}

fn texts(c: &Column) -> Vec<String> {
    (0..c.len())
        .map(|i| match c.get(i).unwrap() {
            Value::Text(s) => s.to_string(),
            v => panic!("not text: {v:?}"),
        })
        .collect()
}

/// A zlib stream of `data` (deflate from the `zip` crate, header and Adler-32 added here).
fn zlib(data: &[u8]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    w.start_file("a", opts).unwrap();
    w.write_all(data).unwrap();
    let bytes = w.finish().unwrap().into_inner();
    let size = u32::from_le_bytes(bytes[18..22].try_into().unwrap()) as usize;
    let start = 30
        + u16::from_le_bytes([bytes[26], bytes[27]]) as usize
        + u16::from_le_bytes([bytes[28], bytes[29]]) as usize;
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    let mut out = vec![0x78, 0x9c];
    out.extend(&bytes[start..start + size]);
    out.extend((b << 16 | a).to_be_bytes());
    out
}

#[test]
fn hand_assembled_fixture() {
    // A little-endian file holding `x = [1 2 3]` (1×3 double), assembled by hand.
    let mut f = b"MATLAB 5.0 MAT-file".to_vec();
    f.resize(116, b' '); // descriptive text, blank-padded to 116 bytes
    f.extend([0; 8]); // subsystem data offset: none
    f.extend([0x00, 0x01]); // version 0x0100, little-endian
    f.extend(*b"IM"); // endian indicator: 'MI' written as a little-endian u16
    #[rustfmt::skip]
    f.extend([
        14, 0, 0, 0,   72, 0, 0, 0,   // miMATRIX, 72 bytes follow
        6, 0, 0, 0,    8, 0, 0, 0,    // miUINT32, 8 bytes: array flags
        6, 0, 0, 0,    0, 0, 0, 0,    //   class mxDOUBLE_CLASS (6), no flags; nzmax 0
        5, 0, 0, 0,    8, 0, 0, 0,    // miINT32, 8 bytes: dimensions
        1, 0, 0, 0,    3, 0, 0, 0,    //   1 × 3
        1, 0, 1, 0,    b'x', 0, 0, 0, // small element: miINT8 (1), 1 byte: name "x"
        9, 0, 0, 0,    24, 0, 0, 0,   // miDOUBLE, 24 bytes: real part
    ]);
    for v in [1.0f64, 2.0, 3.0] {
        f.extend(v.to_le_bytes());
    }
    assert_eq!(f.len(), 128 + 80);
    let imp = read(&f);
    assert_eq!(imp.columns.len(), 1);
    assert_eq!(imp.columns[0].meta.long_name, "x");
    assert_eq!(imp.columns[0].meta.short_name, "A");
    assert_eq!(imp.columns[0].to_f64_vec(), [1.0, 2.0, 3.0]);
    assert_eq!(
        imp.metadata[0],
        ("header".into(), "MATLAB 5.0 MAT-file".into())
    );
    // The writer gives the same bytes.
    assert_eq!(
        LE.file(&[LE.numeric("x", MX_DOUBLE, MI_DOUBLE, &[1, 3], &[1.0, 2.0, 3.0])])[128..],
        f[128..]
    );
}

#[test]
fn numeric_classes() {
    let v = [-3.0, 0.0, 7.0];
    let u = [0.0, 1.0, 200.0];
    let cases = [
        ("d", MX_DOUBLE, MI_DOUBLE, &v),
        ("d8", MX_DOUBLE, MI_UINT8, &u), // MATLAB stores small integers compactly
        ("s", MX_SINGLE, MI_SINGLE, &v),
        ("i8", MX_INT8, MI_INT8, &v),
        ("u8", MX_UINT8, MI_UINT8, &u),
        ("i16", MX_INT16, MI_INT16, &v),
        ("u16", MX_UINT16, MI_UINT16, &u),
        ("i32", MX_INT32, MI_INT32, &v),
        ("u32", MX_UINT32, MI_UINT32, &u),
        ("i64", MX_INT64, MI_INT64, &v),
        ("u64", MX_UINT64, MI_UINT64, &u),
    ];
    for w in [LE, BE] {
        let els: Vec<_> = cases
            .iter()
            .map(|(n, c, t, x)| w.numeric(n, *c, *t, &[3, 1], *x))
            .collect();
        let imp = read(&w.file(&els));
        assert_eq!(imp.columns.len(), cases.len());
        for (n, c, _, x) in cases {
            let column = col(&imp, n);
            assert_eq!(column.to_f64_vec(), x.to_vec(), "{n}");
            let int = matches!(column.data(), ColumnData::I64(_));
            assert_eq!(int, c != MX_DOUBLE && c != MX_SINGLE, "{n}");
        }
    }
}

#[test]
fn int64_extremes_are_exact() {
    let mut body = Vec::new();
    for v in [i64::MIN, -1, i64::MAX] {
        body.extend(v.to_le_bytes());
    }
    let i = LE.matrix("i", MX_INT64, &[1, 3], &[LE.el(MI_INT64, &body)]);
    let mut body = Vec::new();
    for v in [0u64, u64::MAX] {
        body.extend(v.to_le_bytes());
    }
    let u = LE.matrix("u", MX_UINT64, &[1, 2], &[LE.el(MI_UINT64, &body)]);
    let imp = read(&LE.file(&[i, u]));
    let got: Vec<Value> = (0..3).map(|k| col(&imp, "i").get(k).unwrap()).collect();
    let want: Vec<Value> = (0..3)
        .map(|k| {
            Column::from_i64(vec![i64::MIN, -1, i64::MAX])
                .get(k)
                .unwrap()
        })
        .collect();
    assert_eq!(got, want);
    assert_eq!(col(&imp, "u").to_f64_vec(), [0.0, u64::MAX as f64]);
    assert!(imp.warnings[0].contains("'u'"), "{:?}", imp.warnings);
}

#[test]
fn matrix_complex_and_logical() {
    // 3 × 2 matrix, column-major: columns [1 2 3] and [4 5 6].
    let m = LE.numeric(
        "m",
        MX_DOUBLE,
        MI_DOUBLE,
        &[3, 2],
        &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
    );
    let z = LE.matrix(
        "z",
        MX_DOUBLE | COMPLEX,
        &[2, 1],
        &[
            LE.el(MI_DOUBLE, &LE.nums(MI_DOUBLE, &[1.0, -2.0])),
            LE.el(MI_INT8, &LE.nums(MI_INT8, &[3.0, 4.0])),
        ],
    );
    let b = LE.numeric(
        "flag",
        MX_UINT8 | LOGICAL,
        MI_UINT8,
        &[1, 3],
        &[1.0, 0.0, 1.0],
    );
    // A 2×2×2 array is read as 2 × 4 columns.
    let a3 = LE.numeric(
        "a3",
        MX_DOUBLE,
        MI_UINT8,
        &[2, 2, 2],
        &[1., 2., 3., 4., 5., 6., 7., 8.],
    );
    let imp = read(&LE.file(&[m, z, b, a3]));
    assert_eq!(col(&imp, "m(:,1)").to_f64_vec(), [1.0, 2.0, 3.0]);
    assert_eq!(col(&imp, "m(:,2)").to_f64_vec(), [4.0, 5.0, 6.0]);
    assert_eq!(col(&imp, "z (re)").to_f64_vec(), [1.0, -2.0]);
    assert_eq!(col(&imp, "z (im)").to_f64_vec(), [3.0, 4.0]);
    let flag = col(&imp, "flag");
    assert!(matches!(flag.data(), ColumnData::F64(_)));
    assert_eq!(flag.to_f64_vec(), [1.0, 0.0, 1.0]);
    assert_eq!(col(&imp, "a3(:,4)").to_f64_vec(), [7.0, 8.0]);
    assert!(
        imp.warnings
            .iter()
            .any(|w| w.contains("'a3' has 3 dimensions"))
    );
    let names: Vec<_> = imp
        .columns
        .iter()
        .map(|c| c.meta.short_name.as_str())
        .collect();
    assert_eq!(names[..3], ["A", "B", "C"]);
}

#[test]
fn char_cellstr_and_struct() {
    for w in [LE, BE] {
        // 2 × 3 char array, column-major: rows "abc" and "dé ".
        let c = w.char("c", &[2, 3], "adbéc ");
        // UTF-8 stored single string.
        let u = w.matrix("u", MX_CHAR, &[1, 5], &[w.el(MI_UTF8, "µm/s²".as_bytes())]);
        let cell = w.matrix(
            "names",
            MX_CELL,
            &[1, 3],
            &[
                w.char("", &[1, 3], "one"),
                w.char("", &[1, 5], "three"),
                w.char("", &[0, 0], ""),
            ],
        );
        let mixed = w.matrix(
            "mixed",
            MX_CELL,
            &[1, 2],
            &[
                w.char("", &[1, 1], "a"),
                w.numeric("", MX_DOUBLE, MI_DOUBLE, &[1, 2], &[1.0, 2.0]),
            ],
        );
        let nums = w.matrix(
            "nums",
            MX_CELL,
            &[2, 1],
            &[
                w.numeric("", MX_DOUBLE, MI_DOUBLE, &[1, 1], &[1.5]),
                w.numeric("", MX_INT8, MI_INT8, &[1, 1], &[-2.0]),
            ],
        );
        // s.a = [1 2 3], s.name = 'hi', s.inner = struct('q', 1) (nested: skipped).
        let field_names = |names: &[&str]| {
            let mut b = Vec::new();
            for n in names {
                let mut f = n.as_bytes().to_vec();
                f.resize(8, 0);
                b.extend(f);
            }
            b
        };
        let inner = w.matrix(
            "",
            MX_STRUCT,
            &[1, 1],
            &[
                w.small(MI_INT32, &w.u32(8)),
                w.el(MI_INT8, &field_names(&["q"])),
                w.numeric("", MX_DOUBLE, MI_DOUBLE, &[1, 1], &[1.0]),
            ],
        );
        let s = w.matrix(
            "s",
            MX_STRUCT,
            &[1, 1],
            &[
                w.small(MI_INT32, &w.u32(8)),
                w.el(MI_INT8, &field_names(&["a", "name", "inner"])),
                w.numeric("", MX_DOUBLE, MI_DOUBLE, &[1, 3], &[1.0, 2.0, 3.0]),
                w.char("", &[1, 2], "hi"),
                inner,
            ],
        );
        // A 1 × 2 struct array with fields v (scalar) and t (string).
        let arr = w.matrix(
            "p",
            MX_STRUCT,
            &[1, 2],
            &[
                w.small(MI_INT32, &w.u32(8)),
                w.el(MI_INT8, &field_names(&["v", "t"])),
                w.numeric("", MX_DOUBLE, MI_DOUBLE, &[1, 1], &[10.0]),
                w.char("", &[1, 1], "x"),
                w.numeric("", MX_DOUBLE, MI_DOUBLE, &[1, 1], &[20.0]),
                w.char("", &[1, 2], "yz"),
            ],
        );
        let sparse = w.matrix("sp", MX_SPARSE, &[2, 2], &[]);
        let imp = read(&w.file(&[c, u, cell, mixed, nums, s, arr, sparse]));
        assert_eq!(texts(col(&imp, "c")), ["abc", "dé"]);
        assert_eq!(texts(col(&imp, "u")), ["µm/s²"]);
        assert_eq!(texts(col(&imp, "names")), ["one", "three", ""]);
        assert_eq!(col(&imp, "nums").to_f64_vec(), [1.5, -2.0]);
        assert_eq!(col(&imp, "s.a").to_f64_vec(), [1.0, 2.0, 3.0]);
        assert_eq!(texts(col(&imp, "s.name")), ["hi"]);
        assert_eq!(col(&imp, "p.v").to_f64_vec(), [10.0, 20.0]);
        assert_eq!(texts(col(&imp, "p.t")), ["x", "yz"]);
        for missing in ["mixed", "s.inner", "s.inner.q", "sp"] {
            assert!(imp.columns.iter().all(|c| c.meta.long_name != missing));
        }
        let w = imp.warnings.join("\n");
        assert!(w.contains("'mixed'"), "{w}");
        assert!(w.contains("'s.inner'"), "{w}");
        assert!(w.contains("'sp' is a sparse matrix"), "{w}");
    }
}

#[test]
fn compressed_elements() {
    for w in [LE, BE] {
        let plain = w.numeric("y", MX_DOUBLE, MI_DOUBLE, &[100, 1], &[0.25; 100]);
        let packed = zlib(&plain);
        let mut el = Vec::new();
        el.extend(w.u32(MI_COMPRESSED));
        el.extend(w.u32(packed.len() as u32));
        el.extend(&packed); // compressed elements are not padded
        let second = w.char("t", &[1, 2], "ok");
        let imp = read(&w.file(&[el, second]));
        assert_eq!(col(&imp, "y").to_f64_vec(), vec![0.25; 100]);
        assert_eq!(texts(col(&imp, "t")), ["ok"]);
    }
}

#[test]
fn big_endian_matches_little_endian() {
    let make = |w: W| {
        w.file(&[
            w.numeric("x", MX_DOUBLE, MI_DOUBLE, &[4, 1], &[0.5, -1.0, 1e300, 2.0]),
            w.numeric("n", MX_INT16, MI_INT16, &[1, 4], &[-300.0, 1.0, 2.0, 300.0]),
        ])
    };
    let (le, be) = (make(LE), make(BE));
    assert_ne!(le, be);
    assert_eq!(&be[126..128], b"MI");
    let (a, b) = (read(&le), read(&be));
    assert_eq!(a.columns, b.columns);
    assert_eq!(b.columns[1].to_f64_vec(), [-300.0, 1.0, 2.0, 300.0]);
}

#[test]
fn hdf5_based_v73_is_detected() {
    // MAT v7.3: 128-byte header (version 0x0200), user block up to 512, HDF5 superblock.
    let mut f = b"MATLAB 7.3 MAT-file, Platform: GLNXA64, HDF5 schema 1.00 .".to_vec();
    f.resize(116, b' ');
    f.extend([0; 8]);
    f.extend([0x00, 0x02]);
    f.extend(b"IM");
    f.resize(512, 0);
    f.extend(b"\x89HDF\r\n\x1a\n");
    f.resize(1024, 0);
    let e = read_mat_bytes(&f, "x").unwrap_err().to_string();
    assert!(
        e.contains("HDF5-based file") && e.contains("version 7.3"),
        "{e}"
    );
    // Just the version field also identifies it.
    let e = read_mat_bytes(&f[..128], "x").unwrap_err().to_string();
    assert!(e.contains("HDF5-based"), "{e}");
}

#[test]
fn truncated_and_corrupt_files_give_errors() {
    let w = LE;
    let plain = w.numeric("y", MX_DOUBLE, MI_DOUBLE, &[20, 1], &[1.0; 20]);
    let packed = zlib(&plain);
    let mut comp = Vec::new();
    comp.extend(w.u32(MI_COMPRESSED));
    comp.extend(w.u32(packed.len() as u32));
    comp.extend(&packed);
    let file = w.file(&[
        w.numeric("x", MX_DOUBLE, MI_DOUBLE, &[3, 2], &[1.0; 6]),
        w.char("c", &[2, 2], "abcd"),
        comp,
    ]);
    let full = read(&file).columns.len();
    assert_eq!(full, 4);
    for n in 0..file.len() {
        // Cuts inside a variable are errors; a cut at a variable boundary loses the rest.
        match read_mat_bytes(&file[..n], "t") {
            Ok(imp) => assert!(imp.columns.len() < full, "cut at {n}"),
            Err(e) => assert!(!e.to_string().is_empty()),
        }
    }
    let mut bad = file.clone();
    for i in 128..bad.len() {
        for x in [0xff, 0x80, 0x01] {
            let old = bad[i];
            bad[i] ^= x;
            let _ = read_mat_bytes(&bad, "t"); // must not panic
            bad[i] = old;
        }
    }
    assert!(read_mat_bytes(b"not a mat file", "t").is_err());
    common::assert_no_panic("mat", &file, |b| {
        let _ = read_mat_bytes(b, "t");
    });
}

#[test]
fn import_all_dispatches_mat() {
    let path = std::env::temp_dir().join(format!("novaplot-io-mat-{}.mat", std::process::id()));
    std::fs::write(
        &path,
        LE.file(&[LE.numeric("x", MX_DOUBLE, MI_DOUBLE, &[2, 1], &[1.0, 2.0])]),
    )
    .unwrap();
    let imp = import_all(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(imp.len(), 1);
    assert_eq!(imp[0].columns[0].to_f64_vec(), [1.0, 2.0]);
    assert_eq!(imp[0].source.as_deref(), Some(path.as_path()));
    assert!(imp[0].name.starts_with("novaplot-io-mat-"));
}

fn read_with(bytes: &[u8], options: &MatImportOptions) -> Vec<Imported> {
    read_mat_bytes_with(bytes, "f", options).unwrap()
}

fn names(imp: &Imported) -> Vec<&str> {
    imp.columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect()
}

fn meta<'a>(imp: &'a Imported, key: &str) -> Option<&'a str> {
    imp.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// Field names as a struct stores them (8 bytes each).
fn field_names(names: &[&str]) -> Vec<u8> {
    names
        .iter()
        .flat_map(|n| {
            let mut f = n.as_bytes().to_vec();
            f.resize(8, 0);
            f
        })
        .collect()
}

/// A struct (array) `name` of `dims` with `fields`; `values` element-major.
fn strukt(w: W, name: &str, dims: &[i32], fields: &[&str], values: Vec<Vec<u8>>) -> Vec<u8> {
    let mut parts = vec![
        w.small(MI_INT32, &w.u32(8)),
        w.el(MI_INT8, &field_names(fields)),
    ];
    parts.extend(values);
    w.matrix(name, MX_STRUCT, dims, &parts)
}

#[test]
fn layout_groups_by_length_with_named_x_and_scalars_as_metadata() {
    let w = LE;
    let file = w.file(&[
        w.numeric("amp", MX_DOUBLE, MI_DOUBLE, &[4, 1], &[1.0, 2.0, 3.0, 4.0]),
        w.numeric(
            "freq",
            MX_DOUBLE,
            MI_DOUBLE,
            &[1, 4],
            &[10.0, 20.0, 30.0, 40.0],
        ),
        w.numeric("ref", MX_DOUBLE, MI_DOUBLE, &[2, 1], &[5.0, 6.0]),
        w.numeric("gain", MX_INT16, MI_INT16, &[1, 1], &[3.0]),
        w.char("note", &[1, 2], "ok"),
    ]);
    let t = read_with(&file, &MatImportOptions::default());
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].name, "f");
    assert_eq!(names(&t[0]), ["freq", "amp"]);
    assert_eq!(t[0].columns[0].meta.role, ColumnRole::X);
    assert_eq!(t[0].columns[1].meta.short_name, "B");
    assert_eq!(meta(&t[0], "gain"), Some("3"));
    assert_eq!(meta(&t[0], "note"), Some("ok"));
    assert_eq!(t[1].name, "f n=2");
    assert_eq!(meta(&t[1], "sheet"), Some("n=2"));
    // No X found: all columns are Y.
    assert_eq!(names(&t[1]), ["ref"]);
    assert_eq!(t[1].columns[0].meta.role, ColumnRole::Y);

    // X chosen by hand, none for the second group, scalars as columns.
    let opts = MatImportOptions {
        x: XChoice::Variable("amp".into()),
        group_x: vec![("n=2".into(), XChoice::None)],
        scalars_as_columns: true,
        ..MatImportOptions::default()
    };
    let t = read_with(&file, &opts);
    assert_eq!(names(&t[0]), ["amp", "freq", "gain", "note"]);
    assert_eq!(col(&t[0], "gain").len(), 1);
}

#[test]
fn layout_time_column_from_sample_rate_or_interval() {
    let w = LE;
    let file = w.file(&[
        w.numeric("sig", MX_SINGLE, MI_SINGLE, &[4, 1], &[0.0, 1.0, 0.0, -1.0]),
        w.numeric("fs", MX_DOUBLE, MI_DOUBLE, &[1, 1], &[1000.0]),
        w.numeric("dt", MX_DOUBLE, MI_DOUBLE, &[1, 1], &[0.5]),
    ]);
    let t = read_with(&file, &MatImportOptions::default());
    assert_eq!(t.len(), 1);
    assert_eq!(names(&t[0]), ["t", "sig"]);
    assert_eq!(t[0].columns[0].meta.units, "s");
    assert_eq!(t[0].columns[0].to_f64_vec(), [0.0, 0.001, 0.002, 0.003]);
    let opts = MatImportOptions {
        x: XChoice::parse("dt:dt"),
        ..MatImportOptions::default()
    };
    let t = read_with(&file, &opts);
    assert_eq!(t[0].columns[0].to_f64_vec(), [0.0, 0.5, 1.0, 1.5]);
    // A missing or non-positive scalar gives a warning, no time column.
    let opts = MatImportOptions {
        x: XChoice::SampleRate("nope".into()),
        ..MatImportOptions::default()
    };
    let t = read_with(&file, &opts);
    assert_eq!(names(&t[0]), ["sig"]);
    assert!(t[0].warnings.join(" ").contains("'nope'"));
}

#[test]
fn layout_flattens_nested_structs_and_struct_array_elements() {
    let w = LE;
    let num = |v: &[f64]| w.numeric("", MX_DOUBLE, MI_DOUBLE, &[v.len() as i32, 1], v);
    // cfg.daq.fs = 10, cfg.daq.chan.name = 'A', data.t / data.v (3 rows).
    let chan = strukt(w, "", &[1, 1], &["name"], vec![w.char("", &[1, 1], "A")]);
    let daq = strukt(w, "", &[1, 1], &["fs", "chan"], vec![num(&[10.0]), chan]);
    let cfg = strukt(w, "cfg", &[1, 1], &["daq"], vec![daq]);
    let data = strukt(
        w,
        "data",
        &[1, 1],
        &["t", "v"],
        vec![num(&[0.0, 1.0, 2.0]), num(&[5.0, 6.0, 7.0])],
    );
    // A struct array whose elements hold vectors: one table per element.
    let runs = strukt(
        w,
        "run",
        &[1, 2],
        &["x", "y"],
        vec![
            num(&[1.0, 2.0]),
            num(&[3.0, 4.0]),
            num(&[1.0, 2.0]),
            num(&[5.0, 6.0]),
        ],
    );
    let file = w.file(&[cfg, data, runs]);
    let vars = catalog_mat_bytes(&file).unwrap();
    let listed: Vec<&str> = vars.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(
        listed,
        [
            "cfg.daq.fs",
            "cfg.daq.chan.name",
            "data.t",
            "data.v",
            "run(1).x",
            "run(1).y",
            "run(2).x",
            "run(2).y"
        ]
    );
    let t = read_with(&file, &MatImportOptions::default());
    assert_eq!(t.len(), 3);
    assert_eq!(names(&t[0]), ["data.t", "data.v"]);
    assert_eq!(meta(&t[0], "cfg.daq.fs"), Some("10"));
    assert_eq!(meta(&t[0], "cfg.daq.chan.name"), Some("A"));
    assert_eq!(t[1].name, "f run(1)");
    assert_eq!(names(&t[1]), ["run(1).x", "run(1).y"]);
    assert_eq!(t[2].columns[1].to_f64_vec(), [5.0, 6.0]);
}

#[test]
fn catalog_and_selection_read_only_chosen_variables() {
    let w = LE;
    let plain = w.numeric("big", MX_DOUBLE, MI_DOUBLE, &[1000, 1], &[0.25; 1000]);
    let packed = zlib(&plain);
    let mut comp = Vec::new();
    comp.extend(w.u32(MI_COMPRESSED));
    comp.extend(w.u32(packed.len() as u32));
    comp.extend(&packed);
    // The same variable, its compressed data damaged after the header.
    let mut bad = comp.clone();
    let n = bad.len();
    bad[n - 2] ^= 0xff;
    let file = w.file(&[
        comp.clone(),
        w.numeric("x", MX_DOUBLE, MI_DOUBLE, &[3, 1], &[1.0, 2.0, 3.0]),
        w.numeric("y", MX_INT32, MI_INT32, &[3, 1], &[7.0, 8.0, 9.0]),
        bad,
    ]);
    let vars = catalog_mat_bytes(&file).unwrap();
    assert_eq!(vars.len(), 4);
    assert_eq!(vars[0].name, "big");
    assert_eq!(vars[0].size(), "1000 × 1");
    assert_eq!(vars[0].kind, MatVarKind::Numeric);
    assert_eq!(
        vars[0].preview.as_deref(),
        Some("0.25, 0.25, 0.25, 0.25, 0.25, …")
    );
    assert_eq!(vars[2].class, "int32");
    assert_eq!(vars[2].preview.as_deref(), Some("7, 8, 9"));
    // Reading everything fails on the damaged variable; leaving it out works.
    assert!(read_mat_bytes_with(&file, "f", &MatImportOptions::default()).is_err());
    let opts = MatImportOptions {
        variables: Some(vec!["y".into(), "x".into()]),
        ..MatImportOptions::default()
    };
    let t = read_with(&file, &opts);
    assert_eq!(t.len(), 1);
    assert_eq!(names(&t[0]), ["x", "y"]);
    assert_eq!(t[0].columns[0].meta.role, ColumnRole::X);
    let layout = propose_layout(&vars);
    assert_eq!(layout.groups[0].key, "n=1000");
    assert_eq!(layout.groups[1].x, XChoice::Variable("x".into()));
    // Nothing chosen that exists.
    let opts = MatImportOptions {
        variables: Some(vec!["none".into()]),
        ..MatImportOptions::default()
    };
    let e = read_mat_bytes_with(&file, "f", &opts).unwrap_err();
    assert!(e.to_string().contains("no importable variables"), "{e}");
}

#[test]
fn write_mat_reads_back() {
    let file = novaplot_io::matfile::write_mat(&[
        ("time", &[3, 1], &[0.0, 0.5, 1.0]),
        ("m", &[3, 2], &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
        ("k", &[1, 1], &[2.5]),
    ]);
    let t = read_with(&file, &MatImportOptions::default());
    assert_eq!(names(&t[0]), ["time", "m(:,1)", "m(:,2)"]);
    assert_eq!(t[0].columns[2].to_f64_vec(), [4.0, 5.0, 6.0]);
    assert_eq!(meta(&t[0], "k"), Some("2.5"));
}
