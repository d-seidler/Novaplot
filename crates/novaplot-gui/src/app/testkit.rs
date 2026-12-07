//! Test kit for GUI tests: the window on a project without autosave or MCP, frames with
//! input events, and gestures (clicks, drags, keys, typing, file drops) at screen positions
//! or at drawn texts.
//!
//! Tests of the main window live in `app/tests/<topic>.rs` and see the window's private
//! state; tests of other modules use the kit as `crate::app::testkit` together with
//! [`session`] and [`session_mut`].
//!
//! A gesture test has three steps: build the window ([`test_app`], [`empty_app`]), send the
//! gesture the user would make ([`click_at`], [`pointer_drag`], [`keys`], [`type_text`],
//! [`drop_files`]; positions from [`text_rect`] or [`find_text`]), then check the project in
//! [`session`].

use super::*;

/// Size of the test window in points.
pub(crate) const SCREEN: egui::Vec2 = egui::vec2(1200.0, 800.0);

/// The window on the demo project, without autosave.
pub(crate) fn test_app() -> NovaplotApp {
    app_on(Project::demo())
}

/// The window on an empty project, without autosave.
pub(crate) fn empty_app() -> NovaplotApp {
    app_on(Project::default())
}

/// The window on `project`, without autosave.
pub(crate) fn app_on(project: Project) -> NovaplotApp {
    let mut app = NovaplotApp::with_session(egui::Context::default(), Session::new(project));
    app.autosave.enabled = false;
    // Tests never start other Novaplot processes.
    app.launch_window = |_| Err("Tests do not open new windows.".into());
    app
}

/// The egui context of the window (for tests outside `app`).
pub(crate) fn app_ctx(app: &NovaplotApp) -> egui::Context {
    app.ctx.clone()
}

/// The session of the window (for tests outside `app`).
pub(crate) fn session(app: &NovaplotApp) -> &Session {
    &app.session
}

/// The session of the window, to prepare a project state (for tests outside `app`).
pub(crate) fn session_mut(app: &mut NovaplotApp) -> &mut Session {
    &mut app.session
}

/// Runs a command as the menu does and returns its message.
pub(crate) fn command(app: &mut NovaplotApp, cmd: Cmd) -> Result<String, String> {
    let ctx = app.ctx.clone();
    let id = spec(cmd).id;
    let audit = audited_edit(id).then(|| UndoCheck::before(&app.session));
    let result = app.run(cmd, &ctx);
    if let Some(check) = audit
        && result.is_ok()
    {
        check.verify(&app.session, id);
    }
    result
}

/// Inventory exercised by the existing GUI and protocol fixtures.
pub(crate) const UNDO_AUDIT: &str = include_str!("../../../../docs/design/undo-audit-2026-12.md");

/// Whether this entry edits the project directly or on Apply.
pub(crate) fn audited_edit(id: &str) -> bool {
    let prefix = format!("| `{id}` | Project");
    UNDO_AUDIT.lines().any(|line| line.starts_with(&prefix))
}

/// Captures a fixture before a command or MCP call. Replay uses a separate session so the
/// next interaction in the fixture retains the actual selection, history and merge timer.
pub(crate) struct UndoCheck {
    before: Project,
    steps: usize,
    cursor: (u64, u64),
}

impl UndoCheck {
    pub(crate) fn before(s: &Session) -> Self {
        Self {
            before: s.project.clone(),
            steps: s.history.undo_len() + s.history.trimmed(),
            cursor: (s.history.state_id(), s.history.generation()),
        }
    }

    pub(crate) fn verify(self, s: &Session, action: &str) {
        if s.project == self.before {
            assert_eq!(
                self.cursor,
                (s.history.state_id(), s.history.generation()),
                "{action}"
            );
            return;
        }
        assert_eq!(
            s.history.undo_len() + s.history.trimmed(),
            self.steps + 1,
            "{action}"
        );
        let label = s.history.undo_label().expect("an edit has a label");
        assert!(!label.trim().is_empty(), "{action}");
        let mut replay = Session::new(s.project.clone());
        replay.history = s.history.clone();
        replay.execute("edit.undo").unwrap();
        assert_same_project(
            &replay.project,
            &expected_replay(self.before, &s.project),
            action,
        );
        assert_eq!(replay.history.redo_label(), Some(label), "{action}");
        replay.execute("edit.redo").unwrap();
        assert_same_project(&replay.project, &s.project, action);
    }

