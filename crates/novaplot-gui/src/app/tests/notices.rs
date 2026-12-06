//! Notices (F-6, QOL-40): errors appear where the action was, with what to do next.

use super::*;
use crate::icons::*;

fn drawn(app: &mut NovaplotApp, part: &str) -> bool {
    find_text(app, |t| t.contains(part)).is_some()
}

/// A statistics test run on the wrong number of columns: the error and its hint appear in
/// the pane, the pane stays open, and there is no toast on top of it.
#[test]
fn a_failed_test_shows_its_error_and_hint_in_the_dialog() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(1..4, 0..rows);
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::StatsHypothesis).unwrap();
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert!(app.op_pane.open);
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);

    let error = app.op_pane.error.clone().expect("the test is refused");
    assert!(
        error.contains("needs") && error.contains("got 3"),
        "{error}"
    );
    assert!(app.op_pane.open, "a failed command never closes its pane");
    assert!(drawn(&mut app, "got 3"), "the error is drawn in the dialog");
    assert!(drawn(&mut app, "Tick that many columns"), "with its hint");
    let last = app.notices.last().unwrap();
    assert_eq!(last.level, Level::Error);
    assert!(last.hint.is_some());
    assert!(app.toast.is_none(), "the dialog shows it; no toast on top");
    assert!(
        app.session.history.undo_label().is_none(),
        "nothing changed"
    );
}

/// A command that fails on a graph shows a toast over the document with the error; the
/// status bar keeps it with the error icon, and closing the toast leaves it in the messages.
#[test]
fn a_failed_command_on_a_graph_shows_a_toast() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let ctx = app.ctx.clone();
    app.apply(Action::Run(Cmd::AddAxisBreak), &ctx);
    run_frame(&mut app, vec![]);
    let toast = app.toast.expect("a toast");
    let text = app.notices[toast.index].text.clone();
    assert!(text.contains("axis"), "{text}");

    // Drawn twice: in the toast over the document area and in the status bar (with the icon).
    let hits: Vec<egui::Rect> = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t.contains(&text))
        .map(|(_, r)| r)
        .collect();
    assert_eq!(hits.len(), 2, "toast and status bar");
    assert!(hits.iter().any(|r| app.doc_rect.contains(r.center())));
    assert!(drawn(&mut app, &format!("{IC_ERROR} {}", &text[..20])));

    // Closing the toast keeps the message.
    let close = text_rect(&mut app, "×").center();
    click_at(&mut app, close, 1);
    run_frame(&mut app, vec![]);
    assert!(app.toast.is_none());
    assert_eq!(app.notices.last().unwrap().text, text);
    let hits = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t.contains(&text))
        .count();
    assert_eq!(hits, 1, "only the status bar");
}

/// Messages that only confirm something never open a toast.
#[test]
fn confirmations_do_not_toast() {
    let mut app = test_app();
    app.info("Saved.");
    assert!(app.toast.is_none());
    app.warn("Two rows were skipped.");
    assert_eq!(app.notices[app.toast.unwrap().index].level, Level::Warning);
}

/// A failed fit is listed in View › Messages with its hint; clicking it selects the curve
/// that was fitted.
#[test]
fn a_message_about_a_curve_selects_it_when_clicked() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    app.fit_failed("The fit failed: singular matrix.".into());
    let n = app.notices.last().unwrap();
    assert_eq!(
        n.target.as_ref().unwrap().path.to_string(),
        "layer:0/plot:1"
    );
    assert!(n.hint.as_deref().unwrap().contains("start values"));
    assert!(app.toast.is_none(), "the fit dialog shows it");

    app.session.select(0, ObjectPath::root()).unwrap();
    app.show_console = true;
    run_frame(&mut app, vec![]);
    assert!(drawn(&mut app, "Change the start values"));
    let message = find_text(&mut app, |t| t.starts_with("The fit failed")).unwrap();
    // The Messages panel is at the bottom; the status bar below it shows the text too.
    let in_panel = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t.starts_with("The fit failed"))
        .map(|(_, r)| r)
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .unwrap_or(message);
    click_at(&mut app, in_panel.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.selection.to_string(), "layer:0/plot:1");
}

/// Plot setup closes when it plots; if plotting fails it comes back with the error.
#[test]
fn plot_setup_comes_back_when_plotting_failed() {
    let mut app = test_app();
    command(&mut app, Cmd::PlotSetup).unwrap();
    run_frame(&mut app, vec![]);
    app.plot_setup.open = false;
    app.plot_setup
        .failed("Workbook Book1 has no column Z.".into());
    run_frame(&mut app, vec![]);
    assert!(app.plot_setup.open);
    assert!(drawn(&mut app, "has no column Z"));
    assert!(drawn(&mut app, "short name"), "the hint");
}
