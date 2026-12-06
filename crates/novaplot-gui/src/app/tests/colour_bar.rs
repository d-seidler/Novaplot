use super::*;
use novaplot_plot::{ColorBarPosition, PlotKind};

const BAR: &str = "layer:0/plot:0/modifiers/color_bar";

fn mapped() -> NovaplotApp {
    let mut app = test_app();
    let layer = &mut app.session.project.graphs[0].layers[0];
    layer.plots.truncate(1);
    let p = &mut layer.plots[0];
    p.kind = PlotKind::Scatter;
    p.modifiers.color_column = p.x_column.clone();
    app.session.select(0, ObjectPath::root()).unwrap();
    run_frame(&mut app, vec![]);
    app
}

/// Map geometry from the shared export scene onto the editor's page.
fn strip(app: &mut NovaplotApp) -> egui::Rect {
    let page = mini_toolbar::rect_of(app, "page");
    let g = &app.session.project.graphs[0];
    let scene = novaplot_plot::build_scene(g, &app.session.project, &Default::default());
    let r = scene.color_bars.values().next().unwrap().0;
    let pos = |x, y| {
        page.min
            + egui::vec2(
                (x / g.page.width_pt()) as f32 * page.width(),
                (y / g.page.height_pt()) as f32 * page.height(),
            )
    };
    egui::Rect::from_min_max(pos(r.x0, r.y0), pos(r.x1, r.y1))
}

#[test]
fn pick_move_resize_and_undo_colour_bar() {
    let mut app = mapped();
    let original = strip(&mut app);
    click_at(&mut app, original.center(), 1);
    assert_eq!(app.session.selection, ObjectPath::parse(BAR));
    assert!(find_text(&mut app, |t| t.contains("Colour bar")).is_some());
    let steps = app.session.history.undo_len();
    let at = original.center();
    pointer_drag(&mut app, at, at + egui::vec2(-62.0, 28.0));
    let moved = strip(&mut app);
    assert!(
        moved.center().distance(at) > 30.0,
        "{original:?} to {moved:?}"
    );
    assert_eq!(app.session.history.undo_len(), steps + 1);
    let bar = &app.session.project.graphs[0].layers[0].plots[0]
        .modifiers
        .color_bar;
    assert_eq!(bar.position, ColorBarPosition::Free);
    let bytes = novaplot_session::file::to_bytes(&app.session.project).unwrap();
    let saved = novaplot_session::file::from_bytes(&bytes).unwrap();
    let scene = |project: &Project| {
        novaplot_plot::build_scene(&project.graphs[0], project, &Default::default()).color_bars
    };
    assert_eq!(scene(&saved), scene(&app.session.project));
    let grip = moved.center_bottom();
    pointer_drag(&mut app, grip, grip - egui::vec2(0.0, 35.0));
    assert!(strip(&mut app).height() < moved.height() - 12.0);
    assert_eq!(app.session.history.undo_len(), steps + 2);
    command(&mut app, Cmd::Undo).unwrap();
    assert!((strip(&mut app).height() - moved.height()).abs() < 1.0);
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(strip(&mut app), original);
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.session.selection, ObjectPath::root());
}

#[test]
fn quick_menu_commands_and_fields_edit_the_plot_colour_mapping() {
    let mut app = mapped();
    let at = strip(&mut app).center();
    right_click_at(&mut app, at);
    let map = text_rect(&mut app, "Viridis").center();
    click_at(&mut app, map, 1);
    idle(&mut app, 3);
    let plasma = text_rect(&mut app, "Plasma").center();
    click_at(&mut app, plasma, 1);
    assert_eq!(
        app.session.project.graphs[0].layers[0].plots[0]
            .modifiers
            .colormap,
        novaplot_plot::ColorMap::Plasma
    );
    for label in ["Reverse colormap", "Log scale"] {
        if find_text(&mut app, |t| t == label).is_none() {
            let at = strip(&mut app).center();
            right_click_at(&mut app, at);
        }
        let button = text_rect(&mut app, label).center();
        click_at(&mut app, button, 1);
    }
    let at = strip(&mut app).center();
    right_click_at(&mut app, at);
    for (label, limit) in [("From value", "2"), ("To value", "12")] {
        let row = text_rect(&mut app, label).center();
        let auto = texts(&mut app)
            .into_iter()
            .find(|(t, r)| {
                t == "Auto" && (r.center().y - row.y).abs() < 4.0 && r.center().x > row.x
            })
            .expect("automatic range checkbox")
            .1
            .center();
        click_at(&mut app, auto, 1);
        let row = text_rect(&mut app, label).center();
        let number = texts(&mut app)
            .into_iter()
            .find(|(t, r)| {
                t.parse::<f64>().is_ok()
                    && (r.center().y - row.y).abs() < 4.0
                    && r.center().x > row.x
            })
            .expect("manual range field")
            .1
            .center();
        click_at(&mut app, number, 1);
        keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
        type_text(&mut app, limit);
        keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    }
    let m = &app.session.project.graphs[0].layers[0].plots[0].modifiers;
    assert!(m.reverse && m.log_scale);
    assert_eq!((m.color_min, m.color_max), (Some(2.0), Some(12.0)));
    let range = m.color_range(&[0.0, 1.0, 25.0]).unwrap();
    assert_eq!(range, (2.0, 12.0));
    let midpoint = (range.0 * range.1).sqrt();
    assert!((m.color_fraction(midpoint, range).unwrap() - 0.5).abs() < 1e-12);
}

