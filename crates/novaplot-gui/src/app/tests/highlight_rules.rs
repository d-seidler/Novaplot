//! Selection routing and data projection through the workspace gestures.

use super::*;
use crate::graph_view::data_point_on_screen;
use novaplot_session::prefs::{PlotLinks, Relatives};

fn canvas() -> NovaplotApp {
    let mut app = test_app();
    app.session.place_frames("");
    app.reset_frames(canvas::StartLayout::Demo);
    idle(&mut app, 2);
    app
}

fn toggle_graph(app: &mut NovaplotApp) {
    click_tab(app, Tab::Graph(0), egui::PointerButton::Primary, 2);
    idle(app, 2);
}

fn point(app: &NovaplotApp) -> egui::Pos2 {
    data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 8)
}

#[test]
fn maximise_drops_frame_and_plot_highlights() {
    let mut app = canvas();
    app.session
        .select(0, ObjectPath::parse("layer:0/plot:0"))
        .unwrap();
    toggle_graph(&mut app);
    assert!(!app.tiles().is_empty());
    assert!(app.canvas.selected.is_empty());
    assert!(app.highlights.docs.is_empty());
    assert_eq!(app.session.selection, ObjectPath::root());
}

#[test]
fn restoring_returns_to_the_frame_selection() {
    let mut app = canvas();
    toggle_graph(&mut app);
    let at = point(&app);
    click_at(&mut app, at, 1);
    idle(&mut app, 30);
    assert!(app.session.selected_plot().is_some());
    toggle_graph(&mut app);
    assert!(app.tiles().is_empty());
    assert_eq!(app.canvas.selected, [app.session.project.graphs[0].doc.id]);
    assert_eq!(app.session.selection, ObjectPath::root());
}

#[test]
fn keep_selection_retains_the_edit_target_on_maximise() {
    let mut app = canvas();
    app.session.prefs.edit(|p| p.keep_maximise_selection = true);
    let path = ObjectPath::parse("layer:0/plot:0");
    app.session.select(0, path.clone()).unwrap();
    toggle_graph(&mut app);
    assert_eq!(app.session.selection, path);
    assert_eq!(app.canvas.selected, [app.session.project.graphs[0].doc.id]);
}

fn side_by_side() -> NovaplotApp {
    let mut app = canvas();
    let graph = app.session.project.graphs[0].doc.id;
    let book = app.session.project.workbooks[0].doc.id;
    app.canvas.selected = vec![book, graph];
    app.maximise_frames(graph).unwrap();
    idle(&mut app, 2);
    app
}

fn sheet_projection(app: &NovaplotApp) -> GridState {
    let mut grid = GridState::default();
    app.highlights.apply_sheet(
        &app.session.project,
        &app.session.project.workbooks[0],
        &mut grid,
    );
    grid
}

#[test]
fn selecting_a_curve_tints_its_source_columns() {
    let mut app = side_by_side();
    let at = point(&app);
    click_at(&mut app, at, 1);
    idle(&mut app, 2);
    let grid = &app.grids[&0];
    let wb = &app.session.project.workbooks[0];
    let (li, pi) = plot_of(&app.session.selection).expect("clicked a curve");
    let plot = &app.session.project.graphs[0].layers[li].plots[pi];
    for (_, _, name) in plot.data_refs() {
        let c = wb
            .columns
            .iter()
            .position(|c| c.meta.short_name == name)
            .unwrap();
        assert!(grid.plotted[c].selected && grid.plotted[c].related);
    }
    assert!(app.canvas.related.iter().any(|(id, _)| *id == wb.doc.id));
}

#[test]
fn a_point_projects_its_row_without_moving_the_worksheet_cursor() {
    let mut app = side_by_side();
    let range = app.grids[&0].selected_ranges();
    command(&mut app, Cmd::SelectPoints).unwrap();
    idle(&mut app, 2);
    let at = point(&app);
    click_at(&mut app, at, 1);
    idle(&mut app, 2);
    let grid = &app.grids[&0];
    assert_eq!(grid.projected_rows, [8]);
    assert!(grid.plotted.iter().any(|m| m.selected));
    assert_eq!(grid.selected_ranges(), range);
    app.session.prefs.edit(|p| p.plot_links = PlotLinks::Off);
    idle(&mut app, 2);
    let grid = sheet_projection(&app);
    assert!(grid.projected_rows.is_empty());
    assert!(grid.plotted.iter().all(|m| !m.selected));
    assert!(app.session.row_selection.is_some());
}

