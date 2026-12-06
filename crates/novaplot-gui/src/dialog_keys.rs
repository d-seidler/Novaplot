//! Keyboard behaviour shared by all dialogs.
//!
//! - **Enter** runs the main button (Fit, Plot, Export, …), except while the focus is in a
//!   multi-line text field (there it inserts a line break; Ctrl/⌘+Enter still runs the main
//!   button) or a drop-down is open. A disabled main button ignores it.
//! - **Esc** closes the dialog: only the topmost one, and an open drop-down first.
//! - The focus starts in the first input field ([`first_field`]); Tab follows the layout.
//! - The main button is a filled accent button at the bottom right with Cancel to its left
//!   ([`DialogKeys::footer`]).
//!
//! A dialog calls [`DialogKeys::modal`] (or [`DialogKeys::window`] for a non-modal window) as
//! the first thing inside its content, before any widget can react to the keys.

use egui::{Id, Key, Modifiers, Order, Response, Ui};

/// Temp-data key of the layer whose first field is still to be focused.
fn focus_key() -> Id {
    Id::new("dialog_keys_focus_first")
}

/// Temp-data key marking widget `id` as a multi-line text field.
fn multiline_key(id: Id) -> Id {
    Id::new("dialog_keys_multiline").with(id)
}

/// Enter and Esc as they apply to one dialog in this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DialogKeys {
    /// Enter was pressed for this dialog: run the main button.
    pub enter: bool,
    /// Esc was pressed for this dialog: close it.
    pub escape: bool,
    /// The dialog is shown for the first frame.
    pub opened: bool,
}

/// What the user did in a dialog's button row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Footer {
    /// The main button was clicked or Enter was pressed (and the button is enabled).
    pub main: bool,
    /// Cancel was clicked or Esc was pressed.
    pub cancel: bool,
}

impl DialogKeys {
    /// The keys of a modal dialog ([`egui::Modal`]). Call it first inside the modal's
    /// content. Keys go only to the topmost modal.
    pub fn modal(ui: &Ui) -> Self {
        let layer = ui.layer_id();
        let top = ui
            .ctx()
            .memory(|m| m.top_modal_layer())
            .is_none_or(|t| t == layer);
        Self::read(ui, top, top)
    }

    /// The keys of a non-modal dialog window ([`egui::Window`]). Call it first inside the
    /// window's content. The window gets the keys while the focus is in it, or while nothing
    /// has the focus and it is the topmost window; never while a modal dialog is open.
    pub fn window(ui: &Ui) -> Self {
        let ctx = ui.ctx();
        let layer = ui.layer_id();
        let no_modal = ctx.memory(|m| m.top_modal_layer()).is_none();
        let (focus_here, top) = match ctx.memory(|m| m.focused()) {
            Some(id) => (
                ctx.read_response(id).map(|r| r.layer_id) == Some(layer),
                false,
            ),
            None => (
                false,
                ctx.memory(|m| m.areas().top_layer_id(Order::Middle)) == Some(layer),
            ),
        };
        let active = no_modal && (focus_here || top);
        Self::read(ui, active, active)
    }

    fn read(ui: &Ui, enter_active: bool, escape_active: bool) -> Self {
        let ctx = ui.ctx();
        let layer = ui.layer_id();
        title_line(ui);
        // A dialog shown in the frame before stayed open; otherwise it was just opened.
        let now = ctx.cumulative_frame_nr();
        let shown_id = Id::new("dialog_keys_shown").with(layer.id);
        let opened = ctx.data_mut(|d| {
            let last = d.get_temp::<u64>(shown_id);
            d.insert_temp(shown_id, now);
            last.is_none_or(|l| l + 1 < now)
        });
        if opened {
            ctx.data_mut(|d| d.insert_temp(focus_key(), layer));
        }
        let popup = egui::Popup::is_any_open(ctx);
        let in_multiline = ctx
            .memory(|m| m.focused())
            .is_some_and(|id| ctx.data(|d| d.get_temp::<()>(multiline_key(id)).is_some()));
        let enter = enter_active
            && !popup
            && ctx.input_mut(|i| {
                i.consume_key(Modifiers::COMMAND, Key::Enter)
                    || (!in_multiline && i.consume_key(Modifiers::NONE, Key::Enter))
            });
        let escape = escape_active
            && !popup
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        Self {
            enter,
            escape,
            opened,
        }
    }

