//! Project panel.

use super::*;
use crate::icons::*;

/// Opens the folded sheets of the first workbook in the project panel: a click on the
/// triangle left of its entry.
fn open_book_sheets(app: &mut NovaplotApp) {
    let name = format!("{IC_WORKBOOK} {}", app.session.project.workbooks[0].name);
    let entry = texts(app)
        .into_iter()
        .find(|(t, _)| *t == name)
        .expect("workbook entry")
        .1;
    click_at(app, egui::pos2(entry.min.x - 18.0, entry.center().y), 1);
    // Until the unfolding animation is over.
    for _ in 0..10 {
        run_frame(app, vec![]);
    }
}

#[test]
fn project_tree_shows_layers_of_multi_layer_graphs() {
    let mut s = Session::new(Project::demo());
    let g = s.plot_columns(0, None, &[1, 2], PlotKind::Line).unwrap();
    // One layer: flat.
    assert_eq!(
        graph_tree(&s.project.graphs[g]),
        [TreeRow::Plot(0, 0), TreeRow::Plot(0, 1)]
    );
    s.add_layer(g, novaplot_plot::NewLayer::RightY { host: 0 })
        .unwrap();
    s.add_layer(g, novaplot_plot::NewLayer::PanelBelow).unwrap();
    assert_eq!(
        graph_tree(&s.project.graphs[g]),
        [
            TreeRow::Layer(0, "Panel 1".into()),
            TreeRow::Plot(0, 0),
            TreeRow::Plot(0, 1),
            TreeRow::Layer(1, "Right Y (on panel 1)".into()),
            TreeRow::Layer(2, "Panel 2".into()),
        ]
    );
}

#[test]
fn plots_move_between_layers_in_the_project_panel() {
    let mut s = Session::new(Project::demo());
    let g = s.plot_columns(0, None, &[1, 2, 3], PlotKind::Line).unwrap();
    s.add_layer(g, novaplot_plot::NewLayer::RightY { host: 0 })
        .unwrap();
    let ys = |s: &Session, l: usize| -> Vec<String> {
        s.project.graphs[g].layers[l]
            .plots
            .iter()
            .map(|p| p.y_column.clone())
            .collect()
    };
    let drag = |plot| Payload::Plot {
        graph: g,
        layer: 0,
        plot,
    };
    // Onto its own layer entry: nothing to do.
    assert!(panel_drop_action(PanelItem::Layer(g, 0), &drag(0), false, false).is_none());
    // Onto the right-Y layer entry: moved there (insertion as last).
    let (a, insert, _) = panel_drop_action(PanelItem::Layer(g, 1), &drag(1), false, false).unwrap();
    assert!(!insert);
    apply_move(&mut s, a);
    assert_eq!(ys(&s, 0), ["B", "D"]);
    assert_eq!(ys(&s, 1), ["C"]);
    // Alt: copy onto the lower half of the plot entry C: inserted after it.
    let (a, insert, _) = panel_drop_action(PanelItem::Plot(g, 1, 0), &drag(0), true, true).unwrap();
    assert!(insert, "an insertion line");
    apply_move(&mut s, a);
    assert_eq!(ys(&s, 0), ["B", "D"]);
    assert_eq!(ys(&s, 1), ["C", "B"]);
    // Reorder within a layer: D before B.
    let (a, _, _) = panel_drop_action(PanelItem::Plot(g, 0, 0), &drag(1), false, false).unwrap();
    apply_move(&mut s, a);
    assert_eq!(ys(&s, 0), ["D", "B"]);
    // Onto the graph entry: its first layer.
    let from_right = Payload::Plot {
        graph: g,
        layer: 1,
        plot: 0,
    };
    let (a, _, _) = panel_drop_action(PanelItem::Graph(g), &from_right, false, false).unwrap();
    apply_move(&mut s, a);
    assert_eq!(ys(&s, 0), ["D", "B", "C"]);
}

/// A project panel entry whose indices name another plot after a delete is forgotten, so
/// Ctrl/⌘+C/V never act on the wrong plot.
#[test]
fn stale_project_panel_entry_is_dropped() {
    let mut app = test_app();
    app.panel_focus = true;
    app.panel_item = Some(PanelItem::Plot(0, 0, 1));
    run_frame(&mut app, vec![]);
    assert_eq!(app.panel_item, Some(PanelItem::Plot(0, 0, 1)));
    // Deleting plot 0 shifts "C" to index 0 and "D" to index 1.
    app.session.project.graphs[0].layers[0].plots.remove(0);
    run_frame(&mut app, vec![egui::Event::Copy]);
    assert_eq!(app.panel_item, None);
    assert!(
        app.session.plot_clipboard.is_none(),
        "nothing copied from a stale entry"
    );
    // A plot that no longer exists at all is dropped too.
    app.panel_item = Some(PanelItem::Plot(0, 0, 9));
    run_frame(&mut app, vec![]);
    assert_eq!(app.panel_item, None);
}

