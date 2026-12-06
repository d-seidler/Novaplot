//! Handles of the selected layer, page and texts, and the pointer read-out (QOL-82, QOL-83,
//! QOL-87).

use super::*;

/// Selects `path` in `s` and shows it in `v`.
fn select(v: &mut View, s: &mut novaplot_session::Session, path: &str) {
    s.select(0, ObjectPath::parse(path)).unwrap();
    v.sync(s);
}

/// QOL-82: an edge of the selected layer changes only its width or height; one undo step.
#[test]
fn layer_edges_change_width_or_height_only() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let mut v = View::new();
    select(&mut v, &mut s, "layer:0");
    let r = v.built.layers[0].rect;
    let l0 = s.project.graphs[0].layers[0].clone();

    let right = v.screen(Point::new(r.x1, r.center().y));
    let ev = v.drag(right, Vec2::new(-40.0, 25.0));
    assert!(ev.iter().any(|e| matches!(
        e,
        ViewEvent::Set {
            label: "Resize layer",
            ..
        }
    )));
    apply(&mut s, &ev);
    let l = &s.project.graphs[0].layers[0];
    assert!(l.width < l0.width - 1.0, "{l:?}");
    assert_eq!((l.left, l.top, l.height), (l0.left, l0.top, l0.height));
    s.execute("edit.undo").unwrap();
    assert_eq!(
        s.project.graphs[0].layers[0].width, l0.width,
        "one undo step"
    );

    // The top edge: the height changes, the bottom edge stays.
    v.sync(&s);
    let top = v.screen(Point::new(r.center().x, r.y0));
    apply(&mut s, &v.drag(top, Vec2::new(30.0, 20.0)));
    let l = &s.project.graphs[0].layers[0];
    assert!(l.height < l0.height - 1.0, "{l:?}");
    assert!((l.top + l.height - (l0.top + l0.height)).abs() < 1e-9);
    assert_eq!((l.left, l.width), (l0.left, l0.width));
}

/// QOL-82: the selected page has handles at its corners and edges that change its size.
#[test]
fn page_handles_resize_the_page() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let mut v = View::new();
    select(&mut v, &mut s, "page");
    let p0 = s.project.graphs[0].page.clone();
    let (w, h) = (v.built.scene.width_pt, v.built.scene.height_pt);
    let mm = 25.4 / 72.0 / f64::from(v.k);

    apply(
        &mut s,
        &v.drag(v.screen(Point::new(w, h)), Vec2::new(30.0, 15.0)),
    );
    let p = &s.project.graphs[0].page;
    assert_eq!(p.width, (p0.width + 30.0 * mm).round());
    assert_eq!(p.height, (p0.height + 15.0 * mm).round());
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.graphs[0].page, p0, "one undo step");

    // The bottom edge: only the height.
    v.sync(&s);
    apply(
        &mut s,
        &v.drag(v.screen(Point::new(w / 2.0, h)), Vec2::new(20.0, -30.0)),
    );
    let p = &s.project.graphs[0].page;
    assert_eq!(p.width, p0.width);
    assert_eq!(p.height, (p0.height - 30.0 * mm).round());
}

