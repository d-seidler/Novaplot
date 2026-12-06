//! Worksheet follow-up gesture and unit tests (QOL-31 follow-ups, QOL-32 rest):
//! - Copy, cut, clear, delete rows and fill skip rows hidden by an active filter
//! - Worksheet context menus come from commands.rs, including "Sort worksheet by this column"
//! - Range drags starting in frozen cells (vertical and horizontal)
//! - Frozen columns stay fixed while scrolling horizontally, and remain clickable/draggable
//! - Sparkline row below headers (renders polylines, shows summary on hover, stays frozen)

use super::*;
use crate::icons::IC_SORT_DOWN;
use crate::workbook_view::GridEvent;
use novaplot_data::Value;
use novaplot_session::sheet_view::{FilterKind, is_sorted_by};

fn sheet_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    app
}

fn header_center(app: &mut NovaplotApp, name: &str) -> egui::Pos2 {
    let prefix = format!("{name} (");
    find_text(app, |t| t.starts_with(&prefix))
        .unwrap_or_else(|| panic!("header of column {name}"))
        .center()
}

fn col_values(app: &NovaplotApp, col: usize) -> Vec<Value> {
    let c = &session(app).project.workbooks[0].columns[col];
    (0..c.len()).map(|i| c.get(i).unwrap()).collect()
}

/// Filter-skipping across clipboard, clear, delete rows, Fill down, Fill handle and Fill columns.
#[test]
fn filtered_copy_clear_delete_and_fill_skip_hidden_rows() {
    let mut app = empty_app();
    let wb = novaplot_session::Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "FilterSheet".into(),
        columns: vec![
            novaplot_data::Column::from_f64(vec![1.0, 99.0, 3.0, 99.0, 5.0, 99.0]).with_meta(
                novaplot_data::ColumnMeta {
                    short_name: "A".into(),
                    long_name: "Signal".into(),
                    units: "V".into(),
                    ..Default::default()
                },
            ),
            novaplot_data::Column::from_f64(vec![1.0, 0.0, 1.0, 0.0, 1.0, 0.0])
                .with_meta(novaplot_data::ColumnMeta::named("Keep")),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    };
    session_mut(&mut app).add_workbook(wb);
    app.open(Tab::Workbook(0));
    let cond = FilterKind::Range.condition("1", "").unwrap();
    session_mut(&mut app)
        .set_column_filter(0, "Keep", Some(cond))
        .unwrap();
    run_frame(&mut app, vec![]);

    // Copy & Copy with headers skip hidden rows 1, 3, 5.
    app.grids.get_mut(&0).unwrap().select_block(0..1, 0..6);
    let wb_ref = &session(&app).project.workbooks[0];
    let GridEvent::Copy { rows: copied } = app.grids[&0].copy_selection(wb_ref) else {
        panic!("expected Copy event");
    };
    assert_eq!(copied, vec![vec!["1"], vec!["3"], vec!["5"]]);
    let GridEvent::CopyWithHeaders {
        rows: with_hdrs, ..
    } = app.grids[&0].copy_with_headers(wb_ref, &[novaplot_session::LabelRow::LongName])
    else {
        panic!("expected CopyWithHeaders event");
    };
    assert_eq!(
        with_hdrs,
        vec![vec!["Signal"], vec!["1"], vec!["3"], vec!["5"]]
    );

    // Clear (Delete) only clears kept rows 0, 2, 4; hidden rows keep 99.
    command(&mut app, Cmd::ClearCells).unwrap();
    assert_eq!(
        col_values(&app, 0)
            .into_iter()
            .map(|v| matches!(v, Value::Missing))
            .collect::<Vec<_>>(),
        [true, false, true, false, true, false]
    );
    assert_eq!(col_values(&app, 0)[1], Value::F64(99.0));
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(col_values(&app, 0)[0], Value::F64(1.0));

    // Delete rows (Shift+Space across rows 0..3 -> DeleteCells): only kept rows 0 and 2 go.
    app.grids.get_mut(&0).unwrap().select_block(0..2, 0..3);
    command(&mut app, Cmd::DeleteCells).unwrap();
    assert_eq!(col_values(&app, 0), [99.0, 99.0, 5.0, 99.0].map(Value::F64));
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(col_values(&app, 0).len(), 6);

    // Fill down over A1:A5: copies kept row 0 (1.0) into kept rows 2 and 4; hidden 1, 3 stay 99.
    app.grids.get_mut(&0).unwrap().select_block(0..1, 0..5);
    command(&mut app, Cmd::FillDown).unwrap();
    assert_eq!(
        col_values(&app, 0),
        [1.0, 99.0, 1.0, 99.0, 1.0, 99.0].map(Value::F64)
    );
    command(&mut app, Cmd::Undo).unwrap();

    // Fill columns (Row numbers) writes 1, 2, 3 into kept rows 0, 2, 4 only.
    app.grids.get_mut(&0).unwrap().select_block(0..1, 0..6);
    command(&mut app, Cmd::FillRowNumbers).unwrap();
    assert_eq!(
        col_values(&app, 0),
        [1.0, 99.0, 2.0, 99.0, 3.0, 99.0].map(Value::F64)
    );
}

