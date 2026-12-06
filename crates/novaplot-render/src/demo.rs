//! Demo scene exercising every primitive, used by tests and as a backend smoke test.

use std::f64::consts::PI;

use kurbo::{Affine, BezPath, Cap, Circle, Join, Rect, Shape, Stroke};
use peniko::Color;

use crate::scene::{FillPath, Group, Image, ObjectId, RgbaImage, Scene, StrokePath};

/// A 6 × 4 inch (432 × 288 pt) plot-like scene.
///
/// Contains a plot frame, tick marks, a clipped group (plot area) with an alpha-filled area, a
/// sine polyline that overshoots the clip, circle markers and a dashed line, a colour-bar
/// image, and grey rectangles standing in for text (one of them rotated by a group transform).
pub fn demo_scene() -> Scene {
    let mut scene = Scene::new(432.0, 288.0);
    scene.background = Some(Color::WHITE);

    let black = Color::from_rgb8(0, 0, 0);
    let grey = Color::from_rgb8(160, 160, 160);
    let blue = Color::from_rgb8(31, 119, 180);
    let orange = Color::from_rgb8(255, 127, 14);
    let red = Color::from_rgb8(214, 39, 40);

    // Plot area in points.
    let area = Rect::new(60.0, 24.0, 372.0, 240.0);
    let x_of = |t: f64| area.x0 + (t / (2.0 * PI)) * area.width();
    let y_of = |v: f64| area.y0 + (1.0 - (v + 1.0) / 2.0) * area.height();

    // Plot area: translated group clipped to the frame; the curve overshoots ±1.2.
    let mut plot = Group::new()
        .with_transform(Affine::translate((area.x0, area.y0)))
        .with_clip(Rect::new(0.0, 0.0, area.width(), area.height()).to_path(0.1))
        .with_id(ObjectId(1));
    let to_local = |p: (f64, f64)| (p.0 - area.x0, p.1 - area.y0);
    let n = 200;
    let sine: Vec<_> = (0..=n)
        .map(|i| {
            let t = 2.0 * PI * f64::from(i) / f64::from(n);
            to_local((x_of(t), y_of(1.2 * t.sin())))
        })
        .collect();

    let mut fill = BezPath::new();
    fill.move_to(to_local((x_of(0.0), y_of(0.0))));
    for &p in &sine {
        fill.line_to(p);
    }
    fill.line_to(to_local((x_of(2.0 * PI), y_of(0.0))));
    fill.close_path();
    plot.push(FillPath::new(fill, blue.with_alpha(0.25)).with_id(ObjectId(2)));

    let mut dashed = BezPath::new();
    for i in 0..=n {
        let t = 2.0 * PI * f64::from(i) / f64::from(n);
        let p = to_local((x_of(t), y_of(0.6 * t.cos())));
        if i == 0 {
            dashed.move_to(p);
        } else {
            dashed.line_to(p);
        }
    }
    plot.push(
        StrokePath::new(dashed, Stroke::new(1.0).with_dashes(0.0, [6.0, 3.0]), red)
            .with_id(ObjectId(3)),
    );

    let mut line = BezPath::new();
    for (i, &p) in sine.iter().enumerate() {
        if i == 0 {
            line.move_to(p);
        } else {
            line.line_to(p);
        }
    }
    plot.push(
        StrokePath::new(
            line,
            Stroke::new(1.5)
                .with_join(Join::Round)
                .with_caps(Cap::Round),
            blue,
        )
        .with_id(ObjectId(2)),
    );

    for &p in sine.iter().step_by(20) {
        let marker = Circle::new(p, 3.5).to_path(0.01);
        plot.push(FillPath::new(marker.clone(), orange).with_id(ObjectId(4)));
        plot.push(StrokePath::new(marker, Stroke::new(0.75), black).with_id(ObjectId(4)));
    }
    scene.push(plot);

    // Frame and ticks (outward, 4 pt).
    scene.push(StrokePath::new(area.to_path(0.1), Stroke::new(1.0), black).with_id(ObjectId(5)));
    let mut ticks = BezPath::new();
    for i in 0..=4 {
        let x = x_of(f64::from(i) * PI / 2.0);
        ticks.move_to((x, area.y1));
        ticks.line_to((x, area.y1 + 4.0));
    }
    for i in 0..=4 {
        let y = y_of(-1.0 + f64::from(i) * 0.5);
        ticks.move_to((area.x0, y));
        ticks.line_to((area.x0 - 4.0, y));
    }
    scene.push(StrokePath::new(ticks, Stroke::new(0.75), black).with_id(ObjectId(5)));

    // Text stand-ins: tick labels, axis titles and a plot title.
    for i in 0..=4 {
        let x = x_of(f64::from(i) * PI / 2.0);
        scene.push(FillPath::new(
            Rect::new(x - 8.0, area.y1 + 7.0, x + 8.0, area.y1 + 15.0).to_path(0.1),
            grey,
        ));
        let y = y_of(-1.0 + f64::from(i) * 0.5);
        scene.push(FillPath::new(
            Rect::new(area.x0 - 26.0, y - 4.0, area.x0 - 7.0, y + 4.0).to_path(0.1),
            grey,
        ));
    }
    scene.push(FillPath::new(
        Rect::new(196.0, 262.0, 236.0, 272.0).to_path(0.1),
        grey,
    ));
    scene.push(FillPath::new(
        Rect::new(166.0, 6.0, 266.0, 17.0).to_path(0.1),
        grey,
    ));
    let mut y_title = Group::new().with_transform(
        Affine::translate((14.0, (area.y0 + area.y1) / 2.0)) * Affine::rotate(-PI / 2.0),
    );
    y_title.push(FillPath::new(
        Rect::new(-25.0, -5.0, 25.0, 5.0).to_path(0.1),
        grey,
    ));
    scene.push(y_title);

    // Colour bar: 1 × 32 px gradient stretched to 12 × 216 pt.
    let pixels: Vec<u8> = (0..32u8)
        .flat_map(|i| [255 - i * 8, 40 + i * 4, i * 8, 255])
        .collect();
    let bar = RgbaImage::new(1, 32, pixels).expect("valid image");
    let bar_rect = Rect::new(390.0, area.y0, 402.0, area.y1);
    scene.push(Image::new(bar, bar_rect).with_id(ObjectId(6)));
    scene.push(StrokePath::new(
        bar_rect.to_path(0.1),
        Stroke::new(0.5),
        black,
    ));

    scene
}
