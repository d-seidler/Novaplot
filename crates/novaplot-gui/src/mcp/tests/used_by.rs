//! Tests of `used_by` in `get_properties` (SI-02): the other plots that read a plot's Y
//! column, and the plots that read a worksheet column.

use super::*;

/// `get_properties` of a plot lists the plots of other graphs with the same Y column; of a
/// column, every plot that reads it; other parts have `used_by: null`.
#[test]
fn properties_list_the_plots_using_the_data() {
    let mut s = Session::new(Project::demo());
    let mut copy = s.project.graphs[0].clone();
    copy.name = "Copy".into();
    copy.doc = Default::default();
    s.project.graphs.push(copy);
    s.project.assign_ids();
    let source = s.project.graphs[0].layers[0].plots[0].source.clone();
    let y = s.project.graphs[0].layers[0].plots[0].y_column.clone();
    let mut h = Headless(s);

    let (e, msg) = tool(
        &mut h,
        "get_properties",
        json!({ "graph": 0, "path": "layer:0/plot:0" }),
    );
    assert!(!e, "{msg}");
    let o: Json = serde_json::from_str(&msg).unwrap();
    let used = o["used_by"].as_array().unwrap();
    assert!(
        used.iter()
            .any(|u| u["graph"] == "Copy" && u["layer"] == 0 && u["plot"] == 0),
        "{used:?}"
    );
    assert!(
        !used
            .iter()
            .any(|u| u["graph"] != "Copy" && u["layer"] == 0 && u["plot"] == 0),
        "not the plot itself: {used:?}"
    );

    let (_, msg) = tool(&mut h, "get_properties", json!({ "graph": 0, "path": "" }));
    let o: Json = serde_json::from_str(&msg).unwrap();
    assert!(o["used_by"].is_null());

    let (e, msg) = tool(
        &mut h,
        "get_properties",
        json!({ "workbook": source, "path": format!("column:{y}") }),
    );
    assert!(!e, "{msg}");
    let o: Json = serde_json::from_str(&msg).unwrap();
    let used = o["used_by"].as_array().unwrap();
    assert_eq!(used.len(), 2, "one plot in each graph: {used:?}");
}
