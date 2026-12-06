//! Tests of the worksheet grid.

use super::*;
use novaplot_data::{Column, ColumnMeta};

fn book() -> Workbook {
    Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "B".into(),
        columns: vec![
            Column::from_f64(vec![1.0, 2.0, 3.0]).with_meta(ColumnMeta::named("A")),
            Column::from_f64(vec![10.0, 20.0, 30.0]).with_meta(ColumnMeta::named("B")),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    }
}

/// Runs one headless frame with `events` and returns what the grid reported.
fn frame(
    ctx: &egui::Context,
    wb: &Workbook,
    state: &mut GridState,
    events: Vec<Event>,
) -> Vec<GridEvent> {
    let mut out = Vec::new();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 600.0),
        )),
        events,
        ..Default::default()
    };
    let mut full = ctx.run_ui(input, |ui| {
        out = show(ui, 0, wb, state);
    });
    full.textures_delta.clear();
    out
}

#[test]
#[ignore = "benchmark"]
fn perf_worksheet_scroll_1m_rows() {
    let project = crate::perf::big_project(1_000_000);
    let wb = &project.workbooks[0];
    let ctx = egui::Context::default();
    let mut state = GridState::default();
    let mut t = 0.0;
    let mut step = |state: &mut GridState, scroll: Option<usize>| {
        state.scroll_to = scroll;
        t += 1.0;
        let mut full = ctx.run_ui(crate::perf::input(egui::vec2(1200.0, 800.0), t), |ui| {
            show(ui, 0, wb, state);
        });
        full.textures_delta.clear();
    };
    step(&mut state, Some(500_000));
    crate::perf::bench("worksheet 1M: scroll step at row 500,000", 20, |i| {
        step(&mut state, Some(500_000 + 3 * (i % 100)));
    });
    crate::perf::bench("worksheet 1M: idle frame", 20, |_| step(&mut state, None));
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn focused(wb: &Workbook) -> (egui::Context, GridState) {
    let ctx = egui::Context::default();
    let mut state = GridState {
        want_focus: true,
        ..Default::default()
    };
    frame(&ctx, wb, &mut state, vec![]);
    frame(&ctx, wb, &mut state, vec![]);
    (ctx, state)
}

fn button(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// QOL-65: dragging the fill handle down continues the selected cells.
#[test]
fn dragging_the_fill_handle_continues_the_selection() {
    let wb = book();
    let (ctx, mut st) = focused(&wb);
    st.select_block(0..1, 0..2);
    frame(&ctx, &wb, &mut st, vec![]);
    let h = st.fill_handle.expect("fill handle drawn").center();
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(h)]);
    frame(&ctx, &wb, &mut st, vec![button(h, true)]);
    let to = h + egui::vec2(0.0, 12.0);
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(to)]);
    assert!(st.fill_drag.is_some(), "drag started");
    let ev = frame(&ctx, &wb, &mut st, vec![button(to, false)]);
    assert_eq!(
        ev,
        vec![GridEvent::FillSeries {
            cols: 0..1,
            rows: 0..2,
            to: FillTo::Down(3)
        }]
    );
    // The filled cell joins the selection.
    assert_eq!(st.data_block(), Some((0..1, 0..3)));
    // Right: from A into B.
    assert_eq!(
        fill_target(
            &(0..1, 0..2),
            Cell {
                row: LABELS,
                col: 1
            }
        ),
        Some((1..2, 0..2))
    );
    assert_eq!(
        fill_target(
            &(0..1, 0..2),
            Cell {
                row: LABELS,
                col: 0
            }
        ),
        None
    );
}

/// QOL-76: dragging the border of the selected block still carries the cells (it does not
/// start a range selection), dragging inside a cell selects a range.
#[test]
fn dragging_the_selection_border_moves_the_cells() {
    let wb = book();
    let (ctx, mut st) = focused(&wb);
    st.select_block(0..1, 0..2);
    frame(&ctx, &wb, &mut st, vec![]);
    // The bottom edge of A2, left of the fill handle.
    let corner = st.fill_handle.expect("fill handle drawn").center() + egui::vec2(3.0, 3.0);
    let edge = corner - egui::vec2(30.0, 2.0);
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(edge)]);
    frame(&ctx, &wb, &mut st, vec![button(edge, true)]);
    let to = edge + egui::vec2(0.0, 30.0);
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(to)]);
    frame(&ctx, &wb, &mut st, vec![]);
    assert!(egui::DragAndDrop::has_payload_of_type::<Payload>(&ctx));
    assert!(!st.range_drag);
    assert_eq!(st.data_block(), Some((0..1, 0..2)), "selection unchanged");
    frame(&ctx, &wb, &mut st, vec![button(to, false)]);
    frame(&ctx, &wb, &mut st, vec![]);

    // Inside a cell (above the edge): a range from the pressed cell.
    let inside = corner - egui::vec2(30.0, 10.0);
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(inside)]);
    frame(&ctx, &wb, &mut st, vec![button(inside, true)]);
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(to)]);
    assert!(st.range_drag);
    frame(&ctx, &wb, &mut st, vec![button(to, false)]);
    assert!(!st.range_drag);
    assert_eq!(st.anchor.row, LABELS + 1, "anchor = pressed cell A2");
    assert!(st.cursor.row > LABELS + 1);
}

