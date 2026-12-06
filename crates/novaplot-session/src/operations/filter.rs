//! Filtering a signal column: FFT, IIR or FIR low/high/band pass or band stop.

use novaplot_analysis::signal::Window;
use novaplot_core::props::{PropKind, TypeSchema};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{Inputs, Operation, Output, read_options, schema_of};
use crate::signal_ops::{
    BAND_CHOICES, BandKind, IIR_DESIGN_CHOICES, IirDesign, SignalOp, SignalOptions, filter_column,
    window_id, window_key, window_of,
};
use crate::{OpResult, Project};

/// The filter technique.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FilterKind {
    /// In the frequency domain (ideal or Butterworth-shaped).
    #[default]
    Fft,
    /// Recursive filter (Butterworth, Chebyshev, elliptic, Bessel).
    Iir,
    /// Finite impulse response, window method.
    Fir,
}

novaplot_core::choice_enum!(FilterKind {
    Fft => ("fft", "FFT filter"),
    Iir => ("iir", "IIR filter"),
    Fir => ("fir", "FIR filter"),
});

impl FilterKind {
    fn op(self) -> SignalOp {
        match self {
            FilterKind::Fft => SignalOp::FftFilter,
            FilterKind::Iir => SignalOp::IirFilter,
            FilterKind::Fir => SignalOp::FirFilter,
        }
    }
}

/// Options of [`FilterOp`] (the filter part of [`SignalOptions`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilterOptions {
    /// The technique.
    pub kind: FilterKind,
    /// `lowpass`, `highpass`, `bandpass` or `bandstop`.
    pub band: String,
    /// Cut-off frequency (lower edge of band filters), in cycles per X unit.
    pub cutoff: f64,
    /// Upper edge of band filters.
    pub cutoff2: f64,
    /// IIR order; FFT: 0 = ideal, n ≥ 1 Butterworth-shaped of order n.
    pub order: i64,
    /// IIR family: `butterworth`, `chebyshev1`, `chebyshev2`, `elliptic`, `bessel`.
    pub design: String,
    /// Run IIR/FIR forwards and backwards (no phase shift).
    pub zero_phase: bool,
    /// Number of FIR coefficients.
    pub taps: i64,
    /// Parameter-free window of the FIR design.
    #[serde(with = "window_key")]
    pub window: Window,
}

impl Default for FilterOptions {
    fn default() -> Self {
        Self::from_signal(SignalOp::FftFilter, &SignalOptions::default())
    }
}

novaplot_core::inspectable!(FilterOptions, "Filter", "Options of filtering a signal column.", {
    essentials ["kind", "band", "cutoff", "cutoff2", "order"]
    props {
        kind: "Filter", "FFT: removes frequencies in the frequency domain (ideal, or Butterworth-shaped with an order). IIR: a recursive filter of the chosen family and order. FIR: a finite impulse response designed with a window.", section = Data;
        band: "Band", "Low-pass keeps frequencies below the cut-off, high-pass above it, band-pass between the two cut-offs, band-stop removes those between them.", kind = PropKind::Choice(BAND_CHOICES), section = Data;
        cutoff: "Cut-off", "Cut-off frequency in cycles per X unit (the lower edge for band filters).", section = Data;
        cutoff2: "Upper cut-off", "Upper edge of band-pass and band-stop filters, in cycles per X unit.", section = Data;
        order: "Order", "IIR filter order; for the FFT filter 0 is an ideal (brick-wall) filter and n ≥ 1 a Butterworth-shaped response of order n.", kind = novaplot_core::props::PropKind::Int { min: 0, max: 50 }, section = Data;
        design: "IIR family", "Butterworth: flat pass band. Chebyshev I/II: steeper with ripple in the pass/stop band. Elliptic: steepest, ripple in both. Bessel: least overshoot (flat delay).", kind = PropKind::Choice(IIR_DESIGN_CHOICES), section = Advanced;
        zero_phase: "Zero phase", "Run IIR and FIR filters forwards and backwards, so the signal is not shifted in time.", section = Advanced;
        taps: "FIR taps", "Number of FIR coefficients (odd for high-pass and band-stop).", kind = novaplot_core::props::PropKind::Int { min: 3, max: 100_001 }, section = Advanced;
        window: "FIR window", "Window of the FIR design: a window with lower side lobes gives more stop-band attenuation and a wider transition.", section = Advanced;
    }
    children {}
    lists {}
});

