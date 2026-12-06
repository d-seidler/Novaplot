//! NetCDF classic (CDF-1) and 64-bit offset (CDF-2) import (WP-408).
//!
//! Files are built with a minimal writer following "NetCDF Classic and 64-bit Offset File
//! Format" (Unidata), plus one hand-assembled fixture.

use novaplot_data::{Column, ColumnData, Value};
mod common;

use novaplot_io::netcdf::read_netcdf_bytes;
use novaplot_io::{Imported, import_all};

const NC_BYTE: u32 = 1;
const NC_CHAR: u32 = 2;
const NC_SHORT: u32 = 3;
const NC_INT: u32 = 4;
const NC_FLOAT: u32 = 5;
const NC_DOUBLE: u32 = 6;

/// An attribute value.
#[derive(Clone)]
enum A {
    Text(&'static str),
    Short(Vec<i16>),
    Float(Vec<f32>),
    Double(Vec<f64>),
}

impl A {
    fn encode(&self) -> (u32, u32, Vec<u8>) {
        match self {
            A::Text(s) => (NC_CHAR, s.len() as u32, s.as_bytes().to_vec()),
            A::Short(v) => (
                NC_SHORT,
                v.len() as u32,
                v.iter().flat_map(|x| x.to_be_bytes()).collect(),
            ),
            A::Float(v) => (
                NC_FLOAT,
                v.len() as u32,
                v.iter().flat_map(|x| x.to_be_bytes()).collect(),
            ),
            A::Double(v) => (
                NC_DOUBLE,
                v.len() as u32,
                v.iter().flat_map(|x| x.to_be_bytes()).collect(),
            ),
        }
    }
}

struct V {
    name: &'static str,
    dims: Vec<u32>,
    atts: Vec<(&'static str, A)>,
    ty: u32,
    /// Big-endian data, all records concatenated for record variables.
    data: Vec<u8>,
}

/// Minimal NetCDF classic writer.
struct Nc {
    version: u8,
    /// `None` writes the streaming marker.
    numrecs: Option<u32>,
    dims: Vec<(&'static str, u32)>,
    gatts: Vec<(&'static str, A)>,
    vars: Vec<V>,
}

fn pad4(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}

fn name(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u32).to_be_bytes());
    out.extend(s.as_bytes());
    pad4(out);
}

fn atts(out: &mut Vec<u8>, atts: &[(&str, A)]) {
    if atts.is_empty() {
        out.extend([0; 8]);
        return;
    }
    out.extend(0x0Cu32.to_be_bytes());
    out.extend((atts.len() as u32).to_be_bytes());
    for (n, a) in atts {
        name(out, n);
        let (ty, count, data) = a.encode();
        out.extend(ty.to_be_bytes());
        out.extend(count.to_be_bytes());
        out.extend(data);
        pad4(out);
    }
}

impl Nc {
    fn is_record(&self, v: &V) -> bool {
        v.dims
            .first()
            .is_some_and(|&d| self.dims[d as usize].1 == 0)
    }

    fn records(&self) -> usize {
        self.numrecs.unwrap_or(0) as usize
    }

    fn header(&self, begins: &[u64]) -> Vec<u8> {
        let mut out = b"CDF".to_vec();
        out.push(self.version);
        out.extend(self.numrecs.unwrap_or(u32::MAX).to_be_bytes());
        if self.dims.is_empty() {
            out.extend([0; 8]);
        } else {
            out.extend(0x0Au32.to_be_bytes());
            out.extend((self.dims.len() as u32).to_be_bytes());
            for (n, len) in &self.dims {
                name(&mut out, n);
                out.extend(len.to_be_bytes());
            }
        }
        atts(&mut out, &self.gatts);
        out.extend(0x0Bu32.to_be_bytes());
        out.extend((self.vars.len() as u32).to_be_bytes());
        for (v, &begin) in self.vars.iter().zip(begins) {
            name(&mut out, v.name);
            out.extend((v.dims.len() as u32).to_be_bytes());
            for d in &v.dims {
                out.extend(d.to_be_bytes());
            }
            atts(&mut out, &v.atts);
            out.extend(v.ty.to_be_bytes());
            out.extend((self.record_len(v).next_multiple_of(4) as u32).to_be_bytes());
            if self.version == 1 {
                out.extend((begin as u32).to_be_bytes());
            } else {
                out.extend(begin.to_be_bytes());
            }
        }
        out
    }

