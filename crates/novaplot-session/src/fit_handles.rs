//! Fit by hand (QOL-03): the start values of the fit workbench's request moved on the curve
//! panel instead of typed. A small table of parameter names says which handles a model gets:
//!
//! | Shape | Parameters | Handles |
//! |---|---|---|
//! | Peak | centre `xc`, amplitude or area `A`, widths `w`, `wG`, `wL`, baseline `y0` | top (centre and height), half width |
//! | Decay or growth | baseline `y0`, amplitudes `A`, `A1`…`A3`, rate `t1` or `R0` | start, plateau |
//!
//! Positions are found by evaluating the model (the height at the centre, the half width at
//! half maximum), and a dragged position maps back to values by scaling the amplitudes and
//! widths, so area-normalised and amplitude forms behave the same. The window, MCP and tests
//! use the same functions ([`hand_model`], [`HandModel::drag`], [`Session::workbench_drag_handle`]).
//!
//! Points excluded in the workbench are omitted by the fit request and kept with its row.

use novaplot_analysis::fit::{CompiledFunction, ParamSpec};
use novaplot_analysis::library::{FitFunction, by_id};

use crate::fit_workbench::FitWorkbench;
use crate::fitting::fit_data_of;
use crate::user_functions::user_function_id;
use crate::{FitData, FitRequest, OpResult, Project, Session};

/// Centre parameters of a peak.
const CENTRES: &[&str] = &["xc"];
/// Amplitude (or area) parameters of a peak.
const PEAK_AMPLITUDES: &[&str] = &["A"];
/// Width parameters of a peak (all are scaled together).
const WIDTHS: &[&str] = &["w", "wG", "wL"];
/// Baseline parameters.
const BASELINES: &[&str] = &["y0"];
/// Amplitude parameters of a decay or growth (all are scaled together).
const DECAY_AMPLITUDES: &[&str] = &["A", "A1", "A2", "A3"];
/// Rate parameters that mark a decay or growth.
const RATES: &[&str] = &["t1", "R0"];
/// Parameters that are positions on the X axis (slider over the X range).
const X_POSITIONS: &[&str] = &["xc", "x0"];
/// Parameters that are lengths on the X axis (slider from 0 to the X span).
const X_LENGTHS: &[&str] = &["w", "wG", "wL", "dx", "t0", "t1", "t2", "t3"];
/// Parameters that are levels on the Y axis (slider over the Y range).
const Y_LEVELS: &[&str] = &["y0", "a"];

/// A model that can be evaluated: a library function or a compiled user function.
pub struct ModelEval {
    names: Vec<String>,
    kind: EvalKind,
}

enum EvalKind {
    Library(&'static FitFunction),
    User(CompiledFunction),
}

impl ModelEval {
    /// The model `function` of `project` (library id or `user:<id>`).
    pub fn of(project: &Project, function: &str) -> OpResult<Self> {
        if let Some(id) = user_function_id(function) {
            let f = project
                .user_functions
                .iter()
                .find(|f| f.id.eq_ignore_ascii_case(id))
                .ok_or_else(|| format!("There is no user fit function '{id}'. Define it first."))?;
            let compiled = f
                .compile()
                .map_err(|e| format!("The fit function {} is not valid: {e}", f.name))?;
            Ok(Self {
                names: f.param_names().iter().map(|&n| n.to_owned()).collect(),
                kind: EvalKind::User(compiled),
            })
        } else {
            let f =
                by_id(function).ok_or_else(|| format!("There is no fit function '{function}'."))?;
            Ok(Self {
                names: f.param_names().iter().map(|&n| n.to_owned()).collect(),
                kind: EvalKind::Library(f),
            })
        }
    }

    /// Parameter names in order.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Model values at the points `x` for parameters `p`.
    pub fn values(&self, x: &[f64], p: &[f64]) -> Vec<f64> {
        match &self.kind {
            EvalKind::Library(f) => x.iter().map(|&x| f.eval(x, p)).collect(),
            EvalKind::User(c) => c.values(x, p),
        }
    }

    /// Model value at `x`.
    pub fn at(&self, x: f64, p: &[f64]) -> f64 {
        self.values(&[x], p)[0]
    }

    /// Index of the first parameter named one of `names`.
    fn find(&self, names: &[&str]) -> Option<usize> {
        self.names.iter().position(|n| names.contains(&n.as_str()))
    }