/// QOL-78: the zoom keeps between its limits and scales the remembered column widths.
#[test]
fn zoom_steps_scale_the_column_widths() {
    let mut st = GridState {
        widths: vec![100.0, 0.0],
        ..Default::default()
    };
    st.zoom_step(Some(true));
    assert!((st.zoom() - 1.1).abs() < 1e-6);
    assert!((st.widths[0] - 110.0).abs() < 1e-3 && st.widths[1] == 0.0);
    assert!(st.reset_widths);
    for _ in 0..50 {
        st.zoom_step(Some(true));
    }
    assert_eq!(st.zoom(), 3.0);
    for _ in 0..50 {
        st.zoom_step(Some(false));
    }
    assert_eq!(st.zoom(), 0.5);
    st.zoom_step(None);
    assert_eq!(st.zoom(), 1.0);
    assert!((st.widths[0] - 100.0).abs() < 1e-2);
}

/// QOL-65: Ctrl/⌘+D copies the first selected row into the rows below.
#[test]
fn fill_down_copies_the_first_row() {
    let wb = book();
    let mut st = GridState::default();
    st.select_block(0..2, 0..3);
    assert_eq!(
        st.command_event(Cmd::FillDown, &wb),
        Ok(Some(GridEvent::FillSeries {
            cols: 0..2,
            rows: 0..1,
            to: FillTo::Down(3)
        }))
    );
    st.select_block(0..1, 2..3);
    assert_eq!(
        st.command_event(Cmd::FillDown, &wb),
        Ok(Some(GridEvent::FillSeries {
            cols: 0..1,
            rows: 1..2,
            to: FillTo::Down(3)
        }))
    );
}

/// QOL-66: `=…` typed into an empty column sets its formula; in a column with data it
/// asks first.
#[test]
fn typing_equals_sets_the_column_formula() {
    let mut wb = book();
    wb.columns
        .push(Column::from_f64(vec![f64::NAN; 3]).with_meta(ColumnMeta::named("C")));
    let (ctx, mut st) = focused(&wb);
    let type_in = |st: &mut GridState, col, row, a: &str, b: &str| {
        st.go_to(col, row);
        frame(&ctx, &wb, st, vec![Event::Text(a.into())]);
        frame(&ctx, &wb, st, vec![Event::Text(b.into())]);
        frame(&ctx, &wb, st, vec![key(Key::Enter, Modifiers::NONE)])
    };
    let ev = type_in(&mut st, 2, 1, "=A", "*2");
    assert_eq!(
        ev,
        vec![GridEvent::SetFormula {
            column: 2,
            formula: "A*2".into()
        }]
    );
    let ev = type_in(&mut st, 1, 2, "=A", "+1");
    assert!(ev.is_empty(), "{ev:?}");
    assert_eq!(
        st.notice,
        Some(Notice::ConfirmFormula {
            column: 1,
            name: "B".into(),
            formula: "A+1".into()
        })
    );
    // The first cell of a column with data sets it at once.
    let ev = type_in(&mut st, 1, 0, "=A", "+1");
    assert_eq!(
        ev,
        vec![GridEvent::SetFormula {
            column: 1,
            formula: "A+1".into()
        }]
    );
    st.formula_failed("Unknown column Q.");
    assert_eq!(
        st.notice,
        Some(Notice::FormulaError("Unknown column Q.".into()))
    );
}

