//! Parquet, Arrow IPC / Feather and JSON import and export (WP-407).

use std::path::PathBuf;
use std::sync::Arc;

use arrow_array::types::Int8Type;
use arrow_array::{
    ArrayRef, BooleanArray, Date32Array, DictionaryArray, Float32Array, Int64Array, ListArray,
    RecordBatch, StringArray, StructArray, UInt64Array,
};
use arrow_schema::{DataType as ArrowType, Field, Schema};
use novaplot_data::{Column, ColumnMeta, ColumnRole, Complex64, DataType, Value};
use novaplot_io::json::{read_json_str, read_ndjson_str, write_json_string};
use novaplot_io::{
    JsonLayout, ParquetCodec, export_arrow, export_json, export_parquet, export_parquet_with,
    import_all, import_file,
};

fn tmp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("novaplot-io-arrow-{}-{name}", std::process::id()))
}

fn meta(i: usize, long: &str) -> ColumnMeta {
    ColumnMeta {
        short_name: novaplot_io::csv::short_name(i),
        long_name: long.into(),
        role: if i == 0 { ColumnRole::X } else { ColumnRole::Y },
        ..ColumnMeta::default()
    }
}

/// 2024-01-02 03:04:05.5 UTC in nanoseconds.
const T0: i64 = 1_704_164_645_500_000_000;

/// Columns of every type, each with a missing value in row 1, plus metadata.
fn sample() -> Vec<Column> {
    let mut x = Column::from_f64(vec![0.5, f64::NAN, -2e-9, 1e300]).with_meta(ColumnMeta {
        units: "s".into(),
        comments: "sampling time".into(),
        formula: Some("i/2".into()),
        ..meta(0, "Time")
    });
    x.meta.user_params.clear();
    let mut n = Column::from_i64(vec![1, 2, -3, 4]).with_meta(meta(1, "Count"));
    let mut t = Column::from_text(["a", "b", "", "日本語"]).with_meta(ColumnMeta {
        units: "–".into(),
        ..meta(2, "Label")
    });
    let mut c = Column::from_categories(["lo", "hi", "lo", "mid"]).with_meta(meta(3, "Level"));
    let mut d = Column::from_datetime_ns(vec![T0, T0 + 1, T0 - 86_400_000_000_000, 0]).with_meta(
        ColumnMeta {
            timezone: Some("Europe/Berlin".into()),
            ..meta(4, "When")
        },
    );
    let mut z = Column::from_complex(vec![
        Complex64::new(1.0, 2.0),
        Complex64::new(3.0, -4.0),
        Complex64::new(0.0, 0.0),
        Complex64::new(-1.5, 0.25),
    ])
    .with_meta(meta(5, "Z"));
    for col in [&mut n, &mut t, &mut c, &mut d, &mut z] {
        col.set(1, Value::Missing).unwrap();
    }
    vec![x, n, t, c, d, z]
}

/// What [`sample`] reads back as from Parquet / Arrow: integers become numeric.
fn sample_read_back() -> Vec<Column> {
    let mut cols = sample();
    let m = cols[1].meta.clone();
    cols[1] = Column::from_f64(vec![1.0, f64::NAN, -3.0, 4.0]).with_meta(m);
    cols
}

fn assert_columns(got: &[Column], want: &[Column]) {
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(want) {
        assert_eq!(g, w, "column {}", w.meta.long_name);
    }
}

