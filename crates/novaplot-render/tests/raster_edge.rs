//! Raster backend edge cases: degenerate styles and geometry must not panic, hang or abort.

use novaplot_render::kurbo::{Affine, BezPath, Cap, Rect, Shape, Stroke};
use novaplot_render::peniko::Color;
use novaplot_render::{FillPath, Group, RenderError, Scene, StrokePath, render_png, render_rgba};

fn line() -> BezPath {
    let mut p = BezPath::new();
    p.move_to((5.0, 5.0));
    p.line_to((45.0, 45.0));
    p
}

fn dark_pixels(scene: &Scene) -> usize {
    let img = render_rgba(scene, 72.0, None).unwrap();
    img.data().chunks(4).filter(|p| p[3] > 0).count()
}

#[test]
fn zero_length_dash_patterns() {
    let solid = {
        let mut s = Scene::new(50.0, 50.0);
        s.push(StrokePath::new(line(), Stroke::new(2.0), Color::BLACK));
        dark_pixels(&s)
    };
    for pattern in [
        vec![0.0, 0.0],
        vec![0.0],
        vec![-1.0, 2.0],
        vec![f64::NAN, 1.0],
    ] {
        let mut s = Scene::new(50.0, 50.0);
        let style = Stroke::new(2.0).with_dashes(0.0, pattern.clone());
        s.push(StrokePath::new(line(), style, Color::BLACK));
        assert_eq!(dark_pixels(&s), solid, "{pattern:?} draws solid as in SVG");
    }
    // Dots: zero-length dashes with round caps are drawn.
    let mut s = Scene::new(50.0, 50.0);
    let style = Stroke::new(2.0)
        .with_caps(Cap::Round)
        .with_dashes(0.0, [0.0, 6.0]);
    s.push(StrokePath::new(line(), style, Color::BLACK));
    let dots = dark_pixels(&s);
    assert!(dots > 0 && dots < solid, "{dots} vs {solid}");
}

#[test]
fn non_finite_geometry_does_not_panic() {
    let mut s = Scene::new(50.0, 50.0);
    let mut p = BezPath::new();
    p.move_to((f64::NAN, 1.0));
    p.line_to((10.0, f64::INFINITY));
    p.line_to((10.0, 10.0));
    p.line_to((20.0, 20.0));
    s.push(StrokePath::new(p.clone(), Stroke::new(1.0), Color::BLACK));
    s.push(StrokePath::new(line(), Stroke::new(f64::NAN), Color::BLACK));
    s.push(FillPath::new(p, Color::BLACK));
    let mut g = Group::new().with_transform(Affine::translate((f64::NAN, 0.0)));
    g.push(FillPath::new(
        Rect::new(0.0, 0.0, 9.0, 9.0).to_path(0.1),
        Color::BLACK,
    ));
    s.push(g);
    let mut g = Group::new().with_transform(Affine::scale(0.0));
    g.push(FillPath::new(
        Rect::new(0.0, 0.0, 9.0, 9.0).to_path(0.1),
        Color::BLACK,
    ));
    s.push(g);
    render_rgba(&s, 72.0, None).unwrap();
}

#[test]
fn huge_dpi_is_an_error_not_an_abort() {
    let s = Scene::new(432.0, 288.0);
    // 65535 × 43690 px would need 11 GB.
    let err = render_png(&s, 10_922.0, None).unwrap_err();
    assert!(matches!(err, RenderError::InvalidSize { .. }), "{err}");
    // Ordinary export resolutions still work.
    // 20 × 10 pt at 1200 dpi: 333.3 × 166.7 px, rounded.
    let img = render_rgba(&Scene::new(20.0, 10.0), 1200.0, None).unwrap();
    assert_eq!((img.width(), img.height()), (333, 167));
}