    /// Indices of all parameters named one of `names`.
    fn all(&self, names: &[&str]) -> Vec<usize> {
        (0..self.names.len())
            .filter(|&i| names.contains(&self.names[i].as_str()))
            .collect()
    }
}

/// What a handle on the curve panel moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HandleKind {
    /// The top of a peak: dragging sets the centre (x) and the height (y).
    Top,
    /// The half width at half maximum on the right of a peak: dragging sets the width (x).
    Width,
    /// The start of a decay or growth: dragging scales the amplitudes (y).
    Start,
    /// The plateau of a decay or growth: dragging sets the baseline (y), the start stays.
    Plateau,
}

impl HandleKind {
    /// Handle names accepted by the workbench tools.
    pub const ALL: [Self; 4] = [Self::Top, Self::Width, Self::Start, Self::Plateau];

    /// The stable name of this handle.
    pub fn id(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Width => "width",
            Self::Start => "start",
            Self::Plateau => "plateau",
        }
    }

    /// What dragging the handle does, for its tooltip.
    pub fn help(self) -> &'static str {
        match self {
            Self::Top => "Drag to move the peak: centre and height.",
            Self::Width => "Drag sideways to change the width of the peak.",
            Self::Start => "Drag up or down to change the start of the curve (its amplitude).",
            Self::Plateau => "Drag up or down to change the plateau (the baseline y0).",
        }
    }
}

/// One handle: where it is drawn and which parameters it moves.
#[derive(Debug, Clone, PartialEq)]
pub struct FitHandle {
    /// What it moves.
    pub kind: HandleKind,
    /// X position.
    pub x: f64,
    /// Y position.
    pub y: f64,
    /// Indices of the parameters a drag changes.
    pub params: Vec<usize>,
}

/// The shape a model's parameter names make (see the module table).
enum Shape {
    Peak {
        centre: usize,
        amplitude: usize,
        widths: Vec<usize>,
        base: Option<usize>,
    },
    Decay {
        amplitudes: Vec<usize>,
        base: usize,
    },
}

/// A positive number small against `scale`.
fn tiny(scale: f64) -> f64 {
    scale.abs().max(1e-300) * 1e-9
}

/// The start values of a request with what the handles and sliders need.
pub struct HandModel {
    /// The model.
    pub eval: ModelEval,
    x_scale: Option<crate::fitting::XScale>,
    /// Start values.
    pub values: Vec<f64>,
    /// Which parameters are fixed.
    pub fixed: Vec<bool>,
    /// The X range of the fitted points (smaller first).
    pub x_range: (f64, f64),
    /// The Y range of the fitted points (smaller first).
    pub y_range: (f64, f64),
}

impl HandModel {
    fn shape(&self) -> Option<Shape> {
        let e = &self.eval;
        let base = e.find(BASELINES);
        if let (Some(centre), Some(amplitude)) = (e.find(CENTRES), e.find(PEAK_AMPLITUDES)) {
            let widths = e.all(WIDTHS);
            if !widths.is_empty() {
                return Some(Shape::Peak {
                    centre,
                    amplitude,
                    widths,
                    base,
                });
            }
        }
        let amplitudes = e.all(DECAY_AMPLITUDES);
        match (base, e.find(RATES)) {
            (Some(base), Some(_)) if !amplitudes.is_empty() => {
                Some(Shape::Decay { amplitudes, base })
            }
            _ => None,
        }
    }

    fn f(&self, x: f64, p: &[f64]) -> f64 {
        self.eval.at(self.x_scale.map_or(x, |s| s.at(x)), p)
    }

    /// Height of a peak above its baseline at its centre.
    fn height(&self, p: &[f64], centre: usize, base: Option<usize>) -> f64 {
        self.f(p[centre], p) - base.map_or(0.0, |b| p[b])
    }