    pub(crate) fn rejected(self, s: &Session, action: &str) {
        assert_same_project(&s.project, &self.before, action);
        assert_eq!(
            self.cursor,
            (s.history.state_id(), s.history.generation()),
            "{action}"
        );
    }
}

/// Reference manifest for replay. Check every field, including the current z order and
/// display state for placements open on both sides of the transition.
pub(crate) fn expected_replay(mut recorded: Project, live: &Project) -> Project {
    use novaplot_session::{Frame, FrameState};
    for doc in recorded
        .workbooks
        .iter_mut()
        .map(|w| &mut w.doc)
        .chain(recorded.graphs.iter_mut().map(|g| &mut g.doc))
        .chain(recorded.notes.iter_mut().map(|n| &mut n.doc))
    {
        let frame = |folder: &str, recorded: &mut Option<Frame>| {
            if let Some(f) = recorded
                && f.state != FrameState::Hidden
                && let Some(view) = live
                    .frame_in(doc.id, folder)
                    .filter(|v| v.state != FrameState::Hidden)
            {
                f.z = view.z;
                f.state = view.state;
            }
        };
        frame(&doc.folder, &mut doc.frame);
        for p in &mut doc.also {
            frame(&p.folder, &mut p.frame);
        }
    }
    recorded
}

/// Checks the exact file manifest and the column data stored alongside it.
pub(crate) fn assert_same_project(actual: &Project, expected: &Project, action: &str) {
    let manifest = |p: &Project| novaplot_session::file::manifest_json(p).unwrap();
    assert_eq!(
        manifest(actual),
        manifest(expected),
        "{action}: project manifest"
    );
    assert_eq!(
        actual.workbooks, expected.workbooks,
        "{action}: column data"
    );
}

/// Performs one user gesture and replays its step through the window's Edit commands.
pub(crate) fn assert_undoable(
    app: &mut NovaplotApp,
    label: &str,
    gesture: impl FnOnce(&mut NovaplotApp),
) {
    let before = app.session.project.clone();
    let steps = app.session.history.undo_len();
    gesture(app);
    let after = app.session.project.clone();
    assert_ne!(before, after, "{label}: gesture did not edit the project");
    assert_eq!(app.session.history.undo_len(), steps + 1, "{label}");
    assert_eq!(app.session.history.undo_label(), Some(label));
    command(app, Cmd::Undo).unwrap();
    assert_same_project(
        &app.session.project,
        &expected_replay(before, &after),
        label,
    );
    assert_eq!(app.session.history.redo_label(), Some(label));
    command(app, Cmd::Redo).unwrap();
    assert_same_project(&app.session.project, &after, label);
}

// ------------------------------------------------------------------ frames

/// Input of one frame of the test window with `events`.
pub(crate) fn input(events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
        events,
        ..Default::default()
    }
}

/// Runs one frame of the whole window with `input` and returns what it drew.
pub(crate) fn frame(app: &mut NovaplotApp, input: egui::RawInput) -> egui::FullOutput {
    let ctx = app.ctx.clone();
    let mut out = ctx.run_ui(input, |ui| app.frame(ui));
    out.textures_delta.clear();
    out
}

/// Runs one frame of the whole window with `events`.
pub(crate) fn run_frame(app: &mut NovaplotApp, events: Vec<egui::Event>) {
    frame(app, input(events));
}

/// Waits until the preview jobs of the operation pane have finished and applies their
/// results (without a frame). Gestures and measurements start with it, so they see the pane
/// as the user does a moment after changing an option: a preview that arrived between the
/// frame a text was measured in and the frames of the click could otherwise change the pane
/// under the pointer (N-1). How the pane looks while a preview runs is tested with
/// `OpPane::forget_preview`.
pub(crate) fn await_previews(app: &mut NovaplotApp) {
    let owner = crate::op_host::PREVIEW_OWNER;
    let running =
        |app: &NovaplotApp| {
            app.session.jobs.running().iter().any(
                |j| matches!(&j.kind, novaplot_session::jobs::JobKind::Preview(o) if o == owner),
            )
        };
    let start = std::time::Instant::now();
    let ctx = app.ctx.clone();
    while running(app) {
        assert!(start.elapsed().as_secs() < 60, "the preview takes too long");
        std::thread::sleep(std::time::Duration::from_millis(1));
        app.poll_jobs(&ctx);
    }
}

