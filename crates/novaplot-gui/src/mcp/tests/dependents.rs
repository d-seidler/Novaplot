//! Tests of the data flow in `get_properties`: the sources of a graph and the dependents of a
//! sheet, across folders (WS-8c).

use super::*;

/// `get_properties` of a graph lists the workbooks it plots; of a sheet, the graphs that use
/// its workbook, each with id, kind, name and home folder.
#[test]
fn properties_list_sources_and_dependents() {
    let mut s = Session::new(Project::demo());
    let graph = s.project.graphs[0].doc.id;
    let source = s.project.graphs[0].layers[0].plots[0].source.clone();
    let book = s
        .project
        .workbooks
        .iter()
        .find(|w| w.name == source)
        .unwrap()
        .doc
        .id;
    s.set_folder(graph, "Ch1").unwrap();
    let mut h = Headless(s);

    let (e, msg) = tool(&mut h, "get_properties", json!({ "graph": 0, "path": "" }));
    assert!(!e, "{msg}");
    let o: Json = serde_json::from_str(&msg).unwrap();
    let sources = o["sources"].as_array().unwrap();
    assert_eq!(sources[0]["id"].as_u64(), Some(book.0));
    assert_eq!(sources[0]["kind"], "sheet");
    assert_eq!(sources[0]["name"], source.as_str());
    assert_eq!(sources[0]["folder"], "");

    let (e, msg) = tool(
        &mut h,
        "get_properties",
        json!({ "workbook": source, "path": "" }),
    );
    assert!(!e, "{msg}");
    let o: Json = serde_json::from_str(&msg).unwrap();
    let deps = o["dependents"].as_array().unwrap();
    assert!(
        deps.iter().any(|d| d["id"].as_u64() == Some(graph.0)
            && d["kind"] == "graph"
            && d["folder"] == "Ch1"),
        "{deps:?}"
    );
}
