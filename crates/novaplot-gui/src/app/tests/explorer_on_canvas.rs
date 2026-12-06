//! The project explorer shows which documents are on the canvas of their folder: rows of
//! documents without a visible frame there are dimmed, and a double-click shows their frame.

use super::*;
use crate::icons::{IC_GRAPH, IC_WORKBOOK};
use novaplot_session::FrameState;

/// Whether the explorer row `text` is drawn in the weak (dimmed) text colour.
fn dimmed(app: &mut NovaplotApp, text: &str) -> bool {
    let weak = app.ctx.global_style().visuals.weak_text_color();
    frame(app, input(vec![]))
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.pos.x < 180.0 && t.galley.text() == text => {
                Some(t.galley.job.sections[0].format.color == weak)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("'{text}' is not in the project panel"))
}

/// The screen rectangle of the explorer row `text`.
fn row_rect(app: &mut NovaplotApp, text: &str) -> egui::Rect {
    texts(app)
        .into_iter()
        .find(|(t, r)| r.min.x < 180.0 && t == text)
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("'{text}' is not in the project panel"))
}

/// A closed graph frame dims the graph's row; a click on it shows the frame again and the row
/// looks as before. A minimised frame is on the canvas: its row is not dimmed.
#[test]
fn rows_of_documents_off_the_canvas_are_dimmed() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let graph = format!("{IC_GRAPH} {}", app.session.project.graphs[0].name);
    let book = format!("{IC_WORKBOOK} {}", app.session.project.workbooks[0].name);
    assert!(!dimmed(&mut app, &book));
    assert!(!dimmed(&mut app, &graph), "both on the canvas");

    let id = app.frame_owner(Tab::Graph(0)).unwrap();
    let ctx = app.ctx.clone();
    app.apply(Action::SetFrameState(id, FrameState::Hidden), &ctx);
    run_frame(&mut app, vec![]);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Hidden);
    assert!(dimmed(&mut app, &graph), "closed: dimmed");
    assert!(!dimmed(&mut app, &book));

    let at = row_rect(&mut app, &graph).center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(
        frame_of(&app, Tab::Graph(0)).state,
        FrameState::Hidden,
        "a click only selects"
    );
    // A pause, so the double-click does not continue the click (a triple-click maximises).
    idle(&mut app, 30);
    click_at(&mut app, at, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Normal);
    assert!(!dimmed(&mut app, &graph), "shown again");

    app.apply(Action::SetFrameState(id, FrameState::Minimized), &ctx);
    run_frame(&mut app, vec![]);
    assert!(!dimmed(&mut app, &graph), "minimised is on the canvas");
}

/// A workbook without a frame on the canvas (made by a script) is dimmed; a click places
/// and shows its frame.
#[test]
fn a_workbook_without_a_frame_is_dimmed_until_shown() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    let b = app
        .session
        .add_workbook(novaplot_session::empty_workbook("Alpha"));
    run_frame(&mut app, vec![]);
    let row = format!("{IC_WORKBOOK} {}", app.session.project.workbooks[b].name);
    assert!(dimmed(&mut app, &row));
    let at = row_rect(&mut app, &row).center();
    click_at(&mut app, at, 2);
    run_frame(&mut app, vec![]);
    assert!(app.is_open(Tab::Workbook(b)));
    assert!(!dimmed(&mut app, &row));
}
