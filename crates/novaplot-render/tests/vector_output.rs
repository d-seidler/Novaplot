//! Vector output keeps geometry within the 1/100 pt grid: path coordinates read back from the
//! PDF content stream and from the SVG (parsed by usvg) match the scene. Also covers edge
//! cases of both writers (non-finite input, degenerate styles and transforms).

use novaplot_render::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape, Stroke};
use novaplot_render::peniko::Color;
use novaplot_render::{FillPath, Group, Image, RgbaImage, Scene, StrokePath, render_svg};

/// Deterministic pseudo-random numbers in [0, 1).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn polyline(rng: &mut Lcg, n: usize, area: Rect) -> BezPath {
    let mut p = BezPath::new();
    for i in 0..n {
        let pt = (
            area.x0 + rng.next() * area.width(),
            area.y0 + rng.next() * area.height(),
        );
        if i == 0 || i % 97 == 0 {
            p.move_to(pt);
        } else {
            p.line_to(pt);
        }
    }
    p
}

/// A page with a plain polyline and a polyline in a rotated, scaled and clipped group.
/// Returns the scene and the expected stroke vertices in page points (y down).
fn scene() -> (Scene, Vec<Point>, Rect) {
    let mut rng = Lcg(7);
    let mut scene = Scene::new(432.0, 288.0);
    let style = Stroke::new(0.75);
    let blue = Color::from_rgb8(10, 20, 200);
    let a = polyline(&mut rng, 2000, Rect::new(10.0, 10.0, 420.0, 270.0));
    let t = Affine::translate((200.0, 100.0)) * Affine::rotate(0.3) * Affine::scale(7.0);
    let b = polyline(&mut rng, 500, Rect::new(-10.0, -10.0, 10.0, 10.0));
    let clip = Rect::new(-12.0, -12.0, 12.0, 12.0);
    let mut expected: Vec<Point> = a.elements().iter().filter_map(PathEl::end_point).collect();
    expected.extend(
        b.elements()
            .iter()
            .filter_map(|e| e.end_point().map(|p| t * p)),
    );
    scene.push(StrokePath::new(a, style.clone(), blue));
    let mut g = Group::new().with_transform(t).with_clip(clip.to_path(0.1));
    g.push(StrokePath::new(b, style, blue));
    scene.push(g);
    (scene, expected, clip)
}

fn assert_close(got: &[Point], expected: &[Point], tol: f64) {
    assert_eq!(got.len(), expected.len(), "number of vertices");
    let worst = got
        .iter()
        .zip(expected)
        .map(|(g, e)| (g.x - e.x).abs().max((g.y - e.y).abs()))
        .fold(0.0, f64::max);
    assert!(worst <= tol, "largest deviation {worst} pt > {tol} pt");
}

#[test]
fn svg_coordinates_stay_on_the_grid() {
    let (scene, expected, _) = scene();
    let svg = render_svg(&scene).unwrap();
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).expect("SVG parses");
    // usvg works in px; scale back to points.
    let k = f64::from(tree.size().width()) / scene.width_pt;
    let mut got = Vec::new();
    collect_usvg(tree.root(), &mut got);
    let got: Vec<Point> = got
        .into_iter()
        .map(|p| Point::new(p.x / k, p.y / k))
        .collect();
    // Grid rounding (0.005 pt) plus f32 in usvg.
    assert_close(&got, &expected, 0.006);
}

fn collect_usvg(g: &usvg::Group, out: &mut Vec<Point>) {
    for node in g.children() {
        match node {
            usvg::Node::Group(g) => collect_usvg(g, out),
            usvg::Node::Path(p) => {
                let t = p.abs_transform();
                for seg in p.data().segments() {
                    let pt = match seg {
                        usvg::tiny_skia_path::PathSegment::MoveTo(p)
                        | usvg::tiny_skia_path::PathSegment::LineTo(p) => p,
                        _ => continue,
                    };
                    let (x, y) = (f64::from(pt.x), f64::from(pt.y));
                    out.push(Point::new(
                        f64::from(t.sx) * x + f64::from(t.kx) * y + f64::from(t.tx),
                        f64::from(t.ky) * x + f64::from(t.sy) * y + f64::from(t.ty),
                    ));
                }
            }
            _ => {}
        }
    }
}