    /// The main button: filled with the accent colour, `tip` as tooltip. True when it was
    /// clicked, or Enter was pressed, while `enabled`.
    pub fn main_button(&self, ui: &mut Ui, label: &str, tip: &str, enabled: bool) -> bool {
        let button = crate::theme::primary(ui, label);
        let r = ui
            .add_enabled(enabled, button)
            .on_hover_text(tip)
            .on_disabled_hover_text(tip);
        enabled && (r.clicked() || self.enter)
    }

    /// The button row: `extra` buttons on the left, Cancel and the main button (see
    /// [`Self::main_button`]) at the right. Esc counts as Cancel.
    pub fn footer(
        &self,
        ui: &mut Ui,
        label: &str,
        tip: &str,
        enabled: bool,
        extra: impl FnOnce(&mut Ui),
    ) -> Footer {
        let mut out = Footer {
            cancel: self.escape,
            ..Footer::default()
        };
        // The width of the dialog content so far: auto-sized windows would grow to their
        // maximum width if the row filled the available width.
        let row = ui.min_rect().width();
        ui.horizontal(|ui| {
            extra(ui);
            // Cancel is added before the main button so that Tab visits them left to right.
            let width = |ui: &Ui, text: &str| {
                let font = egui::TextStyle::Button.resolve(ui.style());
                ui.painter()
                    .layout_no_wrap(text.to_owned(), font, egui::Color32::PLACEHOLDER)
                    .size()
                    .x
                    + 2.0 * ui.spacing().button_padding.x
            };
            let needed = width(ui, "Cancel") + width(ui, label) + ui.spacing().item_spacing.x;
            let used = if ui.min_rect().width() > 0.0 {
                ui.min_rect().width() + ui.spacing().item_spacing.x
            } else {
                0.0
            };
            let free = row - used - needed - 1.0;
            if free.is_finite() && free > 0.0 {
                ui.add_space(free);
            }
            let control = crate::theme::tokens(ui.ctx()).control_size();
            let cancel = egui::Button::new("Cancel").min_size(control);
            if ui.add(cancel).on_hover_text("Close (Esc).").clicked() {
                out.cancel = true;
            }
            out.main = self.main_button(ui, label, tip, enabled);
        });
        out
    }
}

/// The menu each dialog is opened from, by the id of its modal or window: the title line of
/// the dialog is drawn in the colour of that menu's area ([`Menu::area`](crate::commands::Menu::area)).
pub const DIALOG_MENUS: &[(&str, crate::commands::Menu)] = {
    use crate::commands::Menu::*;
    &[
        ("formula_dialog", Data),
        ("plot_setup_window", Plot),
        ("export_dialog", File),
        ("import_dialog", File),
        ("find_dialog", Edit),
        ("go_to_row", Edit),
        ("report_dialog", Help),
    ]
};

/// The area of the dialog shown in layer `layer`, if it is one of [`DIALOG_MENUS`].
pub fn dialog_area(layer: egui::LayerId) -> Option<crate::theme::Area> {
    DIALOG_MENUS
        .iter()
        .find(|(name, _)| Id::new(*name) == layer.id)
        .map(|(_, menu)| menu.area())
}

/// Draws the title line of the dialog in `ui`'s layer: a stripe in its area colour along the
/// top edge (where the dialog was drawn last frame).
fn title_line(ui: &Ui) {
    let ctx = ui.ctx();
    let layer = ui.layer_id();
    let (Some(area), Some(rect)) = (dialog_area(layer), ctx.memory(|m| m.area_rect(layer.id)))
    else {
        return;
    };
    let t = crate::theme::tokens(ctx);
    let inset = t.radius + 2.0;
    let stripe = egui::Rect::from_min_max(
        egui::pos2(rect.left() + inset, rect.top()),
        egui::pos2(rect.right() - inset, rect.top() + crate::theme::TAB_STRIPE),
    );
    ctx.layer_painter(layer)
        .rect_filled(stripe, 0.0, t.area(area));
}

