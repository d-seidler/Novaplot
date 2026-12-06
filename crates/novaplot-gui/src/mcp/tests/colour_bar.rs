use super::*;

#[test]
fn tree_and_properties_address_the_colour_bar() {
    let mut host = Headless(Session::new(Project::demo()));
    let path = "layer:0/plot:0/modifiers/color_bar";
    let (error, tree) = tool(&mut host, "get_object_tree", json!({"graph":0}));
    assert!(!error, "{tree}");
    let tree: Vec<Json> = serde_json::from_str(&tree).unwrap();
    assert!(
        tree.iter()
            .any(|o| o["path"] == path && o["type"] == "Colour bar")
    );
    let (error, message) = tool(
        &mut host,
        "set_properties",
        json!({"graph":0,"changes":[
            {"path":path,"key":"position","value":"free"},
            {"path":path,"key":"length","value":96},
            {"path":path,"key":"title","value":"Intensity"}
        ]}),
    );
    assert!(!error, "{message}");
    let bar = &host.0.project.graphs[0].layers[0].plots[0]
        .modifiers
        .color_bar;
    assert_eq!(bar.title, "Intensity");
    assert_eq!(bar.length, Some(96.0));
    assert_eq!(bar.position, novaplot_plot::ColorBarPosition::Free);
}
