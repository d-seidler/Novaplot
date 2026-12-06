//! Workbook frame inner margin (design tokens spacing on all sides, including sheet tabs and
//! the row-number column) and worksheet hit tests inside it.

use super::*;
use crate::workbook_view::display;

/// Opens a normal (non-maximised) workbook frame in front on the workspace canvas.
fn workbook_frame_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    app
}

/// Screen rectangle of the workbook frame body (below its title bar).
fn workbook_body(app: &mut NovaplotApp) -> egui::Rect {
    let title = title_bar(app, Tab::Workbook(0));
    let f = frame_of(app, Tab::Workbook(0)).rect;
    egui::Rect::from_min_size(
        egui::pos2(title.min.x, title.max.y),
        egui::vec2(title.width(), f[3] as f32 - title.height()),
    )
}

/// Clipped screen rectangle (`clip_rect`) and text rectangle of the last drawn shape matching `pred`.
fn text_with_clip(app: &mut NovaplotApp, pred: impl Fn(&str) -> bool) -> (egui::Rect, egui::Rect) {
    frame(app, input(vec![]))
        .shapes
        .into_iter()
        .rev()
        .find_map(|s| match s.shape {
            egui::Shape::Text(t) if pred(t.galley.text()) => {
                Some((s.clip_rect, t.galley.rect.translate(t.pos.to_vec2())))
            }
            _ => None,
        })
        .expect("matching text shape")
}

#[test]
fn workbook_has_pane_inner_margin_on_all_sides_and_keeps_hit_tests() {
    let mut app = workbook_frame_app();
    // Add enough columns so the grid fills the full frame width too.
    for k in 0..8 {
        app.session
            .add_column(0, &format!("Extra{k}"), "", None)
            .unwrap();
    }
    run_frame(&mut app, vec![]);

    let body = workbook_body(&mut app);
    let margin = app.ctx.global_style().spacing.window_margin;
    assert!(margin.left > 0 && margin.top > 0 && margin.right > 0 && margin.bottom > 0);

    let sheet_tab = text_rect(&mut app, "Sheet1");
    let heading = text_rect(&mut app, "Book1");
    let long_name = text_rect(&mut app, "Long Name");
    let (_, row1) = text_with_clip(&mut app, |t| t == "1");
    let (cell_clip, _) = text_with_clip(&mut app, |t| t == "0.05");

    assert!(
        sheet_tab.min.y >= body.min.y + f32::from(margin.top) - 0.5,
        "sheet tab top inset: {sheet_tab:?} in {body:?} (margin {margin:?})"
    );
    for (what, rect) in [
        ("sheet tab", sheet_tab),
        ("heading", heading),
        ("row-number label", long_name),
        ("row 1", row1),
    ] {
        assert!(
            rect.min.x >= body.min.x + f32::from(margin.left) - 0.5,
            "{what} left inset: {rect:?} in {body:?} (margin {margin:?})"
        );
    }
    assert!(
        (heading.min.x - (body.min.x + f32::from(margin.left))).abs() <= 1.0,
        "heading aligns with pane inner margin: {heading:?} vs {body:?}"
    );
    assert!(
        (long_name.min.x - (body.min.x + f32::from(margin.left))).abs() <= 1.0,
        "row-number column aligns with pane inner margin: {long_name:?} vs {body:?}"
    );
    assert!(
        cell_clip.min.x >= body.min.x + f32::from(margin.left) - 0.5
            && cell_clip.max.x <= body.max.x - f32::from(margin.right) + 0.5
            && cell_clip.max.y <= body.max.y - f32::from(margin.bottom) + 0.5,
        "grid viewport respects inner margin on all sides: {cell_clip:?} in {body:?} (margin {margin:?})"
    );

    // Hit tests with the inset: cell click, range drag, column resize, and sheet bar "+".
    let col_b = find_text(&mut app, |t| t.starts_with("B ("))
        .expect("column B header")
        .center()
        .x;
    let a1 = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == "0" && r.center().x < col_b - 30.0)
        .expect("A1 cell")
        .1
        .center();
    click_at(&mut app, a1, 1);
    assert_eq!(app.grids[&0].cursor_data_cell(), Some((0, 0)));

    let a2 = text_rect(&mut app, "0.05").center();
    let row3 = text_rect(&mut app, "0.1").center().y;
    pointer_drag(&mut app, a2, egui::pos2(col_b, row3));
    assert_eq!(app.grids[&0].data_blocks(), [(0..2, 1..3)]);

    let border = display::header_border(&app.grids[&0], 0) + egui::vec2(4.0, 0.0);
    pointer_drag(&mut app, border, border + egui::vec2(40.0, 0.0));
    let w = app.session.project.workbooks[0].columns[0]
        .meta
        .display
        .width
        .expect("resized width stored");
    assert!((w - 150.0).abs() <= 3.0, "{w}");

    let sheets_before = app.session.project.workbooks.len();
    let plus = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == "+" && body.contains(r.center()))
        .expect("sheet bar '+' button")
        .1
        .center();
    click_at(&mut app, plus, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.workbooks.len(), sheets_before + 1);
}