#[cfg(feature = "pdf")]
mod pdf {
    use super::*;
    use lopdf::content::Content;
    use novaplot_render::kurbo::Cap;
    use novaplot_render::render_pdf;

    /// Operations of the page content stream.
    fn operations(pdf: &[u8]) -> Vec<lopdf::content::Operation> {
        let doc = lopdf::Document::load_mem(pdf).expect("PDF parses");
        let page = doc.get_pages()[&1];
        let content = doc.get_page_content(page);
        Content::decode_strict(&content)
            .expect("content stream parses")
            .operations
    }

    fn nums(op: &lopdf::content::Operation) -> Vec<f64> {
        op.operands
            .iter()
            .map(|o| f64::from(o.as_float().expect("number")))
            .collect()
    }

    /// Path vertices (end points of m, l, c) in page points, y down, clip paths included.
    fn vertices(pdf: &[u8], height: f64) -> Vec<Point> {
        let mut ctm = Affine::IDENTITY;
        let mut stack = Vec::new();
        let mut out = Vec::new();
        for op in operations(pdf) {
            let v = nums(&op);
            match op.operator.as_str() {
                "q" => stack.push(ctm),
                "Q" => ctm = stack.pop().expect("balanced q/Q"),
                "cm" => ctm *= Affine::new([v[0], v[1], v[2], v[3], v[4], v[5]]),
                "m" | "l" | "c" => {
                    let n = v.len();
                    let p = ctm * Point::new(v[n - 2], v[n - 1]);
                    out.push(Point::new(p.x, height - p.y));
                }
                _ => {}
            }
        }
        assert!(stack.is_empty(), "balanced q/Q");
        out
    }

    #[test]
    fn pdf_coordinates_stay_on_the_grid() {
        let (scene, mut expected, clip) = scene();
        let pdf = render_pdf(&scene).unwrap();
        // The clip outline comes right before the group's children.
        let t = Affine::translate((200.0, 100.0)) * Affine::rotate(0.3) * Affine::scale(7.0);
        let clip_pts: Vec<Point> = clip
            .to_path(0.1)
            .elements()
            .iter()
            .filter_map(PathEl::end_point)
            .map(|p| t * p)
            .collect();
        let at = 2000;
        expected.splice(at..at, clip_pts[..4].iter().copied());
        // f32 parsing in lopdf adds up to ~3e-5 pt.
        assert_close(&vertices(&pdf, scene.height_pt), &expected, 0.0051);
    }

    #[test]
    fn pdf_state_is_written_once_and_alpha_shared() {
        let mut scene = Scene::new(100.0, 100.0);
        let red = Color::from_rgba8(255, 0, 0, 128);
        for i in 0..10 {
            let y = 5.0 + 9.0 * f64::from(i);
            let mut line = BezPath::new();
            line.move_to((5.0, y));
            line.line_to((95.0, y));
            scene.push(StrokePath::new(line, Stroke::new(2.0), red));
            scene.push(FillPath::new(
                Rect::new(5.0, y, 9.0, y + 3.0).to_path(0.1),
                red,
            ));
        }
        let ops = operations(&render_pdf(&scene).unwrap());
        let count = |name: &str| ops.iter().filter(|o| o.operator == name).count();
        assert_eq!(count("S"), 10);
        assert_eq!(count("f"), 10);
        assert_eq!((count("RG"), count("rg"), count("w")), (1, 1, 1));
        assert_eq!(count("gs"), 2, "one stroke and one fill opacity");
    }