/// QOL-67: double-clicking the border between two headers fits the left column.
#[test]
fn double_click_on_header_border_fits_the_column() {
    let mut wb = book();
    wb.columns[0].meta.long_name = "A rather long long name for this column".into();
    let (ctx, mut st) = focused(&wb);
    let w0 = st.widths[0];
    let p = st.borders[0];
    let ev = frame(
        &ctx,
        &wb,
        &mut st,
        vec![
            Event::PointerMoved(p),
            button(p, true),
            button(p, false),
            button(p, true),
            button(p, false),
        ],
    );
    assert!(st.editing.is_none(), "no rename");
    // QOL-32: the fitted width is stored with the column.
    assert!(
        matches!(
            ev.as_slice(),
            [GridEvent::Display(display::DisplayEvent::Width {
                col: 0,
                ..
            })]
        ),
        "{ev:?}"
    );
    frame(&ctx, &wb, &mut st, vec![]);
    frame(&ctx, &wb, &mut st, vec![]);
    assert!(st.widths[0] > w0 + 60.0, "{w0} → {}", st.widths[0]);
    // Column B keeps its width.
    assert!((st.widths[1] - 110.0).abs() < 2.0, "{}", st.widths[1]);
}

#[test]
fn column_width_drags_only_in_header_and_respects_min_width() {
    let wb = book();
    let (ctx, mut st) = focused(&wb);
    let border = st.borders[0];

    // Dragging at the same x in a body row does not resize the column.
    let body_p = egui::pos2(border.x, border.y + 80.0);
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(body_p)]);
    frame(&ctx, &wb, &mut st, vec![button(body_p, true)]);
    let body_to = body_p + egui::vec2(40.0, 0.0);
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(body_to)]);
    let ev = frame(&ctx, &wb, &mut st, vec![button(body_to, false)]);
    assert!(ev.is_empty(), "body drag should not emit Width: {ev:?}");
    assert!((st.widths[0] - 110.0).abs() < 1.0, "{}", st.widths[0]);

    // Dragging the header border below 50 pt clamps to 50 pt * zoom.
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(border)]);
    frame(&ctx, &wb, &mut st, vec![button(border, true)]);
    let narrow_to = border - egui::vec2(90.0, 0.0);
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(narrow_to)]);
    frame(&ctx, &wb, &mut st, vec![]);
    let ev = frame(&ctx, &wb, &mut st, vec![button(narrow_to, false)]);
    assert_eq!(
        ev,
        vec![GridEvent::Display(display::DisplayEvent::Width {
            col: 0,
            width: 50.0,
        })]
    );
    assert!((st.widths[0] - 50.0).abs() < 1.0, "{}", st.widths[0]);

    // With zoom != 1.0, dragging stores unzoomed width and keeps min 50 pt * zoom.
    st.set_zoom(2.0);
    frame(&ctx, &wb, &mut st, vec![]);
    let border = st.borders[0];
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(border)]);
    frame(&ctx, &wb, &mut st, vec![button(border, true)]);
    let wide_to = border + egui::vec2(40.0, 0.0);
    frame(&ctx, &wb, &mut st, vec![Event::PointerMoved(wide_to)]);
    frame(&ctx, &wb, &mut st, vec![]);
    let ev = frame(&ctx, &wb, &mut st, vec![button(wide_to, false)]);
    assert_eq!(
        ev,
        vec![GridEvent::Display(display::DisplayEvent::Width {
            col: 0,
            width: 70.0,
        })]
    );
    assert!((st.widths[0] - 140.0).abs() < 1.0, "{}", st.widths[0]);
}

#[test]
fn selecting_many_whole_columns_stays_fast() {
    let n = 50_000;
    let columns = (0..8)
        .map(|c| {
            Column::from_f64((0..n).map(|i| (i * c) as f64).collect::<Vec<_>>())
                .with_meta(ColumnMeta::named(format!("C{c}")))
        })
        .collect();
    let wb = Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Big".into(),
        columns,
        metadata: Vec::new(),
        sheet: String::new(),
    };
    let (ctx, mut st) = focused(&wb);
    st.anchor = Cell { row: 0, col: 0 };
    st.cursor = Cell {
        row: LABELS + n - 1,
        col: 7,
    };
    st.extra.push((
        Cell { row: 0, col: 2 },
        Cell {
            row: LABELS + n - 1,
            col: 3,
        },
    ));
    let t = std::time::Instant::now();
    for _ in 0..3 {
        frame(&ctx, &wb, &mut st, vec![]);
    }
    assert_eq!(st.selected_count(), (LABELS + n) * 8);
    // Debug build, three frames: was minutes with the quadratic de-duplication.
    assert!(t.elapsed().as_secs_f64() < 30.0, "{:?}", t.elapsed());
}

