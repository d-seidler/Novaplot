//! Scrolling a worksheet right keeps the row-number column (which also names the header rows:
//! Long Name, Units, …) at the left, like scrolling down keeps the header rows at the top. Data
//! columns scroll away unless the sheet freezes them (Freeze panes).

use super::*;
use novaplot_session::sheet_view::FilterKind;

fn wide_sheet(ncols: usize, nrows: usize) -> novaplot_session::Workbook {
    let cols = (0..ncols)
        .map(|k| {
            let name = format!("C{}", k + 1);
            let vals: Vec<f64> = (1..=nrows).map(|r| (k * 100 + r) as f64).collect();
            let mut meta = novaplot_data::ColumnMeta::named(&name);
            meta.display.width = Some(150.0);
            novaplot_data::Column::from_f64(vals).with_meta(meta)
        })
        .collect();
    novaplot_session::Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Wide".into(),
        columns: cols,
        metadata: Vec::new(),
        sheet: String::new(),
    }
}

fn open_sheet(wb: novaplot_session::Workbook) -> NovaplotApp {
    let mut app = empty_app();
    session_mut(&mut app).add_workbook(wb);
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    click_frame(&mut app, Tab::Workbook(0));
    app
}

fn header_rect(app: &mut NovaplotApp, name: &str) -> Option<egui::Rect> {
    let prefix = format!("{name} (");
    find_text(app, |t| t.starts_with(&prefix))
}

fn row_number_rect(app: &mut NovaplotApp, row: &str, max_x: f32) -> Option<egui::Rect> {
    texts(app)
        .into_iter()
        .rev()
        .find(|(t, r)| t == row && r.center().x <= max_x)
        .map(|(_, r)| r)
}

fn scroll_right(app: &mut NovaplotApp, over: egui::Pos2, steps: usize) {
    run_frame(app, vec![egui::Event::PointerMoved(over)]);
    for _ in 0..steps {
        run_frame(
            app,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(-200.0, 0.0),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            }],
        );
    }
    idle(app, 40);
}

/// The x range where row number `row` is drawn left of `max_x`, if it is.
fn row_number_left(app: &mut NovaplotApp, row: &str, max_x: f32) -> Option<egui::Rect> {
    row_number_rect(app, row, max_x)
}

#[test]
fn scrolled_right_keeps_the_row_numbers_and_labels_but_not_the_first_column() {
    let mut app = open_sheet(wide_sheet(14, 5));
    let c1_before = header_rect(&mut app, "C1").expect("C1 header");
    let cell = find_text(&mut app, |t| t == "1").expect("C1 row 1");
    let row1_before = row_number_rect(&mut app, "1", c1_before.min.x).expect("row number 1");
    let units_before = find_text(&mut app, |t| t == "Units").expect("label of the Units row");

    scroll_right(&mut app, cell.center(), 4);

    assert!(
        find_text(&mut app, |t| (8..=14)
            .any(|k| t.starts_with(&format!("C{k} ("))))
        .is_some(),
        "scrolled horizontally to later columns"
    );
    assert!(
        header_rect(&mut app, "C1").is_none(),
        "the first column scrolls away like any other"
    );
    let row1_after =
        row_number_left(&mut app, "1", c1_before.min.x).expect("row number 1 stays in view");
    assert!((row1_after.min.x - row1_before.min.x).abs() <= 5.0);
    let units_after = find_text(&mut app, |t| t == "Units").expect("the Units label stays");
    assert!((units_after.min.x - units_before.min.x).abs() <= 5.0);

    // A click on the kept row number still selects that row.
    click_at(&mut app, row1_after.center(), 1);
    assert_eq!(app.grids[&0].cursor_data_cell().map(|(_, r)| r), Some(0));
}

#[test]
fn header_only_mode_keeps_the_row_numbers_too() {
    let mut app = open_sheet(wide_sheet(14, 5));
    command(&mut app, Cmd::FreezeHeaderRowsOnly).unwrap();
    let c1 = header_rect(&mut app, "C1").expect("C1 header");
    let over = text_rect(&mut app, "101").center();
    scroll_right(&mut app, over, 4);
    assert!(header_rect(&mut app, "C1").is_none());
    assert!(row_number_rect(&mut app, "1", c1.min.x).is_some());
    command(&mut app, Cmd::UnfreezePanes).unwrap();
}

