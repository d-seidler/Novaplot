//! The Unit section of the number format popup: the unit of the chosen columns, "Convert to"
//! with the common units of its kind, a preview and the exchange rate of currencies; for
//! date/time columns the elapsed time in seconds. The changes go out as
//! [`DisplayEvent`]s and run as session operations (`Session::convert_units`,
//! `Session::elapsed_time`).

use egui::{RichText, Ui};
use novaplot_data::DataType;
use novaplot_data::units::{
    CurrencyRates, Dimension, Unit, compatible, convert_value, parse_unit, suggestions,
};
use novaplot_session::{Workbook, format_number};

use super::GridEvent;
use super::display::DisplayEvent;
use crate::commands::Cmd;

/// Draws the Unit section for columns `cols` (valid, at least one) of `wb`. `to` is the text of
/// "Convert to"; `rates` the exchange rates for the preview.
pub(super) fn unit_section(
    ui: &mut Ui,
    wb: &Workbook,
    cols: &[usize],
    rates: &CurrencyRates,
    to: &mut String,
    events: &mut Vec<GridEvent>,
) {
    ui.label(RichText::new("Unit").strong());
    let first = &wb.columns[cols[0]];
    if first.data_type() == DataType::DateTime {
        if ui
            .button("Elapsed time (s)")
            .on_hover_text(
                "Replace the dates and times by the seconds since the first one (unit s, shown as h:mm:ss), for fitting and calculations. One undo step.",
            )
            .clicked()
        {
            events.push(GridEvent::Display(DisplayEvent::ElapsedTime {
                cols: cols.to_vec(),
            }));
        }
        return;
    }
    let units: Vec<&str> = cols
        .iter()
        .map(|&c| wb.columns[c].meta.units.trim())
        .collect();
    let mixed = units.iter().any(|u| *u != units[0]);
    let from = parse_unit(units[0]);
    let shown = if mixed {
        "mixed".to_owned()
    } else if units[0].is_empty() {
        "none (enter it in the Units row of the header)".to_owned()
    } else {
        match &from {
            Some(u) => format!("{} ({})", u.symbol, u.dimension.label()),
            None => format!("{} (not a unit Novaplot knows)", units[0]),
        }
    };
    ui.label(format!("Unit: {shown}"));

    let mut convert = false;
    ui.horizontal(|ui| {
        ui.label("Convert to");
        let edit = ui.add(egui::TextEdit::singleline(to).desired_width(72.0));
        convert |= edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if let Some(dim) = from.as_ref().map(|u| u.dimension) {
            egui::ComboBox::from_id_salt(("convert_to_units", &wb.name))
                .selected_text("Common")
                .width(72.0)
                .show_ui(ui, |ui| {
                    for &s in suggestions(dim) {
                        if ui.selectable_label(to.trim() == s, s).clicked() {
                            *to = s.to_owned();
                        }
                    }
                })
                .response
                .on_hover_text(format!("Common units of {}.", dim.label()));
        }
    });

    let target = parse_unit(to);
    let check = check(wb, cols, to, target.as_ref(), rates);
    match (&check, &from, &target) {
        (Ok(()), Some(from), Some(target)) => {
            let x = sample(wb, cols[0]).unwrap_or(1.0);
            if let Ok(y) = convert_value(x, from, target, rates) {
                ui.label(
                    RichText::new(format!(
                        "{} {}  →  {} {}",
                        format_number(x),
                        from.symbol,
                        format_number(y),
                        target.symbol
                    ))
                    .monospace(),
                )
                .on_hover_text("A value of the column in its unit and after the conversion.");
            }
            if target.dimension == Dimension::Currency {
                rate_line(ui, from, target, rates, events);
            }
        }
        (Err(reason), _, _) if !to.trim().is_empty() => {
            ui.label(RichText::new(reason).weak());
        }
        _ => {}
    }
    let enabled = check.is_ok();
    let button = ui
        .add_enabled(enabled, egui::Button::new("Convert"))
        .on_hover_text(
            "Convert the values to this unit and set it as the columns' unit (one undo step).",
        );
    let button = match &check {
        Err(reason) => button.on_disabled_hover_text(reason.as_str()),
        Ok(()) => button,
    };
    if enabled && (convert || button.clicked()) {
        events.push(GridEvent::Display(DisplayEvent::ConvertUnits {
            cols: cols.to_vec(),
            to: to.trim().to_owned(),
        }));
    }
}

/// `Ok` if every column can be converted to `to`, else why not.
fn check(
    wb: &Workbook,
    cols: &[usize],
    to: &str,
    target: Option<&Unit>,
    rates: &CurrencyRates,
) -> Result<(), String> {
    let to = to.trim();
    if to.is_empty() {
        return Err("Type or choose the unit to convert to.".into());
    }
    let target = target.ok_or_else(|| format!("'{to}' is not a unit Novaplot knows."))?;
    for &c in cols {
        let col = &wb.columns[c];
        let name = &col.meta.short_name;
        if !matches!(col.data_type(), DataType::F64 | DataType::I64) {
            return Err(format!("Column {name} does not hold numbers."));
        }
        let units = col.meta.units.trim();
        if units.is_empty() {
            return Err(format!(
                "Column {name} has no unit: enter it in the Units row first."
            ));
        }
        let from = parse_unit(units)
            .ok_or_else(|| format!("Column {name} has the unknown unit '{units}'."))?;
        if !compatible(&from, target) {
            return Err(format!(
                "{units} ({}) cannot be converted to {to} ({}).",
                from.dimension.label(),
                target.dimension.label()
            ));
        }
        convert_value(1.0, &from, target, rates)?;
    }
    Ok(())
}

/// The first finite, non-zero value of column `c` (of the first 1000 rows).
fn sample(wb: &Workbook, c: usize) -> Option<f64> {
    let col = &wb.columns[c];
    (0..col.len().min(1000))
        .filter_map(|i| match col.get(i).ok()? {
            novaplot_data::Value::F64(x) => Some(x),
            novaplot_data::Value::I64(n) => Some(n as f64),
            _ => None,
        })
        .find(|x| x.is_finite() && *x != 0.0)
}

/// "1 EUR = 1.172 USD, rates as of …" and a link to the rates in the preferences.
fn rate_line(
    ui: &mut Ui,
    from: &Unit,
    target: &Unit,
    rates: &CurrencyRates,
    events: &mut Vec<GridEvent>,
) {
    let Some(r) = rates.rate(&from.symbol, &target.symbol) else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "1 {} = {} {}, rates as of {}",
                from.symbol,
                format_number(r),
                target.symbol,
                rates.as_of
            ))
            .weak(),
        );
        if ui
            .link("Edit rates…")
            .on_hover_text(
                "Open the preferences: the exchange rates are the setting Currency rates (approximate built-in rates unless you enter current ones).",
            )
            .clicked()
        {
            events.push(GridEvent::Command(Cmd::Preferences));
        }
    });
}