/// Worksheet header, row-header and cell context menus come from commands.rs and support Sort.
#[test]
fn worksheet_context_menus_come_from_registry_and_sort_by_column() {
    let mut app = sheet_app();

    // Header right-click -> Sort worksheet by this column -> Descending.
    let b_hdr = header_center(&mut app, "B");
    right_click_at(&mut app, b_hdr);
    assert!(egui::Popup::is_any_open(&app_ctx(&app)));
    let sort_sub = text_rect(&mut app, "Sort worksheet by this column").center();
    click_at(&mut app, sort_sub, 1);
    run_frame(&mut app, vec![]);
    let desc = text_rect(&mut app, "Sort descending").center();
    click_at(&mut app, desc, 1);
    run_frame(&mut app, vec![]);
    assert!(is_sorted_by(&session(&app).project.workbooks[0], 1, true));
    assert_eq!(app.grids[&0].sorted_by(), Some((1, true)));
    assert!(find_text(&mut app, |t| t == IC_SORT_DOWN).is_some());

    command(&mut app, Cmd::Undo).unwrap();
    run_frame(&mut app, vec![]);
    assert!(
        !egui::Popup::is_any_open(&app_ctx(&app)),
        "header menu should be closed after choosing submenu item"
    );

    // Row header right-click -> menu from registry.
    let spark_rect = text_rect(&mut app, "Sparkline");
    let row1_y = texts(&mut app)
        .into_iter()
        .rev()
        .find(|(t, r)| {
            t == "1"
                && r.center().x >= spark_rect.min.x - 10.0
                && r.center().x <= spark_rect.max.x + 30.0
                && r.center().y > spark_rect.max.y
                && r.center().y < spark_rect.max.y + 30.0
        })
        .expect("row header 1")
        .1
        .center()
        .y;
    right_click_at(&mut app, egui::pos2(spark_rect.center().x, row1_y));
    assert!(
        egui::Popup::is_any_open(&app_ctx(&app)),
        "row header context menu did not open"
    );
    assert!(find_text(&mut app, |t| t == "Insert rows or columns").is_some());
    assert!(find_text(&mut app, |t| t == "Copy with headers").is_some());
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);

    // Cell right-click -> "Edit" opens the in-place cell editor.
    let a2 = text_rect(&mut app, "0.05").center();
    right_click_at(&mut app, a2);
    assert!(find_text(&mut app, |t| t == "Set column values…").is_some());
    let edit_btn = text_rect(&mut app, "Edit").center();
    click_at(&mut app, edit_btn, 1);
    run_frame(&mut app, vec![]);
    assert!(app.grids[&0].is_editing());
}

