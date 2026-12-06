//! The Analysis › Signal and Time–frequency entries in the operation pane: each opens the pane
//! for its operation on the selected column or curve; correlation and convolution also take a
//! second signal.

use super::*;
use novaplot_session::SignalOp;

/// The operation a Signal or Time–frequency command opens in the pane.
pub(super) fn signal_operation(cmd: Cmd) -> Option<&'static str> {
    Some(match cmd {
        Cmd::SignalFft => "signal.fft",
        Cmd::SignalPsd => "signal.psd",
        Cmd::SignalFilter => "signal.filter",
        Cmd::SignalCorrelate => "signal.correlate",
        Cmd::SignalConvolve => "signal.convolve",
        Cmd::SignalSnr => "signal.snr",
        Cmd::SignalSpectrogram => "signal.spectrogram",
        Cmd::SignalCwt => "signal.cwt",
        Cmd::SignalDenoise => "signal.wavelet_denoise",
        Cmd::SignalHilbert => "signal.hilbert",
        Cmd::SignalLombScargle => "signal.lomb_scargle",
        _ => return None,
    })
}

impl NovaplotApp {
    /// Opens the pane for the operation of signal command `cmd` (see `open_op_pane`). An
    /// operation with a second signal takes the second selected column of the sheet; one that
    /// needs it takes the next Y column with numbers when no second column is selected.
    pub(super) fn open_signal_pane(&mut self, cmd: Cmd) -> Result<(), String> {
        let op = signal_operation(cmd).ok_or("Not a signal command.")?;
        self.open_op_pane(op)?;
        let Some(sop) = SignalOp::of_operation(op).filter(|o| o.takes_second()) else {
            return Ok(());
        };
        let pane = &self.op_pane;
        let Some(b) = self.session.project.sheet_pos(pane.sheet) else {
            return Ok(());
        };
        let wb = &self.session.project.workbooks[b];
        let first = pane.columns.first().cloned().unwrap_or_default();
        let other = |c: &novaplot_data::Column| {
            c.meta.short_name != first
                && Some(&c.meta.short_name) != pane.x.as_ref()
                && c.meta.role != novaplot_data::ColumnRole::X
        };
        // Picked without a selection: a Y column with numbers and no gap before its last
        // number (the signal tools need a value in every row).
        let is_signal = |c: &novaplot_data::Column| {
            let v = c.analysis_values();
            let len = v.iter().rposition(|v| v.is_finite()).map_or(0, |i| i + 1);
            other(c) && len >= 2 && v[..len].iter().all(|v| v.is_finite())
        };
        let selected = if self.front().kind == FrontKind::Worksheet {
            self.selected_columns(b)
        } else {
            Vec::new()
        };
        let second = selected
            .iter()
            .filter_map(|&c| wb.columns.get(c))
            .find(|c| other(c))
            .or_else(|| {
                sop.needs_second()
                    .then(|| wb.columns.iter().find(|c| is_signal(c)))
                    .flatten()
            })
            .map(|c| c.meta.short_name.clone());
        self.op_pane.columns.truncate(1);
        self.op_pane.columns.extend(second);
        Ok(())
    }
}