    /// Distance from the centre to the right half-maximum point, if there is one.
    fn half_width(&self, p: &[f64], centre: usize, base: Option<usize>, width: f64) -> Option<f64> {
        let xc = p[centre];
        let b = base.map_or(0.0, |b| p[b]);
        let h = self.height(p, centre, base);
        let span = self.x_range.1 - self.x_range.0;
        let step = width.abs().max(span / 1000.0).max(tiny(xc)) / 20.0;
        let below = |t: f64| (self.f(xc + t, p) - b).abs() <= h.abs() / 2.0;
        let mut hi = (1..=4000).map(|k| k as f64 * step).find(|&t| below(t))?;
        let mut lo = hi - step;
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if below(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Some(0.5 * (lo + hi)).filter(|t| t.is_finite() && *t > 0.0)
    }

    /// Which end of the X range a decay starts from (where it is farthest from its
    /// baseline), and the other end.
    fn decay_ends(&self, p: &[f64], base: usize) -> (f64, f64) {
        let (a, b) = self.x_range;
        let d = |x: f64| (self.f(x, p) - p[base]).abs();
        if d(a) >= d(b) || !d(b).is_finite() {
            (a, b)
        } else {
            (b, a)
        }
    }

    /// The handles of the model at its start values (none for models the table does not
    /// know, or when a handle's parameters are fixed or cannot move the curve).
    pub fn handles(&self) -> Vec<FitHandle> {
        let p = &self.values;
        let free = |i: &usize| !self.fixed.get(*i).copied().unwrap_or(false);
        let mut out = Vec::new();
        match self.shape() {
            Some(Shape::Peak {
                centre,
                amplitude,
                widths,
                base,
            }) => {
                let h = self.height(p, centre, base);
                if !(h.is_finite() && h.abs() > tiny(p[amplitude])) {
                    return out;
                }
                let b = base.map_or(0.0, |b| p[b]);
                if free(&centre) && free(&amplitude) {
                    out.push(FitHandle {
                        kind: HandleKind::Top,
                        x: p[centre],
                        y: b + h,
                        params: vec![centre, amplitude],
                    });
                }
                let moved: Vec<usize> = widths.iter().copied().filter(free).collect();
                if !moved.is_empty()
                    && let Some(hw) = self.half_width(p, centre, base, p[widths[0]])
                {
                    let mut params = moved;
                    params.extend(Some(amplitude).filter(free));
                    out.push(FitHandle {
                        kind: HandleKind::Width,
                        x: p[centre] + hw,
                        y: b + h / 2.0,
                        params,
                    });
                }
            }
            Some(Shape::Decay { amplitudes, base }) => {
                let amps: Vec<usize> = amplitudes.iter().copied().filter(free).collect();
                let (start, end) = self.decay_ends(p, base);
                let s = self.f(start, p);
                if !amps.is_empty() && s.is_finite() && (s - p[base]).abs() > tiny(s) {
                    out.push(FitHandle {
                        kind: HandleKind::Start,
                        x: start,
                        y: s,
                        params: amps.clone(),
                    });
                }
                if free(&base) {
                    let mut params = vec![base];
                    params.extend(amps);
                    out.push(FitHandle {
                        kind: HandleKind::Plateau,
                        x: end,
                        y: p[base],
                        params,
                    });
                }
            }
            None => {}
        }
        out
    }

    /// The start values after dragging the handle `kind` to (`x`, `y`) from where the start
    /// values put it; `None` if the model has no such handle.
    pub fn drag(&self, kind: HandleKind, x: f64, y: f64) -> Option<Vec<f64>> {
        let handle = self.handles().into_iter().find(|h| h.kind == kind)?;
        let mut p = self.values.clone();
        let moves = |i: usize| handle.params.contains(&i);
        let scale = |p: &mut Vec<f64>, idx: &[usize], k: f64| {
            if k.is_finite() {
                for &i in idx.iter().filter(|&&i| moves(i)) {
                    p[i] *= k;
                }
            }
        };
        match (self.shape()?, kind) {
            (
                Shape::Peak {
                    centre,
                    amplitude,
                    base,
                    ..
                },
                HandleKind::Top,
            ) => {
                p[centre] = x;
                let b = base.map_or(0.0, |b| p[b]);
                let h = self.height(&p, centre, base);
                if h.abs() > tiny(h) {
                    scale(&mut p, &[amplitude], (y - b) / h);
                }
            }
            (
                Shape::Peak {
                    centre,
                    amplitude,
                    widths,
                    base,
                },
                HandleKind::Width,
            ) => {
                let hw = handle.x - p[centre];
                let d = (x - p[centre]).max(hw * 0.02);
                let h0 = self.height(&p, centre, base);
                scale(&mut p, &widths, d / hw);
                let h1 = self.height(&p, centre, base);
                if h1.abs() > tiny(h1) {
                    scale(&mut p, &[amplitude], h0 / h1);
                }
            }
            (Shape::Decay { amplitudes, base }, HandleKind::Start) => {
                let k = (y - p[base]) / (handle.y - p[base]);
                scale(&mut p, &amplitudes, k);
            }
            (Shape::Decay { amplitudes, base }, HandleKind::Plateau) => {
                let (start, _) = self.decay_ends(&p, base);
                let s = self.f(start, &p);
                let d = s - p[base];
                p[base] = y;
                if d.abs() > tiny(d) {
                    scale(&mut p, &amplitudes, (s - y) / d);
                }
            }
            _ => return None,
        }
        p.iter().all(|v| v.is_finite()).then_some(p)
    }

    /// Evaluates the preview at graph X coordinates using the request's polynomial scaling.
    pub fn curve_values(&self, x: &[f64], values: &[f64]) -> Vec<f64> {
        self.eval
            .values(&crate::fitting::scale_x(x, self.x_scale), values)
    }

    /// The model at the start values on `n` points (at least 2) over the X range.
    pub fn curve(&self, values: &[f64], n: usize) -> (Vec<f64>, Vec<f64>) {
        let n = n.max(2);
        let (a, b) = self.x_range;
        let x: Vec<f64> = (0..n)
            .map(|i| a + (b - a) * i as f64 / (n - 1) as f64)
            .collect();
        let y = self.curve_values(&x, values);
        (x, y)
    }

    /// The range of the slider of parameter `i`: the X range for a position, 0 to the X span
    /// for a width or time, the Y range (widened by half) for a level, ± twice the Y span for
    /// other parameters; always wide enough to hold the start value.
    pub fn slider_range(&self, i: usize) -> (f64, f64) {
        let name = self.eval.names.get(i).map_or("", String::as_str);
        let v = self.values.get(i).copied().unwrap_or(0.0);
        let (x0, x1) = self.x_range;
        let (y0, y1) = self.y_range;
        let xs = (x1 - x0).abs().max(tiny(x1));
        let ys = (y1 - y0).abs().max(tiny(y1));
        let (mut lo, mut hi) = if X_POSITIONS.contains(&name) {
            (x0, x1)
        } else if X_LENGTHS.contains(&name) {
            if v < 0.0 { (-xs, 0.0) } else { (0.0, xs) }
        } else if Y_LEVELS.contains(&name) {
            (y0 - ys / 2.0, y1 + ys / 2.0)
        } else {
            (-2.0 * ys, 2.0 * ys)
        };
        if v.is_finite() {
            let m = v.abs() * 0.5;
            if v < lo {
                lo = v - m;
            }
            if v > hi {
                hi = v + m;
            }
        }
        (lo, hi)
    }
}

/// The smallest and largest finite value of `v` ((0, 1) if there is none).
fn extent(v: &[f64]) -> (f64, f64) {
    let (a, b) = v
        .iter()
        .filter(|v| v.is_finite())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
            (a.min(v), b.max(v))
        });
    if a <= b { (a, b) } else { (0.0, 1.0) }
}