// ------------------------------------------------------------------ what is drawn

/// The texts drawn in one frame of the whole window, in drawing order, with their screen
/// rectangles (after the operation pane's previews arrived, see [`await_previews`]).
pub(crate) fn texts(app: &mut NovaplotApp) -> Vec<(String, egui::Rect)> {
    await_previews(app);
    frame_texts(&frame(app, input(vec![])))
        .map(|(text, rect, _)| (text.to_owned(), rect))
        .collect()
}

/// Text, full text rectangle and paint clip from this frame, without advancing the clock.
pub(crate) fn frame_texts(
    out: &egui::FullOutput,
) -> impl Iterator<Item = (&str, egui::Rect, egui::Rect)> {
    out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => Some((
            t.galley.text(),
            t.galley.rect.translate(t.pos.to_vec2()),
            s.clip_rect,
        )),
        _ => None,
    })
}

/// Screen rectangle of the last text drawn that matches `find`, if any (the document area is
/// drawn after the panels).
pub(crate) fn find_text(app: &mut NovaplotApp, find: impl Fn(&str) -> bool) -> Option<egui::Rect> {
    texts(app)
        .into_iter()
        .rev()
        .find(|(t, _)| find(t))
        .map(|(_, r)| r)
}

/// Screen rectangle of the last text `text` drawn in one frame of the whole window.
pub(crate) fn text_rect(app: &mut NovaplotApp, text: &str) -> egui::Rect {
    find_text(app, |t| t == text).unwrap_or_else(|| panic!("'{text}' is not drawn"))
}

/// Texts drawn left of `x` in one frame of the whole window.
pub(crate) fn texts_left_of(app: &mut NovaplotApp, x: f32) -> Vec<String> {
    texts(app)
        .into_iter()
        .filter(|(_, r)| r.min.x < x)
        .map(|(t, _)| t)
        .collect()
}

// ------------------------------------------------------------------ keys

/// A key press without modifiers.
pub(crate) fn press(key: egui::Key) -> egui::Event {
    key_with(key, egui::Modifiers::NONE)
}