    /// Bytes of one record (or of the whole fixed-size variable).
    fn record_len(&self, v: &V) -> usize {
        if self.is_record(v) {
            v.data.len() / self.records().max(1)
        } else {
            v.data.len()
        }
    }

    fn build(&self) -> Vec<u8> {
        let header_len = self.header(&vec![0; self.vars.len()]).len();
        let mut begins = vec![0u64; self.vars.len()];
        let mut pos = header_len;
        for (i, v) in self.vars.iter().enumerate() {
            if !self.is_record(v) {
                begins[i] = pos as u64;
                pos += v.data.len().next_multiple_of(4);
            }
        }
        let rec: Vec<usize> = (0..self.vars.len())
            .filter(|&i| self.is_record(&self.vars[i]))
            .collect();
        let single = rec.len() == 1;
        for &i in &rec {
            begins[i] = pos as u64;
            let n = self.record_len(&self.vars[i]);
            pos += if single { n } else { n.next_multiple_of(4) };
        }
        let mut out = self.header(&begins);
        for v in &self.vars {
            if !self.is_record(v) {
                out.extend(&v.data);
                pad4(&mut out);
            }
        }
        for r in 0..self.records() {
            for &i in &rec {
                let n = self.record_len(&self.vars[i]);
                out.extend(&self.vars[i].data[r * n..(r + 1) * n]);
                if !single {
                    pad4(&mut out);
                }
            }
        }
        out
    }
}

fn f64s(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
fn i16s(v: &[i16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
fn i32s(v: &[i32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}

fn texts(c: &Column) -> Vec<String> {
    (0..c.len())
        .map(|i| match c.get(i).unwrap() {
            Value::Text(s) => s.to_string(),
            v => panic!("not text: {v:?}"),
        })
        .collect()
}

fn col<'a>(t: &'a Imported, long: &str) -> &'a Column {
    t.columns
        .iter()
        .find(|c| c.meta.long_name == long)
        .unwrap_or_else(|| panic!("no column {long} in {}", t.name))
}

fn table<'a>(tables: &'a [Imported], name: &str) -> &'a Imported {
    tables
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no table {name}"))
}

fn meta<'a>(t: &'a Imported, key: &str) -> &'a str {
    &t.metadata.iter().find(|(k, _)| k == key).unwrap().1
}

/// Asserts equality with NaN equal to NaN.
fn assert_values(got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!(g == w || (g.is_nan() && w.is_nan()), "{got:?} vs {want:?}");
    }
}

