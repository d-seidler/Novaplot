//! "Keep to" in the fit workbench: the user chooses where a kept fit goes (sheets in the
//! data's book, a new book, or columns of the data sheet), and the message says where it went.

use super::*;
use novaplot_session::operations::FitDestination;

/// The workbench on the demo's measured curve with one fit in the table.
fn fitted_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    run_frame(&mut app, vec![]);
    let fit = text_rect(&mut app, "Fit");
    click_at(&mut app, fit.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.fit_workbench.as_ref().unwrap().rows.len(), 1);
    app
}

/// Opens "Keep to" and picks the entry starting with `choice`.
fn keep_to(app: &mut NovaplotApp, choice: &str) {
    let combo = find_text(app, |t| t.starts_with("New sheets in")).expect("the Keep to choice");
    click_at(app, combo.center(), 1);
    run_frame(app, vec![]);
    let entry = find_text(app, |t| t.starts_with(choice)).expect("the entry");
    click_at(app, entry.center(), 1);
    run_frame(app, vec![]);
}

fn click_keep(app: &mut NovaplotApp) {
    let keep = text_rect(app, "Keep");
    click_at(app, keep.center(), 1);
    run_frame(app, vec![]);
}

fn last_notice(app: &NovaplotApp) -> String {
    app.notices
        .last()
        .map(|n| n.text.clone())
        .unwrap_or_default()
}

/// The default names the data's book; Keep then adds the sheets there and says so.
#[test]
fn keep_names_the_book_it_adds_to() {
    let mut app = fitted_app();
    let book = app.session.project.workbooks[0].book_name().to_owned();
    text_rect(&mut app, &format!("New sheets in {book}"));
    let books = app.session.project.workbooks.len();
    click_keep(&mut app);
    assert_eq!(app.session.project.workbooks.len(), books + 2);
    let n = last_notice(&app);
    assert!(
        n.contains("Kept to report") && n.contains(&format!("in {book}")),
        "{n}"
    );
}

/// "A new book" puts the report and the curve into a new book.
#[test]
fn keep_to_a_new_book() {
    let mut app = fitted_app();
    keep_to(&mut app, "A new book");
    assert_eq!(
        app.session.fit_workbench.as_ref().unwrap().destination,
        FitDestination::NewBook
    );
    text_rect(&mut app, "A new book");
    click_keep(&mut app);
    let last = app.session.project.workbooks.last().unwrap();
    assert!(last.book_name().starts_with("Fit"), "{}", last.name);
    assert!(last_notice(&app).contains(&format!("in {}", last.book_name())));
}

/// "Columns of …" appends the fitted value and the residual of each row to the data sheet.
#[test]
fn keep_to_columns_of_the_data_sheet() {
    let mut app = fitted_app();
    let (g, l, p) = {
        let w = app.session.fit_workbench.as_ref().unwrap();
        (
            app.session.project.graph_pos(w.target.graph).unwrap(),
            w.target.layer,
            w.target.plot,
        )
    };
    let source = app.session.project.graphs[g].layers[l].plots[p]
        .source
        .clone();
    let sheet = app.session.project.source_index(&source).unwrap();
    let before = app.session.project.workbooks[sheet].columns.len();
    keep_to(&mut app, "Columns of");
    click_keep(&mut app);
    let wb = &app.session.project.workbooks[sheet];
    assert_eq!(wb.columns.len(), before + 2);
    assert!(wb.columns[before].meta.long_name.starts_with("Fit of"));
    assert!(
        wb.columns[before + 1]
            .meta
            .long_name
            .starts_with("Residual of")
    );
    assert!(last_notice(&app).contains("at the end of"));
}