/// A key press with `modifiers`.
pub(crate) fn key_with(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// Presses `key` with `modifiers` and runs one more frame, so its effect is applied.
pub(crate) fn keys(app: &mut NovaplotApp, key: egui::Key, modifiers: egui::Modifiers) {
    run_frame(app, vec![key_with(key, modifiers)]);
    run_frame(app, vec![]);
}

/// Types `text` into the focused field, then one more frame.
pub(crate) fn type_text(app: &mut NovaplotApp, text: &str) {
    run_frame(app, vec![egui::Event::Text(text.into())]);
    run_frame(app, vec![]);
}

// ------------------------------------------------------------------ pointer

fn button_event(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// Clicks `button` at `p` `count` times (2 = double-click), one frame per press and release,
/// once the operation pane's previews arrived (see [`await_previews`]).
pub(crate) fn click_button_at(
    app: &mut NovaplotApp,
    p: egui::Pos2,
    button: egui::PointerButton,
    count: usize,
) {
    await_previews(app);
    run_frame(app, vec![egui::Event::PointerMoved(p)]);
    for _ in 0..count {
        run_frame(app, vec![button_event(p, button, true)]);
        run_frame(app, vec![button_event(p, button, false)]);
    }
}

/// Clicks (`count` = 1) or double-clicks (2) the primary button at `p`.
pub(crate) fn click_at(app: &mut NovaplotApp, p: egui::Pos2, count: usize) {
    click_button_at(app, p, egui::PointerButton::Primary, count);
}

/// Right-clicks at `p` (opens the context menu there), then one more frame so the menu is
/// drawn and its entries can be found with [`text_rect`].
pub(crate) fn right_click_at(app: &mut NovaplotApp, p: egui::Pos2) {
    click_button_at(app, p, egui::PointerButton::Secondary, 1);
    run_frame(app, vec![]);
}

/// Moves the pointer to `p` without a button and lets it rest there for `frames` frames
/// (1/60 s each), so hover effects and tooltips appear.
pub(crate) fn hover_at(app: &mut NovaplotApp, p: egui::Pos2, frames: usize) {
    run_frame(app, vec![egui::Event::PointerMoved(p)]);
    idle(app, frames.saturating_sub(1));
}

/// Moves the pointer from `a` to `b` with the primary button down (a click if `a == b`).
pub(crate) fn pointer_drag(app: &mut NovaplotApp, a: egui::Pos2, b: egui::Pos2) {
    button_drag(app, egui::PointerButton::Primary, a, b);
}

/// Moves the pointer from `a` to `b` with `button` down.
pub(crate) fn button_drag(
    app: &mut NovaplotApp,
    button: egui::PointerButton,
    a: egui::Pos2,
    b: egui::Pos2,
) {
    run_frame(app, vec![egui::Event::PointerMoved(a)]);
    run_frame(app, vec![button_event(a, button, true)]);
    if a != b {
        run_frame(app, vec![egui::Event::PointerMoved(a.lerp(b, 0.5))]);
        run_frame(app, vec![egui::Event::PointerMoved(b)]);
    }
    run_frame(app, vec![button_event(b, button, false)]);
    run_frame(app, vec![]);
}

/// Moves the pointer from `a` to `b` with the primary button down while Space is held.
pub(crate) fn space_drag(app: &mut NovaplotApp, a: egui::Pos2, b: egui::Pos2) {
    let space = |pressed| egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    run_frame(app, vec![egui::Event::PointerMoved(a), space(true)]);
    pointer_drag(app, a, b);
    run_frame(app, vec![space(false)]);
}

/// Shift+drags from `a` to `b` with the primary button (Shift held throughout).
pub(crate) fn shift_drag(app: &mut NovaplotApp, a: egui::Pos2, b: egui::Pos2) {
    drag_with_modifiers(app, a, b, egui::Modifiers::SHIFT);
}

/// Drags from `a` to `b` with the primary button and the given modifiers held throughout.
pub(crate) fn drag_with_modifiers(
    app: &mut NovaplotApp,
    a: egui::Pos2,
    b: egui::Pos2,
    modifiers: egui::Modifiers,
) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    let changed = egui::Event::ModifiersChanged;
    run_frame(app, vec![changed(modifiers), egui::Event::PointerMoved(a)]);
    run_frame(app, vec![button(a, true)]);
    run_frame(app, vec![egui::Event::PointerMoved(a.lerp(b, 0.5))]);
    run_frame(app, vec![egui::Event::PointerMoved(b)]);
    run_frame(app, vec![button(b, false)]);
    run_frame(app, vec![changed(egui::Modifiers::NONE)]);
}

/// Turns the wheel (two-finger scroll) by `delta` points at `p` with `modifiers`, then runs
/// a few frames while smooth scrolling spreads it (less than [`canvas::GESTURE_LATCH`]).
pub(crate) fn wheel_at(
    app: &mut NovaplotApp,
    p: egui::Pos2,
    delta: egui::Vec2,
    modifiers: egui::Modifiers,
) {
    run_frame(app, vec![egui::Event::PointerMoved(p)]);
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        modifiers,
        phase: egui::TouchPhase::Move,
    };
    run_frame(app, vec![egui::Event::PointerMoved(p), wheel]);
    for _ in 0..6 {
        run_frame(app, vec![]);
    }
}

/// Runs `n` frames without input (1/60 s each).
pub(crate) fn idle(app: &mut NovaplotApp, n: usize) {
    for _ in 0..n {
        run_frame(app, vec![]);
    }
}

/// Clicks the project panel entry whose text matches `find`.
pub(crate) fn click_panel_entry(app: &mut NovaplotApp, find: impl Fn(&str) -> bool) {
    let at = frame(app, input(vec![]))
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.pos.x < 150.0 && find(t.galley.text()) => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("panel entry");
    pointer_drag(app, at, at);
}

