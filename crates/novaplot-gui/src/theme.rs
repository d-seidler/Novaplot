//! The look of the user interface: the design tokens of the style "Lab" ([`Tokens`]: surfaces,
//! accent, area colours, states, shape) for the dark and the light theme, and egui's visuals
//! set from them. GUI code takes colours from [`tokens`] and never writes its own; the tests
//! here check the contrast of every text colour on every surface.

use egui::{Color32, Stroke, Theme, Visuals};

/// Applies the Novaplot colours to the dark and the light theme of `ctx`, with the look that
/// was chosen for it.
pub fn apply(ctx: &egui::Context) {
    set_look(ctx, look(ctx));
}

/// Colours of cursors A and B on the graph (drawn on the figure page, so the same in both
/// themes): orange and blue, distinguishable with common colour vision deficiencies.
pub const CURSOR_COLORS: [Color32; 2] = [
    Color32::from_rgb(224, 110, 0),
    Color32::from_rgb(0, 114, 189),
];

/// Background of the data reader's value tag.
pub const READER_TAG: Color32 = Color32::from_rgb(40, 40, 46);

/// Colours of the worksheet grid, derived from the theme's visuals. All fills are opaque, so
/// that the states never mix: one selection colour (strong in headers, lighter in cells),
/// a hover colour for headers, the header-row background, and text colours that stay readable
/// on all of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridColors {
    /// Background of the data cells.
    pub cell: Color32,
    /// Background of the label rows (long name, units, …) and the row numbers.
    pub label: Color32,
    /// Selected cells.
    pub selected: Color32,
    /// Header (and row number) of a whole selected column (row).
    pub header_selected: Color32,
    /// Header (and row number) of a column (row) with some selected cells.
    pub header_partly: Color32,
    /// Header under the pointer.
    pub header_hover: Color32,
    /// Outline of the cursor cell.
    pub cursor: Color32,
    /// Text on every fill above.
    pub text: Color32,
    /// Text of masked cells (struck through).
    pub masked: Color32,
}

/// Grid colours for visuals `v` (dark or light).
pub fn grid_colors(v: &Visuals) -> GridColors {
    let cell = v.panel_fill;
    let sel = v.selection.bg_fill;
    GridColors {
        cell,
        label: v.faint_bg_color,
        selected: cell.lerp_to_gamma(sel, 0.8),
        header_selected: sel,
        header_partly: v.faint_bg_color.lerp_to_gamma(sel, 0.35),
        header_hover: v.widgets.hovered.weak_bg_fill,
        cursor: v.selection.stroke.color,
        text: v.strong_text_color(),
        masked: if v.dark_mode {
            Color32::from_rgb(255, 130, 130)
        } else {
            Color32::from_rgb(176, 0, 0)
        },
    }
}

/// The accent colour: selection, focus, the main button and the active tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Accent {
    /// Blue `#2f7fd6` (the default).
    #[default]
    Blue,
    /// Teal `#12968a`.
    Teal,
    /// Violet `#7a5cd6`.
    Violet,
    /// Amber `#d9860b`.
    Amber,
    /// Graphite: a neutral accent for users who want no colour in the interface.
    Graphite,
}

impl Accent {
    /// All presets, in the order they are offered.
    pub const ALL: [Accent; 5] = [
        Accent::Blue,
        Accent::Teal,
        Accent::Violet,
        Accent::Amber,
        Accent::Graphite,
    ];

    /// Name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Accent::Blue => "Blue",
            Accent::Teal => "Teal",
            Accent::Violet => "Violet",
            Accent::Amber => "Amber",
            Accent::Graphite => "Graphite",
        }
    }

    /// The preset's colour.
    pub fn color(self) -> Color32 {
        match self {
            Accent::Blue => rgb(0x2f7fd6),
            Accent::Teal => rgb(0x12968a),
            Accent::Violet => rgb(0x7a5cd6),
            Accent::Amber => rgb(0xd9860b),
            Accent::Graphite => rgb(0x6b7688),
        }
    }
}