#[test]
fn colour_scale_commands_edit_all_selected_bars_as_one_step() {
    let mut app = mapped();
    let layer = &mut app.session.project.graphs[0].layers[0];
    layer.plots[0].modifiers.color_min = Some(1.0);
    layer.plots[0].modifiers.color_max = Some(10.0);
    layer.plots.push(layer.plots[0].clone());
    app.session.select(0, ObjectPath::parse(BAR)).unwrap();
    app.session
        .toggle_select(0, ObjectPath::parse("layer:0/plot:1/modifiers/color_bar"))
        .unwrap();
    for cmd in [
        Cmd::BarAuto,
        Cmd::BarReverse,
        Cmd::BarLog,
        Cmd::BarTicks,
        Cmd::BarHide,
    ] {
        let steps = app.session.history.undo_len();
        command(&mut app, cmd).unwrap();
        assert_eq!(app.session.history.undo_len(), steps + 1);
        for p in &app.session.project.graphs[0].layers[0].plots {
            let m = &p.modifiers;
            assert!(match cmd {
                Cmd::BarAuto => m.color_min.is_none() && m.color_max.is_none(),
                Cmd::BarReverse => m.reverse,
                Cmd::BarLog => m.log_scale,
                Cmd::BarTicks => !m.color_bar.show_ticks,
                Cmd::BarHide => !m.color_bar.visible,
                _ => unreachable!(),
            });
        }
    }
}

#[test]
fn docked_colour_bar_quick_menu_changes_the_position() {
    let mut app = mapped();
    app.session
        .prefs
        .edit(|p| p.mini_toolbar_place = novaplot_session::prefs::MiniToolbarPlace::Docked);
    let at = strip(&mut app).center();
    click_at(&mut app, at, 1);
    let menu = text_rect(&mut app, "Colour scale").center();
    click_at(&mut app, menu, 1);
    let preset = text_rect(&mut app, "Right").center();
    hover_at(&mut app, preset, 12);
    let bottom = text_rect(&mut app, "Bottom").center();
    click_at(&mut app, bottom, 1);
    assert_eq!(
        app.session.project.graphs[0].layers[0].plots[0]
            .modifiers
            .color_bar
            .position,
        ColorBarPosition::Bottom
    );
    let strip = strip(&mut app);
    assert!(strip.width() > strip.height());
}

#[test]
fn format_eight_uses_the_original_right_edge() {
    let mut project = novaplot_session::file::from_bytes(include_bytes!(
        "../../../../novaplot-session/tests/data/project/v8.novaplot"
    ))
    .unwrap();
    let plot = &mut project.graphs[0].layers[0].plots[0];
    plot.kind = PlotKind::Scatter;
    plot.modifiers.color_column = plot.x_column.clone();
    assert_eq!(plot.modifiers.color_bar.position, ColorBarPosition::Right);
    let scene = novaplot_plot::build_scene(&project.graphs[0], &project, &Default::default());
    let strip = scene.color_bars.values().next().unwrap().0;
    let rect = scene.layers[0].rect;
    assert!(strip.x0 > rect.x1);
    assert_eq!((strip.y0, strip.y1), (rect.y0, rect.y1));
}