#[test]
fn frozen_columns_of_the_sheet_stay_with_the_row_numbers() {
    let mut app = open_sheet(wide_sheet(14, 5));
    app.grids.get_mut(&0).unwrap().go_to(2, 0);
    command(&mut app, Cmd::FreezePanes).unwrap();
    assert_eq!(session(&app).project.workbooks[0].view.frozen_columns, 2);

    let c1_before = header_rect(&mut app, "C1").expect("C1 header");
    let c2_before = header_rect(&mut app, "C2").expect("C2 header");
    let over = find_text(&mut app, |t| t == "101")
        .expect("C2 row 1")
        .center();
    scroll_right(&mut app, over, 4);

    assert!(
        find_text(&mut app, |t| (8..=14)
            .any(|k| t.starts_with(&format!("C{k} ("))))
        .is_some(),
        "scrolled horizontally to later columns"
    );
    let c1_after = header_rect(&mut app, "C1").expect("C1 kept");
    let c2_after = header_rect(&mut app, "C2").expect("C2 kept");
    assert!((c1_after.min.x - c1_before.min.x).abs() < 4.0);
    assert!((c2_after.min.x - c2_before.min.x).abs() < 4.0);
    assert!(row_number_rect(&mut app, "1", c1_after.min.x).is_some());
}

#[test]
fn edge_cases_zero_one_filtered_and_zoomed_sheets() {
    // 0 columns: opens and draws cleanly.
    let mut app_zero = open_sheet(wide_sheet(0, 0));
    assert!(find_text(&mut app_zero, |t| t.contains("no columns")).is_some());

    // 1 very wide column scrolled right: the row numbers stay in view.
    let mut wb1 = wide_sheet(1, 3);
    wb1.columns[0].meta.display.width = Some(1800.0);
    let mut app_one = open_sheet(wb1);
    let c1 = header_rect(&mut app_one, "C1").expect("C1 header");
    scroll_right(
        &mut app_one,
        egui::pos2(c1.min.x + 20.0, c1.max.y + 80.0),
        3,
    );
    assert!(row_number_rect(&mut app_one, "1", c1.min.x).is_some());

    // Filtered sheet: the kept row numbers are those shown (2 and 4).
    let mut wb_filt = wide_sheet(14, 4);
    wb_filt.columns[1] = novaplot_data::Column::from_f64(vec![0.0, 1.0, 0.0, 1.0]).with_meta(
        novaplot_data::ColumnMeta {
            short_name: "C2".into(),
            display: novaplot_data::ColumnDisplay {
                width: Some(150.0),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    let mut app_filt = open_sheet(wb_filt);
    let cond = FilterKind::Range.condition("1", "").unwrap();
    session_mut(&mut app_filt)
        .set_column_filter(0, "C2", Some(cond))
        .unwrap();
    run_frame(&mut app_filt, vec![]);
    let c1 = header_rect(&mut app_filt, "C1").expect("C1 header");
    scroll_right(&mut app_filt, c1.center() + egui::vec2(0.0, 100.0), 4);
    assert!(header_rect(&mut app_filt, "C1").is_none());
    assert!(row_number_rect(&mut app_filt, "2", c1.min.x).is_some());
    assert!(row_number_rect(&mut app_filt, "4", c1.min.x).is_some());
    assert!(row_number_rect(&mut app_filt, "1", c1.min.x).is_none());

    // Zoomed sheet: row number 1 stays in view.
    let mut app_zoom = open_sheet(wide_sheet(14, 5));
    command(&mut app_zoom, Cmd::ZoomIn).unwrap();
    command(&mut app_zoom, Cmd::ZoomIn).unwrap();
    run_frame(&mut app_zoom, vec![]);
    let c1 = header_rect(&mut app_zoom, "C1").expect("C1 header");
    scroll_right(&mut app_zoom, c1.center() + egui::vec2(0.0, 100.0), 4);
    assert!(header_rect(&mut app_zoom, "C1").is_none());
    assert!(row_number_rect(&mut app_zoom, "1", c1.min.x).is_some());
}