#[test]
fn type_enter_commits_and_moves_down() {
    let wb = book();
    let (ctx, mut st) = focused(&wb);
    assert_eq!(
        st.cursor,
        Cell {
            row: LABELS,
            col: 0
        }
    );
    frame(&ctx, &wb, &mut st, vec![Event::Text("4".into())]);
    assert!(st.editing.is_some());
    frame(&ctx, &wb, &mut st, vec![Event::Text("2".into())]);
    let ev = frame(&ctx, &wb, &mut st, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(
        ev,
        vec![GridEvent::Edit(vec![CellEdit {
            column: 0,
            row: 0,
            text: "42".into()
        }])]
    );
    assert_eq!(
        st.cursor,
        Cell {
            row: LABELS + 1,
            col: 0
        }
    );
    assert!(st.editing.is_none());
    // Focus is back on the grid: arrows navigate again.
    frame(&ctx, &wb, &mut st, vec![]);
    frame(
        &ctx,
        &wb,
        &mut st,
        vec![key(Key::ArrowRight, Modifiers::NONE)],
    );
    assert_eq!(
        st.cursor,
        Cell {
            row: LABELS + 1,
            col: 1
        }
    );
}

#[test]
fn escape_cancels_and_f2_keeps_value() {
    let wb = book();
    let (ctx, mut st) = focused(&wb);
    frame(&ctx, &wb, &mut st, vec![key(Key::F2, Modifiers::NONE)]);
    assert_eq!(st.editing.as_ref().map(|e| e.text.as_str()), Some("1"));
    frame(&ctx, &wb, &mut st, vec![]);
    let ev = frame(&ctx, &wb, &mut st, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(ev.is_empty() && st.editing.is_none());
}

#[test]
fn navigation_selection_and_clear() {
    let wb = book();
    let (ctx, mut st) = focused(&wb);
    frame(
        &ctx,
        &wb,
        &mut st,
        vec![
            key(Key::ArrowDown, Modifiers::SHIFT),
            key(Key::ArrowRight, Modifiers::SHIFT),
        ],
    );
    assert_eq!(st.selected_cells().len(), 4);
    let ev = frame(&ctx, &wb, &mut st, vec![key(Key::Delete, Modifiers::NONE)]);
    let GridEvent::Edit(edits) = &ev[0] else {
        panic!("{ev:?}")
    };
    assert_eq!(edits.len(), 4);
    assert!(edits.iter().all(|e| e.text.is_empty()));
    // Up from the first data row reaches the label rows; typing there edits the label.
    frame(
        &ctx,
        &wb,
        &mut st,
        vec![
            key(Key::ArrowUp, Modifiers::COMMAND),
            key(Key::ArrowUp, Modifiers::NONE),
        ],
    );
    assert_eq!(st.cursor.label(), Some(LabelRow::Formula));
    frame(&ctx, &wb, &mut st, vec![Event::Text("B".into())]);
    frame(&ctx, &wb, &mut st, vec![Event::Text("*2".into())]);
    let ev = frame(&ctx, &wb, &mut st, vec![key(Key::Tab, Modifiers::NONE)]);
    // The cursor was in column B (index 1, the last column), so Tab stays there.
    assert_eq!(
        ev,
        vec![GridEvent::Label {
            column: 1,
            row: LabelRow::Formula,
            text: "B*2".into()
        }]
    );
    assert_eq!(
        st.cursor,
        Cell {
            row: LabelRow::ROWS.len() - 1,
            col: 1
        }
    );
    // Ctrl/⌘+A selects all data.
    frame(&ctx, &wb, &mut st, vec![key(Key::A, Modifiers::COMMAND)]);
    assert_eq!(st.selected_cells().len(), 6);
}

#[test]
fn copy_cut_paste_events() {
    let wb = book();
    let (ctx, mut st) = focused(&wb);
    frame(
        &ctx,
        &wb,
        &mut st,
        vec![
            key(Key::ArrowRight, Modifiers::SHIFT),
            key(Key::ArrowDown, Modifiers::SHIFT),
        ],
    );
    let ev = frame(&ctx, &wb, &mut st, vec![Event::Copy]);
    assert_eq!(
        ev,
        vec![GridEvent::Copy {
            rows: vec![vec!["1".into(), "10".into()], vec!["2".into(), "20".into()]]
        }]
    );
    let ev = frame(&ctx, &wb, &mut st, vec![Event::Cut]);
    assert!(
        matches!(&ev[..], [GridEvent::Copy { .. }, GridEvent::Edit(e)] if e.len() == 4),
        "{ev:?}"
    );
    let ev = frame(&ctx, &wb, &mut st, vec![Event::Paste("x".into())]);
    assert_eq!(
        ev,
        vec![GridEvent::Paste {
            col: 0,
            row: PasteRow::Data(0),
            fill: Some(vec![(0, 0), (1, 0), (0, 1), (1, 1)]),
            values_only: false,
        }]
    );
    // Single cell in a header row (column B, where the cursor is): paste starts there, no fill.
    frame(
        &ctx,
        &wb,
        &mut st,
        vec![
            key(Key::ArrowUp, Modifiers::COMMAND),
            key(Key::ArrowUp, Modifiers::NONE),
        ],
    );
    let ev = frame(&ctx, &wb, &mut st, vec![Event::Paste("x".into())]);
    assert_eq!(
        ev,
        vec![GridEvent::Paste {
            col: 1,
            row: PasteRow::Label(LABELS - 1),
            fill: None,
            values_only: false,
        }]
    );
    assert!(matches!(
        st.paste_values_only(&wb),
        GridEvent::Paste {
            values_only: true,
            ..
        }
    ));
}

/// Regression: when several characters arrived in one frame, only the first one started
/// the edit and the rest were lost.
#[test]
fn text_typed_within_one_frame_is_kept() {
    let wb = book();
    let (ctx, mut st) = focused(&wb);
    frame(
        &ctx,
        &wb,
        &mut st,
        vec![Event::Text("4".into()), Event::Text("2".into())],
    );
    assert_eq!(st.editing.as_ref().map(|e| e.text.as_str()), Some("42"));
    frame(&ctx, &wb, &mut st, vec![]);
    let ev = frame(&ctx, &wb, &mut st, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(
        ev,
        vec![GridEvent::Edit(vec![CellEdit {
            column: 0,
            row: 0,
            text: "42".into()
        }])]
    );
}

/// Regression: Delete on a block spanning header rows and data gave one event (and one
/// undo step) per header cell.
#[test]
fn clearing_header_rows_and_data_is_one_event() {
    let mut wb = book();
    wb.columns[0].meta.long_name = "Time".into();
    wb.columns[1].meta.long_name = "Signal".into();
    wb.columns[1].meta.units = "V".into();
    let (ctx, mut st) = focused(&wb);
    st.anchor = Cell { row: 0, col: 0 };
    st.cursor = Cell {
        row: LABELS,
        col: 1,
    };
    let ev = frame(&ctx, &wb, &mut st, vec![key(Key::Delete, Modifiers::NONE)]);
    let [GridEvent::Clear { edits, labels }] = &ev[..] else {
        panic!("{ev:?}")
    };
    assert_eq!(edits.len(), 2);
    assert_eq!(
        labels,
        &[
            (0, LabelRow::LongName),
            (1, LabelRow::LongName),
            (1, LabelRow::Units)
        ]
    );
    // Through the session: one undo step restores everything.
    let mut s = novaplot_session::Session::new(novaplot_session::Project::empty());
    s.add_workbook(wb.clone());
    s.clear_cells(0, edits, labels).unwrap();
    let w = &s.project.workbooks[0];
    assert!(w.columns[1].meta.long_name.is_empty() && w.columns[1].meta.units.is_empty());
    assert!(w.columns[0].is_missing(0) && w.columns[1].is_missing(0));
    s.execute("edit.undo").unwrap();
    // The sheet got its id when it was added; everything else is as before.
    let back = &s.project.workbooks[0];
    assert!(!back.doc.id.is_unset());
    assert!(back.columns == wb.columns && back.metadata == wb.metadata);
}

#[test]
fn copy_with_headers_puts_header_rows_above_the_selected_data() {
    let mut wb = book();
    wb.columns[0].meta.long_name = "Time".into();
    wb.columns[0].meta.units = "s".into();
    wb.columns[1].meta.long_name = "Signal".into();
    let (ctx, mut st) = focused(&wb);
    // Rows 2–3 of both columns.
    frame(
        &ctx,
        &wb,
        &mut st,
        vec![
            key(Key::ArrowDown, Modifiers::NONE),
            key(Key::ArrowDown, Modifiers::SHIFT),
            key(Key::ArrowRight, Modifiers::SHIFT),
        ],
    );
    let ev = st.copy_with_headers(&wb, &LabelRow::COPY_DEFAULT);
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(
        ev,
        GridEvent::CopyWithHeaders {
            rows: vec![
                s(&["Time", "Signal"]),
                s(&["s", ""]),
                s(&["2", "20"]),
                s(&["3", "30"])
            ],
            headers: LabelRow::COPY_DEFAULT.to_vec(),
        }
    );
    // A whole column (selected from its long name down) copies its header rows once.
    st.anchor = Cell { row: 0, col: 0 };
    st.cursor = Cell {
        row: LABELS + 2,
        col: 0,
    };
    let GridEvent::CopyWithHeaders { rows, .. } =
        st.copy_with_headers(&wb, &[LabelRow::ShortName, LabelRow::LongName])
    else {
        unreachable!()
    };
    assert_eq!(
        rows,
        [s(&["A"]), s(&["Time"]), s(&["1"]), s(&["2"]), s(&["3"])]
    );
}

#[test]
fn header_and_row_highlighting() {
    let wb = book();
    let (ctx, mut st) = focused(&wb);
    // One cell: its column header and row number are partly highlighted.
    assert_eq!(
        st.header_look(0, 3),
        HeaderLook {
            selected: false,
            partly: true
        }
    );
    assert_eq!(st.header_look(1, 3), HeaderLook::default());
    assert!(st.row_look(LABELS, 2).partly);
    assert_eq!(st.row_look(LABELS + 1, 2), HeaderLook::default());
    // Whole column B: strong; Ctrl/⌘+A: every column strong, rows strong too.
    st.anchor = Cell {
        row: LABELS,
        col: 1,
    };
    st.cursor = Cell {
        row: LABELS + 2,
        col: 1,
    };
    assert!(st.header_look(1, 3).selected);
    assert_eq!(st.header_look(0, 3), HeaderLook::default());
    frame(&ctx, &wb, &mut st, vec![key(Key::A, Modifiers::COMMAND)]);
    assert!(st.header_look(0, 3).selected && st.header_look(1, 3).selected);
    assert!(st.row_look(LABELS + 1, 2).selected);
    // After deleting a column, a selection that pointed past the end is clamped.
    let mut small = book();
    small.columns.pop();
    st.extra.push((
        Cell {
            row: LABELS,
            col: 1,
        },
        Cell {
            row: LABELS,
            col: 1,
        },
    ));
    frame(&ctx, &small, &mut st, vec![]);
    assert!(st.selected_columns().iter().all(|&c| c == 0));
}

/// The plot markers follow the columns by name: after moving columns, on another sheet
/// (none), and for the selected plot.
#[test]
fn plot_markers_follow_columns() {
    use novaplot_session::{Project, Session};
    let mut s = Session::new(Project::empty());
    let mut wb = book();
    wb.columns
        .push(Column::from_f64(vec![5.0, 6.0, 7.0]).with_meta(ColumnMeta::named("C")));
    s.add_workbook(wb);
    let g = s.plot_columns(0, None, &[1, 2], PlotKind::Line).unwrap();
    let graph = &s.project.graphs[g];
    let colors: Vec<Color32> = graph.layers[0]
        .plots
        .iter()
        .map(|p| crate::graph_view::c32(p.main_color()).to_opaque())
        .collect();
    let m = plot_markers(Some(graph), &[(0, 1)], &s.project.workbooks[0]);
    assert!(m[0].x && m[0].colors.is_empty() && m[0].selected);
    assert_eq!(m[1].colors, [colors[0]]);
    assert!(!m[1].selected && !m[1].x);
    assert_eq!(m[2].colors, [colors[1]]);
    assert!(m[2].selected);
    // Move C to the front: its marker moves with it.
    s.move_columns(0, &[2], 0).unwrap();
    let m = plot_markers(Some(&s.project.graphs[g]), &[], &s.project.workbooks[0]);
    assert_eq!(m[0].colors, [colors[1]]);
    assert!(m[1].x && !m[1].selected);
    // Another sheet with the same column names but another name has no markers.
    let mut other = book();
    other.name = "Other".into();
    let m = plot_markers(Some(&s.project.graphs[g]), &[], &other);
    assert!(m.iter().all(|m| !m.is_used()));
    // Several selected plots mark all their columns.
    let m = plot_markers(
        Some(&s.project.graphs[g]),
        &[(0, 0), (0, 1)],
        &s.project.workbooks[0],
    );
    assert!(m.iter().all(|m| m.selected));
    assert!(plot_markers(None, &[], &other).iter().all(|m| !m.is_used()));
}

/// Regression: text typed into a cell was neither committed nor dropped when the sheet was
/// hidden (other tab or sheet) – it waited in the editor and was applied whenever the
/// sheet came back, possibly to a changed sheet.
#[test]
fn edit_left_open_in_a_hidden_sheet_is_committed() {
    let wb = book();
    let (ctx, mut st) = focused(&wb);
    frame(&ctx, &wb, &mut st, vec![Event::Text("7".into())]);
    assert!(st.is_editing());
    assert!(!st.edit_left_open(ctx.cumulative_frame_nr() - 1));
    // A frame in which the sheet is not shown.
    let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
    assert!(st.edit_left_open(ctx.cumulative_frame_nr() - 1));
    assert_eq!(
        st.finish_edit(&wb),
        vec![GridEvent::Edit(vec![CellEdit {
            column: 0,
            row: 0,
            text: "7".into()
        }])]
    );
    assert!(!st.is_editing());
}

/// Regression: a block selected in a sheet that was never shown (after moving columns or
/// column math) was reset to A1 by the sheet's first frame.
#[test]
fn block_selected_before_the_first_frame_is_kept() {
    let wb = book();
    let ctx = egui::Context::default();
    let mut st = GridState::default();
    st.select_block(1..2, 1..3);
    frame(&ctx, &wb, &mut st, vec![]);
    assert_eq!(st.data_blocks(), vec![(1..2, 1..3)]);
}

#[test]
fn dates_are_shown_and_edited_as_iso_8601() {
    let v = Value::DateTime(1_714_564_800_000_000_000);
    assert_eq!(cell_text(&v), "2024-05-01 12:00:00");
    assert_eq!(edit_text(&v), "2024-05-01 12:00:00");
}

/// Regression: right-click "Plot" on a selected row (or a cell in it) plotted every
/// column of the sheet, because the row's rectangle touches all columns.
#[test]
fn plotting_from_a_row_selection_plots_one_column() {
    let mut st = GridState::default();
    // A whole data row of a 4-column, 10-row sheet.
    st.select_block(0..4, 3..4);
    assert_eq!(st.selected_columns(), [0, 1, 2, 3]);
    assert!(st.column_selection(4, 10).is_empty());
    assert_eq!(st.plot_columns(2, 4, 10), [2]);
    // Selected columns (whole or a cell block within them) are plotted together.
    st.select_block(1..3, 0..10);
    assert_eq!(st.plot_columns(2, 4, 10), [1, 2]);
    assert_eq!(st.plot_columns(3, 4, 10), [3], "outside the selection");
    st.select_block(1..3, 2..5);
    assert_eq!(st.plot_columns(1, 4, 10), [1, 2]);
    // All columns selected entirely: the whole sheet was asked for.
    st.select_block(0..4, 0..10);
    assert_eq!(st.plot_columns(0, 4, 10), [0, 1, 2, 3]);
}

/// The right-click path: "Plot ▸ Line" on a column header plots exactly the selected
/// columns (or the clicked one), never every column of the sheet.
#[test]
fn right_click_plot_plots_only_the_selected_columns() {
    use novaplot_session::{Project, Session};
    let mut s = Session::new(Project::demo());
    let (ncols, rows) = (4, s.project.workbooks[0].rows());
    let plotted = |s: &mut Session, st: &GridState, clicked: usize| -> Vec<String> {
        let ev = GridEvent::PlotColumns {
            cols: st.plot_columns(clicked, ncols, rows),
            kind: PlotKind::Line,
        };
        let (sels, req) = plot_request(0, &ev).unwrap();
        let placed = s.plot_selection(&sels, &req).unwrap();
        s.project.graphs[placed.graph]
            .layers
            .iter()
            .flat_map(|l| &l.plots)
            .map(|p| format!("{} vs {}", p.y_column, p.x_column))
            .collect()
    };
    let mut st = GridState::default();
    // Whole columns B and C selected; right-click on C.
    st.select_block(1..3, 0..rows);
    assert_eq!(plotted(&mut s, &st, 2), ["B vs A", "C vs A"]);
    // Right-click on D outside the selection: D only.
    assert_eq!(plotted(&mut s, &st, 3), ["D vs A"]);
    // A selected data row is no column selection: the clicked column only.
    st.select_block(0..4, 5..6);
    assert_eq!(plotted(&mut s, &st, 1), ["B vs A"]);
    // Nothing selected: the clicked column.
    let st = GridState::default();
    assert_eq!(plotted(&mut s, &st, 2), ["C vs A"]);
    // Double-Y from the menu: exactly the selected columns, on two layers.
    let mut st = GridState::default();
    st.select_block(2..4, 0..rows);
    let ev = GridEvent::PlotDoubleY(st.plot_columns(3, ncols, rows));
    let (sels, req) = plot_request(0, &ev).unwrap();
    let placed = s.plot_selection(&sels, &req).unwrap();
    assert_eq!(placed.plots, [(0, 0), (1, 0)]);
}

#[test]
fn designation_tooltips() {
    let wb = novaplot_session::Project::demo().workbooks.remove(0);
    let des = wb.designations();
    assert_eq!(des[0].label(), "X1");
    assert_eq!(des[2].label(), "Y1");
    assert_eq!(
        designation_text(&wb, &des, 2),
        "Y1, belongs to X column A (X1)"
    );
}

#[test]
fn drag_sources_follow_the_selection() {
    let mut st = GridState::default();
    st.select_block(1..3, 0..3);
    assert_eq!(
        st.whole_columns(3),
        [1, 2],
        "header selection drags whole columns"
    );
    assert_eq!(st.data_block(), Some((1..3, 0..3)));
    st.select_block(0..1, 1..2);
    assert!(
        st.whole_columns(3).is_empty(),
        "a cell range is not a column"
    );
    assert_eq!(st.data_block(), Some((0..1, 1..2)));
    st.cursor.row = 0; // a label row: no cell block to drag
    assert_eq!(st.data_block(), None);
}

#[test]
fn selection_statistics() {
    let mut a = Column::from_f64(vec![1.0, f64::NAN, 3.0, 4.0]).with_meta(ColumnMeta::named("A"));
    a.set_masked(3, true).unwrap();
    let wb = Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "S".into(),
        columns: vec![
            a,
            Column::from_text(["a", "b", "c", "d"]).with_meta(ColumnMeta::named("T")),
            Column::from_f64(vec![10.0, 20.0, 30.0, 40.0]).with_meta(ColumnMeta::named("C")),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    };
    // A1:T4 (1, NaN, 3, masked 4, four texts), A3 again (counted once), C1:C2, and rows
    // past the end (ignored). Counted: 1, 3, 10, 20.
    let s = selection_stats(
        &wb,
        &[(0..2, 0..4), (0..1, 2..3), (2..3, 0..2), (2..3, 9..20)],
    );
    assert_eq!((s.count, s.text, s.masked), (4, 4, 1));
    assert_eq!((s.sum, s.mean, s.min, s.max), (34.0, 8.5, 1.0, 20.0));
    // Deviations from 8.5: −7.5, −5.5, 1.5, 11.5 → squares sum to 221; SD = √(221/3).
    assert!((s.sd - (221.0f64 / 3.0).sqrt()).abs() < 1e-12);
    // √(221/3) = 8.5829288…, shown with six significant digits.
    assert_eq!(
        s.text(),
        "Count 4  Sum 34  Mean 8.5  SD 8.58293  Min 1  Max 20  · 4 text  · 1 masked"
    );
    // One value: no SD. Text only: count 0.
    let one = selection_stats(&wb, &[(2..3, 0..1)]);
    assert_eq!((one.count, one.mean), (1, 10.0));
    assert!(one.sd.is_nan());
    assert_eq!(
        selection_stats(&wb, &[(1..2, 0..4)]).text(),
        "Count 0  · 4 text"
    );
}

#[test]
fn selecting_a_range_shows_statistics() {
    let wb = book();
    let (ctx, mut st) = focused(&wb);
    assert_eq!(
        st.stats_text(&wb, 0).as_deref(),
        Some("A1: 1"),
        "one cell: its full value (QOL-30)"
    );
    frame(
        &ctx,
        &wb,
        &mut st,
        vec![
            key(Key::ArrowDown, Modifiers::SHIFT),
            key(Key::ArrowDown, Modifiers::SHIFT),
        ],
    );
    assert_eq!(
        st.stats_text(&wb, 0).as_deref(),
        Some("Count 3  Sum 6  Mean 2  SD 1  Min 1  Max 3")
    );
    // Ctrl/⌘-click adds a second range: column B, rows 1–2.
    st.extra.push((st.anchor, st.cursor));
    st.anchor = Cell {
        row: LABELS,
        col: 1,
    };
    st.cursor = Cell {
        row: LABELS + 1,
        col: 1,
    };
    assert_eq!(
        st.stats_text(&wb, 0).as_deref().map(|t| &t[..15]),
        Some("Count 5  Sum 36")
    );
    assert_eq!(st.selected_ranges(), [(1, 0..2), (0, 0..3)]);
}

#[test]
fn numbers_are_short() {
    assert_eq!(format_number(0.15000000000000002), "0.15");
    assert_eq!(format_number(26.525242193944088), "26.5252");
    assert_eq!(format_number(-0.027070965850801487), "-0.027071");
    assert_eq!(format_number(80.0), "80");
    assert_eq!(format_number(1e-7), "1e-7");
    assert_eq!(format_number(-1.5e12), "-1.5e12");
    assert_eq!(format_number(f64::NAN), "--");
    assert_eq!(format_number(0.0), "0");
}
