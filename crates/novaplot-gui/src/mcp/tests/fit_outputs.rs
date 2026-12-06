//! What a fit adds is reachable by AI clients (QOL-110b): `get_object_tree` lists the fitted
//! curve and the result box under clear names, `get_properties` reads every part of them.

use super::*;

/// The paths and names of `get_object_tree` of graph 0.
fn tree(h: &mut Headless) -> Vec<(String, String)> {
    let (e, msg) = tool(h, "get_object_tree", json!({ "graph": 0 }));
    assert!(!e, "{msg}");
    let nodes: Json = serde_json::from_str(&msg).unwrap();
    nodes
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            (
                n["path"].as_str().unwrap().to_owned(),
                n["name"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn fitted_curve_and_result_box_are_in_the_object_tree() {
    let mut h = Headless(Session::new(Project::demo()));
    let data = h.0.project.graphs[0].layers[0].plots[1].display_name(&h.0.project);
    let before = tree(&mut h);
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": "layer:0/plot:1", "function": "Gauss" }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    let curve = r["curve_plot"].as_str().unwrap().to_owned();
    h.0.select(0, ObjectPath::parse(&curve)).unwrap();
    let (e, msg) = tool(
        &mut h,
        "run_command",
        json!({ "id": "analysis.fit_result_box" }),
    );
    assert!(!e, "{msg}");

    let after = tree(&mut h);
    let new: Vec<&(String, String)> = after.iter().filter(|n| !before.contains(n)).collect();
    let name_of = |path: &str| {
        new.iter()
            .find(|(p, _)| p == path)
            .unwrap_or_else(|| panic!("{path} is not listed"))
            .1
            .clone()
    };
    assert_eq!(name_of(&curve), format!("Plot: Gauss fit of {data}"));
    let text = format!("text:{}", h.0.project.graphs[0].annotations.len() - 1);
    assert!(
        name_of(&text).starts_with("Text: Gauss fit of"),
        "{}",
        name_of(&text)
    );

    // Every new part reads, with a label and help text for each property.
    for (path, _) in &new {
        let (e, msg) = tool(
            &mut h,
            "get_properties",
            json!({ "graph": 0, "path": path }),
        );
        assert!(!e, "{path}: {msg}");
        let props: Json = serde_json::from_str(&msg).unwrap();
        for p in props["properties"].as_array().unwrap() {
            assert!(!p["value"].is_null(), "{path}.{}", p["key"]);
            assert!(
                !p["label"].as_str().unwrap().is_empty() && !p["help"].as_str().unwrap().is_empty(),
                "{path}.{}",
                p["key"]
            );
        }
    }
    let (_, msg) = tool(
        &mut h,
        "get_properties",
        json!({ "graph": 0, "path": curve }),
    );
    let props: Json = serde_json::from_str(&msg).unwrap();
    let name = props["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["key"] == "name")
        .unwrap();
    assert_eq!(name["value"], format!("Gauss fit of {data}"));
    let (_, msg) = tool(
        &mut h,
        "get_properties",
        json!({ "graph": 0, "path": text }),
    );
    assert!(msg.contains("xc = "), "{msg}");
}
