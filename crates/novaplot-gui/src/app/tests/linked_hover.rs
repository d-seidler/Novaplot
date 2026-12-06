//! Linked hover across views (SI-01): resting the pointer on a plot or a column header tints
//! what belongs to it in the other views after a short delay, and the tint goes at once when
//! the pointer leaves.

use super::*;
use crate::app::linked_hover::{LinkKey, column_key, linked, plot_key};
use crate::graph_view::data_point_on_screen;

/// Frames of 1/60 s that are longer than the hover delay.
const PAST_DELAY: usize = 12;

/// The demo window with its frames on the canvas, every plot of graph 0 but the first hidden
/// (so the pointer picks that one), and nothing selected. Returns the window and the sheet
/// index of the first plot.
fn demo_frames() -> (NovaplotApp, usize) {
    let mut app = test_app();
    for plot in &mut app.session.project.graphs[0].layers[0].plots[1..] {
        plot.visible = false;
    }
    app.session.prefs.edit(|p| p.link_hover = true);
    app.session.place_frames("");
    app.reset_frames(canvas::StartLayout::Demo);
    app.session.select(0, ObjectPath::root()).unwrap();
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let p = &app.session.project;
    let b = p
        .source_index(&p.graphs[0].layers[0].plots[0].source)
        .unwrap();
    (app, b)
}

/// The index of column `name` of sheet `b`.
fn col(app: &NovaplotApp, b: usize, name: &str) -> usize {
    app.session.project.workbooks[b]
        .columns
        .iter()
        .position(|c| c.meta.short_name == name)
        .unwrap()
}

/// Linked hover marks the worksheet and project panel until the pointer leaves.
#[test]
fn resting_on_a_curve_tints_its_columns_and_relatives() {
    let (mut app, b) = demo_frames();
    let point = data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 10);
    hover_at(&mut app, point, 2);
    assert_eq!(app.hover.link, None, "not before the delay");
    idle(&mut app, PAST_DELAY);
    let key = plot_key(&app.session.project, 0, 0, 0);
    assert_eq!(app.hover.link, key);
    run_frame(&mut app, vec![]);

    let plot = app.session.project.graphs[0].layers[0].plots[0].clone();
    let marks = &app.grids[&b].plotted;
    assert!(marks[col(&app, b, &plot.y_column)].related, "{marks:?}");
    assert!(marks[col(&app, b, &plot.x_column)].related, "{marks:?}");
    assert!(app.views[&0].related_plots.is_empty());
    let sheet = app.session.project.workbooks[b].doc.id;
    let owner = app.session.project.frame_owner(sheet).unwrap();
    assert!(app.highlights.hover_docs.contains(&owner));
    assert!(app.canvas.related.is_empty());
    assert!(app.session.history.undo_label().is_none(), "no undo step");

    hover_at(&mut app, egui::pos2(2.0, SCREEN.y - 2.0), 1);
    assert_eq!(app.hover.link, None, "gone at once");
    run_frame(&mut app, vec![]);
    assert!(app.grids[&b].plotted.iter().all(|m| !m.related));
    assert!(app.views[&0].related_plots.is_empty());
}

/// A hovered worksheet header links to the graph in the project panel.
#[test]
fn resting_on_a_column_header_tints_the_project_panel() {
    let (mut app, b) = demo_frames();
    let y = app.session.project.graphs[0].layers[0].plots[0]
        .y_column
        .clone();
    let header = find_text(&mut app, |t| t.starts_with(&format!("{y} ("))).expect("header");
    hover_at(&mut app, header.center(), PAST_DELAY);
    let key = column_key(&app.session.project, b, col(&app, b, &y));
    assert_eq!(app.hover.link, key);
    run_frame(&mut app, vec![]);
    assert!(app.views[&0].related_plots.is_empty());
    let graph = app.session.project.graphs[0].doc.id;
    let owner = app.session.project.frame_owner(graph).unwrap();
    assert!(app.highlights.hover_docs.contains(&owner));
    assert!(app.canvas.related.is_empty());
}

/// With the preference off, resting on a curve tints nothing.
#[test]
fn linked_hover_can_be_switched_off() {
    let (mut app, b) = demo_frames();
    app.session.prefs.edit(|p| p.link_hover = false);
    let point = data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 10);
    hover_at(&mut app, point, PAST_DELAY);
    assert_eq!(app.hover.link, None);
    assert!(app.grids[&b].plotted.iter().all(|m| !m.related));
}

/// What belongs to a plot: its columns, the other plots reading one of them (also in other
/// graphs) and, for the explorer, its sheet and the other graphs; columns link the reverse.
#[test]
fn linked_relatives_of_a_plot_and_of_a_column() {
    let mut app = test_app();
    let mut copy = app.session.project.graphs[0].clone();
    copy.name = "Copy".into();
    copy.doc = Default::default();
    app.session.project.graphs.push(copy);
    app.session.project.assign_ids();
    let p = &app.session.project;
    let plot = &p.graphs[0].layers[0].plots[0];
    let b = p.source_index(&plot.source).unwrap();
    let sheet = p.workbooks[b].doc.id;
    let (g0, g1) = (p.graphs[0].doc.id, p.graphs[1].doc.id);

    let l = linked(p, &plot_key(p, 0, 0, 0).unwrap());
    assert!(l.has_column(sheet, &plot.y_column) && l.has_column(sheet, &plot.x_column));
    assert!(
        l.plots
            .iter()
            .any(|r| r.graph == g1 && r.layer == 0 && r.plot == 0)
    );
    assert!(!l.plots.iter().any(|r| r.graph == g0 && r.plot == 0));
    assert!(l.docs.contains(&sheet) && l.docs.contains(&g1) && !l.docs.contains(&g0));
    assert_eq!(l.graphs.len(), 2);

    let key = LinkKey::Columns {
        sheet,
        cols: vec![plot.y_column.clone()],
    };
    let l = linked(p, &key);
    assert!(l.plots.iter().any(|r| r.graph == g0 && r.plot == 0));
    assert!(l.docs.contains(&g0) && l.docs.contains(&g1) && !l.docs.contains(&sheet));
}
