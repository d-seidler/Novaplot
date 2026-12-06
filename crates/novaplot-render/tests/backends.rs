//! Backend tests: SVG and PNG of the demo scene must agree.

use std::path::PathBuf;

use novaplot_render::{Scene, demo_scene, render_png, render_rgba, render_rgba_region, render_svg};

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/render-spike");
    std::fs::create_dir_all(&dir).expect("create output dir");
    dir
}

fn png_size(png: &[u8]) -> (u32, u32) {
    let decoder = png::Decoder::new(std::io::Cursor::new(png));
    let reader = decoder.read_info().expect("valid PNG");
    let info = reader.info();
    (info.width, info.height)
}

#[test]
fn png_pixel_size_matches_dpi() {
    let scene = demo_scene();
    for (dpi, expected) in [
        (72.0, (432, 288)),
        (150.0, (900, 600)),
        (300.0, (1800, 1200)),
    ] {
        let png = render_png(&scene, dpi, None).unwrap();
        assert_eq!(png_size(&png), expected, "at {dpi} DPI");
    }
    // Non-integer sizes round to the nearest pixel.
    let odd = Scene::new(100.0, 50.0);
    let img = render_rgba(&odd, 96.0, None).unwrap();
    assert_eq!((img.width(), img.height()), (133, 67));
}

/// Items just outside a region (thick strokes, miter joins, transformed groups) are culled
/// only if they cannot reach into it.
#[test]
fn region_culling_keeps_items_reaching_in() {
    use novaplot_render::kurbo::{Affine, BezPath, Join, Rect, Shape, Stroke};
    use novaplot_render::peniko::Color;
    use novaplot_render::{FillPath, Group, StrokePath};
    let mut scene = Scene::new(200.0, 200.0);
    let region = Rect::new(50.0, 50.0, 150.0, 150.0);
    let red = Color::from_rgba8(200, 0, 0, 255);
    for (i, d) in [-8.0, -3.0, -0.6, 0.0, 0.4].into_iter().enumerate() {
        // A sharp miter spike pointing into the region from the left.
        let mut spike = BezPath::new();
        let y = 60.0 + 15.0 * i as f64;
        spike.move_to((region.x0 + d - 10.0, y - 3.0));
        spike.line_to((region.x0 + d - 2.0, y));
        spike.line_to((region.x0 + d - 10.0, y + 3.0));
        let style = Stroke::new(3.0)
            .with_join(Join::Miter)
            .with_miter_limit(10.0);
        scene.push(StrokePath::new(spike, style, red));
        // A fill above the region, moved down into it by a group transform.
        let mut g = Group::new().with_transform(Affine::translate((0.0, 20.0 + d)));
        g.push(FillPath::new(
            Rect::new(60.0 + 15.0 * i as f64, 25.0, 70.0 + 15.0 * i as f64, 30.0).to_path(0.1),
            red,
        ));
        scene.push(g);
    }
    let dpi = 144.0;
    let full = render_rgba(&scene, dpi, None).unwrap();
    let part = render_rgba_region(&scene, region, dpi, None).unwrap();
    let (ox, oy) = (100, 100);
    let mut differing = 0;
    for y in 0..part.height() {
        for x in 0..part.width() {
            let a = (y * part.width() + x) as usize * 4;
            let b = ((y + oy) * full.width() + x + ox) as usize * 4;
            differing += usize::from(part.data()[a..a + 4] != full.data()[b..b + 4]);
        }
    }
    assert_eq!(differing, 0);
    assert!(part.data().chunks(4).any(|p| p[3] > 0), "spikes reach in");
}