/// What a part of the interface is about. Each area has a colour taken from the default curve
/// palette (Okabe-Ito), so the interface and the figures belong together. Used in small doses
/// only: icon tints, the stripe on a document tab, the title line of a dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Area {
    /// Data and worksheets (green).
    Data,
    /// Graphs and plotting (blue).
    Graph,
    /// Analysis and fitting (orange).
    Analysis,
    /// Statistics (purple).
    Statistics,
    /// Drawing and annotations (rose).
    Draw,
    /// Files and editing (no colour of its own: the muted text colour).
    Neutral,
}

/// How much room controls take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Density {
    /// 28 point controls.
    #[default]
    Comfortable,
    /// 24 point controls.
    Compact,
}

/// The background around the figure page on the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Surround {
    /// The mid grey of the theme.
    #[default]
    Theme,
    /// Light grey in both themes.
    LightGrey,
    /// Dark grey in both themes.
    DarkGrey,
    /// White.
    White,
}

/// The choices of the user that the look depends on, besides light or dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Look {
    /// Accent colour.
    pub accent: Accent,
    /// User override for direct selection marks.
    pub selection_color: novaplot_session::prefs::HighlightColor,
    /// User override for related marks.
    pub related_color: novaplot_session::prefs::HighlightColor,
    /// Size of controls.
    pub density: Density,
    /// Background around the figure page.
    pub surround: Surround,
    /// Toolbar icons tinted with the colour of their menu's area ([`Tokens::area`]).
    pub colored_icons: bool,
    /// Toolbar buttons show their label under the icon.
    pub toolbar_labels: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            accent: Accent::default(),
            selection_color: Default::default(),
            related_color: Default::default(),
            density: Density::default(),
            surround: Surround::default(),
            colored_icons: true,
            toolbar_labels: false,
        }
    }
}

impl Look {
    /// The look the user chose in the preferences (section Appearance).
    pub fn from_prefs(p: &novaplot_session::prefs::Preferences) -> Self {
        use novaplot_session::prefs::{AccentChoice, DensityChoice, SurroundChoice};
        Self {
            selection_color: p.selection_color,
            related_color: p.related_color,
            accent: match p.accent {
                AccentChoice::Blue => Accent::Blue,
                AccentChoice::Teal => Accent::Teal,
                AccentChoice::Violet => Accent::Violet,
                AccentChoice::Amber => Accent::Amber,
                AccentChoice::Graphite => Accent::Graphite,
            },
            density: match p.density {
                DensityChoice::Comfortable => Density::Comfortable,
                DensityChoice::Compact => Density::Compact,
            },
            surround: match p.canvas_surround {
                SurroundChoice::Theme => Surround::Theme,
                SurroundChoice::Light => Surround::LightGrey,
                SurroundChoice::Dark => Surround::DarkGrey,
                SurroundChoice::White => Surround::White,
            },
            colored_icons: p.colored_icons,
            toolbar_labels: p.toolbar_labels,
        }
    }
}

