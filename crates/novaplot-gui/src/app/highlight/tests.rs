//! Decisions shared by every consumer, exercised without a window or paint pass.

use super::*;

#[test]
fn local_relatives_exclude_other_graphs_and_preserve_column_links() {
    let mut s = Session::new(Project::demo());
    s.duplicate_graph(0).unwrap();
    s.select(0, ObjectPath::parse("layer:0/plot:0")).unwrap();
    let all = HighlightState::resolve(&s, &[], None, false);
    assert!(!all.peers.is_empty());
    assert!(!all.docs.is_empty());
    s.prefs.edit(|p| p.selection_relatives = Relatives::View);
    let local = HighlightState::resolve(&s, &[], None, false);
    assert!(local.docs.is_empty());
    assert!(
        local
            .peers
            .iter()
            .all(|r| r.graph == s.project.graphs[0].doc.id)
    );
    assert_eq!(local.columns, all.columns);
}

#[test]
fn projection_resolves_subparts_and_every_bound_role_across_sheets() {
    let mut s = Session::new(Project::demo());
    let plot = &s.project.graphs[0].layers[0].plots[0];
    let x = plot.x_column.clone();
    let y = plot.y_column.clone();
    let mut other = s.project.workbooks[0].clone();
    other.name = "Other".to_owned();
    other.doc = Default::default();
    s.project.workbooks.push(other);
    s.project.assign_ids();
    let plot = &mut s.project.graphs[0].layers[0].plots[0];
    plot.x_source = "Other".to_owned();
    plot.errors.y_column = "C".to_owned();
    plot.labels.column = "D".to_owned();
    s.select(0, ObjectPath::parse("layer:0/plot:0/symbol"))
        .unwrap();
    let state = HighlightState::resolve(&s, &[], None, false);
    assert!(
        state
            .columns
            .contains(&(s.project.workbooks.last().unwrap().doc.id, x))
    );
    for name in [y.as_str(), "C", "D"] {
        assert!(
            state
                .columns
                .contains(&(s.project.workbooks[0].doc.id, name.to_owned()))
        );
    }
}

#[test]
fn link_off_preserves_direct_point_commands_and_hides_other_rings() {
    let mut s = Session::new(Project::demo());
    s.select_points(0, 0, 0, [3, 5]).unwrap();
    s.prefs.edit(|p| {
        p.plot_links = PlotLinks::Off;
        p.dim_strength = 42;
    });
    let state = HighlightState::resolve(&s, &[], None, false);
    let mut v = ViewState::default();
    state.apply_graph(&s.project, 0, &mut v);
    assert_eq!(v.row_marks, [(0, 0, vec![3, 5])]);
    assert!(state.columns.is_empty());
    assert_eq!(v.dim_opacity, 0.42);
    s.select_rows(0, [4]).unwrap();
    HighlightState::resolve(&s, &[], None, false).apply_graph(&s.project, 0, &mut v);
    assert!(v.row_marks.is_empty());
}
