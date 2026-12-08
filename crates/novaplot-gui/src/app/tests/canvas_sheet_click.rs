//! Clicking and dragging worksheet tabs on workbook frames in canvas view.

use super::*;

fn setup(fit_all: bool) -> (NovaplotApp, usize) {
    let mut app = test_app();
    let second = app.session.duplicate_sheet(0).unwrap();
    app.session.rename_sheet(second, "Second").unwrap();
    app.session
        .set_cells(
            second,
            &[novaplot_session::CellEdit {
                column: 0,
                row: 0,
                text: "42.5".into(),
            }],
        )
        .unwrap();
    app.retarget_tabs();
    app.reset_frames(canvas::StartLayout::Demo);
    for (tab, rect) in [
        (Tab::Workbook(0), [16, 16, 420, 360]),
        (Tab::Graph(0), [460, 16, 420, 360]),
    ] {
        let id = app.frame_owner(tab).unwrap();
        app.session.move_frame(id, rect).unwrap();
    }
    app.session.prefs.edit(|p| p.show_minimap = false);
    run_frame(&mut app, vec![]);
    if fit_all {
        command(&mut app, Cmd::ZoomToFitAll).unwrap();
        run_frame(&mut app, vec![]);
        assert!(app.canvas.views[""].zoom < 1.0);
    } else {
        assert_eq!(app.canvas.views[""].zoom, 1.0);
    }
    (app, second)
}

fn screen(app: &NovaplotApp) -> egui::emath::TSTransform {
    app.canvas.views[""].screen_transform(app.canvas.area)
}

fn sheet_tab(app: &mut NovaplotApp, sheet: usize) -> egui::Pos2 {
    let name = app.session.project.workbooks[sheet].sheet_name().to_owned();
    let drawn = texts(app);
    let rect = screen(app) * canvas::to_rect(frame_of(app, Tab::Workbook(0)).rect);
    drawn
        .into_iter()
        .filter(|(text, r)| *text == name && rect.contains(r.center()))
        // The workbook also shows the active sheet name in its information strip below the tabs.
        .min_by(|(_, a), (_, b)| a.top().total_cmp(&b.top()))
        .unwrap_or_else(|| panic!("visible sheet tab '{name}'"))
        .1
        .center()
}

fn frame_has_text(app: &mut NovaplotApp, expected: &str) -> bool {
    let rect = screen(app) * canvas::to_rect(frame_of(app, Tab::Workbook(0)).rect);
    texts(app)
        .into_iter()
        .any(|(text, r)| text == expected && rect.contains(r.center()))
}

#[test]
fn clicking_sheet_tabs_switches_the_workbook_frame_at_full_and_fit_zoom() {
    for fit_all in [false, true] {
        let (mut app, second) = setup(fit_all);
        let owner = app.frame_owner(Tab::Workbook(0)).unwrap();
        let before_rect = frame_of(&app, Tab::Workbook(0)).rect;
        assert_eq!(app.frame_tab(owner), Some(Tab::Workbook(0)));
        assert_eq!(front(&app), Some(Tab::Graph(0)));
        assert!(!frame_has_text(&mut app, "42.5"));

        let tab_second = sheet_tab(&mut app, second);
        click_at(&mut app, tab_second, 1);
        run_frame(&mut app, vec![]);

        assert_eq!(
            app.frame_tab(owner),
            Some(Tab::Workbook(second)),
            "fit_all={fit_all}"
        );
        assert_eq!(front(&app), Some(Tab::Workbook(second)));
        assert_eq!(app.session.active_book, Some(second));
        assert_eq!(frame_of(&app, Tab::Workbook(0)).rect, before_rect);
        assert!(frame_has_text(&mut app, "42.5"), "fit_all={fit_all}");

        let tab_first = sheet_tab(&mut app, 0);
        click_at(&mut app, tab_first, 1);
        run_frame(&mut app, vec![]);

        assert_eq!(
            app.frame_tab(owner),
            Some(Tab::Workbook(0)),
            "fit_all={fit_all}"
        );
        assert_eq!(app.session.active_book, Some(0));
        assert!(!frame_has_text(&mut app, "42.5"), "fit_all={fit_all}");
    }
}

#[test]
fn dragging_an_inactive_sheet_tab_plots_it_without_switching_the_sheet() {
    for fit_all in [false, true] {
        let (mut app, second) = setup(fit_all);
        let owner = app.frame_owner(Tab::Workbook(0)).unwrap();
        let before_plots = app.session.project.graphs[0].layers[0].plots.len();

        let from = sheet_tab(&mut app, second);
        let graph_rect = screen(&app) * canvas::to_rect(frame_of(&app, Tab::Graph(0)).rect);
        let to = graph_rect.center();
        pointer_drag(&mut app, from, to);

        assert!(
            app.session.project.graphs[0].layers[0].plots.len() > before_plots,
            "fit_all={fit_all}: sheet drag should add plots"
        );
        assert_eq!(
            app.frame_tab(owner),
            Some(Tab::Workbook(0)),
            "fit_all={fit_all}: dragging a sheet tab must not switch the workbook frame"
        );

        // A drag that returns to the same sheet tab before release does not switch it either.
        let from = sheet_tab(&mut app, second);
        let detour = from + egui::vec2(0.0, 60.0);
        run_frame(&mut app, vec![egui::Event::PointerMoved(from)]);
        run_frame(
            &mut app,
            vec![egui::Event::PointerButton {
                pos: from,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        run_frame(&mut app, vec![egui::Event::PointerMoved(detour)]);
        run_frame(&mut app, vec![egui::Event::PointerMoved(from)]);
        run_frame(
            &mut app,
            vec![egui::Event::PointerButton {
                pos: from,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        run_frame(&mut app, vec![]);
        assert_eq!(
            app.frame_tab(owner),
            Some(Tab::Workbook(0)),
            "fit_all={fit_all}: cancelled drag back onto tab must not switch the sheet"
        );
    }
}
