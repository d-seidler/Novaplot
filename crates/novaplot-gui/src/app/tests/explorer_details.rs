//! The details right of the names in the explorer (`3 plots`, `from Demo`, …) stay visible at
//! the default panel width also for documents inside folders; each row sizes its detail by
//! its text and shortens its name first, and drops the detail only when the name would get
//! narrower than about four characters.

use super::*;
use crate::app::panels::explorer::{ListColumn, NAME_MIN, fit_details};
use crate::icons::*;

fn panel_width(app: &NovaplotApp) -> f32 {
    egui::containers::PanelState::load(&app.ctx, Id::new("project"))
        .unwrap()
        .size()
        .x
}

/// Drags the right edge of the project panel from `from` to `to`.
fn drag_panel(app: &mut NovaplotApp, from: f32, to: f32) {
    let (a, b) = (egui::pos2(from, 400.0), egui::pos2(to, 400.0));
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    run_frame(app, vec![egui::Event::PointerMoved(a)]);
    run_frame(app, vec![button(a, true)]);
    run_frame(
        app,
        vec![egui::Event::PointerMoved(egui::pos2(
            (from + to) / 2.0,
            400.0,
        ))],
    );
    run_frame(app, vec![egui::Event::PointerMoved(b)]);
    run_frame(app, vec![button(b, false)]);
    run_frame(app, vec![]);
}

/// The first text drawn in the project panel (`width` wide) that is `text`.
fn in_panel(app: &mut NovaplotApp, width: f32, text: &str) -> Option<egui::Rect> {
    texts(app)
        .into_iter()
        .find(|(t, r)| r.min.x < width && t == text)
        .map(|(_, r)| r)
}

/// The demo project like `v6.novaplot`: the workbook filed in folder `Demo` and shown as a
/// linked copy in folder `Figures`, where the graph is filed; `Figures` is on the canvas, so
/// that its documents (depth 2) are listed.
fn v6_like() -> NovaplotApp {
    let mut app = test_app();
    app.session.new_folder("", "Demo").unwrap();
    app.session.new_folder("", "Figures").unwrap();
    let book = app.session.project.workbooks[0].doc.id;
    app.session.set_folder(book, "Demo").unwrap();
    app.session.show_in_folder(book, "Figures").unwrap();
    let graph = app.session.project.graphs[0].doc.id;
    app.session.set_folder(graph, "Figures").unwrap();
    app.session.place_frames("Figures");
    app.show_folder("Figures");
    for _ in 0..3 {
        run_frame(&mut app, vec![]);
    }
    app
}

fn plots_text(app: &NovaplotApp) -> String {
    let n: usize = app.session.project.graphs[0]
        .layers
        .iter()
        .map(|l| l.plots.len())
        .sum();
    if n == 1 {
        "1 plot".to_owned()
    } else {
        format!("{n} plots")
    }
}

/// At the default width, the graph inside a folder shows its plot count and the linked copy
/// of the workbook shows `from Demo`; both names are drawn left of their details.
#[test]
fn details_of_rows_in_a_folder_stay_at_the_default_width() {
    let mut app = v6_like();
    let width = panel_width(&app);
    assert!((185.0..=200.0).contains(&width), "default width: {width}");
    let graph_name = format!("{IC_GRAPH} {}", app.session.project.graphs[0].name);
    let book_name = format!(
        "{IC_WORKBOOK} {} {IC_LINK}",
        app.session.project.workbooks[0].name
    );
    let plots = plots_text(&app);
    let graph = in_panel(&mut app, width, &graph_name).expect("graph row");
    let count = in_panel(&mut app, width, &plots).expect("plot count of the graph");
    assert!(
        (graph.center().y - count.center().y).abs() < 4.0,
        "same row"
    );
    assert!(graph.min.x < count.min.x && count.max.x <= width);
    let book = in_panel(&mut app, width, &book_name).expect("linked copy row");
    let from = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == "from Demo" && (r.center().y - book.center().y).abs() < 4.0)
        .map(|(_, r)| r)
        .expect("`from Demo` on the row of the linked copy");
    assert!(book.max.x <= from.min.x + 1.0 && from.max.x <= width);
}

/// A long name inside a folder is shortened, its detail is still drawn, and nothing of the
/// row reaches beyond the panel's right edge.
#[test]
fn long_name_is_shortened_and_keeps_its_detail() {
    let mut app = v6_like();
    let long = "Calibration measurement of sample 42 long";
    assert_eq!(long.chars().count(), 41);
    app.session.project.graphs[0].name = long.into();
    for _ in 0..3 {
        run_frame(&mut app, vec![]);
    }
    let width = panel_width(&app);
    assert!(
        (185.0..=200.0).contains(&width),
        "the panel keeps its width: {width}"
    );
    let plots = plots_text(&app);
    let name = in_panel(&mut app, width, &format!("{IC_GRAPH} {long}")).expect("the name");
    let count = in_panel(&mut app, width, &plots).expect("the detail of the long name");
    assert!(name.max.x <= count.min.x + 1.0, "{name:?} {count:?}");
    assert!(
        name.width() > NAME_MIN / 2.0,
        "a part of the name is drawn: {name:?}"
    );
    let row: Vec<egui::Rect> = texts(&mut app)
        .into_iter()
        .filter(|(_, r)| r.min.x < width && (r.center().y - name.center().y).abs() < 4.0)
        .map(|(_, r)| r)
        .collect();
    assert!(
        row.iter().all(|r| r.max.x <= width + 0.5),
        "inside the panel: {row:?}"
    );
}

/// In the narrowest panel the details go before the names do.
#[test]
fn narrow_panel_drops_details_before_names() {
    let mut app = v6_like();
    let w0 = panel_width(&app);
    drag_panel(&mut app, w0, 60.0);
    let width = panel_width(&app);
    assert!(width <= 125.0, "dragged to the minimum: {width}");
    let graph_name = format!("{IC_GRAPH} {}", app.session.project.graphs[0].name);
    let plots = plots_text(&app);
    let graph = in_panel(&mut app, width, &graph_name).expect("the graph's name stays");
    assert!(graph.width() > 10.0, "{graph:?}");
    assert!(
        in_panel(&mut app, width, &plots).is_none(),
        "the detail is dropped"
    );
    assert!(in_panel(&mut app, width, "from Demo").is_none());
}

/// The width rule: the details that fit beside a name of at least [`NAME_MIN`]; optional ones
/// (Comment, Type, Order) are dropped before Size.
#[test]
fn width_rule_keeps_size_longest() {
    use ListColumn::*;
    assert_eq!(fit_details(150.0, &[(Size, 50.0)]), vec![Size]);
    assert_eq!(fit_details(NAME_MIN + 50.0, &[(Size, 50.0)]), vec![Size]);
    assert_eq!(fit_details(NAME_MIN + 49.0, &[(Size, 50.0)]), vec![]);
    let all = [(Type, 50.0), (Size, 50.0), (Comment, 90.0), (Order, 20.0)];
    assert_eq!(fit_details(400.0, &all), vec![Type, Size, Comment, Order]);
    // 210 used: Comment goes first.
    assert_eq!(fit_details(200.0, &all), vec![Type, Size, Order]);
    // Then Type, then Order; Size stays longest.
    assert_eq!(fit_details(110.0, &all), vec![Size, Order]);
    assert_eq!(fit_details(95.0, &all), vec![Size]);
    assert_eq!(fit_details(80.0, &all), vec![]);
    assert_eq!(fit_details(0.0, &[]), vec![]);
}
