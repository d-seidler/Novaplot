//! Fields of worksheet commands. Style commands share their fields with the model.
use super::{Cmd, spec};
use novaplot_data::fill::Fill;
use novaplot_session::command_args::{ArgumentKind, ArgumentSpec};

pub(super) const TARGET_UNIT: &[ArgumentSpec] = &[ArgumentSpec::new(
    "to",
    "Convert to",
    "Target unit, such as min, °C or mV. For elapsed seconds from date/time data use s.",
    ArgumentKind::Text(Some("s")),
)];
pub(super) const ROW: &[ArgumentSpec] = &[ArgumentSpec::new(
    "row",
    "Row",
    "One-based data row to scroll into view.",
    ArgumentKind::Row,
)];
pub(super) const DIGITS: &[ArgumentSpec] = &[ArgumentSpec::new(
    "digits",
    "Digits",
    "Significant digits or decimal places, according to the column notation.",
    ArgumentKind::Integer(0, 17, 6),
)];
const fn number(
    name: &'static str,
    label: &'static str,
    help: &'static str,
    default: f64,
) -> ArgumentSpec {
    ArgumentSpec::new(
        name,
        label,
        help,
        ArgumentKind::Number {
            range: None,
            unit: "",
            default,
        },
    )
}
pub(super) const LINEAR: &[ArgumentSpec] = &[
    number("start", "Start", "First value in the sequence.", 0.),
    number("step", "Step", "Difference between consecutive values.", 1.),
];
pub(super) const UNIFORM: &[ArgumentSpec] = &[
    number("low", "Lower bound", "Smallest possible value.", 0.),
    number("high", "Upper bound", "Exclusive upper bound.", 1.),
];
pub(super) const NORMAL: &[ArgumentSpec] = &[
    number("mean", "Mean", "Mean of the distribution.", 0.),
    number(
        "sd",
        "Standard deviation",
        "Standard deviation of the distribution.",
        1.,
    ),
];

/// Builds a worksheet fill using supplied values or their registry defaults.
pub(crate) fn column_fill(cmd: Cmd, args: &serde_json::Value) -> Option<Fill> {
    let number = |key: &str| {
        args.get(key)
            .and_then(serde_json::Value::as_f64)
            .or_else(|| {
                let field = spec(cmd).arguments.iter().find(|f| f.name == key)?;
                match field.kind {
                    ArgumentKind::Number { default, .. } => Some(default),
                    _ => None,
                }
            })
    };
    let seed = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64)
    };
    Some(match cmd {
        Cmd::FillRowNumbers => Fill::RowNumbers { start: 1 },
        Cmd::FillLinear => Fill::Linear {
            start: number("start")?,
            step: number("step")?,
        },
        Cmd::FillUniform => Fill::Uniform {
            low: number("low")?,
            high: number("high")?,
            seed: seed(),
        },
        Cmd::FillNormal => Fill::Normal {
            mean: number("mean")?,
            sd: number("sd")?,
            seed: seed(),
        },
        _ => return None,
    })
}
