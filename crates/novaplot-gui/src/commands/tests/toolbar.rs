//! Tests of the toolbar built from the command registry.

use super::*;

/// The toolbar: a fixed part, and a context part for what is in front. Every button has an
/// icon, and at most 16 buttons show (QOL-101: the drawing tools, the plot types, the
/// "New" commands and the read-out tools are one drop-down button each).
#[test]
fn toolbar_has_a_fixed_and_a_context_part() {
    let ctx = egui::Context::default();
    crate::icons::install(&ctx);
    let mut out = ctx.run_ui(Default::default(), |_| {});
    out.textures_delta.clear();
    let on = |front| -> Vec<Cmd> {
        toolbar(front)
            .into_iter()
            .flatten()
            .flat_map(|s| s.commands().to_vec())
            .map(|c| c.cmd)
            .collect()
    };
    let buttons = |front| toolbar(front).into_iter().flatten().count();
    let menu = |front, title| -> Vec<Cmd> {
        toolbar(front)
            .into_iter()
            .flatten()
            .find_map(|s| match s {
                ToolbarSlot::Menu(t, cmds) if t == title => {
                    Some(cmds.iter().map(|c| c.cmd).collect())
                }
                _ => None,
            })
            .unwrap_or_default()
    };
    assert_eq!(
        menu(FrontKind::Graph, "Draw").len(),
        7,
        "the seven drawing tools"
    );
    assert!(menu(FrontKind::Graph, "Draw").contains(&Cmd::ToolBracket));
    assert_eq!(
        menu(FrontKind::Worksheet, "Plot type"),
        menu(FrontKind::Graph, "Plot type")
    );
    assert!(menu(FrontKind::Graph, "Plot type").contains(&Cmd::PlotAsScatter));
    assert!(menu(FrontKind::Other, "Plot type").is_empty());
    for front in [FrontKind::Worksheet, FrontKind::Graph, FrontKind::Other] {
        assert!(
            buttons(front) <= 16,
            "{front:?} shows {} buttons",
            buttons(front)
        );
    }
    let fixed = on(FrontKind::Other);
    assert_eq!(
        &fixed[..5],
        [
            Cmd::NewProject,
            Cmd::NewGraph,
            Cmd::NewWorkbook,
            Cmd::OpenProject,
            Cmd::SaveProject
        ]
    );
    assert!(fixed.contains(&Cmd::Undo) && !fixed.contains(&Cmd::ToolZoom));
    let sheet = on(FrontKind::Worksheet);
    assert!(sheet.contains(&Cmd::SetColumnValues) && !sheet.contains(&Cmd::ToolZoom));
    let graph = on(FrontKind::Graph);
    assert!(graph.contains(&Cmd::ToolZoom) && graph.contains(&Cmd::DataReader));
    assert!(!graph.contains(&Cmd::SetColumnValues));
    for cmd in [Cmd::Fit, Cmd::AddPlot, Cmd::CopyGraph, Cmd::ZoomToFit] {
        assert!(graph.contains(&cmd) && !fixed.contains(&cmd), "{cmd:?}");
    }
    assert!(sheet.contains(&Cmd::StatsOnColumns) && !graph.contains(&Cmd::StatsOnColumns));
    for front in [FrontKind::Worksheet, FrontKind::Graph, FrontKind::Other] {
        let shown = on(front);
        assert!(shown.starts_with(&fixed), "the fixed part comes first");
        for cmd in shown {
            let c = spec(cmd);
            let glyph = c.icon.glyph();
            assert!(
                !glyph.is_empty(),
                "{} is on the toolbar without an icon",
                c.id
            );
            // The drawing tools use arrow glyphs, many of which the UI font lacks.
            if c.cmd.tool().is_some() {
                let ok = ctx.fonts_mut(|f| f.has_glyphs(&egui::FontId::proportional(16.0), glyph));
                assert!(ok, "{} icon {glyph:?} is not in the font", c.id);
            }
        }
    }
    for c in COMMANDS
        .iter()
        .filter(|c| c.places[0].submenu == Some("Draw"))
    {
        assert!(c.cmd.tool().is_some(), "{}", c.id);
    }
}