/// Range drag starting in a frozen cell (when vertically scrolled) selects starting from that
/// frozen cell instead of the scrolled cell beneath it.
#[test]
fn range_drag_starting_in_frozen_cell_selects_range() {
    let mut app = sheet_app();
    let a3 = text_rect(&mut app, "0.1").center();
    click_at(&mut app, a3, 1);
    command(&mut app, Cmd::FreezePanes).unwrap();
    assert_eq!(session(&app).project.workbooks[0].view.frozen_rows, 2);

    // Scroll far down so the frozen strip sits over scrolled data rows.
    run_frame(&mut app, vec![egui::Event::PointerMoved(a3)]);
    run_frame(
        &mut app,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -350.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
        }],
    );
    for _ in 0..60 {
        run_frame(&mut app, vec![]);
    }
    let a1_y = text_rect(&mut app, "0").center().y;
    let a2 = text_rect(&mut app, "0.05").center();
    let a1 = egui::pos2(a2.x, a1_y);
    let col_b = header_center(&mut app, "B").x;
    pointer_drag(&mut app, a1, egui::pos2(col_b, a2.y));
    assert_eq!(app.grids[&0].data_blocks(), [(0..2, 0..2)]);
    assert_eq!(app.grids[&0].cursor_data_cell(), Some((1, 1)));

    // Drag from frozen row A1 down into a visible non-frozen row below the freeze border.
    let target_row_cell = texts(&mut app)
        .into_iter()
        .filter(|(t, r)| {
            (r.center().x - a1.x).abs() < 40.0 && r.min.y > a2.y + 80.0 && t.parse::<f64>().is_ok()
        })
        .map(|(_, r)| r.center())
        .next()
        .expect("visible non-frozen cell below frozen rows");
    pointer_drag(&mut app, a1, target_row_cell);
    let blocks = app.grids[&0].data_blocks();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].0, 0..1);
    assert_eq!(blocks[0].1.start, 0, "anchor stayed on frozen cell A1");
    assert!(
        blocks[0].1.end > 5,
        "drag extended past frozen border: {blocks:?}"
    );
}

/// Gesture test for frozen columns: horizontal scroll keeps frozen columns in view, clicks
/// and range drags on them hit the frozen columns rather than the scrolled columns beneath.
#[test]
fn frozen_columns_stay_fixed_and_interactive_when_scrolled_horizontally() {
    let mut app = empty_app();
    let cols = (0..14)
        .map(|k| {
            let name = format!("C{}", k + 1);
            let vals: Vec<f64> = (1..=5).map(|r| (k * 100 + r) as f64).collect();
            let mut meta = novaplot_data::ColumnMeta::named(&name);
            meta.display.width = Some(150.0);
            novaplot_data::Column::from_f64(vals).with_meta(meta)
        })
        .collect();
    let wb = novaplot_session::Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Wide".into(),
        columns: cols,
        metadata: Vec::new(),
        sheet: String::new(),
    };
    session_mut(&mut app).add_workbook(wb);
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    // The workbook takes the wheel once clicked into.
    click_frame(&mut app, Tab::Workbook(0));

    // Select C3 row 1 (col 2, row 0) to freeze columns C1 and C2 (2 frozen columns, 0 frozen rows).
    app.grids.get_mut(&0).unwrap().go_to(2, 0);
    command(&mut app, Cmd::FreezePanes).unwrap();
    assert_eq!(
        (
            session(&app).project.workbooks[0].view.frozen_rows,
            session(&app).project.workbooks[0].view.frozen_columns
        ),
        (0, 2)
    );
    let c1_hdr_before = header_center(&mut app, "C1");
    let c1_cell1_before = find_text(&mut app, |t| t == "1").expect("C1 row 1 cell");

    // Scroll horizontally to the right over the grid.
    run_frame(
        &mut app,
        vec![egui::Event::PointerMoved(c1_cell1_before.center())],
    );
    for _ in 0..4 {
        run_frame(
            &mut app,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(-200.0, 0.0),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            }],
        );
    }
    for _ in 0..40 {
        run_frame(&mut app, vec![]);
    }

    // Later columns scrolled into view, while C1 stayed fixed at the left.
    assert!(
        find_text(&mut app, |t| {
            (8..=14).any(|k| t.starts_with(&format!("C{k} (")))
        })
        .is_some(),
        "scrolled horizontally to later columns"
    );
    let c1_hdr_after = header_center(&mut app, "C1");
    assert!(
        (c1_hdr_after.x - c1_hdr_before.x).abs() < 2.0,
        "frozen header C1 stayed put: {c1_hdr_after:?} vs {c1_hdr_before:?}"
    );

    // Click inside frozen C1 row 1 while scrolled horizontally -> selects col 0 (not column under it).
    let c1_cell2_y = texts(&mut app)
        .into_iter()
        .rev()
        .find(|(t, r)| t == "2" && (r.center().x - c1_cell1_before.center().x).abs() < 40.0)
        .map_or(c1_cell1_before.center().y + 20.0, |(_, r)| r.center().y);
    click_at(&mut app, c1_cell1_before.center(), 1);
    assert_eq!(app.grids[&0].cursor_data_cell(), Some((0, 0)));

    // Drag from the cell interior. Its left selection border moves the selected block.
    let c2_x = header_center(&mut app, "C2").x;
    pointer_drag(
        &mut app,
        c1_cell1_before.center() + egui::vec2(12.0, 0.0),
        egui::pos2(c2_x, c1_cell2_y),
    );
    assert_eq!(app.grids[&0].data_blocks(), [(0..2, 0..2)]);

    // Click frozen header C1 selects whole column 0.
    click_at(&mut app, c1_hdr_after, 1);
    assert_eq!(app.grids[&0].selected_columns(), [0]);

    command(&mut app, Cmd::UnfreezePanes).unwrap();
    assert_eq!(session(&app).project.workbooks[0].view.frozen_columns, 0);
}