#[test]
fn copy_and_paste_plots_in_the_project_panel() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    let g2 = app
        .session
        .plot_columns(0, None, &[3], PlotKind::Line)
        .unwrap();
    let before = app.session.project.clone();
    // Ctrl/⌘+C with a plot entry clicked last in the panel.
    app.panel_focus = true;
    app.panel_item = Some(PanelItem::Plot(0, 0, 1));
    run_frame(&mut app, vec![egui::Event::Copy]);
    assert_eq!(
        app.session
            .plot_clipboard
            .as_ref()
            .map(|p| p.y_column.as_str()),
        Some("C")
    );
    assert_eq!(app.session.project, before, "copying changes nothing");
    // Ctrl/⌘+V on a graph entry: at the end of its first layer.
    app.panel_item = Some(PanelItem::Graph(g2));
    run_frame(&mut app, vec![egui::Event::Paste("text".into())]);
    assert_eq!(ys(&app, g2, 0), ["D", "C"]);
    // On a plot entry: right after it (the same data twice in one layer).
    app.panel_item = Some(PanelItem::Plot(0, 0, 0));
    run_frame(&mut app, vec![egui::Event::Paste("text".into())]);
    assert_eq!(ys(&app, 0, 0), ["B", "C", "C", "D"]);
    // Context menu items do the same through actions; each paste is one undo step.
    app.apply(Action::PastePlot(0, 0, None), &ctx);
    assert_eq!(ys(&app, 0, 0), ["B", "C", "C", "D", "C"]);
    let before = expected_replay(before, &app.session.project);
    for _ in 0..3 {
        app.run(Cmd::Undo, &ctx).unwrap();
    }
    assert_eq!(app.session.project, before);
    // Outside the panel (last click elsewhere) the keys belong to the graph or worksheet.
    app.panel_focus = false;
    run_frame(&mut app, vec![egui::Event::Paste("text".into())]);
    assert_eq!(app.session.project, before);
    assert_eq!(
        panel_paste_target(PanelItem::Layer(1, 2)),
        Some((1, 2, None))
    );
    assert_eq!(panel_paste_target(PanelItem::Book(0)), None);
}

#[test]
fn project_panel_shows_sheets_as_a_tree() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let book = app.session.project.workbooks[0].name.clone();
    let texts = texts_left_of(&mut app, 150.0);
    assert!(texts.iter().any(|t| t.contains(&book)), "{texts:?}");
    let (sheet1, raw_row) = (format!("{IC_SHEET} Sheet1"), format!("{IC_SHEET} Raw"));
    assert!(!texts.contains(&sheet1), "folded");
    let raw = app.session.add_sheet(0, Some("Raw")).unwrap();
    run_frame(&mut app, vec![]);
    let texts = texts_left_of(&mut app, 150.0);
    assert!(!texts.contains(&raw_row), "folded: {texts:?}");
    open_book_sheets(&mut app);
    let texts = texts_left_of(&mut app, 150.0);
    assert!(texts.contains(&sheet1), "{texts:?}");
    assert!(texts.contains(&raw_row), "{texts:?}");
    // Clicking a sheet entry shows it in the workbook's tab.
    app.apply(Action::Open(Tab::Workbook(0)), &app.ctx.clone());
    app.apply(Action::SwitchSheet(raw, raw), &app.ctx.clone());
    assert_eq!(app.session.active_book, Some(raw));
    assert!(!app.is_open(Tab::Workbook(0)), "the tab switched");
    assert!(app.is_open(Tab::Workbook(raw)));
    // Dragging a sheet onto another one moves it before or after it.
    let (a, insert, _) =
        panel_drop_action(PanelItem::Sheet(0), &Payload::Sheet(raw), false, false).unwrap();
    assert!(insert);
    assert_eq!(
        a,
        DropAction::MoveSheet {
            sheet: raw,
            target: 0,
            after: Some(false)
        }
    );
    assert!(panel_drop_action(PanelItem::Sheet(raw), &Payload::Sheet(raw), false, true).is_none());
    let p = &app.session.project;
    assert_eq!(sheet_drop_position(p, raw, 0, Some(false)), 0);
    assert_eq!(sheet_drop_position(p, 0, raw, Some(true)), 1);
    assert_eq!(sheet_drop_position(p, 0, raw, None), 1);
    app.apply(Action::Drop(a), &app.ctx.clone());
    let p = &app.session.project;
    assert_eq!(p.workbooks[0].sheet_name(), "Raw");
    assert_eq!(p.workbooks[0].name, book);
    // The tab still shows Raw, now under the workbook's name.
    assert_eq!(app.session.active_book, Some(0));
    assert!(app.is_open(Tab::Workbook(0)));
    assert!(p.check().is_empty(), "{:?}", p.check());
}

