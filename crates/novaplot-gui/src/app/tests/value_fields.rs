//! Value fields of the inspector: lengths with units (QOL-89) and the colour popup (QOL-90).

use super::*;
use novaplot_core::Color;

const LINE: &str = "layer:0/plot:0/line";

fn line(app: &NovaplotApp, key: &str) -> Value {
    ObjectPath::parse(LINE)
        .get(&app.session.project.graphs[0], key)
        .unwrap()
}

fn width(app: &NovaplotApp) -> f64 {
    match line(app, "width") {
        Value::Float(w) => w,
        v => panic!("{v:?}"),
    }
}

/// The first text drawn right of the last label `label`, on its row (the value widget).
fn field_right_of(app: &mut NovaplotApp, label: &str) -> egui::Rect {
    let l = text_rect(app, label);
    texts(app)
        .into_iter()
        .filter(|(_, r)| r.left() > l.right() && (r.center().y - l.center().y).abs() < 4.0)
        .min_by(|a, b| a.1.left().total_cmp(&b.1.left()))
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("nothing right of '{label}'"))
}

/// Clicks the length field of the line width and types `text` with Enter.
fn type_width(app: &mut NovaplotApp, text: &str) {
    let at = field_right_of(app, "Width").center();
    click_at(app, at, 1);
    run_frame(app, vec![]);
    keys(app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(app, text);
    keys(app, egui::Key::Enter, egui::Modifiers::NONE);
}

/// QOL-89: a length field takes `8 cm`, `3.5in`, `12 mm`, `10 pt`, `2 pc`; a bare number is
/// in the unit chosen in the preferences, and the field shows that unit.
#[test]
fn length_fields_take_units() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::parse(LINE)), &ctx);
    run_frame(&mut app, vec![]);

    for (text, pt) in [
        ("0.5 cm", 0.5 * 72.0 / 2.54),
        ("0.1in", 7.2),
        ("2 mm", 2.0 * 72.0 / 25.4),
        ("10 pt", 10.0),
        ("1 pc", 12.0),
        ("4", 4.0),
    ] {
        type_width(&mut app, text);
        assert!(
            (width(&app) - pt).abs() < 1e-6,
            "{text}: {} pt, want {pt}",
            width(&app)
        );
    }

    // Millimetres chosen: the field shows mm, and a bare number is read in mm.
    app.apply(
        Action::SetPreference("length_unit", Value::Choice("mm".into())),
        &ctx,
    );
    run_frame(&mut app, vec![]);
    assert!(
        texts(&mut app).iter().any(|(t, _)| t.contains("mm")),
        "the field shows the unit"
    );
    type_width(&mut app, "3");
    assert!(
        (width(&app) - 3.0 * 72.0 / 25.4).abs() < 1e-6,
        "{}",
        width(&app)
    );
    type_width(&mut app, "2 pt");
    assert!((width(&app) - 2.0).abs() < 1e-6, "{}", width(&app));
}

/// QOL-90: the colour field opens a popup with a hex field (with or without #), the colours
/// of the graph, recently picked colours and the palette.
#[test]
fn colour_popup_takes_hex_and_offers_recent_graph_and_palette_colours() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::parse(LINE)), &ctx);
    run_frame(&mut app, vec![]);
    let Value::Color(before) = line(&app, "color") else {
        panic!()
    };

    // Click the swatch's hex code: the popup opens.
    let hex = before.to_string();
    let at = text_rect(&mut app, &hex).center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    for title in ["Hex", "In this graph", "Palette"] {
        text_rect(&mut app, title);
    }

    // Paste a code without # into the hex field and press Enter.
    let field = field_right_of(&mut app, "Hex").center();
    click_at(&mut app, field, 1);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "1f77b4");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    let blue = Color::rgb(0x1f, 0x77, 0xb4);
    assert_eq!(line(&app, "color"), Value::Color(blue));
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.prefs.get().recent_colors(), [blue]);
    text_rect(&mut app, "Recent");

    // An invalid code says so and changes nothing. (The popup moved: it grew a row.)
    let field = field_right_of(&mut app, "Hex").center();
    click_at(&mut app, field, 1);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "#12");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(line(&app, "color"), Value::Color(blue));
    let shown = texts(&mut app);
    assert!(
        shown.iter().any(|(t, _)| t.contains("not a colour code")),
        "{shown:?}"
    );

    // The first swatch of the palette.
    let palette = text_rect(&mut app, "Palette");
    let swatch = egui::pos2(palette.left() + 9.0, palette.bottom() + 12.0);
    click_at(&mut app, swatch, 1);
    run_frame(&mut app, vec![]);
    let first = novaplot_plot::PALETTE[0];
    assert_eq!(line(&app, "color"), Value::Color(first));
    assert_eq!(app.session.prefs.get().recent_colors(), [first, blue]);
}