/// The points `w`'s request fits (excluded points left out).
pub(crate) fn workbench_data(
    project: &Project,
    w: &FitWorkbench,
    request: &FitRequest,
) -> OpResult<FitData> {
    let g = project
        .graph_pos(w.target.graph)
        .ok_or("The graph of the fit workbench no longer exists.")?;
    let request = FitRequest {
        excluded: w.excluded.clone(),
        ..request.clone()
    };
    fit_data_of(project, g, w.target.layer, w.target.plot, &request)
}

/// The start values of `w`'s request: its parameters if it has them (one per model
/// parameter), else the automatic guesses for the points it fits.
pub fn start_specs(project: &Project, w: &FitWorkbench) -> OpResult<Vec<ParamSpec>> {
    let eval = ModelEval::of(project, &w.request.function)?;
    if let Some(p) = w
        .request
        .params
        .as_ref()
        .filter(|p| p.len() == eval.names.len())
    {
        return Ok(p.clone());
    }
    match &eval.kind {
        EvalKind::Library(f) => {
            let d = workbench_data(project, w, &w.request)?;
            Ok(f.default_specs(&w.request.model_x(&d.x)?, &d.y))
        }
        EvalKind::User(_) => {
            let id = user_function_id(&w.request.function).unwrap_or_default();
            project
                .user_functions
                .iter()
                .find(|f| f.id.eq_ignore_ascii_case(id))
                .map(|f| f.specs())
                .ok_or_else(|| format!("There is no user fit function '{id}'. Define it first."))
        }
    }
}