impl FilterOptions {
    /// The options of filter operation `op` in `o`.
    pub fn from_signal(op: SignalOp, o: &SignalOptions) -> Self {
        Self {
            kind: match op {
                SignalOp::IirFilter => FilterKind::Iir,
                SignalOp::FirFilter => FilterKind::Fir,
                _ => FilterKind::Fft,
            },
            band: o.band.id().into(),
            cutoff: o.cutoff,
            cutoff2: o.cutoff2,
            order: i64::try_from(o.order).unwrap_or(i64::MAX),
            design: o.design.id().into(),
            zero_phase: o.zero_phase,
            taps: i64::try_from(o.taps).unwrap_or(i64::MAX),
            window: o.window,
        }
    }

    /// The signal operation and its options.
    pub fn to_signal(&self) -> OpResult<(SignalOp, SignalOptions)> {
        let band = BandKind::ALL
            .into_iter()
            .find(|b| b.id() == self.band)
            .ok_or_else(|| {
                format!(
                    "Unknown band '{}': use lowpass, highpass, bandpass or bandstop.",
                    self.band
                )
            })?;
        let design = IirDesign::ALL
            .into_iter()
            .find(|d| d.id() == self.design)
            .ok_or_else(|| format!("Unknown IIR family '{}'.", self.design))?;
        let window = window_of(window_id(self.window))?;
        let count = |v: i64, what: &str| {
            usize::try_from(v).map_err(|_| format!("The {what} must not be negative."))
        };
        Ok((
            self.kind.op(),
            SignalOptions {
                band,
                cutoff: self.cutoff,
                cutoff2: self.cutoff2,
                order: count(self.order, "order")?,
                design,
                zero_phase: self.zero_phase,
                taps: count(self.taps, "number of taps")?,
                window,
                ..SignalOptions::default()
            },
        ))
    }
}

/// Filters a signal column into a new column after it.
pub struct FilterOp;

impl Operation for FilterOp {
    fn id(&self) -> &'static str {
        "signal.filter"
    }
    fn label(&self) -> &'static str {
        "Filter"
    }
    fn description(&self) -> &'static str {
        "Filter a signal column (FFT, IIR or FIR; low, high or band pass, band stop) into a new column after it. X must be evenly spaced."
    }
    fn undo_label(&self, options: &Json) -> String {
        read_options::<FilterOptions>(options).map_or_else(
            |_| self.label().to_owned(),
            |o| o.kind.op().label().to_owned(),
        )
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(FilterOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<FilterOptions>()
    }
    fn option_relevant(&self, options: &Json, key: &str) -> bool {
        let o = read_options::<FilterOptions>(options).unwrap_or_default();
        match key {
            "cutoff2" => matches!(o.band.as_str(), "bandpass" | "bandstop"),
            "order" => o.kind != FilterKind::Fir,
            "design" => o.kind == FilterKind::Iir,
            "zero_phase" => o.kind != FilterKind::Fft,
            "taps" | "window" => o.kind == FilterKind::Fir,
            _ => true,
        }
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let (op, o) = read_options::<FilterOptions>(options)?.to_signal()?;
        let (wb, cols, x) = inputs.resolve(project)?;
        let (column, what) = filter_column(wb, cols[0], x, op, &o)?;
        let src = format!("{}!{}", wb.name, wb.columns[cols[0]].meta.short_name);
        Ok(Output {
            columns: vec![column],
            sheets: Vec::new(),
            message: format!("Filtered {src} ({what}) into column {{columns}}."),
            warnings: Vec::new(),
        })
    }
}
