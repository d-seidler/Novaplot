//! Tests of `clone_with_data` (QOL-13): a graph or a sheet with its graphs onto new data.

use super::*;

/// A graph clone onto another sheet, a sheet clone with the graphs that use it, and the
/// errors for missing arguments and unmatched columns.
#[test]
fn clone_with_data_clones_a_graph_or_a_sheet() {
    let mut s = Session::new(Project::demo());
    let mut wb = s.project.workbooks[0].clone();
    wb.name = "Sample2".into();
    wb.doc = Default::default();
    s.add_workbook(wb);
    s.add_workbook(novaplot_session::empty_workbook("Other"));
    let mut h = Headless(s);

    let (e, msg) = tool(
        &mut h,
        "clone_with_data",
        json!({ "graph": 0, "to_workbook": "Sample2" }),
    );
    assert!(!e && msg.contains("Graph1 (Sample2)"), "{msg}");
    assert_eq!(h.0.project.graphs[1].layers[0].plots[0].source, "Sample2");

    let (e, msg) = tool(
        &mut h,
        "clone_with_data",
        json!({ "workbook": "Book1", "to_workbook": "Sample2" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.graphs.len(), 3);
    h.0.execute("edit.undo").unwrap();
    assert_eq!(h.0.project.graphs.len(), 2);

    let (e, msg) = tool(
        &mut h,
        "clone_with_data",
        json!({ "graph": 0, "to_workbook": "Other" }),
    );
    assert!(e && msg.contains("Nothing was cloned"), "{msg}");
    assert_eq!(h.0.project.graphs.len(), 2);

    let (e, msg) = tool(&mut h, "clone_with_data", json!({}));
    assert!(e && msg.contains("Give 'graph'"), "{msg}");
}
