//! The table of fits (QOL-02) and fit results where they are needed (QOL-05): sorting by a
//! header, ticking a row, Duplicate, and copying the parameters of a fitted curve from its
//! context menu.

use super::*;
use crate::graph_view::data_point_on_screen;
use crate::icons::{IC_DUPLICATE, IC_UNCHECKED};
use novaplot_session::FitRequest;

/// The workbench tab on the demo's measured curve with Gauss, ExpDec1 and Line tried.
fn app_with_three_fits() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    for f in ["Gauss", "ExpDec1", "Line"] {
        app.session
            .workbench_try(FitRequest {
                function: f.into(),
                ..FitRequest::default()
            })
            .unwrap();
    }
    run_frame(&mut app, vec![]);
    app
}

/// The function names of the table from top to bottom (the lowest text of each name: the
/// model picker above shows one of them too).
fn table_order(app: &mut NovaplotApp) -> Vec<String> {
    let mut rows: Vec<(String, f32)> = Vec::new();
    for (t, r) in texts(app) {
        if !["Gauss", "ExpDec1", "Line"].contains(&t.as_str()) {
            continue;
        }
        match rows.iter_mut().find(|(n, _)| *n == t) {
            Some(row) => row.1 = row.1.max(r.center().y),
            None => rows.push((t, r.center().y)),
        }
    }
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    rows.into_iter().map(|(n, _)| n).collect()
}

/// The header `name` of the table (the lowest text: the results above show AIC too).
fn header(app: &mut NovaplotApp, name: &str) -> egui::Rect {
    texts(app)
        .into_iter()
        .filter(|(t, _)| t == name)
        .map(|(_, r)| r)
        .max_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .unwrap_or_else(|| panic!("no header {name}"))
}

/// The text `glyph` in the table row of `function`.
fn in_row(app: &mut NovaplotApp, function: &str, glyph: &str) -> egui::Rect {
    let all = texts(app);
    let y = all
        .iter()
        .filter(|(t, _)| t == function)
        .map(|(_, r)| r.center().y)
        .fold(f32::MIN, f32::max);
    all.into_iter()
        .find(|(t, r)| t == glyph && (r.center().y - y).abs() < 4.0)
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("no {glyph} in the row of {function}"))
}

/// A click on the AIC header sorts the rows by AIC, a second click reverses the order.
#[test]
fn sort_by_aic_and_reverse() {
    let mut app = app_with_three_fits();
    assert_eq!(
        table_order(&mut app),
        ["Gauss", "ExpDec1", "Line"],
        "as fitted"
    );
    let w = app.session.fit_workbench.clone().unwrap();
    let by_aic: Vec<String> = w
        .sorted_rows(novaplot_session::fit_results::FitColumn::Aic, false)
        .into_iter()
        .map(|r| w.rows[r].function.clone())
        .collect();
    let aic = header(&mut app, "AIC");
    click_at(&mut app, aic.center(), 1);
    assert_eq!(table_order(&mut app), by_aic);
    let aic = header(&mut app, "AIC");
    click_at(&mut app, aic.center(), 1);
    let mut reversed = by_aic.clone();
    reversed.reverse();
    assert_eq!(table_order(&mut app), reversed);
}

/// The tick box of a row puts it into the session's rows shown in the curve panel; a second
/// click takes it out.
#[test]
fn tick_a_row_to_show_it() {
    let mut app = app_with_three_fits();
    let tick = in_row(&mut app, "ExpDec1", IC_UNCHECKED);
    click_at(&mut app, tick.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.fit_workbench.as_ref().unwrap().shown, [1]);
    click_at(&mut app, tick.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.session.fit_workbench.as_ref().unwrap().shown.is_empty());
}

/// Duplicate on a row makes its settings the current request; the model picker shows it.
#[test]
fn duplicate_a_row() {
    let mut app = app_with_three_fits();
    app.session.fit_workbench.as_mut().unwrap().rows[0]
        .request
        .x_range = Some((1.0, 9.0));
    let dup = in_row(&mut app, "Gauss", IC_DUPLICATE);
    click_at(&mut app, dup.center(), 1);
    run_frame(&mut app, vec![]);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.request.function, "Gauss");
    assert_eq!(w.request.x_range, Some((1.0, 9.0)));
    assert_eq!(w.current, Some(0));
    assert_eq!(w.rows.len(), 3, "nothing is fitted yet");
    let picker = fit_model_picker(&mut app);
    assert!(picker.max.y < in_row(&mut app, "Gauss", IC_DUPLICATE).min.y);
}

/// Right-click a fitted curve → Copy fit parameters › As text puts the parameters with
/// errors and units on the clipboard.
#[test]
fn copy_parameters_from_a_fitted_curves_context_menu() {
    let mut app = test_app();
    app.session
        .fit_plot(
            0,
            0,
            1,
            &FitRequest {
                function: "Gauss".into(),
                ..FitRequest::default()
            },
        )
        .unwrap();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    // The fitted curve (plot 3) at its highest point, where no other curve is.
    let book = &app.session.project.graphs[0].layers[0].plots[3].source;
    let fit = app
        .session
        .project
        .column(book, "B")
        .unwrap()
        .analysis_values();
    let top = (0..fit.len())
        .filter(|&i| fit[i].is_finite())
        .max_by(|&a, &b| fit[a].total_cmp(&fit[b]))
        .unwrap();
    let p = data_point_on_screen(&app.ctx, &app.session.project, 0, 3, top);
    right_click_at(&mut app, p);
    assert_eq!(
        app.session.selected_plot(),
        Some((0, 0, 3)),
        "the fitted curve is selected"
    );
    let sub = text_rect(&mut app, "Copy fit parameters").center();
    run_frame(&mut app, vec![egui::Event::PointerMoved(sub)]);
    run_frame(&mut app, vec![]);
    if find_text(&mut app, |t| t == "As text").is_none() {
        click_at(&mut app, sub, 1);
        run_frame(&mut app, vec![]);
    }
    let item = text_rect(&mut app, "As text").center();
    run_frame(&mut app, vec![egui::Event::PointerMoved(item)]);
    let mut copied = None;
    // Press, release, and two frames to run the command; the copy is in the frame's output.
    for pressed in [true, false, false, false] {
        let out = frame(
            &mut app,
            input(vec![egui::Event::PointerButton {
                pos: item,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]),
        );
        for c in out.platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c {
                copied = Some(t);
            }
        }
    }
    let text = copied.expect("text on the clipboard");
    assert!(text.starts_with("Gauss: y = "), "{text}");
    assert!(text.contains("xc = ") && text.contains(" ± "), "{text}");
    assert!(
        text.contains(" s\n") && text.contains(" mV\n"),
        "units: {text}"
    );
    assert!(
        app.notices
            .last()
            .is_some_and(|n| n.text.contains("Copied the parameters")),
    );
}
