use novaplot_core::props::ObjectPath;
use novaplot_plot::ReferenceAxis;
use novaplot_session::{Project, Session};

#[test]
fn reference_line_at_a_value_is_one_undo_step() {
    let mut s = Session::new(Project::demo());
    let before = s.project.graphs[0].layers[0].references.len();
    let msg = s.add_reference_line(0, 0, ReferenceAxis::X, 2.5).unwrap();
    assert!(msg.contains("X = 2.5"), "{msg}");
    let refs = &s.project.graphs[0].layers[0].references;
    assert_eq!(refs.len(), before + 1);
    assert_eq!(
        (refs[before].axis, refs[before].value),
        (ReferenceAxis::X, 2.5)
    );
    assert_eq!(
        s.selection,
        ObjectPath::parse(&format!("layer:0/ref:{before}"))
    );

    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.graphs[0].layers[0].references.len(), before);

    assert!(s.add_reference_line(0, 9, ReferenceAxis::Y, 1.0).is_err());
    assert!(
        s.add_reference_line(0, 0, ReferenceAxis::Y, f64::NAN)
            .is_err()
    );
    assert_eq!(s.project.graphs[0].layers[0].references.len(), before);
}
