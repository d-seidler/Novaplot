//! The state of each native window (MW-1): the main window keeps today's Ids, another
//! window's panels and views do not collide with them.

use super::*;
use egui::containers::PanelState;

/// A pass of a second window stores its panel sizes and graph views under its own Ids and
/// state, and leaves those of the main window alone.
#[test]
fn a_second_window_keeps_its_own_ids_and_views() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let main_panel = PanelState::load(&app.ctx, Id::new("project")).unwrap();
    let main_views = app.views.len();
    assert!(main_views > 0);

    let id = egui::ViewportId::from_hash_of("second");
    let mut second = WindowState::main();
    second.id = id;
    app.windows.push(second);
    let ctx = app.ctx.clone();
    let pass = |app: &mut NovaplotApp| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 700.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            app.win = 1;
            app.window_pass(ui);
            app.win = 0;
        });
        out.textures_delta.clear();
    };
    pass(&mut app);
    pass(&mut app);

    assert!(PanelState::load(&app.ctx, Id::new("project").with(id)).is_some());
    let after = PanelState::load(&app.ctx, Id::new("project")).unwrap();
    assert_eq!(
        after.size(),
        main_panel.size(),
        "main window panel untouched"
    );
    assert_eq!(app.windows[0].views.len(), main_views);
    assert!(
        !app.windows[1].views.is_empty(),
        "the second window has its own views"
    );
}