    #[test]
    fn pdf_degenerate_input_is_valid() {
        let mut scene = Scene::new(100.0, 100.0);
        let mut nan = BezPath::new();
        nan.move_to((f64::NAN, 1.0));
        nan.line_to((10.0, f64::INFINITY));
        nan.line_to((10.0, 10.0));
        nan.line_to((20.0, 20.0));
        let zero_dash = Stroke::new(1.0).with_dashes(0.0, [0.0, 0.0]);
        let neg_dash = Stroke::new(1.0).with_dashes(0.0, [-1.0, 2.0]);
        let dots = Stroke::new(1.0)
            .with_caps(Cap::Round)
            .with_dashes(0.0, [0.0, 3.0]);
        for style in [zero_dash, neg_dash, dots, Stroke::new(f64::NAN)] {
            scene.push(StrokePath::new(nan.clone(), style, Color::BLACK));
        }
        scene.push(FillPath::new(nan.clone(), Color::TRANSPARENT));
        let mut singular = Group::new().with_transform(Affine::scale(0.0));
        singular.push(FillPath::new(
            Rect::new(0.0, 0.0, 9.0, 9.0).to_path(0.1),
            Color::BLACK,
        ));
        scene.push(singular);
        let mut bad = Group::new().with_transform(Affine::translate((f64::NAN, 0.0)));
        bad.push(FillPath::new(
            Rect::new(0.0, 0.0, 9.0, 9.0).to_path(0.1),
            Color::BLACK,
        ));
        scene.push(bad);
        let img = RgbaImage::new(1, 1, vec![9; 4]).unwrap();
        scene.push(Image::new(img, Rect::new(f64::NAN, 0.0, 5.0, 5.0)));
        let ops = operations(&render_pdf(&scene).unwrap());
        for op in &ops {
            for o in &op.operands {
                if let Ok(v) = o.as_float() {
                    assert!(v.is_finite(), "{} has a non-finite operand", op.operator);
                }
            }
        }
        // All-zero and negative dash arrays fall back to solid lines; zero-length dashes
        // with round caps (dots) stay.
        let dashes: Vec<_> = ops.iter().filter(|o| o.operator == "d").collect();
        assert_eq!(dashes.len(), 1, "only the dots set a dash pattern");
        let array = dashes[0].operands[0].as_array().unwrap();
        let array: Vec<f32> = array.iter().map(|o| o.as_float().unwrap()).collect();
        assert_eq!(array, [0.0, 300.0], "in 1/100 pt");
        // NaN-width stroke, transparent fill, singular and NaN groups and the image draw
        // nothing: three strokes remain.
        assert_eq!(ops.iter().filter(|o| o.operator == "S").count(), 3);
        assert!(!ops.iter().any(|o| o.operator == "f" || o.operator == "Do"));
    }
}

fn super_line() -> BezPath {
    let mut p = BezPath::new();
    p.move_to((60.0, 60.0));
    p.line_to((90.0, 70.0));
    p
}

#[test]
fn svg_degenerate_input_is_valid() {
    let mut scene = Scene::new(100.0, 100.0);
    let mut nan = BezPath::new();
    nan.move_to((f64::NAN, 1.0));
    nan.line_to((10.0, 10.0));
    nan.line_to((20.0, 20.0));
    scene.push(StrokePath::new(nan, Stroke::new(f64::NAN), Color::BLACK));
    for pattern in [[0.0, 0.0], [f64::NAN, 1.0], [-1.0, 2.0]] {
        let style = Stroke::new(1.0).with_dashes(0.0, pattern);
        scene.push(StrokePath::new(super_line(), style, Color::BLACK));
    }
    let mut bad = Group::new().with_transform(Affine::translate((f64::NAN, 0.0)));
    bad.push(FillPath::new(
        Rect::new(0.0, 0.0, 9.0, 9.0).to_path(0.1),
        Color::BLACK,
    ));
    scene.push(bad);
    let img = RgbaImage::new(1, 1, vec![9; 4]).unwrap();
    scene.push(Image::new(img.clone(), Rect::new(f64::NAN, 0.0, 5.0, 5.0)));
    scene.push(Image::new(img, Rect::new(50.0, 50.0, 40.0, 40.0)));
    let svg = render_svg(&scene).unwrap();
    assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");
    // Invalid dash patterns are drawn solid, like the raster backend does.
    assert!(!svg.contains("stroke-dasharray"), "{svg}");
    assert!(svg.contains("d=\"m10 10 10 10\""), "{svg}");
    assert!(svg.contains("x=\"40\" y=\"40\" width=\"10\""), "{svg}");
    usvg::Tree::from_str(&svg, &usvg::Options::default()).expect("SVG parses");
}

#[test]
fn svg_rejects_invalid_page_size() {
    for (w, h) in [
        (0.0, 10.0),
        (10.0, -1.0),
        (f64::NAN, 10.0),
        (f64::INFINITY, 1.0),
    ] {
        assert!(render_svg(&Scene::new(w, h)).is_err(), "{w}×{h}");
    }
    assert!(render_svg(&Scene::new(10.0, 10.0)).is_ok());
}