/// The design tokens of the style "Lab": every colour and measure the interface is built
/// from. GUI code reads these (with [`tokens`]) instead of writing colours, so a change of
/// the style is a change here. Colours meant for text or icons (`text`, `muted`, `error`,
/// `warning`, `success`, `info`, `link`) have a contrast of at least 4.5 : 1 on `window`,
/// `panel` and `raised`; a test checks it for every accent in both themes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tokens {
    /// Dark theme.
    pub dark: bool,
    /// Background of the window behind the panels, and of input fields.
    pub window: Color32,
    /// Background of panels, worksheets and menus.
    pub panel: Color32,
    /// Background of raised parts: header rows, dialogs and popups in the dark theme, buttons.
    pub raised: Color32,
    /// Lines between and around parts.
    pub border: Color32,
    /// Text.
    pub text: Color32,
    /// Text of less weight: units, hints, disabled entries.
    pub muted: Color32,
    /// Around the figure page on the canvas: a mid grey, so that the strongest contrast of
    /// the window is in the figure and not around it.
    pub surround: Color32,
    /// The accent as a fill: the main button, the active tool, a selected entry.
    pub accent: Color32,
    /// Text and icons on `accent`.
    pub on_accent: Color32,
    /// Background of selected cells and selected text (the accent, toned down).
    pub selection: Color32,
    /// Full-strength stroke for the direct selection.
    pub selected_outline: Color32,
    /// The accent as text: links, the outline of the cursor cell, focus.
    pub link: Color32,
    /// Something failed. States are never told apart by colour alone: add an icon.
    pub error: Color32,
    /// Something needs attention.
    pub warning: Color32,
    /// Something worth noticing worked.
    pub success: Color32,
    /// Neutral information (the accent as text).
    pub info: Color32,
    /// A second highlight, for things related to the selection, e.g. the workbooks a selected
    /// graph uses; never the accent. Full strength for outlines; rows use
    /// [`related_fill`](Self::related_fill).
    pub related: Color32,
    /// Corner radius of controls, in points.
    pub radius: f32,
    /// Width of borders, in points.
    pub border_width: f32,
    /// The grid all distances are multiples of, in points.
    pub grid: f32,
    /// Height of controls, in points (see [`Density`]).
    pub control: f32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn highlight_color(choice: novaplot_session::prefs::HighlightColor, theme: Color32) -> Color32 {
    use novaplot_session::prefs::HighlightColor::*;
    match choice {
        Theme => theme,
        Blue => Accent::Blue.color(),
        Teal => Accent::Teal.color(),
        Violet => Accent::Violet.color(),
        Amber => Accent::Amber.color(),
        Magenta => RELATED,
    }
}

/// The hue of [`Tokens::related`]: magenta, apart from every accent and from the state colours.
const RELATED: Color32 = rgb(0xc2409a);

