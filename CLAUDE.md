# Novaplot: instructions for agents

Pure-Rust application for scientific plotting and data analysis. Read `docs/FUNCTIONS.md`, `docs/ARCHITECTURE.md`
and `docs/ROADMAP.md` before you start; function IDs (e.g. `FIT-03`) refer to FUNCTIONS.md.

## Rules
- Novaplot takes ideas from many tools and has its own design: never name Origin/OriginLab in
  code, comments, docs, UI text, tests or commit messages, and do not describe features as
  copies of another product. Numerical references (SciPy, R, NIST, MATLAB conventions) are fine
  where they pin down a result.
- Cargo workspace: `crates/novaplot-*`, desktop binary in `apps/novaplot`.
- Respect the dependency direction in ARCHITECTURE.md §1. Never add a dependency on a crate
  higher in the stack (e.g. `novaplot-core` must not depend on `novaplot-plot`), and never add
  GUI dependencies outside `novaplot-gui` and `apps/novaplot`.
- Pure Rust: no C/C++ dependencies in default features. Licenses must be MIT/Apache-2.0 compatible.
- Declare shared external dependency versions in `[workspace.dependencies]` in the root
  `Cargo.toml`, and use `foo.workspace = true` in crates.
- Stay within the crate(s) you were assigned. If you need an API from another crate, add a
  minimal one and explain it in the commit message.
- Every public item has a doc comment. Numerical code has reference tests.
- Before finishing: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` must all pass.
- Commit with clear messages; tick off items in `docs/ROADMAP.md` you completed.

## macOS app
- `dist/Novaplot.app` is rebuilt in the background (release, ad-hoc signed) whenever `main`
  changes, by git hooks from `scripts/install-hooks.sh` (run once per clone). The build runs in
  `.worktrees/app`; its log is `dist/build.log`. Manual build: `scripts/macos/build-app.sh`.

## Releases
- `.github/workflows/release.yml` builds all three systems on a tag `v<version>` and publishes the
  release in this repository, with `latest.json` (update manifest: version, notes, per-system
  URL, size, SHA-256) as a release asset; the app reads
  `releases/latest/download/latest.json`.
- Steps: set the version in `Cargo.toml` (`[workspace.package]`), give the newest `CHANGELOG.md`
  section that version as heading (`## 0.1.1 (date)`), regenerate the help, run the full checks,
  push `main`, run CI on all systems (Actions › CI › Run workflow › all systems) and the
  cross-platform workflow, and only when both are green: `git tag -a v<version> -m "Novaplot
  <version>" && git push origin v<version>`. The tag must match the version.
