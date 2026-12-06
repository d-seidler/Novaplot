//! The symbol picker of the in-place text editor (QOL-84): Greek letters and the signs used in
//! axis titles and labels (° ± × · µ Å ≤ ≥ → …), searchable by name. A click on a symbol (or
//! Enter on the first match) inserts it at the caret.

use egui::{Id, Key, Pos2};

/// The symbols the picker offers, with the name the search matches.
pub const SYMBOLS: &[(&str, &str)] = &[
    ("α", "alpha"),
    ("β", "beta"),
    ("γ", "gamma"),
    ("δ", "delta"),
    ("ε", "epsilon"),
    ("ζ", "zeta"),
    ("η", "eta"),
    ("θ", "theta"),
    ("ι", "iota"),
    ("κ", "kappa"),
    ("λ", "lambda"),
    ("µ", "mu micro"),
    ("ν", "nu"),
    ("ξ", "xi"),
    ("π", "pi"),
    ("ρ", "rho"),
    ("σ", "sigma"),
    ("τ", "tau"),
    ("υ", "upsilon"),
    ("φ", "phi"),
    ("χ", "chi"),
    ("ψ", "psi"),
    ("ω", "omega"),
    ("Γ", "Gamma capital"),
    ("Δ", "Delta capital"),
    ("Θ", "Theta capital"),
    ("Λ", "Lambda capital"),
    ("Ξ", "Xi capital"),
    ("Π", "Pi capital"),
    ("Σ", "Sigma capital sum"),
    ("Φ", "Phi capital"),
    ("Ψ", "Psi capital"),
    ("Ω", "Omega capital ohm"),
    ("°", "degree"),
    ("±", "plus minus"),
    ("∓", "minus plus"),
    ("×", "times multiply"),
    ("·", "middle dot multiply"),
    ("÷", "divide"),
    ("−", "minus"),
    ("Å", "angstrom"),
    ("‰", "per mille"),
    ("≤", "less or equal"),
    ("≥", "greater or equal"),
    ("≈", "approximately"),
    ("≠", "not equal"),
    ("∝", "proportional"),
    ("∞", "infinity"),
    ("→", "arrow right"),
    ("←", "arrow left"),
    ("↑", "arrow up"),
    ("↓", "arrow down"),
    ("↔", "arrow both"),
    ("√", "square root"),
    ("∫", "integral"),
    ("∑", "sum"),
    ("∂", "partial"),
    ("∇", "nabla"),
    ("ħ", "h bar planck"),
    ("′", "prime minute"),
    ("″", "double prime second"),
    ("…", "ellipsis"),
    ("²", "squared two superscript"),
    ("³", "cubed three superscript"),
    ("⁻¹", "inverse minus one superscript"),
];

/// The symbols whose name or character contains `query` (case-insensitive; an upper-case
/// query prefers capital letters: `Omega` lists Ω before ω).
pub fn matching(query: &str) -> Vec<(&'static str, &'static str)> {
    let q = query.trim();
    if q.is_empty() {
        return SYMBOLS.to_vec();
    }
    let lower = q.to_lowercase();
    let mut found: Vec<_> = SYMBOLS
        .iter()
        .copied()
        .filter(|(s, name)| *s == q || name.to_lowercase().contains(&lower))
        .collect();
    let capital = q.chars().next().is_some_and(char::is_uppercase);
    found.sort_by_key(|(s, name)| {
        let wanted_case = s.chars().next().is_some_and(char::is_uppercase) == capital;
        (!name.to_lowercase().starts_with(&lower), !wanted_case)
    });
    found
}

/// Shows the picker below `at` with its search field `query`; returns the symbol chosen this
/// frame. `focus` gives the search field the keyboard (when the picker opens). The screen
/// rectangle the picker covers is returned too.
pub fn show(
    ctx: &egui::Context,
    id: Id,
    at: Pos2,
    query: &mut String,
    focus: bool,
) -> (Option<&'static str>, egui::Rect) {
    let mut chosen = None;
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(230.0);
                let search = ui.add(
                    egui::TextEdit::singleline(query)
                        .id(id.with("search"))
                        .hint_text("Search symbols (alpha, degree…)")
                        .desired_width(220.0),
                );
                if focus {
                    search.request_focus();
                }
                let found = matching(query);
                if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    chosen = found.first().map(|(s, _)| *s);
                }
                egui::Grid::new(id.with("grid"))
                    .spacing([2.0, 2.0])
                    .show(ui, |ui| {
                        for (i, (s, name)) in found.iter().enumerate() {
                            let b = ui.add(egui::Button::new(*s).min_size(egui::vec2(24.0, 22.0)));
                            if b.on_hover_text(*name).clicked() {
                                chosen = Some(*s);
                            }
                            if i % 8 == 7 {
                                ui.end_row();
                            }
                        }
                    });
                if found.is_empty() {
                    ui.weak("No symbol of that name");
                }
            });
        });
    (chosen, area.response.rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_symbols_by_name() {
        assert_eq!(matching("deg")[0].0, "°");
        assert_eq!(matching("mu")[0].0, "µ");
        assert_eq!(matching("Omega")[0].0, "Ω");
        assert_eq!(matching("omega")[0].0, "ω");
        assert_eq!(matching("±")[0].0, "±");
        assert!(matching("arrow").iter().any(|(s, _)| *s == "→"));
        assert!(matching("no such thing").is_empty());
        assert_eq!(matching("").len(), SYMBOLS.len());
    }
}
