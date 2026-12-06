//! The signal analyses in the operation pane (QOL-06): opened from Analysis › Signal on a
//! worksheet column, with live preview; options that are fixed lists are drop-downs with
//! labels; Change parameters… on a spectrum replaces it in place; the second signal of a
//! convolution is checked in the pane.

use super::*;

fn frames_until(app: &mut NovaplotApp, done: impl Fn(&NovaplotApp) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(start.elapsed().as_secs() < 20, "timed out");
        run_frame(app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Opens submenu `sub` of an open menu (pointer on it, then a click) and clicks `entry` in it.
fn click_in_submenu(app: &mut NovaplotApp, sub: &str, entry: &str) {
    let at = text_rect(app, sub).center();
    run_frame(app, vec![egui::Event::PointerMoved(at)]);
    run_frame(app, vec![]);
    if find_text(app, |t| t == entry).is_none() {
        click_at(app, at, 1);
        run_frame(app, vec![]);
    }
    let item = text_rect(app, entry);
    click_at(app, item.center(), 1);
    run_frame(app, vec![]);
}

/// Clicks the pane's main button (the lowest text `label`; the heading has the same text).
fn click_main_button(app: &mut NovaplotApp, label: &str) {
    let button = texts(app)
        .into_iter()
        .filter(|(t, _)| t == label)
        .max_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .expect("the main button")
        .1;
    click_at(app, button.center(), 1);
    run_frame(app, vec![]);
}

/// Opens the drop-down showing `current` and picks `choice` in it.
fn pick(app: &mut NovaplotApp, current: &str, choice: &str) {
    let at = text_rect(app, current).center();
    click_at(app, at, 1);
    run_frame(app, vec![]);
    let item = text_rect(app, choice);
    click_at(app, item.center(), 1);
    run_frame(app, vec![]);
}

/// Column B of the demo sheet selected, Analysis › Signal › FFT spectrum… opened.
fn fft_pane() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(1..2, 0..rows);
    run_frame(&mut app, vec![]);
    let analysis = text_rect(&mut app, "Analysis").center();
    click_at(&mut app, analysis, 1);
    run_frame(&mut app, vec![]);
    click_in_submenu(&mut app, "Signal", "FFT spectrum…");
    app
}

/// FFT spectrum… on a worksheet column: the pane opens on it with a preview, and the main
/// button makes the spectrum sheet and its graph as one undo step; the options are
/// remembered.
#[test]
fn fft_from_a_column_makes_the_spectrum_sheet_and_graph() {
    let mut app = fft_pane();
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.op, "signal.fft");
    assert_eq!(app.op_pane.columns, ["B"]);
    assert!(find_text(&mut app, |t| t == "Signal").is_some());
    // Only the options of the spectrum.
    assert!(find_text(&mut app, |t| t == "Detrend").is_some());
    assert!(find_text(&mut app, |t| t == "Wavelet").is_none());
    frames_until(&mut app, |a| a.op_pane.preview().is_some());
    assert!(app.op_pane.preview().unwrap().is_ok());

    let before = app.session.project.clone();
    let graphs = before.graphs.len();
    click_main_button(&mut app, "FFT amplitude spectrum");
    assert!(!app.op_pane.open, "closes on success");
    let s = &app.session;
    let sheet = s
        .project
        .workbooks
        .iter()
        .position(|w| w.name.ends_with("FFT1"))
        .expect("the spectrum sheet");
    assert_eq!(s.project.graphs.len(), graphs + 1, "and its graph");
    assert_eq!(front(&app), Some(Tab::Graph(graphs)));
    assert_eq!(s.project.operations[0].op, "signal.fft");
    assert_eq!(s.record_of_column(sheet, 1), Some(0));
    assert_eq!(s.history.undo_label(), Some("FFT amplitude spectrum"));
    assert!(s.prefs.last_options("signal.fft").is_some());
    let before = expected_replay(before, &s.project);
    app.session.history.undo(&mut app.session.project);
    assert_eq!(app.session.project, before, "one undo step");
}