/// Sparkline row sits right below `F(x)=`, draws sparklines, shows column summary on hover and
/// stays fixed when rows are frozen.
#[test]
fn sparkline_row_renders_below_headers_shows_tooltip_and_stays_frozen() {
    let mut app = sheet_app();
    let fx = text_rect(&mut app, "F(x)=");
    let spark = text_rect(&mut app, "Sparkline");
    let row1 = find_text(&mut app, |t| t == "1").expect("row 1");
    assert!(
        spark.center().y > fx.center().y && spark.center().y < row1.center().y,
        "sparkline row ({spark:?}) should sit between F(x)= ({fx:?}) and row 1 ({row1:?})"
    );

    // Verify a sparkline polyline is actually painted in column B's sparkline cell.
    let col_b_x = header_center(&mut app, "B").x;
    let out = frame(&mut app, input(vec![]));
    let has_polyline = out.shapes.iter().any(|s| match &s.shape {
        egui::Shape::Path(p) => {
            p.points.len() >= 10
                && p.points
                    .iter()
                    .any(|pt| (pt.y - spark.center().y).abs() < 15.0)
                && p.points.iter().any(|pt| (pt.x - col_b_x).abs() < 80.0)
        }
        _ => false,
    });
    assert!(
        has_polyline,
        "expected decimated sparkline polyline in column B"
    );

    // Hover over column B's sparkline cell to show the column summary tooltip.
    let hover_pos = egui::pos2(col_b_x, spark.center().y);
    frame(
        &mut app,
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            time: Some(10.0),
            events: vec![egui::Event::PointerMoved(hover_pos)],
            ..Default::default()
        },
    );
    frame(
        &mut app,
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            time: Some(10.5),
            events: Vec::new(),
            ..Default::default()
        },
    );
    let out = frame(
        &mut app,
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            time: Some(12.0),
            events: Vec::new(),
            ..Default::default()
        },
    );
    let has_summary = out.shapes.iter().any(|s| match &s.shape {
        egui::Shape::Text(t) => t.galley.text().contains("n = 241"),
        _ => false,
    });
    assert!(
        has_summary,
        "hovering sparkline cell should show column summary"
    );

    // Freeze at A3 and scroll down: Sparkline row stays in view between F(x)= and row 1.
    let a3 = text_rect(&mut app, "0.1").center();
    click_at(&mut app, a3, 1);
    command(&mut app, Cmd::FreezePanes).unwrap();
    run_frame(&mut app, vec![egui::Event::PointerMoved(a3)]);
    run_frame(
        &mut app,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -300.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
        }],
    );
    for _ in 0..40 {
        run_frame(&mut app, vec![]);
    }
    let spark_after = text_rect(&mut app, "Sparkline");
    assert!(
        (spark_after.center().y - spark.center().y).abs() < 6.0,
        "sparkline row stays frozen: {spark_after:?} vs {spark:?}"
    );
}
