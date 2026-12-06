//! Frames selected on the canvas show in the project panel and the canvas inspector; the
//! workbooks a selected graph plots are highlighted in the second colour (`Tokens::related`).

use super::*;
use crate::icons::{IC_GRAPH, IC_WORKBOOK};
use novaplot_session::DocId;

/// The demo window with the workbook and the graph as normal frames side by side, apart.
fn canvas_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session.move_frame(book, [10, 10, 300, 460]).unwrap();
    app.session.move_frame(graph, [330, 10, 460, 460]).unwrap();
    run_frame(&mut app, vec![]);
    app
}

/// Clicks into the body of `tab`'s frame on the canvas.
fn click_body(app: &mut NovaplotApp, tab: Tab) {
    let at = title_bar(app, tab).center_bottom() + egui::vec2(0.0, 150.0);
    click_at(app, at, 1);
    run_frame(app, vec![]);
}

/// The documents related to the canvas selection.
fn related(app: &NovaplotApp) -> Vec<DocId> {
    app.related_docs().into_iter().map(|(d, _)| d).collect()
}

/// Whether text `text` is drawn on a filled rectangle of colour `fill`, left of the canvas
/// (`panel`: the project panel) or right of it (the canvas inspector).
fn drawn_on(app: &mut NovaplotApp, text: &str, fill: egui::Color32, panel: bool) -> bool {
    let area = app.canvas.area;
    let shapes = frame(app, input(vec![])).shapes;
    let rects: Vec<egui::Rect> = shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == fill => Some(r.rect),
            _ => None,
        })
        .collect();
    shapes.iter().any(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == text => {
            let at = t.visual_bounding_rect().center();
            let side = if panel {
                at.x < area.min.x
            } else {
                at.x > area.max.x
            };
            side && rects.iter().any(|r| r.contains(at))
        }
        _ => false,
    })
}

/// A click on Graph1's frame selects it in the project panel and in the canvas inspector;
/// Book1, whose data it plots, gets the related fill in both lists and the related outline
/// on the canvas.
#[test]
fn selecting_a_graph_frame_selects_its_entries_and_marks_its_workbook() {
    let mut app = canvas_app();
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    let (graph_name, book_name) = (
        app.session.project.graphs[0].name.clone(),
        app.session.project.workbooks[0].name.clone(),
    );
    assert_eq!(app.session.project.sources_of_graph(graph), vec![book]);

    click_body(&mut app, Tab::Graph(0));
    assert_eq!(app.canvas.selected, vec![graph]);
    assert_eq!(app.panel_item, Some(PanelItem::Graph(0)));
    assert!(
        app.panel_selected(PanelItem::Graph(0)),
        "panel shows the graph"
    );
    assert!(!app.panel_selected(PanelItem::Book(0)));
    assert_eq!(related(&app), vec![book]);
    assert_eq!(
        app.related_docs()[0].1,
        format!("Data for the selected graph {graph_name}")
    );

    let tokens = crate::theme::tokens(&app.ctx);
    let selection = app.ctx.global_style().visuals.selection.bg_fill;
    let graph_row = format!("{IC_GRAPH} {graph_name}");
    let book_row = format!("{IC_WORKBOOK} {book_name}");
    assert!(
        drawn_on(&mut app, &graph_row, selection, false),
        "inspector: the graph's order row is selected"
    );
    assert!(
        drawn_on(&mut app, &graph_row, selection, true),
        "panel: the graph's row is selected"
    );
    let related_fill = tokens.related_fill();
    assert!(
        drawn_on(&mut app, &book_row, related_fill, false),
        "inspector: the workbook row has the related fill"
    );
    assert!(
        drawn_on(&mut app, &book_row, related_fill, true),
        "panel: the workbook row has the related fill"
    );
    // On the canvas: the workbook's frame has the related outline.
    let outlined = frame(&mut app, input(vec![]))
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke.color == tokens.related));
    assert!(
        outlined,
        "the workbook frame is outlined in the related colour"
    );

    // A click on the empty canvas ends the selection, and with it the panel's and the
    // related marks.
    let area = app.canvas.area;
    click_at(
        &mut app,
        egui::pos2(area.min.x + 10.0, area.max.y - 10.0),
        1,
    );
    run_frame(&mut app, vec![]);
    assert!(app.canvas.selected.is_empty());
    assert_eq!(app.panel_item, None);
    assert!(related(&app).is_empty());
}

