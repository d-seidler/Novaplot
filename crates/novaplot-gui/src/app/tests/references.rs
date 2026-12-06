//! Linked copies in the window (WS-8b): a document shown in a folder other than its home,
//! placed by Alt-drag in the project panel, by "Show in folder…" or from the link badge of a
//! graph; its frame and row are marked; Remove from this folder, Unlink and Go to home folder;
//! deleting a document that is shown elsewhere asks how.

use super::*;
use crate::app::references::foreign_sources;
use crate::icons::{IC_FOLDER, IC_LINK, IC_PROVENANCE, IC_WORKBOOK};

/// The id of the first workbook (its first sheet) and of the first graph.
fn ids(app: &NovaplotApp) -> (novaplot_session::DocId, novaplot_session::DocId) {
    let p = &app.session.project;
    (p.workbooks[0].doc.id, p.graphs[0].doc.id)
}

/// The first text drawn in the project panel that is `text`.
fn in_panel(app: &mut NovaplotApp, text: &str) -> Option<egui::Rect> {
    texts(app)
        .into_iter()
        .find(|(t, r)| r.min.x < 180.0 && t == text)
        .map(|(_, r)| r)
}

/// Drags from `a` to `b` with the primary button while Alt/Option is held.
fn alt_drag(app: &mut NovaplotApp, a: egui::Pos2, b: egui::Pos2) {
    let alt = egui::Modifiers::ALT;
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: alt,
    };
    let changed = egui::Event::ModifiersChanged;
    run_frame(app, vec![changed(alt), egui::Event::PointerMoved(a)]);
    run_frame(app, vec![button(a, true)]);
    run_frame(app, vec![egui::Event::PointerMoved(a.lerp(b, 0.5))]);
    run_frame(app, vec![egui::Event::PointerMoved(b)]);
    run_frame(app, vec![button(b, false)]);
    run_frame(app, vec![changed(egui::Modifiers::NONE)]);
    run_frame(app, vec![]);
}

/// The window showing folder `folder` with the document of `tab` in front there.
fn show(app: &mut NovaplotApp, folder: &str, tab: Tab) {
    app.show_folder(folder);
    app.open(tab);
    run_frame(app, vec![]);
}

/// Alt-drag of a row onto a folder shows the document there too; the row there has the link
/// mark, and its context menu removes it from that folder again.
#[test]
fn alt_drag_places_a_linked_copy_and_the_menu_removes_it() {
    let mut app = test_app();
    app.session.new_folder("", "Ch1").unwrap();
    let (book, _) = ids(&app);
    let name = app.session.project.workbooks[0].name.clone();
    let row = format!("{IC_WORKBOOK} {name}");
    let from = in_panel(&mut app, &row).expect("book row").center();
    let to = in_panel(&mut app, &format!("{IC_FOLDER} Ch1"))
        .expect("folder")
        .center();
    alt_drag(&mut app, from, to);
    assert_eq!(app.session.project.placements_of(book), ["Ch1"]);
    assert_eq!(app.session.project.workbooks[0].doc.folder, "", "home kept");
    assert_eq!(app.session.history.undo_label(), Some("Show in folder"));

    app.show_folder("Ch1");
    let linked = format!("{row} {IC_LINK}");
    let at = in_panel(&mut app, &linked)
        .expect("the linked copy is listed with its mark")
        .center();
    right_click_at(&mut app, at);
    let item = text_rect(&mut app, "Remove from this folder");
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.session.project.placements_of(book).is_empty());
    assert!(in_panel(&mut app, &linked).is_none());
}

/// A linked copy has a frame of its own in the folder: marked in its title, moved without
/// moving the frame in its home folder.
#[test]
fn a_linked_copy_has_its_own_marked_frame() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::AsSaved);
    let (book, _) = ids(&app);
    app.session.show_in_folder(book, "Ch1").unwrap();
    let home = app.session.project.frame(book).expect("placed at home");
    show(&mut app, "Ch1", Tab::Workbook(0));
    assert_eq!(app.current_folder, "Ch1", "opened where it is shown");
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    assert!(
        find_text(&mut app, |t| t.ends_with(IC_LINK)
            && t.contains(IC_WORKBOOK))
        .is_some()
    );

    let before = app.session.project.frame_in(book, "Ch1").expect("placed");
    let bar = title_bar(&mut app, Tab::Workbook(0));
    let from = egui::pos2(bar.left() + 40.0, bar.center().y);
    pointer_drag(&mut app, from, from + egui::vec2(30.0, 20.0));
    let after = app.session.project.frame_in(book, "Ch1").unwrap();
    assert_eq!(after.rect[0], before.rect[0] + 30);
    assert_eq!(after.rect[1], before.rect[1] + 20);
    assert_eq!(
        app.session.project.frame(book),
        Some(home),
        "home frame stays"
    );
}

