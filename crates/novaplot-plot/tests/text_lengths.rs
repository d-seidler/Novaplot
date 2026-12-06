//! Tooltips and the inspector show only the first sentence of each help text and type
//! description; it must stay short. Longer explanations go to the help page (`details`).

/// Longest property help (first sentence), in characters.
const HELP: usize = 140;
/// Longest object description (first sentence), in characters.
const DESCRIPTION: usize = 160;

#[test]
fn help_texts_are_short() {
    let mut long = Vec::new();
    for s in novaplot_plot::schemas() {
        if s.description.chars().count() > DESCRIPTION {
            long.push(format!("{}: {}", s.name, s.description));
        }
        for p in s.props {
            if p.help.chars().count() > HELP {
                long.push(format!("{}.{}: {}", s.name, p.key, p.help));
            }
            assert!(!p.help.is_empty(), "{}.{} has no help", s.name, p.key);
        }
    }
    assert!(
        long.is_empty(),
        "too long for a tooltip:\n{}",
        long.join("\n")
    );
}

#[test]
fn plot_kind_descriptions_are_short() {
    for k in novaplot_plot::PlotKind::ALL {
        let n = k.description().chars().count();
        assert!(n <= 100, "{}: {n} characters", k.label());
    }
}

/// The inspector lists only the parts a plot or layer uses.
#[test]
fn relevant_parts() {
    use novaplot_core::props::Inspect;
    use novaplot_plot::{Layer, Plot, PlotKind};
    let names = |o: &dyn Inspect| -> Vec<String> {
        o.relevant_children().into_iter().map(|(s, _)| s).collect()
    };
    let mut p = Plot::default().with_kind(PlotKind::Line);
    assert_eq!(names(&p), ["line"]);
    assert_eq!(p.children().len(), 19, "all parts stay addressable");
    p.errors.y_column = "C".into();
    p.labels.visible = true;
    assert_eq!(names(&p), ["line", "errors", "labels"]);
    let pie = Plot::default().with_kind(PlotKind::Pie);
    assert_eq!(names(&pie), ["fill", "pie"]);
    let scatter = Plot::default().with_kind(PlotKind::Scatter);
    assert_eq!(names(&scatter), ["symbol", "modifiers"]);
    assert!(!p.prop_relevant("z_column") && !p.prop_relevant("column_width"));
    assert!(
        Plot::default()
            .with_kind(PlotKind::Column)
            .prop_relevant("column_width")
    );

    let mut layer = Layer::default();
    layer.plots.push(Plot::default());
    for seg in ["polar", "ternary", "radar", "smith", "waterfall", "three_d"] {
        assert!(!layer.is_relevant(seg), "{seg}");
    }
    assert!(layer.is_relevant("axes") && layer.is_relevant("legend"));
    layer.coordinates = novaplot_plot::Coordinates::Polar;
    assert!(layer.is_relevant("polar"));
    layer
        .plots
        .push(Plot::default().with_kind(PlotKind::Surface));
    assert!(layer.is_relevant("three_d"));
}