- Commits use the author `Dennis <166596521+d-seidler@users.noreply.github.com>` (set in this
  clone's git config); never a private e-mail address.

## GUI and plot model conventions
- Every user action is one entry in `crates/novaplot-gui/src/commands.rs`: id, menu place(s)
  (`m(Menu, group)` or `s(Menu, group, "Submenu")`), icon id, label, description = tooltip,
  shortcuts, status, and after `=>` what else applies: `needs(N_GRAPH | …)` (when it is
  available), `scope(…)`, `bar(Toolbar::…)`, `ctx(P_… , group)` (right-click menus of graph
  parts), `frequent()`. Menus, toolbar, context menus, hotkeys, palette, help and the
  availability shown to users and AI clients come from there; do not build menus or enable
  checks by hand. Frequent actions get a shortcut; a shortcut is unique unless the scopes of
  its commands do not overlap. Ids and shortcuts are stored in `tests/data/commands.txt`;
  after a deliberate change run `NOVAPLOT_UPDATE_COMMANDS=1 cargo test -p novaplot-gui commands`.
- Icons come from one set (`crates/novaplot-gui/src/icons.rs`, ARCHITECTURE.md §5.6): a command's
  icon is its `Icon` id, any other icon a constant `IC_…`; colours come from the design tokens
  (`theme::tokens(ui.ctx())`, §5.5). Do not write glyphs or colours into views.
- Every editable object implements `Inspect` via `inspectable!` with a label and help text for
  each property. Then it automatically appears in the inspector, tooltips, scripts, copy/paste
  format and the help page.
- Every user-visible change gets a line in `CHANGELOG.md`. Then regenerate the help:
  `NOVAPLOT_UPDATE_HELP=1 cargo test -p novaplot-gui help` (a test fails if `docs/HELP.md` is stale).
- Visual check without a display session: `NOVAPLOT_SCREENSHOT=out.png [NOVAPLOT_SELECT=<path>] [NOVAPLOT_POPUP=<path>]
  [NOVAPLOT_TAB=help|mcp|plot_setup|preferences] [NOVAPLOT_PALETTE=<query>] [NOVAPLOT_FORMULA=<formula>]
  [NOVAPLOT_FIT=<function id>[@<plot path>]] [NOVAPLOT_CURSORS=1|reader] cargo run -p novaplot`.
  This renders the UI on the CPU without a window, GPU or window server. Open the PNG with
  your image viewer. Headless defaults to the dark theme and two pixels per point. Set
  `NOVAPLOT_THEME=light|dark` or `NOVAPLOT_SCALE=<pixels per point>` to override these.
  Use `NOVAPLOT_SCREENSHOT_WINDOW=1` for a native-window screenshot on a desktop.
  `NOVAPLOT_OP=<operation id>[@<plot path>]` runs an analysis on a demo curve into its layer and
  selects the result (curve, or result sheet); `NOVAPLOT_KEEP=<function>[@<plot path>]` fits and
  keeps a fit and selects the fitted curve.
  `NOVAPLOT_ANNOTATE=demo` adds a callout, arrow, shaded region and dimension line (selected,
  with handles) to the demo graph. `NOVAPLOT_PRESENT=1` starts in presentation view.
- Where GUI code goes (`crates/novaplot-gui/src`, see ARCHITECTURE.md §5): the main window is the
  folder `app/` (one file per concern: `run.rs` runs commands, `actions.rs` applies what the UI
  pass collected, `dialogs.rs` shows the dialogs, `panels.rs`, `menus.rs`, `tabs.rs`, …); an MCP
  tool is one match arm in the file of its group in `mcp/tools/` plus its entry in
  `mcp/schema.rs`. Keep files below 2500 lines; put a new concern into a new file.
- GUI tests send the gesture the user makes, with the test kit `app/testkit.rs` (`test_app`,
  `click_at`, `right_click_at`, `pointer_drag`, `keys`, `type_text`, `drop_files`, `text_rect`).
  Tests of the main window go into their own file `app/tests/<topic>.rs` (add one `mod` line to
  `app/tests/mod.rs`), MCP tests into `mcp/tests/<group>.rs`; do not append to an existing
  test file of another topic.
- Report to the user with the window's `info` (done as asked), `warn` (worked, needs attention)
  and `fail` (did not work: toast with hint); in a dialog, set its `error` (drawn with
  `notices::banner`) and call `fail_in_dialog`, and keep the dialog open. A hint for an error
  text is one rule in `novaplot_session::notice::HINTS` (with a test that produces the text);
  the window and MCP both show it.
- Several graph parts can be selected (`Session::selected()`; ARCHITECTURE.md §5.3). A command
  that makes sense for many acts on all of them as one undo step; an inspector edit goes
  through `set_property_selected`; a change made on the canvas goes to one part
  (`Action::SetOne`). Selected worksheet rows are in `Session::row_selection`.
- A setting the user chooses is one field of `novaplot_session::prefs::Preferences` plus its
  line in `inspectable!` there (label and help); it then appears on the preferences page, in
  its search and in MCP. Read it with `session.prefs.get()`, change it with `prefs.edit` or
  `prefs.set`; the window applies changes in `follow_prefs`. Options a dialog remembers go
  into `prefs.set_last_options(id, json)`, import options into `set_import_options`. Tests and
  screenshot runs use an in-memory store and never touch `~/.novaplot/settings.json`.
- AI access (MCP, `crates/novaplot-gui/src/mcp/`) is generic: new commands in the registry and new
  inspectable objects are reachable by AI clients automatically. Model operations belong in
  `novaplot-session` (no UI code), so GUI and MCP share them. New kinds of data or documents need
  a matching MCP tool; check with `novaplot --mcp` (headless) or `--mcp-attach` (running window).