/// The start values of `w`'s request with the model, the data ranges, handles and sliders.
pub fn hand_model(project: &Project, w: &FitWorkbench) -> OpResult<HandModel> {
    let eval = ModelEval::of(project, &w.request.function)?;
    let specs = start_specs(project, w)?;
    let d = workbench_data(project, w, &w.request)?;
    Ok(HandModel {
        eval,
        x_scale: w.request.x_scale(&d.x)?,
        values: specs.iter().map(|s| s.initial).collect(),
        fixed: specs.iter().map(|s| s.fixed).collect(),
        x_range: extent(&d.x),
        y_range: extent(&d.y),
    })
}

/// One point of the workbench's curve, for drawing and excluding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurvePoint {
    /// Index of the point in the curve (what [`FitWorkbench::excluded`] holds).
    pub index: usize,
    /// X.
    pub x: f64,
    /// Y.
    pub y: f64,
    /// Left out of the fit by the user.
    pub excluded: bool,
    /// Inside the request's X range.
    pub in_range: bool,
}

/// All finite points of `w`'s curve (masked points left out).
pub fn curve_points(project: &Project, w: &FitWorkbench) -> OpResult<Vec<CurvePoint>> {
    let g = project
        .graph_pos(w.target.graph)
        .ok_or("The graph of the fit workbench no longer exists.")?;
    let p = project.graphs[g]
        .layers
        .get(w.target.layer)
        .and_then(|l| l.plots.get(w.target.plot))
        .ok_or("The curve of the fit workbench no longer exists.")?;
    let xs = project
        .source_values(p.x_sheet(), &p.x_column)
        .ok_or_else(|| format!("Worksheet {} has no column '{}'.", p.x_sheet(), p.x_column))?;
    let ys = project
        .source_values(&p.source, &p.y_column)
        .ok_or_else(|| format!("Worksheet {} has no column '{}'.", p.source, p.y_column))?;
    let (lo, hi) = w
        .request
        .x_range
        .map_or((f64::NEG_INFINITY, f64::INFINITY), |(a, b)| {
            (a.min(b), a.max(b))
        });
    let current = w.current.and_then(|i| w.rows.get(i)).filter(|t| {
        t.request.comparison.rules == w.request.comparison.rules
            && t.request.excluded == w.excluded
            && t.request.x_range == w.request.x_range
    });
    Ok(xs
        .iter()
        .zip(&ys)
        .enumerate()
        .filter(|(_, (x, y))| x.is_finite() && y.is_finite())
        .map(|(index, (&x, &y))| CurvePoint {
            index,
            x,
            y,
            excluded: w.excluded.binary_search(&index).is_ok()
                || w.request
                    .comparison
                    .rules
                    .iter()
                    .any(|r| r.excludes_xy(x, y))
                || current.is_some_and(|t| t.excluded_points.binary_search(&index).is_ok()),
            in_range: x >= lo && x <= hi,
        })
        .collect())
}

impl Session {
    /// The start values of the workbench's request with handles and slider ranges
    /// ([`hand_model`]).
    pub fn workbench_hand(&self) -> OpResult<HandModel> {
        let w = self
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?;
        hand_model(&self.project, w)
    }

    /// Sets the start values of the workbench's request (one per parameter; bounds and fixed
    /// flags stay), without fitting.
    pub fn workbench_set_start_values(&mut self, values: &[f64]) -> OpResult<()> {
        let w = self
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?;
        let mut specs = start_specs(&self.project, w)?;
        if values.len() != specs.len() {
            return Err(format!(
                "{} has {} parameters, not {}.",
                w.request.function,
                specs.len(),
                values.len()
            ));
        }
        if values.iter().any(|v| !v.is_finite()) {
            return Err("Start values must be finite numbers.".into());
        }
        for (s, &v) in specs.iter_mut().zip(values) {
            s.initial = v;
        }
        let request = FitRequest {
            params: Some(specs),
            ..w.request.clone()
        };
        self.workbench_set_request(request)
    }

    /// Drags the handle `kind` of the workbench's model to (`x`, `y`): the start values
    /// follow ([`HandModel::drag`]), nothing is fitted.
    pub fn workbench_drag_handle(&mut self, kind: HandleKind, x: f64, y: f64) -> OpResult<()> {
        let hand = self.workbench_hand()?;
        let values = hand.drag(kind, x, y).ok_or_else(|| {
            format!(
                "The model {} has no handle {kind:?} here.",
                self.fit_workbench
                    .as_ref()
                    .map_or("", |w| w.request.function.as_str())
            )
        })?;
        if values == hand.values {
            return Ok(());
        }
        let w = self
            .fit_workbench
            .as_ref()
            .expect("checked by workbench_hand");
        let before = w.request.clone();
        self.workbench_set_start_values(&values)?;
        self.record_workbench_edit(WorkbenchEdit::Request(Box::new(before)), "Move fit handle");
        Ok(())
    }

