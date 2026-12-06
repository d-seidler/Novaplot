use novaplot_core::props::ObjectPath;
use novaplot_plot::{AnchorPoint, Annotation, AnnotationKind, Coords, SceneOptions, build_scene};
use novaplot_session::{AnnotationPart, Project, Session};

#[test]
fn annotate_point_and_dimension_are_one_undo_step_each() {
    let mut s = Session::new(Project::demo());
    let (x, y) = s.point_value(0, 0, 0, 60).unwrap();
    assert!((x - 3.0).abs() < 1e-12);

    let i = s.annotate_point(0, 0, 0, 60, None).unwrap();
    let a = &s.project.graphs[0].shapes[i];
    assert_eq!(a.kind, AnnotationKind::Callout);
    assert_eq!((a.start.coords, a.start.x, a.start.y), (Coords::Data, x, y));
    assert_eq!(a.end.coords, Coords::Offset);
    assert_eq!(a.label.text, "x = {x}, y = {y}");
    assert_eq!(s.selection, ObjectPath::parse("shape:0"));

    let (b0, b1) = ((1.0, 10.0), (4.0, -20.0));
    let j = s.add_dimension(0, 0, b0, b1).unwrap();
    assert_eq!(j, 1);
    let d = &s.project.graphs[0].shapes[j];
    assert_eq!((d.end.x, d.end.y), b1);

    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.graphs[0].shapes.len(), 1);
    s.execute("edit.undo").unwrap();
    assert!(s.project.graphs[0].shapes.is_empty());
    assert_eq!(s.project, Project::demo());

    // Errors change nothing.
    assert!(s.annotate_point(0, 0, 0, 100_000, None).is_err());
    assert!(s.annotate_point(0, 5, 0, 1, None).is_err());
    assert!(s.add_dimension(0, 3, b0, b1).is_err());
    assert!(s.add_dimension(0, 0, (f64::NAN, 0.0), b1).is_err());
    assert_eq!(s.project, Project::demo());
}

#[test]
fn moves_keep_data_points_on_the_data_and_merge_into_one_step() {
    let mut s = Session::new(Project::demo());
    let i = s.add_dimension(0, 0, (2.0, 0.0), (6.0, 0.0)).unwrap();
    let geo = |s: &Session| {
        build_scene(&s.project.graphs[0], &s.project, &SceneOptions::default()).layers[0].clone()
    };
    let g = geo(&s);
    let before = g.to_page(2.0, 0.0);
    for _ in 0..4 {
        s.move_annotation(0, i, AnnotationPart::Whole, (5.0, 0.0), None, Some("drag"))
            .unwrap();
    }
    let a = &s.project.graphs[0].shapes[i];
    assert_eq!(a.start.coords, Coords::Data, "still a data point");
    let after = g.to_page(a.start.x, a.start.y);
    assert!((after.x - before.x - 20.0).abs() < 1e-6 && (after.y - before.y).abs() < 1e-6);
    // One undo step for the whole drag.
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.graphs[0].shapes[i].start.x, 2.0);

    // Moving only the end of a callout keeps the start on its point.
    let c = s.annotate_point(0, 0, 0, 20, Some("peak")).unwrap();
    let start = s.project.graphs[0].shapes[c].start.clone();
    s.move_annotation(0, c, AnnotationPart::End, (10.0, 4.0), None, None)
        .unwrap();
    let a = &s.project.graphs[0].shapes[c];
    assert_eq!(a.start, start);
    assert_eq!((a.end.x, a.end.y), (30.0 + 10.0, -24.0 + 4.0));
    // Moving the start of a callout keeps its text in place.
    s.move_annotation(0, c, AnnotationPart::Start, (2.0, 0.0), None, None)
        .unwrap();
    let a = &s.project.graphs[0].shapes[c];
    assert_eq!((a.end.x, a.end.y), (38.0, -20.0));
}

#[test]
fn generic_delete_and_duplicate_work_on_annotations() {
    let mut s = Session::new(Project::demo());
    let a = Annotation::new(
        AnnotationKind::Rectangle,
        AnchorPoint::page(10.0, 10.0),
        AnchorPoint::page(20.0, 20.0),
    );
    s.add_annotation(0, a).unwrap();
    s.execute("edit.duplicate").unwrap();
    let shapes = &s.project.graphs[0].shapes;
    assert_eq!(shapes.len(), 2);
    assert!(
        shapes[1].start.x > 10.0 && shapes[1].start.y > 10.0,
        "shifted"
    );
    assert_eq!(s.selection, ObjectPath::parse("shape:1"));
    s.execute("edit.delete").unwrap();
    assert_eq!(s.project.graphs[0].shapes.len(), 1);
    s.delete_annotation(0, 0).unwrap();
    assert!(s.project.graphs[0].shapes.is_empty());
    assert!(s.delete_annotation(0, 0).is_err());
    // Bad layer numbers are rejected.
    let bad = Annotation::dimension(4, (0.0, 0.0), (1.0, 1.0));
    assert!(s.add_annotation(0, bad).is_err());
}

#[test]
fn replacing_an_annotation_merges_drags_and_validates() {
    let mut s = Session::new(Project::demo());
    let i = s.add_dimension(0, 0, (1.0, 0.0), (2.0, 0.0)).unwrap();
    let original = s.project.graphs[0].shapes[i].clone();
    for x in [3.0, 4.0, 5.0] {
        let mut a = original.clone();
        a.end = AnchorPoint::data(0, x, 1.0);
        s.replace_annotation(0, i, a, Some("drag:1")).unwrap();
    }
    assert_eq!(s.project.graphs[0].shapes[i].end.x, 5.0);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.graphs[0].shapes[i], original, "one step per drag");
    // Bad points and indices change nothing.
    let mut bad = original.clone();
    bad.start.x = f64::INFINITY;
    assert!(s.replace_annotation(0, i, bad, None).is_err());
    assert!(s.replace_annotation(0, 7, original.clone(), None).is_err());
    let mut other_layer = original.clone();
    other_layer.end = AnchorPoint::data(3, 1.0, 1.0);
    assert!(s.replace_annotation(0, i, other_layer, None).is_err());
    assert_eq!(s.project.graphs[0].shapes[i], original);
}