/// Gives `r` the keyboard focus if it is the first input field of a dialog shown for the
/// first frame. Call it for the first input field of the dialog.
pub fn first_field(ui: &Ui, r: &Response) {
    let layer = ui.layer_id();
    let pending = ui.ctx().data_mut(|d| {
        let pending = d.get_temp::<egui::LayerId>(focus_key()) == Some(layer);
        if pending {
            d.remove::<egui::LayerId>(focus_key());
        }
        pending
    });
    if pending {
        r.request_focus();
    }
}

/// Marks `r` as a multi-line text field: Enter in it inserts a line break instead of running
/// the main button.
pub fn multiline(ui: &Ui, r: &Response) {
    ui.ctx()
        .data_mut(|d| d.insert_temp(multiline_key(r.id), ()));
}

#[cfg(test)]
pub(crate) mod test_input {
    use egui::{Event, Key, Modifiers, RawInput};

    /// A key press.
    pub fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// One frame of an 1000 × 800 screen with `events`.
    pub fn input(events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 800.0),
            )),
            events,
            ..Default::default()
        }
    }

    /// Runs one frame with `events`; `show` shows the dialog and returns whether its main
    /// action ran.
    pub fn frame(
        ctx: &egui::Context,
        events: Vec<Event>,
        mut show: impl FnMut(&egui::Context) -> bool,
    ) -> bool {
        let mut ran = false;
        let mut out = ctx.run_ui(input(events), |ui| ran = show(ui.ctx()));
        out.textures_delta.clear();
        ran
    }

    /// Opens a dialog, presses Enter (the main action must run) and, opened again, Esc (the
    /// dialog must close). The focus must start in a field of the dialog.
    pub fn enter_and_escape<D>(
        name: &str,
        mut d: D,
        open: impl Fn(&mut D),
        show: impl Fn(&mut D, &egui::Context) -> bool,
        is_open: impl Fn(&D) -> bool,
    ) {
        let ctx = egui::Context::default();
        open(&mut d);
        for _ in 0..2 {
            assert!(
                !frame(&ctx, vec![], |c| show(&mut d, c)),
                "{name}: no action yet"
            );
        }
        assert!(is_open(&d), "{name}: open");
        assert!(
            ctx.memory(|m| m.focused()).is_some(),
            "{name}: the focus starts in a field"
        );
        assert!(
            frame(&ctx, vec![key(Key::Enter, Modifiers::NONE)], |c| show(
                &mut d, c
            )),
            "{name}: Enter runs the main button"
        );
        open(&mut d);
        for _ in 0..2 {
            frame(&ctx, vec![], |c| show(&mut d, c));
        }
        assert!(is_open(&d), "{name}: open again");
        frame(&ctx, vec![key(Key::Escape, Modifiers::NONE)], |c| {
            show(&mut d, c)
        });
        frame(&ctx, vec![], |c| show(&mut d, c));
        assert!(!is_open(&d), "{name}: Esc closes the dialog");
    }
}

#[cfg(test)]
mod tests {
    use super::test_input::{enter_and_escape, frame, key};
    use super::*;
    use novaplot_session::{Project, Session};

