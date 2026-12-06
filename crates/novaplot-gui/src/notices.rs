//! Showing notices ([`novaplot_session::Notice`]): the error banner of a dialog, the toast over
//! the document, and the icon and colour of a level. Where a notice goes is decided by the
//! window (`app`): errors of a dialog stay in the dialog, everything else that failed or needs
//! attention shows as a toast, and all of it is kept in the Messages panel.

use crate::icons::*;
use egui::{Align2, Color32, RichText, Ui};
use novaplot_session::Notice;
use novaplot_session::notice::{Level, hint_for};

/// Source of notices that log what an AI client did.
pub const AI_SOURCE: &str = "ai";

/// Seconds a toast stays: long enough to read the hint, longer for errors.
pub fn toast_seconds(level: Level) -> f64 {
    match level {
        Level::Error => 10.0,
        _ => 6.0,
    }
}

/// Seconds a next-step toast (SI-14) stays while the pointer is not on it.
pub const NEXT_STEP_SECONDS: f64 = 8.0;

/// The text of the button that turns a next-step rule off.
pub const DONT_SUGGEST: &str = "Don't suggest this again";

/// The icon in front of a notice. Levels are never told apart by colour alone.
pub fn icon(n: &Notice) -> &'static str {
    if n.source.as_deref() == Some(AI_SOURCE) {
        return "AI";
    }
    match n.level {
        Level::Info => IC_INFO,
        Level::Success => IC_SUCCESS,
        Level::Warning => IC_WARNING,
        Level::Error => IC_ERROR,
    }
}

/// Text colour of a notice (`None`: the normal text colour): the state tokens of the theme
/// (`success`, `warning`, `error`), the link colour for what an AI client did.
pub fn color(n: &Notice, v: &egui::Visuals) -> Option<Color32> {
    if n.source.as_deref() == Some(AI_SOURCE) {
        return Some(v.hyperlink_color);
    }
    // The theme sets `warn_fg_color` and `error_fg_color` to its state tokens.
    match n.level {
        Level::Info => None,
        Level::Success => Some(crate::theme::Tokens::for_visuals(v).success),
        Level::Warning => Some(v.warn_fg_color),
        Level::Error => Some(v.error_fg_color),
    }
}

/// The colour that marks notice `n` (the edge of its toast): its state token, `info` for
/// plain information.
pub fn accent(n: &Notice, t: &crate::theme::Tokens) -> Color32 {
    match n.level {
        _ if n.source.as_deref() == Some(AI_SOURCE) => t.link,
        Level::Info => t.info,
        Level::Success => t.success,
        Level::Warning => t.warning,
        Level::Error => t.error,
    }
}

/// `text` of notice `n` in its colour.
pub fn rich(n: &Notice, text: impl Into<String>, v: &egui::Visuals) -> RichText {
    let t = RichText::new(text);
    match color(n, v) {
        Some(c) => t.color(c),
        None => t,
    }
}

/// The error of a dialog, shown in the dialog above its buttons: what went wrong and, if a
/// hint is known for it, what to do. The dialog stays open so the input can be corrected.
pub fn banner(ui: &mut Ui, error: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(IC_ERROR).color(ui.visuals().error_fg_color));
        ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
    });
    if let Some(hint) = hint_for(error) {
        ui.label(RichText::new(hint).weak());
    }
}

/// What the user did with a toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastEvent {
    /// Closed it.
    Dismiss,
    /// Clicked its text: select the object it is about.
    GoTo,
    /// Clicked its action button.
    Action,
    /// Clicked next-step button `i` of the notice's `actions` (SI-14).
    Next(usize),
    /// Clicked "Don't suggest this again" (turns the notice's `next_rule` off).
    DontSuggest,
    /// Nothing clicked, but the pointer rests on it: it stays.
    Hovered,
}