    /// Changes the range of the interactive fit as one undoable edit.
    pub fn workbench_set_x_range(&mut self, range: Option<(f64, f64)>) -> OpResult<()> {
        let w = self
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?;
        let before = w.request.clone();
        if range == before.x_range {
            return Ok(());
        }
        self.workbench_set_request(FitRequest {
            x_range: range,
            ..before.clone()
        })?;
        self.record_workbench_edit(WorkbenchEdit::Request(Box::new(before)), "Change fit range");
        Ok(())
    }

    /// Excludes the points `points` of the workbench's curve from its fits, or includes them
    /// again if they are excluded (each one toggles). Returns the number excluded now.
    pub fn workbench_toggle_points(&mut self, points: &[usize]) -> OpResult<usize> {
        let w = self
            .fit_workbench
            .as_mut()
            .ok_or("The fit workbench is not open.")?;
        let mut excluded: std::collections::BTreeSet<_> = w.excluded.iter().copied().collect();
        for &i in points {
            if !excluded.remove(&i) {
                excluded.insert(i);
            }
        }
        let n = excluded.len();
        if !excluded.iter().copied().eq(w.excluded.iter().copied()) {
            let before = std::mem::replace(&mut w.excluded, excluded.into_iter().collect());
            self.workbench_recount();
            self.record_workbench_edit(WorkbenchEdit::Excluded(before), "Toggle fit exclusions");
        }
        Ok(n)
    }

    /// Includes all excluded points of the workbench's curve again.
    pub fn workbench_include_all(&mut self) -> OpResult<()> {
        let w = self
            .fit_workbench
            .as_mut()
            .ok_or("The fit workbench is not open.")?;
        if !w.excluded.is_empty() {
            let before = std::mem::take(&mut w.excluded);
            self.workbench_recount();
            self.record_workbench_edit(WorkbenchEdit::Excluded(before), "Include all fit points");
        }
        Ok(())
    }

    /// Updates the number of points the workbench's request fits.
    pub(crate) fn workbench_recount(&mut self) {
        if let Some(w) = self.fit_workbench.as_ref() {
            let points = workbench_data(&self.project, w, &w.request).map(|d| d.x.len());
            if let Some(w) = self.fit_workbench.as_mut() {
                w.points = points;
            }
        }
    }
}

/// The previous value of the workbench setting changed by a gesture.
#[derive(Debug, Clone)]
pub(crate) enum WorkbenchEdit {
    Request(Box<FitRequest>),
    Excluded(Vec<usize>),
}

impl WorkbenchEdit {
    pub(crate) fn swap(&mut self, w: &mut FitWorkbench) {
        match self {
            Self::Request(request) => std::mem::swap(&mut w.request, request),
            Self::Excluded(excluded) => std::mem::swap(&mut w.excluded, excluded),
        }
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        match self {
            Self::Request(r) => {
                r.function.capacity()
                    + r.params
                        .as_ref()
                        .map_or(0, |p| p.capacity() * std::mem::size_of::<ParamSpec>())
            }
            Self::Excluded(points) => points.capacity() * std::mem::size_of::<usize>(),
        }
    }
}