/// A graph whose data lives in another folder has the provenance badge (not the link mark of
/// linked copies); its menu places a linked copy of the workbook here, which removes the
/// badge, and goes to the workbook in its home folder.
#[test]
fn the_badge_of_a_graph_places_its_source_and_goes_to_it() {
    let mut app = test_app();
    let (book, _) = ids(&app);
    app.session.set_folder(book, "raw").unwrap();
    show(&mut app, "", Tab::Graph(0));
    assert_eq!(foreign_sources(&app.session.project, 0, ""), [book]);
    let badge = find_text(&mut app, |t| t == IC_PROVENANCE).expect("badge drawn");
    click_at(&mut app, badge.center(), 1);
    run_frame(&mut app, vec![]);
    let place = text_rect(&mut app, "Place linked copy here");
    click_at(&mut app, place.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.placements_of(book), [""]);
    assert!(app.session.project.frame_in(book, "").is_some(), "placed");
    assert_eq!(app.current_folder, "");

    // Linked here: no badge any more; it comes back when the copy is removed.
    show(&mut app, "", Tab::Graph(0));
    assert!(foreign_sources(&app.session.project, 0, "").is_empty());
    assert!(find_text(&mut app, |t| t == IC_PROVENANCE).is_none());
    command(&mut app, Cmd::Undo).unwrap();
    show(&mut app, "", Tab::Graph(0));
    let badge = find_text(&mut app, |t| t == IC_PROVENANCE).expect("badge drawn");
    click_at(&mut app, badge.center(), 1);
    run_frame(&mut app, vec![]);
    let go = text_rect(&mut app, "Go to workbook");
    click_at(&mut app, go.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "raw");
    assert_eq!(front(&app), Some(Tab::Workbook(0)));

    // Data at home: no badge.
    assert!(foreign_sources(&app.session.project, 0, "raw").is_empty());
}

/// The commands act on the linked copy in front: Show in folder… asks for the folder, Go to
/// home folder, Remove from this folder and Unlink.
#[test]
fn commands_of_linked_copies() {
    let mut app = test_app();
    let (book, graph) = ids(&app);
    app.session.new_folder("", "Ch1").unwrap();
    show(&mut app, "", Tab::Graph(0));
    command(&mut app, Cmd::ShowInFolder).unwrap();
    assert_eq!(
        app.refs.show_in.as_ref().map(|s| s.folder.as_str()),
        Some("Ch1")
    );
    run_frame(&mut app, vec![]);
    let ok = text_rect(&mut app, "Show there");
    click_at(&mut app, ok.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.refs.show_in.is_none(), "closed after it worked");
    assert_eq!(app.session.project.placements_of(graph), ["Ch1"]);

    // Only a linked copy can be removed or unlinked.
    assert!(command(&mut app, Cmd::RemoveFromFolder).is_err());

    app.session.show_in_folder(book, "Ch1").unwrap();
    show(&mut app, "Ch1", Tab::Workbook(0));
    let msg = command(&mut app, Cmd::GoToHomeFolder).unwrap();
    assert!(msg.contains("home folder"), "{msg}");
    assert_eq!(app.current_folder, "");

    show(&mut app, "Ch1", Tab::Workbook(0));
    command(&mut app, Cmd::RemoveFromFolder).unwrap();
    assert!(app.session.project.placements_of(book).is_empty());
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(app.session.project.placements_of(book), ["Ch1"]);

    let n = app.session.project.workbooks.len();
    show(&mut app, "Ch1", Tab::Workbook(0));
    let msg = command(&mut app, Cmd::UnlinkCopy).unwrap();
    assert!(msg.contains("independent copy"), "{msg}");
    let p = &app.session.project;
    assert!(p.placements_of(book).is_empty());
    assert_eq!(p.workbooks.len(), n + 1);
    let copy = p.workbooks.last().unwrap();
    assert_eq!(copy.doc.folder, "Ch1");
    assert_eq!(front(&app), Some(Tab::Workbook(n)));
}

/// Deleting a document that is shown in other folders asks first; Cancel keeps it, Unlink the
/// others leaves an independent copy in each, Delete everywhere removes it; one undo step each.
#[test]
fn deleting_a_linked_document_asks_how() {
    let mut app = test_app();
    let (book, _) = ids(&app);
    app.session.show_in_folder(book, "Ch1").unwrap();
    app.session.show_in_folder(book, "Ch2").unwrap();
    let ctx = app.ctx.clone();
    let n = app.session.project.workbooks.len();

    app.apply(Action::Doc(DocOp::DeleteBook(0)), &ctx);
    assert_eq!(app.refs.delete.as_ref().map(|d| d.0), Some(book));
    assert_eq!(
        app.session.project.workbooks.len(),
        n,
        "waits for the answer"
    );
    assert!(find_text(&mut app, |t| t.contains("Ch1, Ch2")).is_some());
    let cancel = text_rect(&mut app, "Cancel");
    click_at(&mut app, cancel.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.refs.delete.is_none());
    assert_eq!(app.session.project.workbooks.len(), n);

    let steps = app.session.history.undo_len();
    app.apply(Action::Doc(DocOp::DeleteBook(0)), &ctx);
    let unlink = text_rect(&mut app, "Unlink the others");
    click_at(&mut app, unlink.center(), 1);
    run_frame(&mut app, vec![]);
    let p = &app.session.project;
    assert!(p.find(book).is_none(), "deleted");
    let homes: Vec<&str> = p.workbooks.iter().map(|w| w.doc.folder.as_str()).collect();
    assert_eq!(homes, ["Ch1", "Ch2"]);
    assert_eq!(app.session.history.undo_len(), steps + 1);

    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(app.session.project.placements_of(book), ["Ch1", "Ch2"]);
    app.apply(Action::Doc(DocOp::DeleteBook(0)), &ctx);
    let all = text_rect(&mut app, "Delete everywhere");
    click_at(&mut app, all.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.session.project.workbooks.is_empty());
}