#[test]
fn copy_and_paste_sheets_in_the_project_panel() {
    let mut app = test_app();
    // No maximised graph: the workbook opened by the paste would join it as a tile, and frame
    // states are layout that Undo keeps, so the workbooks would differ after Undo.
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session
        .set_frame_state(graph, novaplot_session::FrameState::Normal)
        .unwrap();
    let raw = app.session.add_sheet(0, Some("Raw")).unwrap();
    let before = app.session.project.clone();
    app.panel_focus = true;
    app.panel_item = Some(PanelItem::Sheet(raw));
    run_frame(&mut app, vec![egui::Event::Copy]);
    assert_eq!(
        app.session
            .sheet_clipboard
            .as_ref()
            .map(|c| c.sheet.name.clone()),
        Some(app.session.project.workbooks[raw].name.clone())
    );
    assert_eq!(app.session.project, before, "copying changes nothing");
    // Ctrl/⌘+V on the sheet: right after it, with a free name.
    run_frame(&mut app, vec![egui::Event::Paste("text".into())]);
    let names: Vec<&str> = app
        .session
        .project
        .sheets_of(0)
        .iter()
        .map(|&j| app.session.project.workbooks[j].sheet_name())
        .collect();
    assert_eq!(names, ["Sheet1", "Raw", "Raw (2)"]);
    // On a workbook entry: at the end of that workbook (a new one here).
    let other = app
        .session
        .add_workbook(novaplot_session::empty_workbook("Other"));
    app.panel_item = Some(PanelItem::Book(other));
    run_frame(&mut app, vec![egui::Event::Paste("text".into())]);
    let pasted = app.session.project.sheet_index("Other", Some("Raw"));
    assert!(pasted.is_some());
    assert!(app.session.project.check().is_empty());
    // Duplicate from the context menu; each operation is one undo step.
    let ctx = app.ctx.clone();
    app.apply(Action::Doc(DocOp::DuplicateSheet(0)), &ctx);
    assert!(
        app.session
            .project
            .sheet_index(&before.workbooks[0].name, Some("Sheet1 (2)"))
            .is_some()
    );
    let before = expected_replay(before, &app.session.project);
    for _ in 0..4 {
        app.run(Cmd::Undo, &ctx).unwrap();
    }
    assert_eq!(app.session.project.workbooks, before.workbooks);
    // Duplicate workbook still copies all sheets.
    app.apply(Action::Doc(DocOp::DuplicateBook(0)), &ctx);
    let copy = app.session.project.workbooks.len() - 1;
    assert_eq!(app.session.project.sheets_of(copy).len(), 2);
    assert_eq!(
        panel_sheet_paste_target(&app.session.project, PanelItem::Graph(0)),
        None
    );
}