#[test]
fn hand_assembled_cdf1_fixture() {
    #[rustfmt::skip]
    let mut f: Vec<u8> = vec![
        b'C', b'D', b'F', 1,          // magic, CDF-1
        0, 0, 0, 0,                   // numrecs = 0
        0, 0, 0, 0x0A, 0, 0, 0, 1,    // NC_DIMENSION, 1 dimension
        0, 0, 0, 1, b'x', 0, 0, 0,    //   name "x" (padded to 4)
        0, 0, 0, 3,                   //   length 3
        0, 0, 0, 0x0C, 0, 0, 0, 1,    // NC_ATTRIBUTE, 1 global attribute
        0, 0, 0, 5, b't', b'i', b't', b'l', b'e', 0, 0, 0, // name "title"
        0, 0, 0, 2, 0, 0, 0, 2,       //   NC_CHAR, 2 values
        b'h', b'i', 0, 0,             //   "hi" (padded)
        0, 0, 0, 0x0B, 0, 0, 0, 1,    // NC_VARIABLE, 1 variable
        0, 0, 0, 1, b'x', 0, 0, 0,    //   name "x"
        0, 0, 0, 1, 0, 0, 0, 0,       //   1 dimension: id 0
        0, 0, 0, 0x0C, 0, 0, 0, 1,    //   NC_ATTRIBUTE, 1 attribute
        0, 0, 0, 5, b'u', b'n', b'i', b't', b's', 0, 0, 0, // name "units"
        0, 0, 0, 2, 0, 0, 0, 1,       //     NC_CHAR, 1 value
        b'm', 0, 0, 0,                //     "m"
        0, 0, 0, 6,                   //   NC_DOUBLE
        0, 0, 0, 24,                  //   vsize 24
        0, 0, 0, 128,                 //   begin: data at byte 128 (the header length)
    ];
    assert_eq!(f.len(), 128);
    for v in [0.5f64, 1.5, 2.5] {
        f.extend(v.to_be_bytes());
    }
    let tables = read_netcdf_bytes(&f, "fix").unwrap();
    assert_eq!(tables.len(), 1);
    let t = &tables[0];
    assert_eq!(t.name, "fix");
    assert_eq!(t.columns.len(), 1);
    let x = &t.columns[0];
    assert_eq!(
        (x.meta.long_name.as_str(), x.meta.units.as_str()),
        ("x", "m")
    );
    assert_eq!(x.to_f64_vec(), [0.5, 1.5, 2.5]);
    assert_eq!(meta(t, "title"), "hi");
    // The writer gives the same bytes.
    let w = Nc {
        version: 1,
        numrecs: Some(0),
        dims: vec![("x", 3)],
        gatts: vec![("title", A::Text("hi"))],
        vars: vec![V {
            name: "x",
            dims: vec![0],
            atts: vec![("units", A::Text("m"))],
            ty: NC_DOUBLE,
            data: f64s(&[0.5, 1.5, 2.5]),
        }],
    };
    assert_eq!(w.build(), f);
}

/// A file with fixed and record variables of every kind.
fn sample(version: u8, numrecs: Option<u32>) -> Nc {
    Nc {
        version,
        numrecs,
        // 0: time (record), 1: station, 2: strlen
        dims: vec![("time", 0), ("station", 2), ("strlen", 5)],
        gatts: vec![
            ("title", A::Text("Sample")),
            ("version", A::Double(vec![1.5, 2.0])),
        ],
        vars: vec![
            V {
                name: "lat",
                dims: vec![],
                atts: vec![("units", A::Text("degrees_north"))],
                ty: NC_DOUBLE,
                data: f64s(&[54.25]),
            },
            V {
                name: "name",
                dims: vec![1, 2],
                atts: vec![],
                ty: NC_CHAR,
                data: b"Kiel\0Sylt ".to_vec(), // NUL- and blank-padded to strlen 5
            },
            V {
                name: "elev",
                dims: vec![1],
                atts: vec![("missing_value", A::Short(vec![-1]))],
                ty: NC_SHORT,
                data: i16s(&[5, -1]),
            },
            V {
                name: "time",
                dims: vec![0],
                atts: vec![("units", A::Text("s"))],
                ty: NC_DOUBLE,
                data: f64s(&[0.0, 60.0, 120.0]),
            },
            V {
                name: "temp",
                dims: vec![0],
                atts: vec![
                    ("long_name", A::Text("Temperature")),
                    ("units", A::Text("degC")),
                    ("_FillValue", A::Float(vec![-999.0])),
                    ("source", A::Text("probe")),
                ],
                ty: NC_FLOAT,
                data: f32s(&[20.5, -999.0, 21.0]),
            },
            V {
                name: "count",
                dims: vec![0],
                atts: vec![
                    ("scale_factor", A::Float(vec![0.5])),
                    ("add_offset", A::Double(vec![10.0])),
                ],
                ty: NC_SHORT,
                data: i16s(&[0, 4, -32767]), // the last is the default fill value
            },
            V {
                name: "field",
                dims: vec![0, 1],
                atts: vec![("units", A::Text("K"))],
                ty: NC_INT,
                // time-major: (t0, s0), (t0, s1), (t1, s0), …
                data: i32s(&[1, 2, 3, 4, 5, 6]),
            },
        ],
    }
}