#[test]
fn parquet_roundtrip_all_types_and_metadata() {
    let path = tmp("all.parquet");
    export_parquet(&sample(), &path).unwrap();
    let imp = import_file(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(
        imp.name,
        format!("novaplot-io-arrow-{}-all", std::process::id())
    );
    assert_eq!(imp.source.as_deref(), Some(path.as_path()));
    assert!(imp.warnings.is_empty(), "{:?}", imp.warnings);
    assert_columns(&imp.columns, &sample_read_back());
    // Parquet's dictionary keeps only labels that occur ("hi" is in a missing row).
    let cats: Vec<&str> = imp.columns[3]
        .categories()
        .unwrap()
        .iter()
        .map(|s| s.as_ref())
        .collect();
    assert_eq!(cats, ["lo", "mid"]);
}

#[test]
fn arrow_keeps_unused_categories() {
    let path = tmp("cats.arrow");
    export_arrow(&sample(), &path).unwrap();
    let imp = import_file(&path).unwrap();
    std::fs::remove_file(&path).ok();
    let cats: Vec<&str> = imp.columns[3]
        .categories()
        .unwrap()
        .iter()
        .map(|s| s.as_ref())
        .collect();
    assert_eq!(cats, ["lo", "hi", "mid"]);
}

#[test]
fn parquet_every_codec_reads_back() {
    for codec in ParquetCodec::ALL {
        let path = tmp(&format!("{codec:?}.parquet"));
        export_parquet_with(&sample(), &path, codec).unwrap();
        let imp = import_file(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_columns(&imp.columns, &sample_read_back());
    }
}

#[test]
fn arrow_and_feather_roundtrip() {
    for ext in ["arrow", "feather"] {
        let path = tmp(&format!("all.{ext}"));
        export_arrow(&sample(), &path).unwrap();
        let all = import_all(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(all.len(), 1);
        assert!(all[0].warnings.is_empty(), "{:?}", all[0].warnings);
        assert_columns(&all[0].columns, &sample_read_back());
    }
}

#[test]
fn ragged_columns_are_padded_with_missing() {
    let path = tmp("ragged.parquet");
    let cols = vec![
        Column::from_f64(vec![1.0, 2.0, 3.0]).with_meta(meta(0, "a")),
        Column::from_text(["x"]).with_meta(meta(1, "b")),
    ];
    export_parquet(&cols, &path).unwrap();
    let imp = import_file(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(imp.columns[1].len(), 3);
    assert_eq!(imp.columns[1].get(0).unwrap(), Value::text("x"));
    assert!(imp.columns[1].is_missing(2));
}

/// Writes a batch to an Arrow IPC file as another program would (no Novaplot metadata).
fn write_foreign(name: &str, batch: &RecordBatch) -> PathBuf {
    let path = tmp(name);
    let file = std::fs::File::create(&path).unwrap();
    let mut w = arrow_ipc::writer::FileWriter::try_new(file, &batch.schema()).unwrap();
    w.write(batch).unwrap();
    w.finish().unwrap();
    path
}

#[test]
fn foreign_arrow_types_map_to_columns() {
    let big = (1u64 << 53) + 1;
    let dict: DictionaryArray<Int8Type> = vec![Some("p"), None, Some("q")].into_iter().collect();
    let inner = StructArray::from(vec![
        (
            Arc::new(Field::new("b", ArrowType::Float32, true)),
            Arc::new(Float32Array::from(vec![1.5, 2.5, 3.5])) as ArrayRef,
        ),
        (
            Arc::new(Field::new("c", ArrowType::Utf8, true)),
            Arc::new(StringArray::from(vec!["u", "v", "w"])) as ArrayRef,
        ),
    ]);
    let list = ListArray::new_null(Arc::new(Field::new("item", ArrowType::Int32, true)), 3);
    let arrays: Vec<(&str, ArrayRef)> = vec![
        (
            "flag",
            Arc::new(BooleanArray::from(vec![Some(true), Some(false), None])),
        ),
        ("id", Arc::new(UInt64Array::from(vec![big, 7, 8]))),
        ("level", Arc::new(dict)),
        (
            "day",
            Arc::new(Date32Array::from(vec![Some(1), None, Some(-1)])),
        ),
        ("a", Arc::new(inner)),
        ("tags", Arc::new(list)),
        (
            "n",
            Arc::new(Int64Array::from(vec![Some(-5), None, Some(5)])),
        ),
    ];
    let fields: Vec<Field> = arrays
        .iter()
        .map(|(n, a)| Field::new(*n, a.data_type().clone(), true))
        .collect();
    let batch = RecordBatch::try_new(
        Arc::new(Schema::new(fields)),
        arrays.into_iter().map(|(_, a)| a).collect(),
    )
    .unwrap();
    let path = write_foreign("foreign.arrow", &batch);
    let imp = import_file(&path).unwrap();
    std::fs::remove_file(&path).ok();

    let names: Vec<&str> = imp
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["flag", "id", "level", "day", "a.b", "a.c", "n"]);
    let shorts: Vec<&str> = imp
        .columns
        .iter()
        .map(|c| c.meta.short_name.as_str())
        .collect();
    assert_eq!(shorts, ["A", "B", "C", "D", "E", "F", "G"]);
    let c = &imp.columns;
    assert_eq!(c[0].to_f64_vec()[..2], [1.0, 0.0]);
    assert!(c[0].is_missing(2));
    assert_eq!(c[1].data_type(), DataType::F64);
    assert_eq!(c[1].to_f64_vec()[0], big as f64);
    assert_eq!(c[2].data_type(), DataType::Categorical);
    assert_eq!(c[2].get(2).unwrap(), Value::Category("q".into()));
    assert!(c[2].is_missing(1));
    assert_eq!(c[2].categories().unwrap().len(), 2);
    assert_eq!(c[3].get(0).unwrap(), Value::DateTime(86_400_000_000_000));
    assert!(c[3].is_missing(1));
    assert_eq!(c[4].to_f64_vec(), [1.5, 2.5, 3.5]);
    assert_eq!(c[5].get(1).unwrap(), Value::text("v"));
    assert!(c[6].is_missing(1));
    assert_eq!(c[6].to_f64_vec()[2], 5.0);

    assert_eq!(imp.warnings.len(), 2, "{:?}", imp.warnings);
    assert!(imp.warnings[0].contains("'id'") && imp.warnings[0].contains("2^53"));
    assert!(imp.warnings[1].contains("'tags'") && imp.warnings[1].contains("skipped"));
}

#[test]
fn invalid_binary_files_report_errors() {
    for ext in ["parquet", "arrow"] {
        let path = tmp(&format!("bad.{ext}"));
        std::fs::write(&path, b"not a real file").unwrap();
        let err = import_file(&path).unwrap_err();
        std::fs::remove_file(&path).ok();
        assert!(err.to_string().contains("invalid"), "{err}");
    }
}

#[test]
fn json_layouts_roundtrip() {
    let cols = sample();
    // JSON keeps long names and values; integers become numbers, categories text,
    // date/times are written in UTC, and complex numbers as text.
    for layout in [JsonLayout::Records, JsonLayout::Columns, JsonLayout::Lines] {
        let ext = if layout == JsonLayout::Lines {
            "jsonl"
        } else {
            "json"
        };
        let path = tmp(&format!("{layout:?}.{ext}"));
        export_json(&cols, &path, layout).unwrap();
        let imp = import_file(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert!(imp.warnings.is_empty(), "{layout:?} {:?}", imp.warnings);
        let c = &imp.columns;
        let names: Vec<&str> = c.iter().map(|c| c.meta.long_name.as_str()).collect();
        assert_eq!(names, ["Time", "Count", "Label", "Level", "When", "Z"]);
        assert_eq!(
            c[0],
            Column::from_f64(vec![0.5, f64::NAN, -2e-9, 1e300]).with_meta(meta(0, "Time"))
        );
        assert_eq!(c[1].to_f64_vec()[2], -3.0);
        assert!(c[1].is_missing(1));
        assert_eq!(c[2].data_type(), DataType::Text);
        assert_eq!(c[2].get(2).unwrap(), Value::text(""));
        assert_eq!(c[2].get(3).unwrap(), Value::text("日本語"));
        assert!(c[2].is_missing(1));
        assert_eq!(c[3].get(3).unwrap(), Value::text("mid"));
        assert_eq!(c[4].data_type(), DataType::DateTime);
        assert_eq!(c[4].get(0).unwrap(), Value::DateTime(T0));
        assert!(c[4].is_missing(1));
        assert_eq!(c[5].get(0).unwrap(), Value::text("1+2i"));
    }
}

#[test]
fn json_nested_records_are_flattened() {
    let text = r#"[
        {"id": 1, "pos": {"x": 1.5, "y": {"z": true}}, "name": "a"},
        {"id": 2, "pos": {"x": null}, "extra": [1, 2]},
        {"id": 3, "name": "c"}
    ]"#;
    let imp = read_json_str(text, "t").unwrap();
    let names: Vec<&str> = imp
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["id", "pos.x", "pos.y.z", "name", "extra"]);
    let c = &imp.columns;
    assert_eq!(c[0].to_f64_vec(), [1.0, 2.0, 3.0]);
    assert_eq!(c[0].meta.role, ColumnRole::X);
    assert_eq!(c[1].to_f64_vec()[0], 1.5);
    assert!(c[1].is_missing(1) && c[1].is_missing(2));
    assert_eq!(c[2].to_f64_vec()[0], 1.0);
    assert!(c[3].is_missing(1));
    assert_eq!(c[4].get(1).unwrap(), Value::text("[1,2]"));
    assert!(imp.warnings.is_empty());
}

#[test]
fn json_column_oriented_and_ndjson() {
    let imp = read_json_str(r#"{"a": [1, 2, 3], "b": {"c": ["x", "y"]}}"#, "t").unwrap();
    let names: Vec<&str> = imp
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["a", "b.c"]);
    assert_eq!(imp.columns[1].len(), 3);
    assert!(imp.columns[1].is_missing(2));

    let nd = "{\"a\": 1, \"t\": \"2024-01-02\"}\n\n{\"b\": \"q\", \"t\": null}\n";
    for imp in [
        read_ndjson_str(nd, "t").unwrap(),
        read_json_str(nd, "t").unwrap(),
    ] {
        let c = &imp.columns;
        assert_eq!(c.len(), 3);
        assert!(c[0].is_missing(1));
        assert_eq!(
            c[1].get(0).unwrap(),
            Value::DateTime(1_704_153_600_000_000_000)
        );
        assert!(c[1].is_missing(1));
        assert!(c[2].is_missing(0));
    }
    assert!(
        read_ndjson_str("{\"a\":1}\n{oops", "t")
            .unwrap_err()
            .to_string()
            .contains("line 2")
    );
    assert!(read_json_str("{oops", "t").is_err());
}

#[test]
fn json_type_edge_cases() {
    let text = r#"[{"m": 1, "big": 9007199254740993, "neg": -9007199254740993},
                   {"m": "two", "big": 1, "neg": 2},
                   {"m": true, "big": null, "neg": 1.5}]"#;
    let imp = read_json_str(text, "t").unwrap();
    let c = &imp.columns;
    assert_eq!(c[0].data_type(), DataType::Text);
    assert_eq!(
        c[0].values(),
        [Value::text("1"), Value::text("two"), Value::text("true")]
    );
    assert_eq!(c[1].data_type(), DataType::F64);
    assert_eq!(c[1].to_f64_vec()[0], 9_007_199_254_740_992.0);
    assert_eq!(imp.warnings.len(), 3, "{:?}", imp.warnings);
    assert!(imp.warnings[0].contains("'m'") && imp.warnings[0].contains("text"));
    assert!(imp.warnings[1].contains("'big'") && imp.warnings[1].contains("2^53"));
    assert!(imp.warnings[2].contains("'neg'"));

    // Arrays of plain values and of rows.
    let imp = read_json_str("[1, 2, null]", "t").unwrap();
    assert_eq!(imp.columns[0].meta.long_name, "value");
    assert!(imp.columns[0].is_missing(2));
    let imp = read_json_str(r#"[[1, "a"], [2, "b"]]"#, "t").unwrap();
    assert_eq!(imp.columns.len(), 2);
    assert_eq!(imp.columns[1].get(1).unwrap(), Value::text("b"));
}

#[test]
fn json_export_text_forms() {
    let cols = vec![
        Column::from_f64(vec![1.0, f64::INFINITY]).named("A"),
        Column::from_text(["q\"uote", "x"]).with_meta(meta(1, "na\"me")),
    ];
    assert_eq!(
        write_json_string(&cols, JsonLayout::Records),
        "[\n{\"A\":1.0,\"na\\\"me\":\"q\\\"uote\"},\n{\"A\":null,\"na\\\"me\":\"x\"}\n]\n"
    );
    assert_eq!(
        write_json_string(&cols, JsonLayout::Columns),
        "{\n\"A\":[1.0,null],\n\"na\\\"me\":[\"q\\\"uote\",\"x\"]\n}\n"
    );
}

/// 1 M rows × (numeric, numeric with missing, text, categorical, date/time) through Parquet.
/// Measured in release on an Apple-silicon Mac (2026-11): write 93 ms, write + read 139 ms.
/// Must stay under 2 s.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "timing; run with cargo test -p novaplot-io --release"
)]
fn parquet_million_rows_roundtrip_is_fast() {
    const N: usize = 1_000_000;
    let labels = ["alpha", "beta", "gamma", "delta"];
    let cols = vec![
        Column::from_f64((0..N).map(|i| i as f64 * 0.001).collect::<Vec<_>>())
            .with_meta(meta(0, "x")),
        Column::from_f64(
            (0..N)
                .map(|i| {
                    if i % 97 == 0 {
                        f64::NAN
                    } else {
                        (i as f64).sin()
                    }
                })
                .collect::<Vec<_>>(),
        )
        .with_meta(meta(1, "y")),
        Column::from_str_slice(&(0..N).map(|i| labels[i % 4]).collect::<Vec<_>>())
            .with_meta(meta(2, "t")),
        Column::from_categories((0..N).map(|i| labels[(i / 7) % 4])).with_meta(meta(3, "c")),
        Column::from_datetime_ns(
            (0..N as i64)
                .map(|i| T0 + i * 1_000_000)
                .collect::<Vec<_>>(),
        )
        .with_meta(meta(4, "d")),
    ];
    let path = tmp("million.parquet");
    let t0 = std::time::Instant::now();
    export_parquet(&cols, &path).unwrap();
    let t_write = t0.elapsed();
    let imp = import_file(&path).unwrap();
    let total = t0.elapsed();
    std::fs::remove_file(&path).ok();
    eprintln!("1 M rows Parquet: write {t_write:?}, write + read {total:?}");
    assert_columns(&imp.columns, &cols);
    assert!(total.as_secs_f64() < 2.0, "took {total:?}");
}