impl Session {
    fn record_workbench_edit(&mut self, before: WorkbenchEdit, label: &str) {
        if let Some(w) = self.fit_workbench.as_mut() {
            w.model_picked = true;
        }
        self.workbench_stop();
        if self.record_undo {
            self.history.checkpoint_fit(&self.project, before, label);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_data::{Column, ColumnMeta, ColumnRole};

    /// A workbench on a Gaussian peak y = 1 + 4·exp(−(x − 5)²/2) at x = 0, 0.25, …, 10.
    fn peak_session(function: &str) -> Session {
        let x: Vec<f64> = (0..=40).map(|i| i as f64 * 0.25).collect();
        let y: Vec<f64> = x
            .iter()
            .map(|x| 1.0 + 4.0 * (-(x - 5.0) * (x - 5.0) / 2.0).exp())
            .collect();
        session_with(x, y, function)
    }

    fn session_with(x: Vec<f64>, y: Vec<f64>, function: &str) -> Session {
        let col = |s: &str, role, v: Vec<f64>| {
            Column::from_f64(v).with_meta(ColumnMeta {
                role,
                ..ColumnMeta::named(s)
            })
        };
        let mut s = Session::new(Project::empty());
        s.add_workbook(crate::Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "Data".into(),
            columns: vec![col("A", ColumnRole::X, x), col("B", ColumnRole::Y, y)],
            metadata: Vec::new(),
            sheet: String::new(),
        });
        let mut g = novaplot_plot::Graph::default();
        g.layers[0]
            .plots
            .push(novaplot_plot::Plot::new("Data", "A", "B", 0));
        s.add_graph(g);
        s.workbench_open(0, 0, 0, function).unwrap();
        s
    }

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() < tol, "{a} vs {b}");
    }

    /// Gauss (area form) y0 = 1, xc = 5, w = 2, A = 4·w·√(π/2): the top handle sits at
    /// (5, 5), the width handle at the half maximum x = 5 + √(2 ln 2) ≈ 6.1774, y = 3.
    #[test]
    fn peak_handles_sit_on_top_and_half_width() {
        let mut s = peak_session("Gauss");
        let a = 4.0 * 2.0 * (std::f64::consts::PI / 2.0).sqrt();
        s.workbench_set_start_values(&[1.0, 5.0, 2.0, a]).unwrap();
        let hand = s.workbench_hand().unwrap();
        let h = hand.handles();
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].kind, HandleKind::Top);
        close(h[0].x, 5.0, 1e-12);
        close(h[0].y, 5.0, 1e-9);
        assert_eq!(h[1].kind, HandleKind::Width);
        close(h[1].x, 5.0 + (2.0 * 2f64.ln()).sqrt(), 1e-9);
        close(h[1].y, 3.0, 1e-9);
        assert_eq!(hand.x_range, (0.0, 10.0));
    }

    /// Dragging the top moves the centre and sets the height; dragging the width scales w
    /// and keeps the height (the area follows).
    #[test]
    fn dragging_peak_handles_sets_start_values() {
        let mut s = peak_session("Gauss");
        let a = 4.0 * 2.0 * (std::f64::consts::PI / 2.0).sqrt();
        s.workbench_set_start_values(&[1.0, 5.0, 2.0, a]).unwrap();
        s.workbench_drag_handle(HandleKind::Top, 6.0, 9.0).unwrap();
        let hand = s.workbench_hand().unwrap();
        let p = &hand.values;
        close(p[1], 6.0, 1e-12);
        close(hand.eval.at(6.0, p), 9.0, 1e-9);
        assert!(s.fit_workbench.as_ref().unwrap().rows.is_empty(), "no fit");

        // Twice the half width: w doubles, the height stays 8 above y0.
        let hw = hand.handles()[1].x - 6.0;
        s.workbench_drag_handle(HandleKind::Width, 6.0 + 2.0 * hw, 0.0)
            .unwrap();
        let hand = s.workbench_hand().unwrap();
        close(hand.values[2], 4.0, 1e-6);
        close(hand.eval.at(6.0, &hand.values), 9.0, 1e-9);
        close(hand.handles()[1].x - 6.0, 2.0 * hw, 1e-6);
    }

    /// Voigt scales both widths; Lorentz and GaussAmp get the same two handles.
    #[test]
    fn other_peaks_have_handles() {
        for f in ["Lorentz", "GaussAmp", "Voigt", "PsdVoigt1", "Laplace"] {
            let s = peak_session(f);
            let hand = s.workbench_hand().unwrap();
            let kinds: Vec<HandleKind> = hand.handles().iter().map(|h| h.kind).collect();
            assert_eq!(kinds, [HandleKind::Top, HandleKind::Width], "{f}");
            let p = hand.drag(HandleKind::Top, 4.0, 7.0).unwrap();
            close(hand.eval.at(4.0, &p), 7.0, 1e-6);
        }
        let s = peak_session("Voigt");
        let hand = s.workbench_hand().unwrap();
        let w = hand.handles()[1].clone();
        assert_eq!(w.params, [3, 4, 2], "wG, wL and A");
        let xc = hand.values[1];
        let p = hand
            .drag(HandleKind::Width, xc + 3.0 * (w.x - xc), 0.0)
            .unwrap();
        close(p[3] / hand.values[3], 3.0, 1e-9);
        close(p[4] / hand.values[4], 3.0, 1e-9);
        // A sine has no peak at xc; a line no handles at all.
        assert!(
            peak_session("Sine")
                .workbench_hand()
                .unwrap()
                .handles()
                .is_empty()
        );
        assert!(
            peak_session("Line")
                .workbench_hand()
                .unwrap()
                .handles()
                .is_empty()
        );
    }

    /// ExpDec1 y0 = 1, A1 = 4, t1 = 2 on x ∈ [0, 10]: the start handle at (0, 5), the
    /// plateau at (10, 1); moving the plateau keeps the start point.
    #[test]
    fn decay_handles_set_start_and_plateau() {
        let x: Vec<f64> = (0..=20).map(|i| i as f64 * 0.5).collect();
        let y: Vec<f64> = x.iter().map(|x| 1.0 + 4.0 * (-x / 2.0).exp()).collect();
        let mut s = session_with(x, y, "ExpDec1");
        s.workbench_set_start_values(&[1.0, 4.0, 2.0]).unwrap();
        let h = s.workbench_hand().unwrap().handles();
        assert_eq!(
            h.iter().map(|h| (h.kind, h.x, h.y)).collect::<Vec<_>>(),
            [
                (HandleKind::Start, 0.0, 5.0),
                (HandleKind::Plateau, 10.0, 1.0)
            ]
        );
        s.workbench_drag_handle(HandleKind::Start, 0.0, 7.0)
            .unwrap();
        close(s.workbench_hand().unwrap().values[1], 6.0, 1e-12);
        s.workbench_drag_handle(HandleKind::Plateau, 10.0, 2.0)
            .unwrap();
        let hand = s.workbench_hand().unwrap();
        close(hand.values[0], 2.0, 1e-12);
        close(hand.eval.at(0.0, &hand.values), 7.0, 1e-12);
    }

    /// Fixed parameters get no handle and no change; sliders span the data.
    #[test]
    fn fixed_parameters_and_slider_ranges() {
        let mut s = peak_session("Gauss");
        let w = s.fit_workbench.as_ref().unwrap();
        let mut specs = start_specs(&s.project, w).unwrap();
        specs[1].fixed = true;
        let r = FitRequest {
            params: Some(specs),
            ..w.request.clone()
        };
        s.workbench_set_request(r).unwrap();
        let hand = s.workbench_hand().unwrap();
        let kinds: Vec<HandleKind> = hand.handles().iter().map(|h| h.kind).collect();
        assert_eq!(kinds, [HandleKind::Width]);
        assert!(s.workbench_drag_handle(HandleKind::Top, 1.0, 1.0).is_err());
        assert_eq!(hand.slider_range(1), (0.0, 10.0), "xc: X range");
        assert_eq!(hand.slider_range(2).0, 0.0, "w from 0");
        let (lo, hi) = hand.slider_range(0);
        assert!(lo < 1.0 && hi > 5.0, "y0 over the Y range");
        let (lo, hi) = hand.slider_range(3);
        assert!(
            lo <= hand.values[3] && hand.values[3] <= hi,
            "holds the value"
        );
    }

    /// Excluded points leave the fit and come back when toggled again or by include all;
    /// the project does not change.
    #[test]
    fn excluded_points_leave_the_fit() {
        let mut s = peak_session("Gauss");
        let before = s.project.clone();
        let all = s.fit_workbench.as_ref().unwrap().points.clone().unwrap();
        assert_eq!(s.workbench_toggle_points(&[3, 7]).unwrap(), 2);
        assert_eq!(s.fit_workbench.as_ref().unwrap().points, Ok(all - 2));
        let row = s
            .workbench_try(s.fit_workbench.as_ref().unwrap().request.clone())
            .unwrap();
        assert_eq!(s.fit_workbench.as_ref().unwrap().rows[row].points, all - 2);
        assert_eq!(s.project, before);
        let pts = curve_points(&s.project, s.fit_workbench.as_ref().unwrap()).unwrap();
        assert_eq!(pts.len(), all);
        assert!(pts[3].excluded && pts[7].excluded && !pts[4].excluded);
        s.workbench_toggle_points(&[3]).unwrap();
        assert_eq!(s.fit_workbench.as_ref().unwrap().excluded, [7]);
        s.workbench_include_all().unwrap();
        assert_eq!(s.fit_workbench.as_ref().unwrap().points, Ok(all));
    }
}