/// Draws notice `n` as a toast at the bottom of `area` (the document area), above everything
/// in it, with a button labelled `action` if given and a button for each of the notice's
/// next-step `actions`. Returns what the user did with it.
pub fn toast(
    ctx: &egui::Context,
    n: &Notice,
    area: egui::Rect,
    action: Option<&str>,
) -> Option<ToastEvent> {
    let mut event = None;
    let shown = egui::Area::new(egui::Id::new("notice_toast"))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(area.center_bottom() - egui::vec2(0.0, 12.0))
        .show(ctx, |ui| {
            let t = crate::theme::tokens(ctx);
            let frame = egui::Frame::popup(ui.style())
                .stroke(egui::Stroke::new(t.border_width, accent(n, &t)));
            frame.show(ui, |ui| {
                ui.set_max_width((area.width() - 40.0).clamp(160.0, 560.0));
                ui.horizontal(|ui| {
                    ui.label(rich(n, icon(n), ui.visuals()));
                    ui.vertical(|ui| {
                        let text = egui::Label::new(rich(n, &n.text, ui.visuals())).wrap();
                        let r = if n.target.is_some() {
                            ui.add(text.sense(egui::Sense::click()))
                                .on_hover_text("Click to select what this is about.")
                        } else {
                            ui.add(text)
                        };
                        if r.clicked() {
                            event = Some(ToastEvent::GoTo);
                        }
                        if let Some(hint) = &n.hint {
                            ui.add(egui::Label::new(RichText::new(hint).weak()).wrap());
                        }
                        if !n.actions.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                for (i, a) in n.actions.iter().enumerate() {
                                    if ui.small_button(a.label).clicked() {
                                        event = Some(ToastEvent::Next(i));
                                    }
                                }
                            });
                        }
                        if n.next_rule.is_some()
                            && ui
                                .add(egui::Link::new(RichText::new(DONT_SUGGEST).small().weak()))
                                .on_hover_text(
                                    "Turn this hint off. Preferences › Interaction turns all of them off or back on.",
                                )
                                .clicked()
                        {
                            event = Some(ToastEvent::DontSuggest);
                        }
                    });
                    if let Some(label) = action
                        && ui.button(label).clicked()
                    {
                        event = Some(ToastEvent::Action);
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text("Close (the message stays in View › Messages).")
                        .clicked()
                    {
                        event = Some(ToastEvent::Dismiss);
                    }
                });
            });
        });
    let hovered = ctx
        .pointer_hover_pos()
        .is_some_and(|p| shown.response.rect.contains(p));
    event.or(hovered.then_some(ToastEvent::Hovered))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_have_their_own_icon_and_errors_stay_longer() {
        let all = [
            Notice::info("a"),
            Notice::success("a"),
            Notice::warning("a"),
            Notice::error("a"),
            Notice::info("a").from_source(AI_SOURCE),
        ];
        let icons: std::collections::HashSet<_> = all.iter().map(icon).collect();
        assert_eq!(icons.len(), all.len());
        let v = egui::Visuals::dark();
        assert_eq!(color(&all[0], &v), None);
        assert_eq!(color(&all[3], &v), Some(v.error_fg_color));
        assert!(toast_seconds(Level::Error) > toast_seconds(Level::Warning));
    }

    /// QOL-104: notices use the state tokens, readable on every surface of both themes.
    #[test]
    fn notices_use_the_state_tokens() {
        use crate::theme::{Tokens, contrast};
        for dark in [true, false] {
            let t = Tokens::of(dark, Default::default());
            let mut v = egui::Visuals::light();
            t.apply_to(&mut v);
            v.dark_mode = dark;
            let [info, success, warning, error] = [
                Notice::info("a"),
                Notice::success("a"),
                Notice::warning("a"),
                Notice::error("a"),
            ];
            assert_eq!(color(&success, &v), Some(t.success));
            assert_eq!(color(&warning, &v), Some(t.warning));
            assert_eq!(color(&error, &v), Some(t.error));
            assert_eq!(accent(&info, &t), t.info);
            assert_eq!(accent(&error, &t), t.error);
            for n in [&info, &success, &warning, &error] {
                for bg in [t.window, t.panel, t.raised] {
                    assert!(contrast(accent(n, &t), bg) >= 4.5, "{dark} {:?}", n.level);
                }
            }
        }
    }

    /// The banner shows the error and the hint for it.
    #[test]
    fn banner_shows_error_and_hint() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            banner(ui, "Open a workbook first.");
        });
        out.textures_delta.clear();
        let texts: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "Open a workbook first."));
        assert!(
            texts.iter().any(|t| t.contains("New workbook")),
            "{texts:?}"
        );
    }
}