/// A selected workbook is selected, not related: selecting Book1 alone (or together with the
/// graph that plots it) marks nothing as related.
#[test]
fn a_selected_workbook_is_not_related() {
    let mut app = canvas_app();
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    click_body(&mut app, Tab::Workbook(0));
    assert_eq!(
        app.canvas.selected,
        vec![book],
        "a click selects the workbook frame"
    );
    assert!(app.panel_selected(PanelItem::Book(0)));
    assert!(related(&app).is_empty());

    app.canvas.selected = vec![graph, book];
    run_frame(&mut app, vec![]);
    assert!(related(&app).is_empty());
    assert!(app.panel_selected(PanelItem::Graph(0)));
    assert!(app.panel_selected(PanelItem::Book(0)));
}

/// A click in the project panel keeps its behaviour: one entry is selected, not the frames
/// selected on the canvas.
#[test]
fn a_panel_click_selects_one_entry() {
    let mut app = canvas_app();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    app.canvas.selected = vec![graph, book];
    run_frame(&mut app, vec![]);
    let name = app.session.project.workbooks[0].name.clone();
    click_panel_entry(&mut app, |t| t == format!("{IC_WORKBOOK} {name}"));
    assert_eq!(app.panel_item, Some(PanelItem::Book(0)));
    assert!(!app.panel_selected(PanelItem::Graph(0)));
}

/// The centre of the row `text` in the project panel (`panel`) or the canvas inspector.
fn row_at(app: &mut NovaplotApp, text: &str, panel: bool) -> egui::Pos2 {
    let area = app.canvas.area;
    texts(app)
        .into_iter()
        .find(|(t, r)| {
            t == text
                && if panel {
                    r.max.x < area.min.x
                } else {
                    r.min.x > area.max.x
                }
        })
        .unwrap_or_else(|| panic!("no row '{text}'"))
        .1
        .center()
}

/// Clicks the row `text` in the project panel (`panel`) or the canvas inspector, with Shift
/// held when `shift`.
fn click_row(app: &mut NovaplotApp, text: &str, panel: bool, shift: bool) {
    let p = row_at(app, text, panel);
    let modifiers = if shift {
        egui::Modifiers::SHIFT
    } else {
        egui::Modifiers::NONE
    };
    let held = egui::Event::ModifiersChanged(modifiers);
    let button = |pressed| egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    run_frame(app, vec![held.clone(), egui::Event::PointerMoved(p)]);
    run_frame(app, vec![held.clone(), button(true)]);
    run_frame(app, vec![held, button(false)]);
    run_frame(
        app,
        vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
    );
    run_frame(app, vec![]);
}

/// The rows of Graph1 and Book1 in the demo window.
fn rows(app: &NovaplotApp) -> (String, String) {
    let p = &app.session.project;
    (
        format!("{IC_GRAPH} {}", p.graphs[0].name),
        format!("{IC_WORKBOOK} {}", p.workbooks[0].name),
    )
}

