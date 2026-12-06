use super::*;

#[test]
fn object_tree_reports_the_inspector_label_beside_each_path() {
    let mut h = Headless(Session::new(Project::empty()));
    let g = h.0.open_example("pole-figure").unwrap().graphs[0];
    let (error, message) = tool(&mut h, "get_object_tree", json!({"graph":g}));
    assert!(!error, "{message}");
    let tree: Vec<Json> = serde_json::from_str(&message).unwrap();
    assert!(
        tree.iter()
            .all(|node| node["label"].as_str().is_some_and(|s| !s.is_empty()))
    );
    for (path, label) in [
        ("layer:0/plot:0", "Intensity map (χ, φ)"),
        (
            "layer:0/plot:0/modifiers/color_bar",
            "Colour bar · Intensity",
        ),
        ("layer:0/polar/radial", "Radial axis χ"),
        ("layer:0/polar/angle", "Angle axis φ"),
        ("shape:0", "Pole marker χ = 30°, φ = 120°"),
    ] {
        let node = tree.iter().find(|node| node["path"] == path).unwrap();
        assert_eq!(node["label"], label, "{path}");
        assert!(node["name"].is_string());
    }
}