#[test]
fn escape_ends_selection_before_leaving_the_tile() {
    let mut app = canvas();
    toggle_graph(&mut app);
    let at = point(&app);
    click_at(&mut app, at, 1);
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    idle(&mut app, 2);
    assert_eq!(app.session.selection, ObjectPath::root());
    assert!(!app.tiles().is_empty());
    assert!(sheet_projection(&app).plotted.iter().all(|m| !m.selected));
}

#[test]
fn hover_observes_delay_and_never_selects() {
    let mut app = canvas();
    toggle_graph(&mut app);
    app.session.prefs.edit(|p| {
        p.link_hover = true;
        p.hover_delay_ms = 900;
    });
    let at = point(&app);
    let before = app.session.selected();
    hover_at(&mut app, at, 10);
    assert!(app.hover.link.is_none());
    app.session.prefs.edit(|p| p.hover_delay_ms = 0);
    hover_at(&mut app, at, 2);
    assert!(app.hover.link.is_some());
    app.session.prefs.edit(|p| p.link_hover = false);
    idle(&mut app, 2);
    assert!(app.hover.link.is_none());
    assert_eq!(app.session.selected(), before);
}

#[test]
fn relatives_can_be_disabled_independently_of_headers() {
    let mut app = canvas();
    toggle_graph(&mut app);
    app.session.prefs.edit(|p| {
        p.selection_relatives = Relatives::Off;
        p.link_hover = false;
    });
    let at = point(&app);
    click_at(&mut app, at, 1);
    idle(&mut app, 2);
    assert!(app.canvas.related.is_empty());
    assert!(app.views[&0].related_plots.is_empty());
    assert!(sheet_projection(&app).plotted.iter().any(|m| m.selected));
}

#[test]
fn theme_overrides_reach_selection_and_related_marks_in_both_themes() {
    use crate::theme::{Look, Tokens};
    use novaplot_session::prefs::{HighlightColor, Preferences};

    let p = Preferences {
        selection_color: HighlightColor::Teal,
        related_color: HighlightColor::Amber,
        ..Default::default()
    };
    for dark in [false, true] {
        let custom = Tokens::of(dark, Look::from_prefs(&p));
        let default = Tokens::of(dark, Look::default());
        assert_ne!(custom.selected_outline, default.selected_outline);
        assert_ne!(custom.selection, default.selection);
        assert_ne!(custom.related, default.related);
        assert_ne!(custom.related_fill(), default.related_fill());
        assert_eq!(custom.accent, default.accent);
    }
}

#[test]
fn overview_zoom_preserves_frame_selection_and_its_relatives() {
    let mut app = canvas();
    click_frame(&mut app, Tab::Graph(0));
    idle(&mut app, 2);
    let selected = app.canvas.selected.clone();
    let related = app.canvas.related.clone();
    let at = title_bar(&mut app, Tab::Graph(0)).center();
    run_frame(
        &mut app,
        vec![egui::Event::PointerMoved(at), egui::Event::Zoom(0.7)],
    );
    idle(&mut app, 3);
    assert!(app.canvas.views[""].zoom < 1.0);
    assert_eq!(app.canvas.selected, selected);
    assert_eq!(app.canvas.related, related);
}

#[test]
fn tiling_frames_returns_tile_editing_to_canvas_selection() {
    let mut app = side_by_side();
    let before = app.tiles();
    let at = point(&app);
    click_at(&mut app, at, 1);
    command(&mut app, Cmd::Tile).unwrap();
    idle(&mut app, 2);
    assert!(app.tiles().is_empty());
    assert!(before.iter().all(|id| app.canvas.selected.contains(id)));
    assert_eq!(app.session.selection, ObjectPath::root());
}

#[test]
fn changing_folder_clears_the_departing_canvas() {
    let mut app = canvas();
    app.session.new_folder("", "Runs").unwrap();
    click_frame(&mut app, Tab::Graph(0));
    idle(&mut app, 2);
    assert!(!app.canvas.related.is_empty());
    app.show_folder("Runs");
    idle(&mut app, 2);
    assert!(app.canvas.selected.is_empty() && app.canvas.related.is_empty());
    assert!(app.canvas.flash.is_none() && app.hover.link.is_none());
}

#[test]
fn empty_canvas_clears_the_source_and_its_relatives() {
    let mut app = canvas();
    click_frame(&mut app, Tab::Graph(0));
    idle(&mut app, 2);
    assert!(!app.canvas.related.is_empty());
    let area = app.canvas.area;
    click_at(
        &mut app,
        egui::pos2(area.left() + 10.0, area.bottom() - 10.0),
        1,
    );
    idle(&mut app, 2);
    assert!(app.canvas.selected.is_empty() && app.canvas.related.is_empty());
}