/// WCAG relative luminance of an sRGB colour.
fn luminance(c: Color32) -> f64 {
    let lin = |u: u8| {
        let x = f64::from(u) / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// WCAG contrast ratio of two colours (1 to 21).
pub fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `c`, moved towards `to` in small steps until its contrast on every colour of `on` is at
/// least `ratio` (or `to` is reached).
fn readable(c: Color32, to: Color32, on: &[Color32], ratio: f64) -> Color32 {
    (0..=20)
        .map(|k| c.lerp_to_gamma(to, k as f32 / 20.0))
        .find(|x| on.iter().all(|bg| contrast(*x, *bg) >= ratio))
        .unwrap_or(to)
}

impl Tokens {
    /// The tokens of the dark or the light theme with the choices of `look`.
    pub fn of(dark: bool, look: Look) -> Self {
        let (window, panel, raised, border, text, muted, surround) = if dark {
            (
                rgb(0x1b1f27),
                rgb(0x232833),
                rgb(0x2c3340),
                rgb(0x3a4252),
                rgb(0xe6e9ef),
                rgb(0x9aa4b5),
                rgb(0x3b4250),
            )
        } else {
            (
                rgb(0xf3f5f8),
                rgb(0xffffff),
                rgb(0xeef1f5),
                rgb(0xd5dbe4),
                rgb(0x1c2330),
                rgb(0x5b6678),
                rgb(0xd9dee6),
            )
        };
        let surfaces = [window, panel, raised];
        // Colours used as text move towards the text colour until they can be read.
        let as_text = |c: Color32| readable(c, text, &surfaces, 4.5);
        let base = look.accent.color();
        // The main button: white text where the accent is dark enough for it, else dark
        // text; the fill is adjusted until the text reads well.
        let (white, ink) = (Color32::WHITE, rgb(0x10141c));
        let on_accent = if contrast(base, white) >= 3.0 {
            white
        } else {
            ink
        };
        let away = if on_accent == white { ink } else { white };
        let accent = readable(base, away, &[on_accent], 4.5);
        let selected_base = highlight_color(look.selection_color, base);
        let selection = readable(
            panel.lerp_to_gamma(selected_base, if dark { 0.5 } else { 0.45 }),
            panel,
            &[text],
            7.0,
        );
        Self {
            dark,
            window,
            panel,
            raised,
            border,
            text,
            muted: as_text(muted),
            surround: match look.surround {
                Surround::Theme => surround,
                Surround::LightGrey => rgb(0xd9dee6),
                Surround::DarkGrey => rgb(0x3b4250),
                Surround::White => Color32::WHITE,
            },
            accent,
            on_accent,
            selection,
            selected_outline: if look.selection_color
                == novaplot_session::prefs::HighlightColor::Theme
            {
                accent
            } else {
                readable(selected_base, text, &surfaces, 3.0)
            },
            link: as_text(base),
            error: as_text(rgb(0xd64545)),
            warning: as_text(rgb(0xd9860b)),
            success: as_text(rgb(0x2e9e5b)),
            info: as_text(base),
            related: readable(
                highlight_color(look.related_color, RELATED),
                text,
                &surfaces,
                3.0,
            ),
            radius: 6.0,
            border_width: 1.0,
            grid: 8.0,
            control: match look.density {
                Density::Comfortable => 28.0,
                Density::Compact => 24.0,
            },
        }
    }

    /// The tokens that match visuals `v`, with the default look: for code that has only the
    /// visuals. Surfaces and states are right for every look; the accent may differ.
    pub fn for_visuals(v: &Visuals) -> Self {
        Self::of(v.dark_mode, Look::default())
    }

    /// Background of rows related to the selection ([`related`](Self::related), toned down
    /// as `selection` is from the accent): `text` stays readable on it.
    pub fn related_fill(&self) -> Color32 {
        readable(
            self.panel
                .lerp_to_gamma(self.related, if self.dark { 0.45 } else { 0.3 }),
            self.panel,
            &[self.text],
            7.0,
        )
    }

    /// The fill a list row gets behind its selectable label: [`related_fill`](Self::related_fill)
    /// for a row related to the selection, else none (a selected row has the selection fill of
    /// its label, which wins over related).
    pub fn related_row_fill(&self, selected: bool, related: bool) -> Option<Color32> {
        (related && !selected).then(|| self.related_fill())
    }

    /// The colour of `area`, readable as an icon or a stripe on every surface (3 : 1).
    pub fn area(&self, area: Area) -> Color32 {
        let c = match area {
            Area::Data => rgb(0x009e73),
            Area::Graph => rgb(0x0072b2),
            Area::Analysis => rgb(0xd55e00),
            Area::Statistics => rgb(0x8b62c9),
            Area::Draw => rgb(0xcc79a7),
            Area::Neutral => return self.muted,
        };
        readable(c, self.text, &[self.window, self.panel, self.raised], 3.0)
    }

    /// Sets the colours and shapes of `v` from the tokens.
    pub fn apply_to(&self, v: &mut Visuals) {
        let t = self;
        let strong = if t.dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        // A surface for controls: the raised surface, a step towards the text per state.
        let step = |k: f32| t.raised.lerp_to_gamma(t.text, k);
        let line = |k: f32| Stroke::new(t.border_width, t.border.lerp_to_gamma(t.text, k));
        v.panel_fill = t.panel;
        v.window_fill = if t.dark { t.raised } else { t.panel };
        v.window_stroke = line(0.25);
        v.faint_bg_color = t.raised;
        v.extreme_bg_color = t.window;
        v.code_bg_color = step(0.06);
        v.weak_text_alpha = 0.72;
        v.error_fg_color = t.error;
        v.warn_fg_color = t.warning;
        v.hyperlink_color = t.link;
        v.selection.bg_fill = t.selection;
        v.selection.stroke = Stroke::new(1.0, strong.lerp_to_gamma(t.selected_outline, 0.25));
        let radius = egui::CornerRadius::same(t.radius as u8);
        v.menu_corner_radius = radius;
        v.window_corner_radius = egui::CornerRadius::same(t.radius as u8 + 2);
        let w = &mut v.widgets;
        for part in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            part.corner_radius = radius;
        }
        w.noninteractive.bg_fill = t.panel;
        w.noninteractive.weak_bg_fill = t.panel;
        w.noninteractive.bg_stroke = line(0.0);
        w.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
        w.inactive.bg_fill = step(0.12);
        w.inactive.weak_bg_fill = step(0.08);
        w.inactive.bg_stroke = line(0.15);
        w.inactive.fg_stroke = Stroke::new(1.0, t.text.lerp_to_gamma(strong, 0.5));
        w.hovered.bg_fill = step(0.2);
        w.hovered.weak_bg_fill = step(0.16);
        w.hovered.bg_stroke = line(0.6);
        w.hovered.fg_stroke = Stroke::new(1.5, strong);
        w.active.bg_fill = step(0.28);
        w.active.weak_bg_fill = step(0.24);
        w.active.bg_stroke = Stroke::new(t.border_width, t.link);
        w.active.fg_stroke = Stroke::new(2.0, strong);
        w.open.bg_fill = step(0.12);
        w.open.weak_bg_fill = step(0.08);
        w.open.bg_stroke = line(0.15);
        w.open.fg_stroke = Stroke::new(1.0, t.text.lerp_to_gamma(strong, 0.5));
    }

    /// Sets the measures of `s` from the tokens: distances come from the
    /// [`grid`](Self::grid), three quarters of it when compact. Rows of lists, trees and menus
    /// keep [`ROW`]: egui sizes them like buttons, and taller rows would push entries out of
    /// the lists in the panels. The buttons that are controls (toolbar, the button row of a
    /// dialog) are [`control`](Self::control) high on their own ([`primary`],
    /// [`toolbar_button`], [`Tokens::control_size`]).
    pub fn apply_spacing(&self, s: &mut egui::Spacing) {
        let g = if self.control < 28.0 {
            self.grid * 0.75
        } else {
            self.grid
        };
        s.interact_size.y = ROW;
        s.item_spacing = egui::vec2(g, (g * 0.375).round());
        s.button_padding = egui::vec2(g / 2.0, 1.0);
        s.menu_margin = egui::Margin::same((g * 0.75).round() as i8);
        s.window_margin = egui::Margin::same((g * 0.75).round() as i8);
    }

    /// Least size of a control button: [`control`](Self::control) high.
    pub fn control_size(&self) -> egui::Vec2 {
        egui::vec2(self.control, self.control)
    }

    /// Shadow under the figure page on the canvas: soft, and a little stronger in the dark
    /// theme so that it shows on the darker surround.
    pub fn page_shadow(&self) -> egui::Shadow {
        egui::Shadow {
            offset: [0, 2],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(if self.dark { 110 } else { 60 }),
        }
    }
}

/// Least height of an interactive row (a list or tree entry, a checkbox), in points.
pub const ROW: f32 = 18.0;

/// Height of the coloured stripe on a document tab, in points.
pub const TAB_STRIPE: f32 = 2.0;

fn look_id() -> egui::Id {
    egui::Id::new("novaplot_look")
}

/// The look chosen for `ctx` (the default until [`set_look`] is called).
pub fn look(ctx: &egui::Context) -> Look {
    ctx.data(|d| d.get_temp(look_id())).unwrap_or_default()
}

/// Chooses the look (accent, density, surround, toolbar icons) for `ctx` and applies its
/// colours and measures to both themes.
pub fn set_look(ctx: &egui::Context, look: Look) {
    ctx.data_mut(|d| d.insert_temp(look_id(), look));
    for (theme, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
        ctx.style_mut_of(theme, |s| {
            let t = Tokens::of(dark, look);
            t.apply_to(&mut s.visuals);
            t.apply_spacing(&mut s.spacing);
        });
    }
}

/// The tokens in effect in `ctx`: the theme shown now with the chosen look.
pub fn tokens(ctx: &egui::Context) -> Tokens {
    Tokens::of(ctx.global_style().visuals.dark_mode, look(ctx))
}

/// The button of the main action of a dialog (OK, Fit, Export): filled with the accent.
/// A dialog has one; it stands at the bottom right with Cancel to its left.
pub fn primary(ui: &egui::Ui, text: &str) -> egui::Button<'static> {
    let t = tokens(ui.ctx());
    egui::Button::new(egui::RichText::new(text).strong().color(t.on_accent))
        .fill(t.accent)
        .min_size(t.control_size())
}

