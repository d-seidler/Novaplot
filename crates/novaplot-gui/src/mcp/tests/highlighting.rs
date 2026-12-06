//! Source columns and highlight settings through the same tools an attached client uses.

use super::*;

#[test]
fn an_attached_selection_shows_ordinary_data_lineage() {
    use crate::app::testkit::{find_text, run_frame, test_app};
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let (error, msg) = tool(
        &mut app,
        "select",
        json!({"graph": 0, "path": "layer:0/plot:0"}),
    );
    assert!(!error, "{msg}");
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |text| text.starts_with("Data:")).is_some());
}

#[test]
fn plot_properties_identify_source_columns_by_sheet_and_role() {
    let mut h = Headless(Session::new(Project::demo()));
    let g = &h.0.project.graphs[0];
    let refs = h.0.project.columns_of_plot(novaplot_session::PlotRef {
        graph: g.doc.id,
        layer: 0,
        plot: 0,
    });
    let (error, msg) = tool(
        &mut h,
        "get_properties",
        json!({"graph": 0, "path": "layer:0/plot:0/symbol"}),
    );
    assert!(!error, "{msg}");
    let out: Json = serde_json::from_str(&msg).unwrap();
    let expected: Vec<_> = refs
        .into_iter()
        .map(|(sheet, name, role)| json!({"sheet_id": sheet.0, "column": name, "role": role.id()}))
        .collect();
    assert_eq!(out["source_columns"], json!(expected));
}
