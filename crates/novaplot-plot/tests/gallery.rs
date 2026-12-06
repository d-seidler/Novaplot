//! PNG export regression gallery. Refresh the references on macOS with
//! `NOVAPLOT_UPDATE_GALLERY=1 cargo test -p novaplot-plot --test gallery`.
//! On other platforms we still render each graph and check image dimensions;
//! the available system fonts can change glyphs and axis layout.

#[path = "gallery/figures.rs"]
mod figures;

use novaplot_plot::{SceneOptions, build_scene};
use novaplot_render::{RgbaImage, decode_png, encode_png, render_png};
use std::{fs, path::Path};

const DPI: f64 = 63.5; // 160 × 120 mm at 2.5 pixels/mm gives 400 × 300 pixels.
const SIZE: (u32, u32) = (400, 300);
const MAX_CHANNEL_DELTA: u8 = 8;

fn changed(a: &[u8], b: &[u8]) -> bool {
    a.iter()
        .zip(b)
        .any(|(&a, &b)| a.abs_diff(b) > MAX_CHANNEL_DELTA)
}

fn dimensions(image: &RgbaImage) -> (u32, u32) {
    (image.width(), image.height())
}

/// Highlight changed pixels in red against a faint grayscale copy of the export.
/// A missing reference pixel (including a missing file) also counts as changed.
fn difference(actual: &RgbaImage, reference: Option<&RgbaImage>) -> (usize, RgbaImage) {
    let mut count = 0;
    let mut diff = Vec::with_capacity(actual.data().len());
    for (i, pixel) in actual.data().as_chunks::<4>().0.iter().enumerate() {
        let x = i % actual.width() as usize;
        let y = i / actual.width() as usize;
        let expected = reference.and_then(|image| {
            if x >= image.width() as usize || y >= image.height() as usize {
                return None;
            }
            let start = 4 * (y * image.width() as usize + x);
            Some(&image.data()[start..start + 4])
        });
        if expected.is_none_or(|p| changed(p, pixel)) {
            count += 1;
            diff.extend([255, 0, 0, 255]);
        } else {
            let gray = 192 + pixel[1] / 4;
            diff.extend([gray, gray, gray, 255]);
        }
    }
    (
        count,
        RgbaImage::new(actual.width(), actual.height(), diff).unwrap(),
    )
}

#[test]
fn exported_figures_match_gallery() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let refs = crate_dir.join("tests/data/gallery");
    let out = crate_dir.join("../../target/gallery");
    let update = std::env::var("NOVAPLOT_UPDATE_GALLERY").as_deref() == Ok("1");
    assert!(
        !update || cfg!(target_os = "macos"),
        "regenerate gallery references on macOS"
    );
    if update {
        fs::create_dir_all(&refs).unwrap();
    }
    let book = figures::Workbook::sample();
    let mut failures = Vec::new();
    for (name, mut graph) in figures::figures() {
        graph.page.width = 160.0;
        graph.page.height = 120.0;
        let built = build_scene(&graph, &book, &SceneOptions::default());
        assert!(built.warnings.is_empty(), "{name}: {:?}", built.warnings);
        let png = render_png(&built.scene, DPI, None).unwrap();
        let actual = decode_png(&png).unwrap();
        assert_eq!(dimensions(&actual), SIZE, "{name}");
        let path = refs.join(format!("{name}.png"));
        if update {
            fs::write(&path, &png).unwrap();
            continue;
        }
        let reference = fs::read(&path).ok().and_then(|bytes| decode_png(&bytes));
        let same_size = reference.as_ref().map(dimensions) == Some(SIZE);
        if same_size && !cfg!(target_os = "macos") {
            continue;
        }
        let (count, diff) = difference(&actual, reference.as_ref());
        let pixels = actual.data().len() / 4;
        if !same_size || count * 200 > pixels {
            fs::create_dir_all(&out).unwrap();
            fs::write(out.join(format!("{name}-actual.png")), png).unwrap();
            fs::write(
                out.join(format!("{name}-diff.png")),
                encode_png(&diff, None).unwrap(),
            )
            .unwrap();
            failures.push(if !same_size {
                format!(
                    "{name}: expected a {0} × {1} reference at {path:?}",
                    SIZE.0, SIZE.1
                )
            } else {
                format!(
                    "{name}: {count}/{pixels} pixels differ (limit {})",
                    pixels / 200
                )
            });
        }
    }
    assert!(
        failures.is_empty(),
        "see target/gallery/\n{}",
        failures.join("\n")
    );
}

#[test]
fn diff_counts_pixels_once_and_checks_alpha() {
    let reference = RgbaImage::new(3, 1, vec![100; 12]).unwrap();
    let actual = RgbaImage::new(
        3,
        1,
        vec![92, 108, 100, 100, 91, 109, 91, 100, 100, 100, 100, 109],
    )
    .unwrap();
    let (count, diff) = difference(&actual, Some(&reference));
    assert_eq!(count, 2);
    assert_eq!(&diff.data()[4..], &[255, 0, 0, 255, 255, 0, 0, 255]);
}