fn check_sample(tables: &[Imported]) {
    let names: Vec<&str> = tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        ["s - station", "s - time", "s - time × station", "s - field"]
    );
    let st = table(tables, "s - station");
    assert_eq!(texts(col(st, "name")), ["Kiel", "Sylt"]);
    assert_values(&col(st, "elev").to_f64_vec(), &[5.0, f64::NAN]);
    assert_eq!(meta(st, "title"), "Sample");
    assert_eq!(meta(st, "version"), "1.5, 2");
    assert_eq!(meta(st, "lat"), "54.25 degrees_north");

    let t = table(tables, "s - time");
    assert_eq!(t.columns[0].meta.long_name, "time");
    assert_eq!(t.columns[0].meta.short_name, "A");
    assert_eq!(t.columns[0].meta.units, "s");
    assert_eq!(t.columns[0].to_f64_vec(), [0.0, 60.0, 120.0]);
    let temp = col(t, "Temperature");
    assert_eq!(temp.meta.units, "degC");
    assert_eq!(temp.meta.comments, "temp");
    assert_eq!(temp.meta.user_params["source"], "probe");
    assert_values(&temp.to_f64_vec(), &[20.5, f64::NAN, 21.0]);
    assert_values(&col(t, "count").to_f64_vec(), &[10.0, 12.0, f64::NAN]);

    let long = table(tables, "s - time × station");
    assert_eq!(long.columns.len(), 3);
    assert_eq!(
        long.columns[0].to_f64_vec(),
        [0.0, 0.0, 60.0, 60.0, 120.0, 120.0]
    );
    assert_eq!(long.columns[1].meta.long_name, "station");
    assert!(matches!(long.columns[1].data(), ColumnData::I64(_)));
    assert_eq!(long.columns[1].to_f64_vec(), [0.0, 1.0, 0.0, 1.0, 0.0, 1.0]);
    assert_eq!(long.columns[2].to_f64_vec(), [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);

    let m = table(tables, "s - field");
    assert_eq!(m.columns.len(), 3);
    assert_eq!(m.columns[0].meta.long_name, "time");
    assert_eq!(m.columns[1].meta.long_name, "station = 0");
    assert_eq!(m.columns[1].meta.units, "K");
    assert_eq!(m.columns[1].meta.comments, "field");
    assert_eq!(m.columns[1].to_f64_vec(), [1.0, 3.0, 5.0]);
    assert_eq!(m.columns[2].to_f64_vec(), [2.0, 4.0, 6.0]);
}

#[test]
fn cdf1_and_cdf2_fixed_and_record_variables() {
    for version in [1, 2] {
        let bytes = sample(version, Some(3)).build();
        assert_eq!(bytes[3], version);
        check_sample(&read_netcdf_bytes(&bytes, "s").unwrap());
        // A file still being written: numrecs from the file size.
        let mut streaming = bytes.clone();
        streaming[4..8].copy_from_slice(&[0xff; 4]);
        check_sample(&read_netcdf_bytes(&streaming, "s").unwrap());
    }
}