#[test]
fn show_on_canvas_respects_attention_and_reduced_motion() {
    let mut app = canvas();
    click_frame(&mut app, Tab::Graph(0));
    idle(&mut app, 2);
    for (flash, reduced, expected) in [
        (true, false, true),
        (true, true, false),
        (false, false, false),
    ] {
        app.session.prefs.edit(|p| {
            p.attention_flash = flash;
            p.reduced_motion = reduced;
        });
        command(&mut app, Cmd::ShowOnCanvas).unwrap();
        assert_eq!(app.canvas.flash.is_some(), expected);
        assert_eq!(app.canvas.selected, [app.session.project.graphs[0].doc.id]);
    }
}

#[test]
fn closing_the_picked_graph_ends_its_lineage() {
    let mut app = side_by_side();
    command(&mut app, Cmd::SelectPoints).unwrap();
    idle(&mut app, 2);
    let at = point(&app);
    click_at(&mut app, at, 1);
    idle(&mut app, 2);
    assert_eq!(app.grids[&0].projected_rows, [8]);
    command(&mut app, Cmd::CloseTab).unwrap();
    idle(&mut app, 2);
    assert!(app.grids[&0].projected_rows.is_empty());
    assert!(app.canvas.related.is_empty());
}

#[test]
fn opening_another_graph_clears_the_previous_multiple_selection() {
    let mut app = canvas();
    app.session.duplicate_graph(0).unwrap();
    app.session
        .select_all(
            0,
            vec![
                ObjectPath::parse("layer:0/plot:0"),
                ObjectPath::parse("layer:0/plot:1"),
            ],
        )
        .unwrap();
    app.open(Tab::Graph(1));
    idle(&mut app, 2);
    assert!(app.session.also_selected.is_empty());
    assert_eq!(app.highlights.paths, [ObjectPath::root()]);
}

#[test]
fn undo_and_redo_resolve_the_restored_plot_selection() {
    let mut app = canvas();
    toggle_graph(&mut app);
    let at = point(&app);
    click_at(&mut app, at, 1);
    idle(&mut app, 2);
    let original = app.highlights.source.unwrap();
    command(&mut app, Cmd::Duplicate).unwrap();
    idle(&mut app, 2);
    let duplicate = app.highlights.source.unwrap();
    assert_ne!(original, duplicate);
    command(&mut app, Cmd::Undo).unwrap();
    idle(&mut app, 2);
    assert_eq!(app.highlights.source, Some(original));
    command(&mut app, Cmd::Redo).unwrap();
    idle(&mut app, 2);
    assert_eq!(app.highlights.source, Some(duplicate));
}

#[test]
fn presentation_has_no_editor_highlights() {
    let mut app = canvas();
    toggle_graph(&mut app);
    let at = point(&app);
    click_at(&mut app, at, 1);
    app.session.prefs.edit(|p| p.emphasis_dims = true);
    keys(&mut app, egui::Key::F5, egui::Modifiers::NONE);
    idle(&mut app, 2);
    let view = &app.presentation.as_ref().unwrap().views[&0];
    assert!(app.highlights.paths.is_empty() && app.highlights.docs.is_empty());
    assert!(view.row_marks.is_empty() && view.related_plots.is_empty());
    assert!(!view.emphasised());
}

/// Stroke colours of the rectangles drawn as the outline of the frame whose title bar is
/// `title` (same top-left corner and width) in one frame.
fn frame_strokes(app: &mut NovaplotApp, title: egui::Rect) -> Vec<egui::Color32> {
    frame(app, input(vec![]))
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if r.stroke.width > 0.0
                    && (r.rect.min - title.min).length() < 4.0
                    && (r.rect.width() - title.width()).abs() < 4.0
                    && r.rect.height() > title.height() * 2.0 =>
            {
                Some(r.stroke.color)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_maximised_workbook_has_no_highlight_border() {
    let mut app = canvas();
    let tokens = crate::theme::tokens(&app.ctx);
    // Click into the workbook (it becomes the front, selected frame), then maximise it.
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let title = title_bar(&mut app, Tab::Workbook(0));
    click_at(&mut app, title.center(), 1);
    idle(&mut app, 2);
    app.maximise_frames(book).unwrap();
    idle(&mut app, 4);
    assert!(!app.tiles().is_empty());
    let title = title_bar(&mut app, Tab::Workbook(0));
    let strokes = frame_strokes(&mut app, title);
    assert!(!strokes.is_empty(), "the frame outline is found");
    for bad in [tokens.accent, tokens.selected_outline, tokens.related] {
        assert!(
            !strokes.contains(&bad),
            "no highlight colour around the maximised frame: {strokes:?}"
        );
    }
}