/// QOL-83: the corners of a selected text scale its font; the handle above rotates it,
/// with Shift in 15° steps. Axis titles get the corners only.
#[test]
fn text_corners_scale_the_font_and_the_handle_above_rotates() {
    let mut project = Project::demo();
    project.graphs[0].title.y = 45.0;
    let mut s = novaplot_session::Session::new(project.clone());
    let mut v = View::with(project);
    select(&mut v, &mut s, "title");
    let b = bounds_of(&v.built.scene, v.id("title")).unwrap();
    let c = v.screen(b.center());
    let size0 = s.project.graphs[0].title.font.size;

    // Half as far again from the centre: 1.5 × the size.
    let corner = v.screen(Point::new(b.x1, b.y1)) + Vec2::splat(3.0);
    apply(&mut s, &v.drag(corner, (corner - c) * 0.5));
    let size = s.project.graphs[0].title.font.size;
    assert!((size - size0 * 1.5).abs() <= 0.5, "{size0} → {size}");
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.graphs[0].title.font.size, size0, "one undo step");

    // The rotation handle, dragged up and to the left (about 79°): 75° with Shift.
    v.sync(&s);
    let handle = Pos2::new(c.x, v.screen(Point::new(b.x0, b.y0)).y - 3.0 - 18.0);
    v.input.modifiers = Modifiers::SHIFT;
    let ev = v.drag(handle, c + Vec2::new(-100.0, -20.0) - handle);
    v.input.modifiers = Modifiers::NONE;
    apply(&mut s, &ev);
    assert_eq!(s.project.graphs[0].title.rotation, 75.0);
    assert_eq!(s.project.graphs[0].title.y, 45.0, "the text does not move");

    // An axis title: its corners scale the font.
    select(&mut v, &mut s, "layer:0/axes/bottom/title");
    let b = bounds_of(&v.built.scene, v.id("layer:0/axes/bottom/title")).unwrap();
    let size0 = s.project.graphs[0].layers[0].axes.bottom.title.font.size;
    let corner = v.screen(Point::new(b.x0, b.y0)) - Vec2::splat(3.0);
    let ev = v.drag(corner, (corner - v.screen(b.center())) * 1.0);
    assert!(ev.iter().any(|e| matches!(
        e,
        ViewEvent::Set { key: "size", path, .. } if path.to_string() == "layer:0/axes/bottom/title/font"
    )));
    apply(&mut s, &ev);
    let size = s.project.graphs[0].layers[0].axes.bottom.title.font.size;
    assert!((size - size0 * 2.0).abs() <= 0.5, "{size0} → {size}");
}

/// The angle of the rotation handle and the font scaling.
#[test]
fn rotation_and_size_follow_the_pointer() {
    let c = Point::new(0.0, 0.0);
    assert_eq!(rotation_to(c, Point::new(0.0, -10.0), false), 0.0);
    assert_eq!(rotation_to(c, Point::new(-10.0, 0.0), false), 90.0);
    assert_eq!(rotation_to(c, Point::new(10.0, 0.0), false), -90.0);
    assert_eq!(rotation_to(c, Point::new(0.0, 10.0), false), 180.0);
    assert_eq!(rotation_to(c, Point::new(-10.0, -3.0), true), 75.0);
    let from = Point::new(10.0, 0.0);
    assert_eq!(scaled_size(10.0, c, from, Point::new(20.0, 0.0)), 20.0);
    assert_eq!(scaled_size(10.0, c, from, Point::new(0.01, 0.0)), 1.0);
    assert_eq!(
        page_resized(
            (100.0, 50.0),
            (Some(true), Some(true)),
            kurbo::Vec2::new(72.0, 0.0),
            true
        ),
        (125.0, 63.0),
        "Shift keeps the aspect ratio (whole mm)"
    );
}

/// QOL-87: over the plot area the pointer position is published in axis units, written like
/// the tick labels (log axes too); outside a layer nothing.
#[test]
fn pointer_position_in_axis_units_only_over_a_layer() {
    let mut project = Project::demo();
    project.graphs[0].layers[0].axes.left.scale = novaplot_plot::axis::Scale::Log10;
    let mut v = View::with(project);
    let g = v.built.layers[0].clone();
    let p = Point::new(
        g.rect.x0 + g.rect.width() * 0.25,
        g.rect.y0 + g.rect.height() * 0.5,
    );
    v.run(vec![vec![Event::PointerMoved(v.screen(p))], vec![]]);
    let text = pointer_coords(&v.ctx).expect("over the plot area");
    let num = |s: &str| s.trim().replace('−', "-").parse::<f64>().unwrap();
    let (x, y) = text
        .strip_prefix("X ")
        .and_then(|t| t.split_once("Y "))
        .unwrap_or_else(|| panic!("{text}"));
    let span = (g.x.hi - g.x.lo).abs();
    assert!((num(x) - g.x.from_pt(p.x)).abs() < span * 0.01, "{text}");
    let y_want = g.y.from_pt(p.y);
    assert!((num(y) / y_want - 1.0).abs() < 0.02, "{text} ({y_want})");

    v.run(vec![
        vec![Event::PointerMoved(v.screen(Point::new(3.0, 3.0)))],
        vec![],
    ]);
    assert_eq!(pointer_coords(&v.ctx), None, "outside the layers");
}
