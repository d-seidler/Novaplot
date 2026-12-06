//! Rohde & Schwarz RTE waveform and FFT export (`tests/data/rs_rte`): the instrument's export
//! format with synthetic values (a 50 Hz signal with a harmonic and noise, and its spectrum).

use std::path::PathBuf;

use novaplot_data::{ColumnRole, DataType};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/rs_rte")
        .join(name)
}

#[test]
fn channel_waveform() {
    let t0 = std::time::Instant::now();
    let imp = novaplot_io::import_file(&fixture("20261022-134554_CHAN1.csv")).unwrap();
    let elapsed = t0.elapsed();

    assert!(imp.warnings.is_empty(), "{:?}", imp.warnings);
    assert_eq!(imp.columns.len(), 2);
    let (x, y) = (&imp.columns[0], &imp.columns[1]);
    assert_eq!(x.len(), 40986, "points from the '# points' header");
    assert_eq!(y.data_type(), DataType::F64);
    assert_eq!(
        (x.meta.long_name.as_str(), x.meta.units.as_str()),
        ("Time", "s")
    );
    assert_eq!(
        (y.meta.long_name.as_str(), y.meta.units.as_str()),
        ("Channel 1", "V")
    );
    assert_eq!(x.meta.role, ColumnRole::X);

    let xs = x.to_f64_vec();
    assert_eq!(xs[0], -0.21209);
    assert!((xs[xs.len() - 1] - 0.19776).abs() < 1e-12);
    // Uniform sampling with dx = 1e-5 s.
    assert!(xs.windows(2).all(|w| ((w[1] - w[0]) - 1e-5).abs() < 1e-9));
    // AC-coupled 5 mV/div signal: about ±5 mV.
    let ys = y.to_f64_vec();
    let (lo, hi) = ys
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    assert!(lo > -0.01 && hi < 0.01 && hi - lo > 0.005, "{lo} … {hi}");

    assert!(
        imp.metadata
            .iter()
            .any(|(k, v)| k == "format" && v.contains("Rohde"))
    );
    assert!(
        imp.name.contains("RTE") && imp.name.contains("2026-10-22 13:45:54"),
        "{}",
        imp.name
    );
    assert!(elapsed.as_secs_f64() < 2.0, "import took {elapsed:?}");
}

/// Writes a minimal R&S export with the given header line and optional settings JSON into a
/// fresh directory and imports it.
fn import_rs(dir: &str, header: &str, settings: Option<&str>) -> novaplot_io::Imported {
    let dir = std::env::temp_dir().join(format!("novaplot-rs-{dir}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("20260101-000000_X.csv");
    std::fs::write(
        &csv,
        format!(
            "# acquired_at: 2026-01-01T00:00:00\n# x_start: 0\n# dx: 1\n\
             # idn: Rohde&Schwarz,RTB,1,1\n# {header}\n0,1,2,3\n1,2,3,4\n"
        ),
    )
    .unwrap();
    if let Some(s) = settings {
        std::fs::write(dir.join("20260101-000000_settings.json"), s).unwrap();
    }
    let imp = novaplot_io::import_file(&csv).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    imp
}

#[test]
fn rs_channel_names_need_a_number() {
    let imp = import_rs("names", "x,C,CHANCE,C2", None);
    let names: Vec<_> = imp
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["Time", "C", "CHANCE", "Channel 2"]);
    assert_eq!(imp.columns[1].meta.units, "");
}

#[test]
fn rs_math_number_may_be_a_string_in_settings() {
    let imp = import_rs(
        "math",
        "x,MATH1,MATH,CHAN1",
        Some(r#"{"maths": [{"math": "1", "expr": "Ch1*2"}]}"#),
    );
    let names: Vec<_> = imp
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["Time", "Math 1: Ch1*2", "MATH", "Channel 1"]);
}

#[test]
fn math_fft_uses_settings_file() {
    let imp = novaplot_io::import_file(&fixture("20261022-134554_MATH1.csv")).unwrap();
    assert_eq!(imp.columns[0].len(), 1476);
    assert_eq!(imp.columns[0].meta.long_name, "Frequency");
    assert_eq!(imp.columns[0].meta.units, "Hz");
    assert_eq!(imp.columns[1].meta.long_name, "Math 1: FFTmag(Ch1)");
    let ys = imp.columns[1].to_f64_vec();
    let max = ys.iter().cloned().fold(f64::MIN, f64::max);
    assert!((-60.0..-30.0).contains(&max), "FFT peak {max}");
}