/// A toolbar button with icon `glyph`: tinted with the colour of `area` when the look asks
/// for coloured icons, with `label` under it when it asks for labels.
pub fn toolbar_button(
    ctx: &egui::Context,
    glyph: &str,
    label: &str,
    area: Area,
) -> egui::Button<'static> {
    let (look, t) = (look(ctx), tokens(ctx));
    let mut icon = egui::RichText::new(glyph).size(crate::icons::TOOLBAR_SIZE);
    if look.colored_icons && area != Area::Neutral {
        icon = icon.color(t.area(area));
    }
    if !look.toolbar_labels {
        return egui::Button::new(icon).min_size(t.control_size());
    }
    // Icon and label as one text: two lines, centred.
    let font = egui::FontId::proportional(crate::icons::TOOLBAR_SIZE);
    let small = egui::TextStyle::Small;
    let mut job = egui::text::LayoutJob::default();
    let fmt = |font_id, color| egui::TextFormat {
        font_id,
        color,
        valign: egui::Align::Center,
        ..Default::default()
    };
    let tint = if look.colored_icons && area != Area::Neutral {
        t.area(area)
    } else {
        Color32::PLACEHOLDER
    };
    job.append(&format!("{glyph}\n"), 0.0, fmt(font, tint));
    let small = ctx.global_style().text_styles.get(&small).cloned();
    job.append(
        label.trim_end_matches('…'),
        0.0,
        fmt(small.unwrap_or_default(), Color32::PLACEHOLDER),
    );
    job.halign = egui::Align::Center;
    // Centred rows lie around x = 0, but a button paints its text from the left edge of the
    // galley's size: move the rows so the text starts at 0 and stays inside the button.
    let mut galley = (*ctx.fonts_mut(|f| f.layout_job(job))).clone();
    let shift = egui::vec2(-galley.rect.min.x, 0.0);
    for row in &mut galley.rows {
        row.pos += shift;
    }
    galley.rect = galley.rect.translate(shift);
    galley.mesh_bounds = galley.mesh_bounds.translate(shift);
    egui::Button::new(std::sync::Arc::new(galley)).min_size(t.control_size())
}