#[test]
fn region_render_matches_cropped_full_render() {
    let scene = demo_scene();
    let dpi = 144.0;
    let full = render_rgba(&scene, dpi, None).unwrap();
    // On the pixel grid (2 px per point): 61×43 pt from (50.5, 30) → 122×86 px from (101, 60).
    let region = novaplot_render::kurbo::Rect::new(50.5, 30.0, 111.5, 73.0);
    let part = render_rgba_region(&scene, region, dpi, None).unwrap();
    assert_eq!((part.width(), part.height()), (122, 86));
    let (ox, oy) = (101, 60);
    let mut max = 0;
    let mut differing = 0;
    for y in 0..part.height() {
        for x in 0..part.width() {
            let a = (y * part.width() + x) as usize * 4;
            let b = ((y + oy) * full.width() + x + ox) as usize * 4;
            let d = (0..4)
                .map(|c| part.data()[a + c].abs_diff(full.data()[b + c]))
                .max()
                .unwrap();
            max = max.max(d);
            differing += usize::from(d > 0);
        }
    }
    assert!(
        max <= 2 && differing < 50,
        "max {max}, {differing} px differ"
    );
    // The whole page as region is exactly `render_rgba`.
    let page = novaplot_render::kurbo::Rect::new(0.0, 0.0, scene.width_pt, scene.height_pt);
    let again = render_rgba_region(&scene, page, dpi, None).unwrap();
    assert_eq!(again.data(), full.data());
    // Size rounds like `render_rgba`; empty regions and bad DPI fail.
    let odd = novaplot_render::kurbo::Rect::new(3.0, 4.0, 103.0, 54.0);
    let img = render_rgba_region(&scene, odd, 96.0, None).unwrap();
    assert_eq!((img.width(), img.height()), (133, 67));
    let empty = novaplot_render::kurbo::Rect::new(3.0, 4.0, 3.0, 54.0);
    assert!(render_rgba_region(&scene, empty, dpi, None).is_err());
    assert!(render_rgba_region(&scene, odd, 0.0, None).is_err());
}

#[test]
fn invalid_dpi_is_rejected() {
    assert!(render_png(&demo_scene(), 0.0, None).is_err());
    assert!(render_png(&demo_scene(), f64::NAN, None).is_err());
    assert!(render_png(&demo_scene(), 1e6, None).is_err());
}

#[test]
fn svg_matches_png_at_150_dpi() {
    let scene = demo_scene();
    let svg = render_svg(&scene).unwrap();
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).expect("SVG parses");

    let direct = render_rgba(&scene, 150.0, None).unwrap();
    let (w, h) = (direct.width(), direct.height());
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).unwrap();
    let size = tree.size();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(w as f32 / size.width(), h as f32 / size.height()),
        &mut pixmap.as_mut(),
    );

    let mut diff_sum = 0u64;
    let mut diff_img = Vec::with_capacity(direct.data().len());
    for (a, b) in direct.data().as_chunks::<4>().0.iter().zip(pixmap.pixels()) {
        let b = b.demultiply();
        let b = [b.red(), b.green(), b.blue(), b.alpha()];
        let mut px_max = 0;
        for c in 0..4 {
            let d = a[c].abs_diff(b[c]);
            diff_sum += u64::from(d);
            px_max = px_max.max(d);
        }
        let v = 255 - px_max;
        diff_img.extend_from_slice(&[v, v, v, 255]);
    }
    let mean = diff_sum as f64 / (f64::from(w) * f64::from(h) * 4.0);

    let dir = out_dir();
    std::fs::write(dir.join("demo-resvg.png"), pixmap.encode_png().unwrap()).unwrap();
    let diff = novaplot_render::RgbaImage::new(w, h, diff_img).unwrap();
    let diff_scene = {
        let mut s = Scene::new(f64::from(w), f64::from(h));
        s.push(novaplot_render::Image::new(
            diff,
            novaplot_render::kurbo::Rect::new(0.0, 0.0, f64::from(w), f64::from(h)),
        ));
        s
    };
    std::fs::write(
        dir.join("demo-diff.png"),
        render_png(&diff_scene, 72.0, None).unwrap(),
    )
    .unwrap();

    println!("mean abs diff: {:.4}/255", mean);
    assert!(mean < 3.0, "mean abs diff {mean:.3}/255 ≥ 3/255");
}
