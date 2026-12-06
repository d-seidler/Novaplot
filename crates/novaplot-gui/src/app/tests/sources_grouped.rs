//! Sources grouped by folder (WS-8d): the plot setup and the operation pane list the
//! workbooks as Here, Used here and by folder; a result made while a graph folder is open is
//! filed with its data and shown in the open folder as a reference.

use super::*;
use crate::icons::IC_WORKBOOK;

fn frames_until(app: &mut NovaplotApp, done: impl Fn(&NovaplotApp) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(start.elapsed().as_secs() < 20, "timed out");
        run_frame(app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The demo project with a workbook `Raw` filed in folder `raw` and a graph `Fig1` in folder
/// `Ch1` that plots it; the window shows `Ch1`.
fn app_in_chapter() -> NovaplotApp {
    let mut p = Project::demo();
    let mut raw = p.workbooks[0].clone();
    raw.name = "Raw".into();
    raw.doc = Default::default();
    raw.doc.folder = "raw".into();
    p.workbooks.push(raw);
    let mut g = p.graphs[0].clone();
    g.name = "Fig1".into();
    g.doc = Default::default();
    g.doc.folder = "Ch1".into();
    for plot in &mut g.layers[0].plots {
        plot.source = "Raw".into();
    }
    p.graphs.push(g);
    p.assign_ids();
    let mut app = app_on(p);
    app.show_folder("Ch1");
    run_frame(&mut app, vec![]);
    app
}

fn raw_index(app: &NovaplotApp) -> usize {
    app.session
        .project
        .workbooks
        .iter()
        .position(|w| w.name == "Raw")
        .unwrap()
}

/// In folder Ch1 the plot setup lists Raw (plotted by Fig1) under "Used here", above the
/// workbooks of the top level; a click on it lists its columns.
#[test]
fn plot_setup_lists_used_here_before_other_folders() {
    let mut app = app_in_chapter();
    let raw = raw_index(&app);
    let project = app.session.project.clone();
    app.plot_setup
        .open(&project, 0, &[], novaplot_session::PlotTarget::NewGraph);
    run_frame(&mut app, vec![]);
    let used = text_rect(&mut app, "Used here");
    let entry = text_rect(&mut app, &format!("{IC_WORKBOOK} Raw"));
    let top = text_rect(&mut app, "Top level");
    assert!(used.min.y < entry.min.y && entry.min.y < top.min.y);
    assert!(
        find_text(&mut app, |t| t == "Here").is_none(),
        "Ch1 holds no data"
    );
    click_at(&mut app, entry.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.plot_setup.sheet(), raw);
}

/// The operation pane's sheet list groups the sheets the same way; an FFT of Raw run while
/// Ch1 is open puts the spectrum sheet into Raw (folder raw), shows Raw in Ch1 as a
/// reference and keeps the new graph in Ch1; undo takes it all back.
#[test]
fn operation_pane_picks_a_sheet_and_files_the_result_with_it() {
    let mut app = app_in_chapter();
    let raw = raw_index(&app);
    let raw_id = app.session.project.workbooks[raw].doc.id;
    let book = app.session.project.workbooks[0].clone();
    app.op_pane
        .open(
            &app.session,
            "signal.fft",
            book.doc.id,
            vec!["B".into()],
            None,
        )
        .unwrap();
    run_frame(&mut app, vec![]);

    // Open the sheet drop-down (the book's name on the row of "Sheet").
    let label = text_rect(&mut app, "Sheet");
    let current = texts(&mut app)
        .into_iter()
        .find(|(t, r)| *t == book.name && (r.center().y - label.center().y).abs() < 8.0)
        .expect("the sheet drop-down")
        .1;
    click_at(&mut app, current.center(), 1);
    run_frame(&mut app, vec![]);
    let used = text_rect(&mut app, "Used here");
    let entry = text_rect(&mut app, "Raw");
    let top = text_rect(&mut app, "Top level");
    assert!(used.min.y < entry.min.y && entry.min.y < top.min.y);
    click_at(&mut app, entry.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.op_pane.sheet, raw_id);
    assert_eq!(app.op_pane.columns, ["B"]);

    frames_until(&mut app, |a| a.op_pane.preview().is_some());
    let before = app.session.project.clone();
    let graphs = before.graphs.len();
    let button = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t == "FFT amplitude spectrum")
        .max_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .expect("the main button")
        .1;
    click_at(&mut app, button.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "closes on success");
    let p = &app.session.project;
    let sheet = p
        .workbooks
        .iter()
        .find(|w| w.name.ends_with("FFT1"))
        .expect("the spectrum sheet");
    assert_eq!(sheet.book_name(), "Raw");
    assert_eq!(sheet.doc.folder, "raw", "filed with its data");
    assert_eq!(p.placements_of(raw_id), ["Ch1"], "shown where it was made");
    assert!(p.frame_docs("Ch1").contains(&raw_id));
    assert_eq!(p.graphs.len(), graphs + 1);
    assert_eq!(
        p.graphs[graphs].doc.folder, "Ch1",
        "the new graph stays here"
    );

    app.session.history.undo(&mut app.session.project);
    assert!(app.session.project.placements_of(raw_id).is_empty());
}
