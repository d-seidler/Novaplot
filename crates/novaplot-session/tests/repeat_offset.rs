use novaplot_core::props::{ObjectPath, Value};
use novaplot_plot::{AnchorPoint, Annotation, AnnotationKind};
use novaplot_session::{AnnotationPart, Project, Session};

#[test]
fn annotation_spacing_includes_default_shift_and_is_one_undo_step() {
    let mut s = Session::new(Project::demo());
    s.add_annotation(
        0,
        Annotation::new(
            AnnotationKind::Rectangle,
            AnchorPoint::page(20.0, 20.0),
            AnchorPoint::page(25.0, 25.0),
        ),
    )
    .unwrap();
    s.execute("edit.duplicate").unwrap();
    s.move_annotation(0, 1, AnnotationPart::Whole, (12.0, -10.0), None, None)
        .unwrap();
    let before = s.history.undo_len();
    s.execute("edit.duplicate").unwrap();
    let g = &s.project.graphs[0];
    let p = &g.shapes[2].start;
    assert!((p.x - 20.0 - 4000.0 / g.page.width_pt()).abs() < 1e-10);
    assert!((p.y - 20.0 + 400.0 / g.page.height_pt()).abs() < 1e-10);
    assert_eq!(s.history.undo_len(), before + 1);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.graphs[0].shapes.len(), 2);
}

#[test]
fn an_unrelated_edit_forgets_the_offset_even_after_undo() {
    let mut s = Session::new(Project::demo());
    s.select(0, ObjectPath::parse("layer:0")).unwrap();
    s.execute("edit.duplicate").unwrap();
    let p = s.selection.clone();
    s.set_property(0, &p, "left", Value::Float(5.0), None)
        .unwrap();
    s.set_property(
        0,
        &ObjectPath::parse("title"),
        "text",
        Value::Text("Changed".into()),
        None,
    )
    .unwrap();
    s.execute("edit.undo").unwrap();
    s.select(0, p).unwrap();
    s.execute("edit.duplicate").unwrap();
    assert_eq!(s.project.graphs[0].layers[2].left, 9.0);
}