/// Regression: a workbook and a graph looked selected together, and selecting a sheet also
/// highlighted its workbook. Only the entry clicked last is selected, and Delete deletes
/// only that one; sheets are deleted with Delete too (one undo step).
#[test]
fn project_panel_selects_and_deletes_one_entry() {
    let mut app = test_app();
    let raw = app.session.add_sheet(0, Some("Raw")).unwrap();
    let graph = app.session.project.graphs[0].name.clone();
    let before = app.session.project.clone();
    click_panel_entry(&mut app, |t| t.starts_with(IC_WORKBOOK));
    assert_eq!(app.panel_item, Some(PanelItem::Book(0)));
    assert!(app.panel_selected(PanelItem::Book(0)));
    click_panel_entry(&mut app, |t| t == format!("{IC_GRAPH} {graph}"));
    assert_eq!(app.panel_item, Some(PanelItem::Graph(0)));
    assert!(app.panel_focus);
    assert!(app.panel_selected(PanelItem::Graph(0)));
    assert!(
        !app.panel_selected(PanelItem::Book(0)),
        "only one entry selected"
    );
    assert!(!app.panel_selected(PanelItem::Plot(0, 0, 0)));
    run_frame(&mut app, vec![press(egui::Key::Delete)]);
    let p = &app.session.project;
    assert_eq!(
        p.graphs.len(),
        before.graphs.len() - 1,
        "the graph is deleted"
    );
    assert_eq!(p.workbooks, before.workbooks, "the workbook stays");
    app.run(Cmd::Undo, &app.ctx.clone()).unwrap();
    assert_eq!(app.session.project, before);

    // A sheet entry: only it looks selected; Delete deletes only that sheet.
    open_book_sheets(&mut app);
    click_panel_entry(&mut app, |t| t == format!("{IC_SHEET} Raw"));
    assert_eq!(app.panel_item, Some(PanelItem::Sheet(raw)));
    assert!(app.panel_selected(PanelItem::Sheet(raw)));
    assert!(
        !app.panel_selected(PanelItem::Book(0)),
        "the workbook is not selected"
    );
    assert!(!app.panel_selected(PanelItem::Sheet(0)));
    assert!(
        app.command_enabled(spec(Cmd::DeleteSelection)),
        "Edit ▸ Delete"
    );
    run_frame(&mut app, vec![press(egui::Key::Delete)]);
    let p = &app.session.project;
    assert_eq!(p.graphs, before.graphs);
    assert_eq!(p.workbooks.len(), before.workbooks.len() - 1);
    assert_eq!(p.sheets_of(0).len(), 1);
    assert!(
        p.sheet_index(&before.workbooks[0].name, Some("Raw"))
            .is_none()
    );
    assert!(p.check().is_empty(), "{:?}", p.check());
    assert_eq!(app.session.history.undo_label(), Some("Delete sheet"));
    app.run(Cmd::Undo, &app.ctx.clone()).unwrap();
    // Undo restores the data; window frames stay where the user left them (the click
    // raised the workbook's frame), so they are not compared.
    let unframed = |books: &novaplot_session::Documents<novaplot_session::Workbook>| {
        let mut books = books.clone();
        for b in &mut books {
            b.doc.frame = None;
        }
        books
    };
    assert_eq!(
        unframed(&app.session.project.workbooks),
        unframed(&before.workbooks)
    );
}

/// The only sheet of a workbook is not deleted (that would delete the workbook): Delete
/// refuses with a message.
#[test]
fn deleting_the_last_sheet_is_refused() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    let before = app.session.project.clone();
    app.panel_item = Some(PanelItem::Sheet(0));
    app.panel_focus = true;
    run_frame(&mut app, vec![]);
    app.apply(Action::Run(Cmd::DeleteSelection), &ctx);
    assert_eq!(app.session.project, before);
    app.apply(Action::Doc(DocOp::DeleteSheet(0)), &ctx);
    assert_eq!(app.session.project, before);
    // Without the focus in the panel, Delete acts on the graph as before.
    app.panel_focus = false;
    assert!(app.panel_delete_op().is_none());
}

/// The left panel follows its dragged edge even with very long entries, which are cut
/// with "…" instead of fixing the panel's width.
#[test]
fn project_panel_resizes_with_long_entries() {
    let mut app = test_app();
    app.session.project.graphs[0].layers[0].plots[0].name =
        "A very long plot name that is much wider than the project panel".into();
    app.session.project.graphs[0].name = "Graph with a really long name for testing".into();
    let id = Id::new("project");
    let width = |app: &NovaplotApp| {
        egui::containers::PanelState::load(&app.ctx, id)
            .unwrap()
            .size()
            .x
    };
    for _ in 0..3 {
        run_frame(&mut app, vec![]);
    }
    let w0 = width(&app);
    assert!(
        (185.0..=200.0).contains(&w0),
        "default width, not the content's: {w0}"
    );
    let drag = |app: &mut NovaplotApp, from: f32, to: f32| {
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
    };
    drag(&mut app, w0, 400.0);
    let wide = width(&app);
    assert!((395.0..=405.0).contains(&wide), "wider: {wide}");
    drag(&mut app, wide, 150.0);
    let narrow = width(&app);
    assert!(
        (145.0..=155.0).contains(&narrow),
        "narrower than the long entries: {narrow}"
    );
    drag(&mut app, narrow, 10.0);
    // The minimum width (the "+ workbook  + graph" buttons may need a little more).
    let min = width(&app);
    assert!((120.0..=130.0).contains(&min), "minimum width: {min}");
    // The width stays while the app runs.
    for _ in 0..3 {
        run_frame(&mut app, vec![]);
    }
    assert_eq!(width(&app), min);
}