/// Dark theme with the default look.
pub fn dark(v: &mut Visuals) {
    Tokens::of(true, Look::default()).apply_to(v);
}

/// Light theme with the default look.
pub fn light(v: &mut Visuals) {
    Tokens::of(false, Look::default()).apply_to(v);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The distance of the hues of `a` and `b` in degrees (0 to 180); 180 if one of them is
    /// a grey, which has no hue to confuse.
    fn hue_distance(a: Color32, b: Color32) -> f32 {
        let hue = |c: Color32| {
            let [r, g, b] = [c.r(), c.g(), c.b()].map(|u| f32::from(u) / 255.0);
            let (max, min) = (r.max(g).max(b), r.min(g).min(b));
            let d = max - min;
            if d < 0.12 {
                return None;
            }
            let h = if max == r {
                ((g - b) / d).rem_euclid(6.0)
            } else if max == g {
                (b - r) / d + 2.0
            } else {
                (r - g) / d + 4.0
            };
            Some(h * 60.0)
        };
        match (hue(a), hue(b)) {
            (Some(x), Some(y)) => {
                let d = (x - y).abs();
                d.min(360.0 - d)
            }
            _ => 180.0,
        }
    }

    #[test]
    fn text_has_strong_contrast() {
        for (name, set) in [("dark", dark as fn(&mut Visuals)), ("light", light)] {
            let mut v = if name == "dark" {
                Visuals::dark()
            } else {
                Visuals::light()
            };
            set(&mut v);
            let text = v.widgets.noninteractive.fg_stroke.color;
            // Normal text: WCAG AAA (7:1) on panels and on the document background.
            for bg in [v.panel_fill, v.extreme_bg_color, v.faint_bg_color] {
                assert!(contrast(text, bg) >= 7.0, "{name}: {}", contrast(text, bg));
            }
            // Button text on buttons and weak text on panels: at least AA (4.5:1).
            let button = v.widgets.inactive;
            assert!(
                contrast(button.fg_stroke.color, button.weak_bg_fill) >= 4.5,
                "{name}"
            );
            let weak = v.weak_text_color();
            assert!(
                contrast(weak, v.panel_fill) >= 4.5,
                "{name}: weak {}",
                contrast(weak, v.panel_fill)
            );
        }
    }

    /// Worksheet states: text readable (AA) on every fill, masked text readable on cells
    /// and selections, the selection clearly different from plain cells and header rows, and
    /// the cursor outline visible on a selected cell.
    #[test]
    fn grid_states_are_readable_and_distinct() {
        for (name, set) in [("dark", dark as fn(&mut Visuals)), ("light", light)] {
            let mut v = if name == "dark" {
                Visuals::dark()
            } else {
                Visuals::light()
            };
            set(&mut v);
            let g = grid_colors(&v);
            for (what, bg) in [
                ("cell", g.cell),
                ("label", g.label),
                ("selected", g.selected),
                ("header selected", g.header_selected),
                ("header partly", g.header_partly),
                ("hover", g.header_hover),
            ] {
                assert!(
                    contrast(g.text, bg) >= 4.5,
                    "{name} {what}: {}",
                    contrast(g.text, bg)
                );
            }
            for bg in [g.cell, g.selected, g.label] {
                assert!(
                    contrast(g.masked, bg) >= 3.0,
                    "{name} masked: {}",
                    contrast(g.masked, bg)
                );
            }
            for (what, other) in [("cell", g.cell), ("label", g.label)] {
                assert!(
                    contrast(g.selected, other) >= 1.3,
                    "{name}: selection vs {what}: {}",
                    contrast(g.selected, other)
                );
            }
            assert!(
                contrast(g.header_selected, g.header_partly) >= 1.2,
                "{name}"
            );
            assert!(contrast(g.cursor, g.selected) >= 3.0, "{name} cursor");
        }
    }

    /// Every colour meant for text can be read on every surface, the main button can be
    /// read, and area colours are visible, for each accent in both themes.
    #[test]
    fn tokens_are_readable_for_every_look() {
        for dark in [true, false] {
            for accent in Accent::ALL {
                for density in [Density::Comfortable, Density::Compact] {
                    let t = Tokens::of(
                        dark,
                        Look {
                            accent,
                            density,
                            ..Look::default()
                        },
                    );
                    let name =
                        format!("{} {}", if dark { "dark" } else { "light" }, accent.label());
                    for bg in [t.window, t.panel, t.raised] {
                        assert!(contrast(t.text, bg) >= 7.0, "{name}: text");
                        for (what, c) in [
                            ("muted", t.muted),
                            ("link", t.link),
                            ("error", t.error),
                            ("warning", t.warning),
                            ("success", t.success),
                            ("info", t.info),
                        ] {
                            assert!(contrast(c, bg) >= 4.5, "{name}: {what} {}", contrast(c, bg));
                        }
                        for area in [
                            Area::Data,
                            Area::Graph,
                            Area::Analysis,
                            Area::Statistics,
                            Area::Draw,
                            Area::Neutral,
                        ] {
                            assert!(contrast(t.area(area), bg) >= 3.0, "{name}: {area:?}");
                        }
                    }
                    assert!(
                        contrast(t.on_accent, t.accent) >= 4.5,
                        "{name}: main button"
                    );
                    assert!(contrast(t.text, t.selection) >= 7.0, "{name}: selection");
                    assert!(
                        contrast(t.selection, t.panel) >= 1.3,
                        "{name}: selection shows"
                    );
                    // The related highlight: an outline that shows, a row fill under text,
                    // and a hue of its own (not an accent, not a state colour).
                    for bg in [t.window, t.panel, t.raised] {
                        assert!(contrast(t.related, bg) >= 3.0, "{name}: related");
                    }
                    let fill = t.related_fill();
                    assert!(contrast(t.text, fill) >= 7.0, "{name}: related fill");
                    assert!(contrast(fill, t.panel) >= 1.2, "{name}: related fill shows");
                    assert!(
                        fill != t.selection,
                        "{name}: related fill is not the selection"
                    );
                    for (what, c) in [
                        ("accent", t.accent),
                        ("error", t.error),
                        ("warning", t.warning),
                        ("success", t.success),
                    ] {
                        assert!(
                            hue_distance(t.related, c) >= 40.0,
                            "{name}: related vs {what}"
                        );
                    }
                    // The surround is a mid grey: less contrast to a white page than the
                    // old near-black, and different from the panels.
                    assert!(contrast(t.surround, Color32::WHITE) < 11.0, "{name}");
                    assert!(t.surround != t.panel && t.surround != t.window);
                }
            }
        }
    }

    /// QOL-104/105: the measures follow the density in both themes; the surround presets
    /// differ from the panels and the page shadow shows on each. (Area colours on the
    /// surfaces are checked by `tokens_are_readable_for_every_look`.)
    #[test]
    fn measures_surround_and_stripes() {
        let ctx = egui::Context::default();
        for (density, control, gap) in [
            (Density::Comfortable, 28.0, 8.0),
            (Density::Compact, 24.0, 6.0),
        ] {
            set_look(
                &ctx,
                Look {
                    density,
                    ..Look::default()
                },
            );
            for theme in [Theme::Dark, Theme::Light] {
                let s = ctx.style_of(theme);
                assert_eq!(s.spacing.interact_size.y, ROW);
                assert_eq!(s.spacing.item_spacing.x, gap);
                // The main button of a dialog and toolbar buttons are `control` high.
                let mut h = [0.0; 2];
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    ui.ctx().set_theme(theme);
                    h[0] = ui.add(primary(ui, "OK")).rect.height();
                    let b = toolbar_button(ui.ctx(), "x", "Fit…", Area::Analysis);
                    h[1] = ui.add(b).rect.height();
                });
                out.textures_delta.clear();
                assert!(
                    h.iter().all(|h| (h - control).abs() < 0.5),
                    "{theme:?}: {h:?}"
                );
            }
        }
        for dark in [true, false] {
            for surround in [
                Surround::Theme,
                Surround::LightGrey,
                Surround::DarkGrey,
                Surround::White,
            ] {
                let t = Tokens::of(
                    dark,
                    Look {
                        surround,
                        ..Look::default()
                    },
                );
                assert!(t.surround != t.window, "{dark} {surround:?}");
                assert!(t.page_shadow().color.a() > 0);
            }
        }
    }

    /// QOL-105: the preferences map to the look.
    #[test]
    fn look_follows_the_preferences() {
        use novaplot_session::prefs::{AccentChoice, Preferences, SurroundChoice};
        assert_eq!(Look::from_prefs(&Preferences::default()), Look::default());
        let p = Preferences {
            accent: AccentChoice::Amber,
            canvas_surround: SurroundChoice::Dark,
            colored_icons: false,
            toolbar_labels: true,
            ..Preferences::default()
        };
        let l = Look::from_prefs(&p);
        assert_eq!(l.accent, Accent::Amber);
        assert_eq!(l.surround, Surround::DarkGrey);
        assert!(!l.colored_icons && l.toolbar_labels);
    }

    /// The look is kept per context, and the visuals follow it.
    #[test]
    fn look_is_applied_to_both_themes() {
        let ctx = egui::Context::default();
        assert_eq!(look(&ctx), Look::default());
        let violet = Look {
            accent: Accent::Violet,
            ..Look::default()
        };
        set_look(&ctx, violet);
        assert_eq!(look(&ctx), violet);
        let t = tokens(&ctx);
        assert_eq!(ctx.global_style().visuals.selection.bg_fill, t.selection);
        assert_eq!(ctx.global_style().visuals.error_fg_color, t.error);
        assert_ne!(t.link, Tokens::of(t.dark, Look::default()).link);
        // The states do not depend on the accent.
        assert_eq!(
            t.error,
            Tokens::for_visuals(&ctx.global_style().visuals).error
        );
    }
}