/// Opens the folded plot list of graph `g` in the project panel: a click on the triangle left
/// of its entry.
pub(crate) fn open_panel_plots(app: &mut NovaplotApp, g: usize) {
    let name = format!(
        "{} {}",
        crate::icons::IC_GRAPH,
        app.session.project.graphs[g].name
    );
    // The first one drawn: the panel comes before the tab with the same title.
    let entry = texts(app)
        .into_iter()
        .find(|(t, _)| *t == name)
        .expect("graph entry")
        .1;
    let toggle = egui::pos2(entry.min.x - 18.0, entry.center().y);
    click_at(app, toggle, 1);
    run_frame(app, vec![]);
}

/// Screen rectangle of the title bar of `tab`'s frame (or of the dock tab of a tool page)
/// as drawn in the last frame.
pub(crate) fn title_bar(app: &mut NovaplotApp, tab: Tab) -> egui::Rect {
    // A tool page in front of the workspace: its dock tab first, as the user would.
    if matches!(tab, Tab::Graph(_) | Tab::Workbook(_) | Tab::Note(_))
        && app.front_tab().is_some_and(|(path, _)| path.is_some())
    {
        let ws = title_bar(app, Tab::Workspace);
        click_at(app, ws.center(), 1);
    }
    let id = Id::new(("tab_rect", tab));
    let drawn = |app: &mut NovaplotApp| {
        app.ctx.data_mut(|d| d.remove::<egui::Rect>(id));
        run_frame(app, vec![]);
        app.ctx.data(|d| d.get_temp::<egui::Rect>(id))
    };
    if let Some(r) = drawn(app) {
        return r;
    }
    // Covered by a maximised frame (or closed): the user brings it up from the project panel.
    let ctx = app.ctx.clone();
    app.apply(Action::Open(tab), &ctx);
    drawn(app).expect("window is shown")
}

/// Clicks the title bar of `tab`'s frame (or the dock tab of a tool page) `times` times
/// with `button`.
pub(crate) fn click_tab(
    app: &mut NovaplotApp,
    tab: Tab,
    button: egui::PointerButton,
    times: usize,
) {
    let rect = title_bar(app, tab);
    click_button_at(app, rect.center(), button, times);
}

/// Clicks the title bar of `tab`'s frame once.
pub(crate) fn click_frame(app: &mut NovaplotApp, tab: Tab) {
    click_tab(app, tab, egui::PointerButton::Primary, 1);
}

/// Drags the title bar of `tab`'s frame by `delta` (screen points).
pub(crate) fn drag_frame(app: &mut NovaplotApp, tab: Tab, delta: egui::Vec2) {
    let rect = title_bar(app, tab);
    // Left of the middle, away from the buttons at the right end.
    let from = egui::pos2(rect.left() + rect.width() * 0.3, rect.center().y);
    pointer_drag(app, from, from + delta);
}

// ------------------------------------------------------------------ windows

/// Opens a secondary window showing `kind` (as Window › New window or Move to new window
/// do) and returns its index in `windows`.
pub(super) fn open_window(app: &mut NovaplotApp, kind: WindowKind) -> usize {
    app.open_window(kind)
}

/// Input of one frame of window `win` with `events`.
pub(crate) fn input_in(app: &NovaplotApp, win: usize, events: Vec<egui::Event>) -> egui::RawInput {
    let id = app.windows[win].id;
    let mut input = egui::RawInput {
        viewport_id: id,
        ..input(events)
    };
    input.viewports.insert(id, egui::ViewportInfo::default());
    input
}

/// Runs one frame of window `win` with `input` and returns what it drew: the whole frame
/// for the main window, the window's own pass for a secondary one (as the viewport renderer
/// runs it). Windows closed in it are removed afterwards.
pub(crate) fn frame_in(
    app: &mut NovaplotApp,
    win: usize,
    input: egui::RawInput,
) -> egui::FullOutput {
    if win == 0 {
        return frame(app, input);
    }
    let ctx = app.ctx.clone();
    let mut out = ctx.run_ui(input, |ui| {
        app.win = win;
        app.window_pass(ui);
        app.win = 0;
    });
    app.drop_closed_windows();
    out.textures_delta.clear();
    out
}