/// Window and Detrend store keys chosen in the drop-downs and show labels in the result popover.
#[test]
fn signal_choices_show_labels_in_made_by() {
    let mut app = fft_pane();
    assert!(find_text(&mut app, |t| t == "Window").is_some());
    pick(&mut app, "Hann", "Blackman–Harris");
    assert_eq!(app.op_pane.options["window"], "blackman_harris");
    pick(&mut app, "None", "Constant (mean)");
    assert_eq!(app.op_pane.options["detrend"], "mean");
    click_main_button(&mut app, "FFT amplitude spectrum");
    let sheet = app
        .session
        .project
        .workbooks
        .iter()
        .position(|w| w.name.ends_with("FFT1"))
        .unwrap();
    app.open(Tab::Workbook(sheet));
    let rows = app.session.project.workbooks[sheet].rows();
    app.grids
        .entry(sheet)
        .or_default()
        .select_whole_column(1, rows);
    run_frame(&mut app, vec![]);
    let line = find_text(&mut app, |s| {
        s.ends_with("Result of FFT amplitude spectrum")
    })
    .unwrap();
    click_at(&mut app, line.center(), 1);
    text_rect(&mut app, "Blackman–Harris");
    text_rect(&mut app, "Constant (mean)");
}

/// Change parameters… on the spectrum reopens the pane with its options; Apply replaces the
/// sheet in place (same sheet, name and graph).
#[test]
fn change_parameters_on_the_spectrum_replaces_it_in_place() {
    let mut app = fft_pane();
    click_main_button(&mut app, "FFT amplitude spectrum");
    let sheet = app
        .session
        .project
        .workbooks
        .iter()
        .position(|w| w.name.ends_with("FFT1"))
        .unwrap();
    let id = app.session.project.workbooks[sheet].doc.id;
    let graphs = app.session.project.graphs.len();
    let amplitude = app.session.project.workbooks[sheet].columns[1].analysis_values();
    app.open(Tab::Workbook(sheet));
    run_frame(&mut app, vec![]);
    let rows = app.session.project.workbooks[sheet].rows();
    app.grids
        .entry(sheet)
        .or_default()
        .select_block(1..2, 0..rows);
    command(&mut app, Cmd::ChangeParameters).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.op_pane.record, Some(0));
    pick(&mut app, "Hann", "Rectangular");
    click_main_button(&mut app, "Apply");
    assert!(!app.op_pane.open);
    let s = &app.session.project;
    assert_eq!(s.operations[0].options["window"], "rectangular");
    let pos = s.sheet_pos(id).expect("the same sheet");
    assert!(s.workbooks[pos].name.ends_with("FFT1"));
    assert_ne!(s.workbooks[pos].columns[1].analysis_values(), amplitude);
    assert_eq!(s.graphs.len(), graphs, "no second graph");
    assert_eq!(s.operations.len(), 1);
}

/// Convolution takes the next complete Y column as second signal; set to none, the pane shows
/// the error and keeps open.
#[test]
fn convolution_checks_the_second_signal_in_the_pane() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(1..2, 0..rows);
    command(&mut app, Cmd::SignalConvolve).unwrap();
    run_frame(&mut app, vec![]);
    // C has gaps, so D is taken.
    assert_eq!(app.op_pane.columns, ["B", "D"]);
    assert!(find_text(&mut app, |t| t == "Second signal").is_some());
    pick(&mut app, "Envelope (D)", "choose a column");
    assert_eq!(app.op_pane.columns, ["B"]);
    frames_until(&mut app, |a| a.op_pane.preview().is_some());
    let e = app.op_pane.preview().unwrap().unwrap_err();
    assert!(e.contains("Second signal"), "{e}");
    let n = app.session.project.workbooks.len();
    app.apply(Action::RunOpPane, &app.ctx.clone());
    assert!(app.op_pane.open && app.op_pane.error.is_some());
    assert_eq!(app.session.project.workbooks.len(), n);
}

/// Every Signal and Time–frequency command opens the pane on its operation.
#[test]
fn every_signal_command_opens_the_pane() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    for c in crate::commands::COMMANDS {
        let Some(op) = crate::app::signal_pane::signal_operation(c.cmd) else {
            continue;
        };
        assert_eq!(c.id, op, "the command is named after its operation");
        app.op_pane.open = false;
        command(&mut app, c.cmd).unwrap();
        assert!(app.op_pane.open && app.op_pane.op == op, "{op}");
    }
    for o in novaplot_session::SignalOp::ALL {
        let id = novaplot_session::operations::SignalAnalysisOp(o);
        let id = novaplot_session::operations::Operation::id(&id);
        assert!(
            crate::commands::COMMANDS.iter().any(|c| c.id == id),
            "no command for {id}"
        );
    }
}
