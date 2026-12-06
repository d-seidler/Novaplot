//! Instrument profiles: recognise known export formats after a generic import and add the
//! meaning of the columns (names, units) and a readable workbook name.

use std::path::Path;

use crate::Imported;

/// Applies the first matching profile. Returns its name.
pub fn apply(imp: &mut Imported) -> Option<&'static str> {
    if rs_scope(imp) {
        return Some("Rohde & Schwarz oscilloscope export");
    }
    None
}

fn meta<'a>(imp: &'a Imported, key: &str) -> Option<&'a str> {
    imp.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// Waveform export of a Rohde & Schwarz oscilloscope (RTE/RTO/RTB/RTM via SCPI):
/// `# acquired_at`, `# sources: ['CHAN1']`, `# x_start`, `# dx`, `# idn: Rohde&Schwarz,…`,
/// header `# x,CHAN1`. Channels are voltage over time. Math channels take their definition
/// from the `<stem>_einstellungen.json` / `_settings.json` written next to the CSV, if present.
fn rs_scope(imp: &mut Imported) -> bool {
    let is_rs = meta(imp, "idn").is_some_and(|i| i.starts_with("Rohde&Schwarz"))
        && meta(imp, "x_start").is_some()
        && meta(imp, "dx").is_some();
    if !is_rs || imp.columns.len() < 2 {
        return false;
    }
    let model = meta(imp, "idn")
        .and_then(|i| i.split(',').nth(1))
        .unwrap_or("scope")
        .to_owned();
    let acquired = meta(imp, "acquired_at").unwrap_or("").replace('T', " ");
    let math_def = imp.source.as_deref().and_then(math_definitions);

    for i in 1..imp.columns.len() {
        let src = imp.columns[i].meta.long_name.clone();
        let upper = src.to_uppercase();
        // `CHAN<n>` or `C<n>` with at least one digit; `C`, `CHAN` or `CHANCE` stay as they are.
        let channel = upper
            .strip_prefix("CHAN")
            .or_else(|| upper.strip_prefix('C'))
            .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        let math = upper.strip_prefix("MATH").filter(|n| !n.is_empty());
        if let Some(n) = channel {
            let y = &mut imp.columns[i].meta;
            y.long_name = format!("Channel {n}");
            y.units = "V".into();
            y.comments = src;
            let x = &mut imp.columns[0].meta;
            x.long_name = "Time".into();
            x.units = "s".into();
        } else if let Some(n) = math {
            let expr = math_def
                .as_ref()
                .and_then(|defs| defs.iter().find(|(m, _)| m == n).map(|(_, e)| e.clone()));
            let y = &mut imp.columns[i].meta;
            y.comments = src.clone();
            match expr {
                Some(e) if e.to_uppercase().starts_with("FFT") => {
                    y.long_name = format!("Math {n}: {e}");
                    let x = &mut imp.columns[0].meta;
                    x.long_name = "Frequency".into();
                    x.units = "Hz".into();
                }
                Some(e) => y.long_name = format!("Math {n}: {e}"),
                None => y.long_name = format!("Math {n}"),
            }
        }
    }
    imp.name = format!("{model} {} {}", acquired, imp.columns[1].meta.comments)
        .trim()
        .to_owned();
    true
}

/// `(math number, expression)` from the settings JSON next to the CSV.
fn math_definitions(csv: &Path) -> Option<Vec<(String, String)>> {
    let stem = csv.file_stem()?.to_string_lossy().into_owned();
    let base = stem
        .rsplit_once('_')
        .map_or(stem.as_str(), |(b, _)| b)
        .to_owned();
    let dir = csv.parent()?;
    let text = ["einstellungen", "settings"]
        .iter()
        .find_map(|s| std::fs::read_to_string(dir.join(format!("{base}_{s}.json"))).ok())?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(
        json.get("maths")?
            .as_array()?
            .iter()
            .filter_map(|m| {
                // The math number may be written as `1` or `"1"`.
                let num = m.get("math")?;
                Some((
                    num.as_str().map_or_else(|| num.to_string(), str::to_owned),
                    m.get("expr")?.as_str()?.to_owned(),
                ))
            })
            .collect(),
    )
}