    #[test]
    fn every_dialog_runs_on_enter_and_closes_on_escape() {
        use crate::{
            export_dialog as ex, find_dialog as fi, import_dialog as im, plot_setup as ps,
            report_dialog as re,
        };
        let p = Project::demo();
        enter_and_escape(
            "export",
            ex::ExportDialog::default(),
            |d| d.open(&p, ex::ExportMode::Graph, 0, 0),
            |d, c| {
                let mut s = Session::new(Project::demo());
                d.show(c, &mut s).is_some() || d.error.is_some()
            },
            |d| d.open,
        );
        let wb = &p.workbooks[0];
        enter_and_escape(
            "find",
            fi::FindDialog::default(),
            |d| d.open(false, None, wb),
            |d, c| d.show(c, Some("B")).is_some(),
            |d| d.open,
        );
        let dir = std::env::temp_dir().join(format!("novaplot-dialog-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("a.csv");
        std::fs::write(&csv, "x,y\n1,2\n2,3\n").unwrap();
        enter_and_escape(
            "import",
            im::ImportDialog::default(),
            |d| d.open_files(vec![csv.clone()]),
            |d, c| matches!(d.show(c), Some(im::ImportEvent::Import { .. })),
            |d| d.open,
        );
        let _ = std::fs::remove_dir_all(&dir);
        enter_and_escape(
            "report",
            re::ReportDialog::default(),
            |d| {
                d.open();
                d.title = "Crash".into();
            },
            |d, c| d.show(c) == Some(re::ReportEvent::Send),
            |d| d.open,
        );
        enter_and_escape(
            "plot setup",
            ps::PlotSetup::default(),
            |d| d.open(&p, 0, &[1, 2], novaplot_session::PlotTarget::NewGraph),
            |d, c| matches!(d.show(c, &p, 0), Some(ps::SetupEvent::Plot { .. })),
            |d| d.open,
        );
    }

    /// QOL-104: the title line of a dialog is drawn in the area colour of its menu.
    #[test]
    fn title_line_in_the_area_colour() {
        let ctx = egui::Context::default();
        let area = crate::commands::Menu::Data.area();
        let color = crate::theme::tokens(&ctx).area(area);
        let mut stripe = false;
        for _ in 0..3 {
            let mut out = ctx.run_ui(test_input::input(vec![]), |ui| {
                egui::Modal::new(Id::new("formula_dialog")).show(ui.ctx(), |ui| {
                    DialogKeys::modal(ui);
                    ui.label("Smooth");
                });
            });
            out.textures_delta.clear();
            stripe = out.shapes.iter().any(|s| match &s.shape {
                egui::Shape::Rect(r) => r.fill == color && r.rect.height() == 2.0,
                _ => false,
            });
        }
        assert!(stripe);
        assert_eq!(
            dialog_area(egui::LayerId::new(
                Order::Foreground,
                Id::new("formula_dialog")
            )),
            Some(area)
        );
        assert_eq!(
            dialog_area(egui::LayerId::new(Order::Foreground, Id::new("other"))),
            None
        );
    }

    /// A disabled main button ignores Enter, and Esc goes to an open drop-down first.
    #[test]
    fn disabled_main_button_and_open_drop_down() {
        let ctx = egui::Context::default();
        // Returns (main, cancel).
        let show = |events, enabled: bool| {
            let mut cancel = false;
            let main = frame(&ctx, events, |c| {
                egui::Modal::new(Id::new("test_dialog"))
                    .show(c, |ui| {
                        let keys = DialogKeys::modal(ui);
                        let r = egui::ComboBox::from_id_salt("test_combo")
                            .selected_text("a")
                            .show_ui(ui, |ui| ui.label("b"));
                        first_field(ui, &r.response);
                        let f = keys.footer(ui, "Run", "", enabled, |_| {});
                        cancel = f.cancel;
                        f.main
                    })
                    .inner
            });
            (main, cancel)
        };
        let enter = || vec![key(Key::Enter, Modifiers::NONE)];
        let esc = || vec![key(Key::Escape, Modifiers::NONE)];
        show(vec![], true);
        assert_eq!(show(enter(), false), (false, false), "disabled");
        assert_eq!(show(enter(), true), (true, false), "enabled");
        egui::Popup::open_id(&ctx, Id::new("some_drop_down"));
        assert_eq!(show(enter(), true), (false, false), "drop-down open");
        egui::Popup::open_id(&ctx, Id::new("some_drop_down"));
        assert_eq!(
            show(esc(), true),
            (false, false),
            "Esc goes to the drop-down"
        );
        egui::Popup::close_all(&ctx);
        assert_eq!(show(esc(), true), (false, true), "then closes the dialog");
    }
}
