//! Worksheet gestures: dragging across cells selects a range (QOL-76), Ctrl/⌘ + wheel and the
//! zoom commands change the text size (QOL-78).

use super::*;

/// The demo workbook in front, one frame drawn.
fn sheet_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    // Clicked into, the workbook takes the wheel.
    click_frame(&mut app, Tab::Workbook(0));
    app
}

fn primary() -> egui::PointerButton {
    egui::PointerButton::Primary
}

fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: primary(),
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// QOL-76: pressing on A2 and dragging to B4 selects A2:B4 (anchor = the pressed cell).
#[test]
fn dragging_across_cells_selects_the_range() {
    let mut app = sheet_app();
    let a2 = text_rect(&mut app, "0.05").center();
    let row4 = text_rect(&mut app, "0.15").center().y;
    let col_b = find_text(&mut app, |t| t.starts_with("B ("))
        .expect("header of column B")
        .center()
        .x;
    pointer_drag(&mut app, a2, egui::pos2(col_b, row4));
    assert_eq!(app.grids[&0].data_blocks(), [(0..2, 1..4)]);
    assert_eq!(app.grids[&0].cursor_data_cell(), Some((1, 3)));

    // Dragging back up past the pressed cell keeps it as the anchor.
    let row1 = text_rect(&mut app, "0").center().y;
    pointer_drag(&mut app, a2, egui::pos2(a2.x, row1));
    assert_eq!(app.grids[&0].data_blocks(), [(0..1, 0..2)]);
    // A plain click still selects one cell.
    click_at(&mut app, a2, 1);
    assert_eq!(app.grids[&0].data_blocks(), [(0..1, 1..2)]);
}

/// QOL-76: holding the pointer below the grid while dragging scrolls on and extends the range.
#[test]
fn dragging_below_the_grid_scrolls_on() {
    let mut app = sheet_app();
    let a2 = text_rect(&mut app, "0.05").center();
    run_frame(&mut app, vec![egui::Event::PointerMoved(a2)]);
    run_frame(&mut app, vec![button(a2, true)]);
    let below = egui::pos2(a2.x, crate::app::testkit::SCREEN.y - 2.0);
    run_frame(&mut app, vec![egui::Event::PointerMoved(below)]);
    for _ in 0..80 {
        run_frame(&mut app, vec![]);
    }
    run_frame(&mut app, vec![button(below, false)]);
    let blocks = app.grids[&0].data_blocks();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].0, 0..1);
    assert_eq!(blocks[0].1.start, 1, "anchor stays on A2");
    assert!(
        blocks[0].1.end > 60,
        "scrolled on while held: {:?}",
        blocks[0]
    );
    // Released: moving the pointer no longer changes the selection.
    run_frame(&mut app, vec![egui::Event::PointerMoved(a2)]);
    run_frame(&mut app, vec![]);
    assert_eq!(app.grids[&0].data_blocks(), blocks);
}

/// Vertical distance between data rows 1 and 2 as drawn.
fn row_step(app: &mut NovaplotApp) -> f32 {
    text_rect(app, "0.05").center().y - text_rect(app, "0").center().y
}

/// QOL-78: the zoom commands and Ctrl/⌘ + wheel change the text size of the worksheet in
/// front; the rows grow with it, the graph view keeps its zoom.
#[test]
fn zoom_commands_and_ctrl_wheel_change_the_sheet_text_size() {
    let mut app = sheet_app();
    let graph_zoom = app.views.get(&0).map(|v| v.zoom);
    let step = row_step(&mut app);
    let width = text_rect(&mut app, "0.05").width();

    command(&mut app, Cmd::ZoomIn).unwrap();
    command(&mut app, Cmd::ZoomIn).unwrap();
    run_frame(&mut app, vec![]);
    assert!(app.grids[&0].zoom() > 1.15);
    assert!(row_step(&mut app) > step * 1.1, "rows follow the text");
    assert!(text_rect(&mut app, "0.05").width() > width * 1.1);
    assert_eq!(app.views.get(&0).map(|v| v.zoom), graph_zoom);

    command(&mut app, Cmd::ZoomOut).unwrap();
    assert!(app.grids[&0].zoom() > 1.05 && app.grids[&0].zoom() < 1.15);
    command(&mut app, Cmd::ZoomToFit).unwrap();
    assert_eq!(app.grids[&0].zoom(), 1.0);
    run_frame(&mut app, vec![]);
    assert!((row_step(&mut app) - step).abs() < 0.5);

    // Ctrl/⌘ + wheel up over the grid: larger.
    let over = text_rect(&mut app, "0.05").center();
    run_frame(&mut app, vec![egui::Event::PointerMoved(over)]);
    run_frame(
        &mut app,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 40.0),
            modifiers: egui::Modifiers::COMMAND,
            phase: egui::TouchPhase::Move,
        }],
    );
    // Smooth scrolling spreads the wheel over later frames.
    for _ in 0..60 {
        run_frame(&mut app, vec![]);
    }
    assert!(app.grids[&0].zoom() > 1.05, "{}", app.grids[&0].zoom());
    assert_eq!(app.views.get(&0).map(|v| v.zoom), graph_zoom);
}
