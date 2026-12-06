//! Running a CWT from the pane uses the job queue and opens the result.

use super::*;

#[test]
fn enter_in_cwt_pane_applies_one_background_result() {
    let mut app = empty_app();
    app.background_jobs = true;
    let book = app.session.add_example_data("wavelet-transform").unwrap();
    app.open(Tab::Workbook(book));
    command(&mut app, Cmd::SignalCwt).unwrap();
    run_frame(&mut app, vec![]);
    let count = app.session.project.operations.len();
    let audit = UndoCheck::before(&app.session);
    run_frame(&mut app, vec![press(egui::Key::Enter)]);
    assert!(app.session.jobs.busy());
    assert!(!app.op_pane.open);
    let start = std::time::Instant::now();
    while app.session.jobs.busy() {
        assert!(start.elapsed().as_secs() < 30);
        run_frame(&mut app, vec![]);
        std::thread::yield_now();
    }
    assert_eq!(app.session.project.operations.len(), count + 1);
    audit.verify(&app.session, "Apply background CWT");
    assert_eq!(app.session.project.operations[count].op, "signal.cwt");
    assert_eq!(
        app.results.last.as_ref().unwrap().title,
        "Wavelet transform (CWT)"
    );
}