/// Shift-click on document rows selects several frames, in the project panel (`panel`) or
/// in the canvas inspector: the selection is the canvas selection, and both panels show it.
fn shift_click_selects_several(panel: bool) {
    let mut app = canvas_app();
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    let (graph_row, book_row) = rows(&app);
    let selection = app.ctx.global_style().visuals.selection.bg_fill;

    click_row(&mut app, &graph_row, panel, false);
    assert_eq!(app.canvas.selected, vec![graph]);
    click_row(&mut app, &book_row, panel, true);
    assert_eq!(app.canvas.selected, vec![graph, book], "Shift-click adds");
    assert_eq!(app.panel_item, Some(PanelItem::Book(0)), "cursor on Book1");
    assert!(app.panel_selected(PanelItem::Graph(0)));
    assert!(app.panel_selected(PanelItem::Book(0)));
    assert!(
        related(&app).is_empty(),
        "a selected workbook is not related"
    );
    for side in [true, false] {
        for row in [&graph_row, &book_row] {
            assert!(
                drawn_on(&mut app, row, selection, side),
                "{row} drawn selected (panel: {side})"
            );
        }
    }

    click_row(&mut app, &book_row, panel, true);
    assert_eq!(
        app.canvas.selected,
        vec![graph],
        "Shift-click again removes"
    );
    assert_eq!(app.panel_item, Some(PanelItem::Book(0)), "the cursor stays");
    assert!(!app.panel_selected(PanelItem::Book(0)));
    assert!(app.panel_selected(PanelItem::Graph(0)));
    assert!(!drawn_on(&mut app, &book_row, selection, true));
    assert_eq!(related(&app), vec![book], "Book1 is related again");

    click_row(&mut app, &book_row, panel, true);
    click_row(&mut app, &book_row, panel, false);
    assert_eq!(
        app.canvas.selected,
        vec![book],
        "a plain click selects one alone"
    );
    assert!(!app.panel_selected(PanelItem::Graph(0)));
    assert!(app.panel_selected(PanelItem::Book(0)));
}

/// Project panel: click Graph1, Shift-click Book1 selects both frames; Shift-click again
/// takes Book1 out; a plain click selects one alone.
#[test]
fn shift_click_in_the_project_panel_selects_several_frames() {
    shift_click_selects_several(true);
}

/// The same in the canvas inspector's lists.
#[test]
fn shift_click_in_the_order_panel_selects_several_frames() {
    shift_click_selects_several(false);
}

/// Two documents selected in the project panel are maximised together (as tiles) by the
/// Maximise button of one of their frames.
#[test]
fn frames_selected_in_the_panel_maximise_together() {
    let mut app = canvas_app();
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    let (graph_row, book_row) = rows(&app);
    click_row(&mut app, &graph_row, true, false);
    click_row(&mut app, &book_row, true, true);
    assert_eq!(app.canvas.selected, vec![graph, book]);
    let ctx = app.ctx.clone();
    app.apply(
        Action::SetFrameState(graph, novaplot_session::FrameState::Maximized),
        &ctx,
    );
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[graph, book]);
}

/// The shown folder's tiles are exactly `ids` (in any order).
fn assert_tiles(app: &NovaplotApp, ids: &[DocId]) {
    let tiles = app.tiles();
    assert!(
        tiles.len() == ids.len() && ids.iter().all(|d| tiles.contains(d)),
        "tiles {tiles:?}, expected {ids:?}"
    );
}

/// A double-click on one of two rows selected in the order panel maximises both (its first
/// click does not end the selection).
#[test]
fn double_click_in_the_order_panel_tiles_the_selected_frames() {
    let mut app = canvas_app();
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    let (graph_row, book_row) = rows(&app);
    click_row(&mut app, &graph_row, false, false);
    click_row(&mut app, &book_row, false, true);
    assert_eq!(app.canvas.selected, vec![graph, book]);
    idle(&mut app, 30);
    let at = row_at(&mut app, &graph_row, false);
    click_at(&mut app, at, 2);
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[graph, book]);
}

/// The colour choices: rows related to the selection get the toned-down related fill
/// (selected rows keep the selection), and the minimap marks related frames in the related
/// colour, never the accent.
#[test]
fn related_colours() {
    for dark in [false, true] {
        let t = crate::theme::Tokens::of(dark, crate::theme::Look::default());
        assert_eq!(t.related_row_fill(false, true), Some(t.related_fill()));
        assert_eq!(t.related_row_fill(true, true), None);
        assert_eq!(t.related_row_fill(false, false), None);
        let (fill, stroke) = crate::app::canvas_overview::minimap_related_style(&t);
        let (sel_fill, sel_stroke) =
            crate::app::canvas_overview::minimap_frame_style(&t, None, true);
        assert_ne!(fill, sel_fill);
        assert_eq!(stroke.color, t.related);
        assert_ne!(Some(stroke.color), sel_stroke.map(|s| s.color));
    }
}
