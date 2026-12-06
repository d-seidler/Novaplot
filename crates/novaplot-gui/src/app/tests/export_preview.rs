//! Export dialog preview (QOL-91): the result at the chosen size, format and resolution,
//! with its pixel and file size; failures in the banner; the options are remembered.

use super::*;

/// Opens "Export graph…" on the demo graph and runs frames until it is drawn.
fn export_dialog() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::ExportGraph).unwrap();
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert!(app.export.open);
    app
}

fn drawn(app: &mut NovaplotApp, part: &str) -> bool {
    find_text(app, |t| t.contains(part)).is_some()
}

fn count(app: &mut NovaplotApp, part: &str) -> usize {
    texts(app).iter().filter(|(t, _)| t.contains(part)).count()
}

/// Picks `entry` in the format box, which shows `current`.
fn pick_format(app: &mut NovaplotApp, current: &str, entry: &str) {
    let at = text_rect(app, current).center();
    click_at(app, at, 1);
    run_frame(app, vec![]);
    let at = text_rect(app, entry).center();
    click_at(app, at, 1);
    run_frame(app, vec![]);
}

/// The preview shows the page size for PDF; choosing PNG renders it once more, with the
/// pixel size and the size of the encoded file. Idle frames do not render again.
#[test]
fn the_preview_follows_the_format_with_pixel_and_file_size() {
    let mut app = export_dialog();
    assert!(drawn(&mut app, "Preview · "));
    assert!(
        drawn(&mut app, "Page "),
        "vector formats show the page size"
    );
    assert!(!drawn(&mut app, "File size"));
    let (renders, _, bytes) = app.export.preview_state();
    assert_eq!(renders, 1);
    assert_eq!(bytes, None);
    let cancel = text_rect(&mut app, "Cancel");
    for _ in 0..3 {
        run_frame(&mut app, vec![]);
    }
    assert_eq!(
        app.export.preview_state().0,
        1,
        "not rendered on every frame"
    );
    assert_eq!(
        text_rect(&mut app, "Cancel"),
        cancel,
        "the dialog keeps its size"
    );

    app.export.dpi = 72.0; // keep the test quick
    pick_format(&mut app, "PDF (vector)", "PNG (image)");
    let (renders, [w, h], bytes) = app.export.preview_state();
    assert_eq!(renders, 2);
    let page = &app.session.project.graphs[0].page;
    assert_eq!(
        w,
        (page.width_pt()).round() as u32,
        "72 dpi: one pixel per point"
    );
    assert_eq!(h, (page.height_pt()).round() as u32);
    assert!(bytes.is_some_and(|b| b > 100));
    assert!(drawn(&mut app, &format!("{w} × {h} px")));
    assert!(drawn(&mut app, "File size"));
    assert!(app.export.error.is_none());
}

/// A size the export refuses shows its error in the dialog's banner, kept in the messages
/// without a toast; a valid size renders again and clears the banner.
#[test]
fn a_failed_preview_shows_the_error_banner() {
    let mut app = export_dialog();
    let at = text_rect(&mut app, "Width").center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert!(app.export.set_width);
    // 300 in is wider than the export allows (typed into the width field).
    app.export.inch = true;
    app.export.width = 300.0;
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);

    let error = app.export.error.clone().expect("the preview fails");
    assert!(error.contains("export width"), "{error}");
    // In the banner and in the status bar.
    assert_eq!(count(&mut app, "export width"), 2, "drawn in the banner");
    assert!(app.export.open);
    assert_eq!(app.notices.last().unwrap().level, Level::Error);
    assert!(app.toast.is_none(), "the dialog shows it; no toast on top");

    app.export.width = 3.0;
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert!(
        app.export.error.is_none(),
        "a good render clears the banner"
    );
    assert_eq!(
        count(&mut app, "export width"),
        1,
        "only the status bar keeps it"
    );
}

/// The options chosen are remembered in the preferences and come back in a new window.
#[test]
fn the_dialog_remembers_its_options() {
    let mut app = export_dialog();
    app.export.dpi = 72.0;
    pick_format(&mut app, "PDF (vector)", "PNG (image)");
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(!app.export.open);
    let saved = app
        .session
        .prefs
        .last_options(crate::export_dialog::OPTIONS_ID)
        .cloned()
        .expect("remembered");
    assert_eq!(saved["format"], "png");

    // A new window (same preferences): the dialog starts with PNG at 72 dpi.
    app.export = Default::default();
    command(&mut app, Cmd::ExportGraph).unwrap();
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert_eq!(app.export.format, 4);
    assert_eq!(app.export.dpi, 72.0);
    assert!(drawn(&mut app, "PNG (image)"));
    assert!(drawn(&mut app, "File size"));
}