#[test]
fn single_record_variable_is_unpadded_and_unsigned_bytes() {
    let nc = Nc {
        version: 1,
        numrecs: Some(3),
        dims: vec![("t", 0)],
        gatts: vec![],
        vars: vec![V {
            name: "v",
            dims: vec![0],
            atts: vec![],
            ty: NC_SHORT,
            data: i16s(&[1, -2, 3]),
        }],
    };
    let bytes = nc.build();
    // Records follow each other without padding: 2 bytes each.
    assert_eq!(&bytes[bytes.len() - 6..], &[0, 1, 0xff, 0xfe, 0, 3]);
    let t = read_netcdf_bytes(&bytes, "one").unwrap();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].name, "one");
    assert_eq!(t[0].columns[0].to_f64_vec(), [1.0, -2.0, 3.0]);

    let nc = Nc {
        version: 2,
        numrecs: Some(0),
        dims: vec![("n", 3)],
        gatts: vec![],
        vars: vec![
            V {
                name: "b",
                dims: vec![0],
                atts: vec![("_Unsigned", A::Text("true"))],
                ty: NC_BYTE,
                data: vec![0, 200, 255],
            },
            V {
                name: "sb",
                dims: vec![0],
                atts: vec![],
                ty: NC_BYTE,
                data: vec![0, 200, 255],
            },
            V {
                name: "d",
                dims: vec![0],
                atts: vec![],
                ty: NC_DOUBLE,
                data: f64s(&[1.0, 9.969_209_968_386_869e36, f64::NAN]),
            },
            V {
                name: "f",
                dims: vec![0],
                atts: vec![("_FillValue", A::Float(vec![f32::NAN]))],
                ty: NC_FLOAT,
                data: f32s(&[9.969_21e36, 2.0, 3.0]),
            },
        ],
    };
    let t = &read_netcdf_bytes(&nc.build(), "b").unwrap()[0];
    assert_eq!(col(t, "b").to_f64_vec(), [0.0, 200.0, 255.0]);
    assert_eq!(col(t, "sb").to_f64_vec(), [0.0, -56.0, -1.0]);
    assert_values(&col(t, "d").to_f64_vec(), &[1.0, f64::NAN, f64::NAN]);
    // An explicit _FillValue replaces the default one.
    assert_values(
        &col(t, "f").to_f64_vec(),
        &[f64::from(9.969_21e36_f32), 2.0, 3.0],
    );
}

#[test]
fn hdf5_and_cdf5_are_detected() {
    let mut f = b"\x89HDF\r\n\x1a\n".to_vec();
    f.resize(96, 0);
    let e = read_netcdf_bytes(&f, "x").unwrap_err().to_string();
    assert!(e.contains("NetCDF-4") && e.contains("HDF5-based"), "{e}");
    let e = read_netcdf_bytes(b"CDF\x05\0\0\0\0", "x")
        .unwrap_err()
        .to_string();
    assert!(e.contains("CDF-5"), "{e}");
    let e = read_netcdf_bytes(b"PK\x03\x04", "x")
        .unwrap_err()
        .to_string();
    assert!(e.contains("not a NetCDF file"), "{e}");
}

#[test]
fn truncated_and_corrupt_files_give_errors() {
    for version in [1, 2] {
        let bytes = sample(version, Some(3)).build();
        for n in 0..bytes.len() {
            assert!(read_netcdf_bytes(&bytes[..n], "t").is_err(), "cut at {n}");
        }
        let mut bad = bytes.clone();
        for i in 0..bad.len() {
            for x in [0xff, 0x80, 0x01] {
                let old = bad[i];
                bad[i] ^= x;
                let _ = read_netcdf_bytes(&bad, "t"); // must not panic
                bad[i] = old;
            }
        }
    }
}

#[test]
fn huge_lengths_and_cuts_do_not_panic() {
    for version in [1, 2] {
        common::assert_no_panic("netcdf", &sample(version, Some(3)).build(), |b| {
            let _ = read_netcdf_bytes(b, "t");
        });
    }
}

#[test]
fn import_all_dispatches_netcdf() {
    let path = std::env::temp_dir().join(format!("novaplot-io-nc-{}.nc", std::process::id()));
    std::fs::write(&path, sample(1, Some(3)).build()).unwrap();
    let tables = import_all(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(tables.len(), 4);
    assert!(
        tables
            .iter()
            .all(|t| t.source.as_deref() == Some(path.as_path()))
    );
}
