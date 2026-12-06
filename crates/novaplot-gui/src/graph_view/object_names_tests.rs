use novaplot_core::props::ObjectPath;
use novaplot_core::props::walk;
use novaplot_plot::{Coordinates, Graph, Plot, PlotKind};
use novaplot_session::{
    Project, Session,
    object_names::{ObjectNames, plot_kind_name},
};
use std::collections::HashSet;

#[test]
fn coordinate_axes_and_reference_lines_name_the_quantity() {
    let project = Project::demo();
    let mut g = project.graphs[0].clone();
    let layer = &mut g.layers[0];
    layer.coordinates = Coordinates::Smith;
    let names = ObjectNames::new(&g, &project);
    let at = |s: &str| ObjectPath::parse(&format!("layer:0/{s}"));
    assert!(
        names
            .label(&at("axes/bottom"))
            .starts_with("Resistance axis ")
    );
    assert!(names.label(&at("axes/left")).starts_with("Reactance axis "));
    let layer = &mut g.layers[0];
    layer.coordinates = Coordinates::Ternary;
    layer.ternary.z.title = "AlN".into();
    let mut reference = novaplot_plot::ReferenceLine::at(novaplot_plot::ReferenceAxis::Y, 8.0);
    reference.label = "Limit".into();
    layer.references = vec![reference];
    let names = ObjectNames::new(&g, &project);
    assert_eq!(names.label(&at("ternary/z")), "Component axis AlN");
    assert_eq!(names.label(&at("ref:0")), "Reference: Y = 8 · Limit");
}

#[test]
fn every_plot_kind_uses_its_quantity_and_respects_a_legend_override() {
    let mut project = Project::demo();
    let g = &mut project.graphs[0].clone();
    let path = ObjectPath::parse("layer:0/plot:0");
    let col = &mut project.workbooks[0].columns[1];
    col.meta.long_name = "Intensity".into();
    for &kind in PlotKind::ALL {
        let p = &mut g.layers[0].plots[0];
        p.kind = kind;
        p.follow_data = Some(true);
        p.z_column = p.y_column.clone();
        let kind_name = plot_kind_name(p.kind, p.contour.fill);
        let name = ObjectNames::new(g, &project).label(&path);
        assert!(name.contains("Intensity"), "{kind:?}: {name}");
        match kind {
            PlotKind::Line => assert_eq!(name, "Curve: Intensity"),
            PlotKind::PolarMap => assert!(name.starts_with("Intensity map (")),
            _ => assert!(name.starts_with(kind_name), "{name}"),
        }
        let p = &mut g.layers[0].plots[0];
        p.follow_data = Some(false);
        p.name = "AlN 4 µm".into();
        assert_eq!(ObjectNames::new(g, &project).label(&path), "AlN 4 µm");
    }
}

fn check_tree(g: &Graph, project: &Project) {
    let names = ObjectNames::new(g, project);
    walk(g, &mut |path, obj, _| {
        let mut siblings = HashSet::new();
        for (seg, part) in obj.children() {
            let child = path.child(seg);
            let name = names.label(&child);
            assert!(
                !name.trim().is_empty() && !matches!(name.as_str(), "Plot" | "Modifiers" | "Line"),
                "{child}: {name}"
            );
            assert_ne!(name, part.type_schema().name, "{child}");
            assert!(!name.starts_with("Plot: "), "{child}: {name}");
            assert!(siblings.insert(name.clone()), "{child}: duplicate {name}");
        }
    });
}

#[test]
fn pole_figure_and_heat_map_with_contours_name_their_parts() {
    let mut s = Session::new(Project::empty());
    let index = s.open_example("pole-figure").unwrap().graphs[0];
    let mut g = s.project.graphs[index].clone();
    check_tree(&g, &s.project);
    let names = ObjectNames::new(&g, &s.project);
    for (path, want) in [
        ("layer:0/polar", "Polar grid"),
        ("layer:0/polar/angle", "Angle axis φ"),
        ("layer:0/polar/radial", "Radial axis χ"),
        ("layer:0/plot:0", "Intensity map (χ, φ)"),
        ("layer:0/plot:0/contour", "Contour lines of Intensity"),
        (
            "layer:0/plot:0/modifiers/color_bar",
            "Colour bar · Intensity",
        ),
        ("shape:0", "Pole marker χ = 30°, φ = 120°"),
        ("shape:0/text", "Pole callout χ = 30°, φ = 120°"),
    ] {
        assert_eq!(names.label(&ObjectPath::parse(path)), want, "{path}")
    }
    g.shapes.clear();
    let l = &mut g.layers[0];
    l.coordinates = Coordinates::Cartesian;
    l.plots[0].kind = PlotKind::Heatmap;
    let mut contour = l.plots[0].clone();
    contour.kind = PlotKind::Contour;
    contour.contour.fill = false;
    l.plots.push(contour.clone());
    contour.contour.fill = true;
    l.plots.push(contour);
    check_tree(&g, &s.project);
    let names = ObjectNames::new(&g, &s.project);
    for (i, want) in [
        "Heat map · Intensity",
        "Contour lines of Intensity",
        "Contour fill of Intensity",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(
            names.label(&ObjectPath::parse(&format!("layer:0/plot:{i}"))),
            *want
        );
    }
}

#[test]
fn duplicate_names_reserve_existing_numbered_labels() {
    let project = Project::demo();
    let mut g = project.graphs[0].clone();
    let p = g.layers[0].plots[0].clone();
    g.layers[0].plots = ["Model", "Model", "Model (2)"]
        .map(|name| Plot {
            name: name.into(),
            follow_data: Some(false),
            ..p.clone()
        })
        .to_vec();
    let names = ObjectNames::new(&g, &project);
    assert_eq!(
        names.label(&ObjectPath::parse("layer:0/plot:1")),
        "Model (3)"
    );
    assert_eq!(
        names.label(&ObjectPath::parse("layer:0/plot:0/line")),
        "Line of Model"
    );
    assert_eq!(
        names.label(&ObjectPath::parse("layer:0/plot:0/symbol")),
        "Symbols of Model"
    );
}