/// Runs one frame of window `win` with `events`.
pub(crate) fn run_frame_in(app: &mut NovaplotApp, win: usize, events: Vec<egui::Event>) {
    let input = input_in(app, win, events);
    frame_in(app, win, input);
}

/// Gives window `win` the focus, as the system does when the user clicks into it: one
/// frame of every window, in which `win` reports the focus and the others do not.
pub(crate) fn focus(app: &mut NovaplotApp, win: usize) {
    for w in 0..app.windows.len() {
        let mut input = input_in(app, w, vec![]);
        input.viewports.insert(
            app.windows[w].id,
            egui::ViewportInfo {
                focused: Some(w == win),
                ..Default::default()
            },
        );
        frame_in(app, w, input);
    }
}

/// The texts drawn in one frame of window `win`, with their screen rectangles.
pub(crate) fn texts_in(app: &mut NovaplotApp, win: usize) -> Vec<(String, egui::Rect)> {
    let input = input_in(app, win, vec![]);
    frame_in(app, win, input)
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((
                t.galley.text().to_owned(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect()
}

/// Screen rectangle of the last text `text` drawn in one frame of window `win`.
pub(crate) fn text_rect_in(app: &mut NovaplotApp, win: usize, text: &str) -> egui::Rect {
    texts_in(app, win)
        .into_iter()
        .rev()
        .find(|(t, _)| t == text)
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("'{text}' is not drawn in window {win}"))
}

/// Clicks the primary button at `p` in window `win` (`count` = 2: double-click).
pub(crate) fn click_at_in(app: &mut NovaplotApp, win: usize, p: egui::Pos2, count: usize) {
    run_frame_in(app, win, vec![egui::Event::PointerMoved(p)]);
    for _ in 0..count {
        let button = |pressed| button_event(p, egui::PointerButton::Primary, pressed);
        run_frame_in(app, win, vec![button(true)]);
        run_frame_in(app, win, vec![button(false)]);
    }
}

/// Moves the pointer from `a` to `b` with the primary button down in window `win`.
pub(crate) fn pointer_drag_in(app: &mut NovaplotApp, win: usize, a: egui::Pos2, b: egui::Pos2) {
    let button = |pos, pressed| button_event(pos, egui::PointerButton::Primary, pressed);
    run_frame_in(app, win, vec![egui::Event::PointerMoved(a)]);
    run_frame_in(app, win, vec![button(a, true)]);
    run_frame_in(app, win, vec![egui::Event::PointerMoved(a.lerp(b, 0.5))]);
    run_frame_in(app, win, vec![egui::Event::PointerMoved(b)]);
    run_frame_in(app, win, vec![button(b, false)]);
    run_frame_in(app, win, vec![]);
}

/// Presses `key` with `modifiers` in window `win` and runs one more frame of it.
pub(crate) fn keys_in(
    app: &mut NovaplotApp,
    win: usize,
    key: egui::Key,
    modifiers: egui::Modifiers,
) {
    run_frame_in(app, win, vec![key_with(key, modifiers)]);
    if win < app.windows.len() {
        run_frame_in(app, win, vec![]);
    }
}

// ------------------------------------------------------------------ files

/// A file dropped in a test.
#[derive(Debug)]
struct TestFile(std::path::PathBuf);

impl egui::DroppedFile for TestFile {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Drops `files` onto the window with the pointer at `p`.
pub(crate) fn drop_files(app: &mut NovaplotApp, p: egui::Pos2, files: &[&std::path::Path]) {
    let mut input = input(vec![egui::Event::PointerMoved(p)]);
    input.dropped_files = files
        .iter()
        .map(|f| {
            let h: egui::DroppedFileHandle = std::sync::Arc::new(TestFile(f.to_path_buf()));
            h
        })
        .collect();
    frame(app, input);
}

// ------------------------------------------------------------------ state of the window

/// The window in front (a tool page, or the document whose frame is in front).
pub(crate) fn front(app: &NovaplotApp) -> Option<Tab> {
    app.front_tab().map(|(_, t)| t)
}

/// All open windows: the tool pages of the dock, then the documents shown on a workspace
/// (graphs, then workbooks).
pub(crate) fn open_tabs(app: &NovaplotApp) -> Vec<Tab> {
    let tools = app
        .dock
        .iter_all_tabs()
        .map(|(_, t)| *t)
        .filter(|t| *t != Tab::Workspace);
    tools.chain(app.shown_frames()).collect()
}

/// The frame of `tab`'s document (for a sheet: of its workbook).
pub(crate) fn frame_of(app: &NovaplotApp, tab: Tab) -> novaplot_session::Frame {
    let owner = app.frame_owner(tab).expect("a document");
    app.session.project.frame(owner).expect("placed")
}

/// The presentation view of the presented graph.
pub(crate) fn presented(app: &NovaplotApp) -> &ViewState {
    let p = app.presentation.as_ref().expect("presenting");
    let Tab::Graph(g) = p.tab else {
        panic!("expected a presented graph")
    };
    &p.views[&g]
}

/// Y columns of the plots of layer `l` of graph `g`, in order.
pub(crate) fn ys(app: &NovaplotApp, g: usize, l: usize) -> Vec<String> {
    app.session.project.graphs[g].layers[l]
        .plots
        .iter()
        .map(|p| p.y_column.clone())
        .collect()
}

/// Applies a plot move as the window does when it is dropped.
pub(crate) fn apply_move(s: &mut Session, a: DropAction) {
    let DropAction::MovePlot {
        graph,
        layer,
        plot,
        to_graph,
        to_layer,
        to_index,
        copy,
    } = a
    else {
        panic!("not a move: {a:?}")
    };
    s.move_plot(graph, layer, plot, to_graph, to_layer, to_index, copy)
        .unwrap();
}

// ------------------------------------------------------------------ fit workbench

/// The model picker in the bar of the fit workbench: the topmost text naming its model
/// (leftmost of a row, before the suggestions).
pub(crate) fn fit_model_picker(app: &mut NovaplotApp) -> egui::Rect {
    let w = app
        .session
        .fit_workbench
        .as_ref()
        .expect("the workbench is open");
    let name =
        novaplot_session::fit_workbench::fit_model(&app.session.project, &w.request.function)
            .map_or_else(|| w.request.function.clone(), |m| m.name);
    texts(app)
        .into_iter()
        .filter(|(t, _)| *t == name)
        .map(|(_, r)| r)
        .min_by(|a, b| {
            (a.min.y.round(), a.min.x)
                .partial_cmp(&(b.min.y.round(), b.min.x))
                .unwrap()
        })
        .expect("the model picker")
}

/// Opens the model picker of the fit workbench and types `query` into its search field
/// (which has the focus when it opens), leaving the list open.
pub(crate) fn search_fit_models(app: &mut NovaplotApp, query: &str) {
    let picker = fit_model_picker(app);
    click_at(app, picker.center(), 1);
    run_frame(app, vec![]);
    type_text(app, query);
}

/// Picks the model `query` names in the fit workbench: opens the picker, types it and
/// presses Enter (the exact id, else the first match).
pub(crate) fn pick_fit_model(app: &mut NovaplotApp, query: &str) {
    search_fit_models(app, query);
    keys(app, egui::Key::Enter, egui::Modifiers::NONE);
    run_frame(app, vec![]);
}

/// Opens "Fit options" in the side bar of the fit workbench, if it is closed.
pub(crate) fn open_fit_options(app: &mut NovaplotApp) {
    if find_text(app, |t| t == "Weights").is_some() {
        return;
    }
    let header = find_text(app, |t| t.starts_with("Fit options")).expect("Fit options");
    click_at(app, header.center(), 1);
    run_frame(app, vec![]);
}

/// Scrolls the side bar of the fit workbench until `text` is drawn; returns where.
pub(crate) fn scroll_fit_side_to(app: &mut NovaplotApp, text: &str) -> egui::Rect {
    let at = find_text(app, |t| t == "Parameters")
        .expect("the side bar")
        .center();
    for _ in 0..30 {
        if let Some(r) = find_text(app, |t| t == text)
            && r.max.y < SCREEN.y - 40.0
        {
            return r;
        }
        wheel_at(app, at, egui::vec2(0.0, -60.0), egui::Modifiers::NONE);
    }
    panic!("'{text}' is not drawn in the side bar")
}
