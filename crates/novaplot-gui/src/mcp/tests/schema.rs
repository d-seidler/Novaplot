use super::*;

#[test]
fn schema_reports_ordered_essentials_and_plot_variants() {
    let mut host = Headless(Session::new(Project::demo()));
    let (error, text) = tool(&mut host, "get_schema", json!({"type": "Plot"}));
    assert!(!error, "{text}");
    let schemas: Json = serde_json::from_str(&text).unwrap();
    let plot = &schemas[0];
    assert_eq!(plot["essentials"][0]["path"], "line/color");
    let fields = plot["properties"].as_array().unwrap();
    let kind = fields.iter().find(|p| p["key"] == "kind").unwrap();
    assert_eq!(kind["essential_order"], 3);
    assert_eq!(kind["section"], "Appearance");
    let heat = plot["variants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["choices"].as_array().unwrap().contains(&json!("heatmap")))
        .unwrap();
    assert_eq!(heat["essentials"][0]["path"], "modifiers/colormap");
}

#[test]
fn registered_schemas_have_ordered_essentials() {
    use novaplot_core::props::Section;
    use std::collections::BTreeSet;
    for s in novaplot_session::schema::all() {
        for list in std::iter::once(s.essentials).chain(s.variants.iter().map(|v| v.essentials)) {
            assert!((1..=8).contains(&list.len()), "{}", s.name);
            let mut seen = BTreeSet::new();
            for e in list {
                assert!(seen.insert(e.path), "{} repeats {}", s.name, e.path);
                let (part, key) = e.parts();
                if part.is_empty() {
                    let p = s.props.iter().find(|p| p.key == key).unwrap();
                    assert_ne!(p.section, Some(Section::Advanced), "{} {}", s.name, key);
                }
            }
        }
    }
}

#[test]
fn essential_paths_resolve_to_editable_properties() {
    use novaplot_core::props::{ObjectPath, Section, walk};
    use novaplot_plot::{
        Annotation, AxisBreak, Graph, Plot, ReferenceAxis, ReferenceLine, TickTableRow,
    };
    use std::collections::BTreeSet;
    let mut g = Graph::default();
    let layer = &mut g.layers[0];
    layer.plots.push(Plot::default());
    layer
        .references
        .push(ReferenceLine::band(ReferenceAxis::X, 1.0, 2.0));
    layer.axes.left.breaks.push(AxisBreak::new(1.0, 2.0, 50.0));
    layer
        .axes
        .left
        .labels
        .table
        .push(TickTableRow::new("Book1", "C", "n"));
    g.shapes
        .push(Annotation::callout(0, 1.0, 2.0, "Peak", 20.0, -20.0));
    let mut visited = BTreeSet::new();
    walk(&g, &mut |_, obj, _| {
        let s = obj.type_schema();
        if !visited.insert(s.name) {
            return;
        }
        for e in s
            .essentials
            .iter()
            .chain(s.variants.iter().flat_map(|v| v.essentials))
        {
            let (part, key) = e.parts();
            let child = ObjectPath::parse(part).resolve(obj).expect(part);
            let spec = child.props().iter().find(|p| p.key == key).expect(e.path);
            assert_ne!(
                spec.section,
                Some(Section::Advanced),
                "{} {}",
                s.name,
                e.path
            );
        }
    });
    assert_eq!(visited.len(), novaplot_plot::schemas().len());
}
