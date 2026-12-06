# Interactive fitting (FIT-11), design 2026-12-05

The fit workbench (docked tab, `fit_view.rs`, `fit_panels/`, session `fit_workbench.rs`,
`fit_handles.rs`) already fits single curves, global fits with shared parameters and surfaces;
it ranks library models for the data, guesses start values, fits in the background with
Cancel, keeps a table of every model tried (R², reduced χ², AIC, BIC, ΔAIC), shows the curve with
a 95 % confidence band and the residuals, and lets the user drag handles on a dashed start curve,
set the X range with two markers and exclude points by click or Shift-box, all inside the
workbench's own small plot. A kept fit is a recorded operation that refits when its data change.

This note says what is still missing for interactive fitting, taking MATLAB's Curve Fitter
(Curve Fitting Toolbox) as the main reference: what to take from it, where Novaplot should do
better, and how, split into work packages.

## 1. What the reference does well, and what we take

| Reference | Novaplot today | Take |
|---|---|---|
| One session around one data set holds many named fits; each fit has its own fit type, options and exclusions, and the fits can be shown side by side. | Table of fits per workbench; one request; tried rows keep their own settings; "Duplicate" copies a row's settings. | Name rows (editable, default "Gauss 1"); exclusions belong to the row that used them. |
| Table of fits with SSE, R², adjusted R², RMSE, DFE; sort by any column. | R², reduced χ², AIC, BIC, ΔAIC. | Add SSE, adjusted R², RMSE (Root-MSE), DFE; add the **Akaike weight** (see §2). |
| Fit types beyond parametric models: **smoothing spline** with a smoothing parameter p (default chosen from the data, slider 0…1), **interpolants** (linear, nearest, cubic spline, shape-preserving PCHIP), **Fourier** (1–8 terms), **sum of sines** (1–8), **rational** (numerator/denominator degree), **power** (a·x^b, a·x^b + c), **Weibull**, **polynomial with "center and scale"** (x → (x − mean)/std for conditioning). | Library of parametric models, polynomials by degree, user formulas. | All of these, as model kinds of the workbench. Splines and interpolants are nonparametric: no parameters table, no AIC; they report SSE, R² and the effective degrees of freedom (spline). |
| **Robust fitting**: Off, LAR (least absolute residuals), Bisquare (iteratively reweighted). | None. | Robust option per row: Off / LAR / Bisquare via IRLS around the existing Levenberg–Marquardt; robust weights shown per point. |
| Fit options: algorithm, start point, lower/upper bounds per coefficient, tolerances, max iterations. | Start values, fixed flag and bounds in `ParamSpec`; sliders for start values. | Bounds editable in the parameters panel (lower / start / upper per row, fix tick); tolerances and iterations under "More". |
| **Exclusions**: click or brush points in the fit plot or the residual plot; **exclusion rules** by X or Y range; excluded points drawn with a cross. | Click and Shift-box in the curve panel; X range markers. | Brush in the residual strip too; rules "exclude x < a", "y > b", and "outliers \|r\| > k·σ" as a list under Data, each switchable. |
| **Prediction bounds**: level, functional vs observation, simultaneous vs non-simultaneous. | 95 % confidence band (functional, non-simultaneous). `fit::bands` already computes prediction half-widths. | Band choice: none / confidence / prediction; level; simultaneous (Scheffé-type, `p·F(p, n−p)`) or pointwise. |
| **Validation data**: goodness of fit of the model on a second data set. | None. | Optional validation curve (another plot or the excluded points): SSE, RMSE on it in the table. |
| Auto-fit on every change. | Auto fit switch. | Keep. |
| Results go to the workspace as a fit object that can be evaluated, differentiated, integrated; "Generate code". | Keep writes the fit curve, parameters and report into the project. | **Evaluate** (§3): value, first and second derivative, integral from a, and inverse (x for a given y) at chosen X values into a result sheet. Code generation becomes "Copy as MCP call" now and a script later (the script crate is not ready). |
| 3D: surface fits with contour and residual plots. | Surface mode with XYZ grid previews. | Residuals of surface fits as a colour map; not in this round otherwise. |

## 2. Where the reference is weak, and how Novaplot does better

1. **Start values are typed, not shown.** Curve Fitter fits from start points in a table; when a
   fit fails, the user guesses numbers. Novaplot shows the model at its start values as a dashed
   curve and lets the user drag it into place. The gap: this only happens in the workbench's own
   small plot. **Fit on the graph** (FIT-11a) puts the same handles, the dashed start curve, the
   X range markers and point exclusion onto the real graph in the canvas while the workbench is
   open for that curve, at full size and with the plot's own axes, so a peak in a crowded
   spectrum can be grabbed precisely. Handles follow the model kind: peak top (centre, height),
   half width, baseline, decay start and plateau, and for polynomials and splines a few control
   points. Dragging updates the dashed curve every frame and, with auto fit on, starts a fit
   when the drag ends (not during it, so the curve does not jump under the pointer).
2. **Outliers are found by eye.** The reference lets the user exclude points but does not say
   which ones look wrong. Novaplot marks suspicious points from the residuals of the current fit
   (studentised residual above k, default 3, and high leverage) with a small ring and offers
   "Exclude n suggested outliers" and "Try a robust fit" next to the table; both create a new
   row, so the original stays for comparison.
3. **Choosing between models is left to the user.** The table shows R² for everything, which
   always prefers more parameters. Novaplot already ranks models and shows ΔAIC; it adds the
   **Akaike weight** wᵢ = exp(−Δᵢ/2)/Σ exp(−Δⱼ/2) as a percentage ("this model carries 72 % of
   the evidence") and greys rows with Δ > 10. Nonparametric rows are compared on SSE/RMSE only
   and marked as such.
4. **Uncertainty is a number per coefficient.** The reference shows confidence intervals but
   not that two parameters are nearly the same thing. Novaplot shows the **parameter
   correlation matrix** on demand and warns on |ρ| > 0.95 ("A and w are strongly correlated:
   fix one or widen the X range"), and for two chosen parameters draws the **SSE contour** over
   their ±3σ box (the confidence region), which shows banana-shaped or unbounded minima.
5. **Residuals are only plotted.** Novaplot adds a compact diagnostics line under the residual
   strip: Durbin–Watson statistic (systematic misfit), runs test, normality of the residuals
   (Shapiro–Wilk p), each with a plain-language verdict, and a residual histogram/QQ toggle.
6. **A fit is a snapshot.** In the reference, a saved fit does not know its data any more.
   Novaplot's kept fit is a recorded operation: it refits when the data change, and Change
   parameters reopens the workbench on it. Interactive work must keep this: every new setting
   (fit type, robust mode, exclusion rules, bounds, band) is part of the record and survives
   save, reload and refit.
7. **Big data stalls the app.** Fits run as background jobs with progress and Cancel; the
   dashed start curve and the handles are evaluated on at most a few thousand X positions; the
   graph overlay uses the plot's decimated points.

## 3. Work packages

Each package keeps GUI, session and MCP in step (MCP: `fit_workbench` / `fit_plot` arguments,
described in `mcp/schema.rs`), records new settings in the fit operation (with project format
migration where fields are added) and comes with session tests, gesture tests and reference
tests for numerics.

| ID | Package | Class | Depends on |
|---|---|---|---|
| FIT-11a | **Fit on the graph**: handles, dashed start curve, X range markers, click/brush exclusion and the suggested-outlier rings drawn on the real graph for the workbench's curve (graph view overlay, `graph_view/`), driven by the existing `fit_handles` API; Esc or closing the workbench ends it; one undo step per drag; MCP: `fit_workbench` actions `drag_handle`, `exclude_points` already exist or get added. | L | — |
| FIT-11b | **More fit types**: smoothing spline (p, default from data, effective dof), interpolants (linear, nearest, cubic, PCHIP), Fourier n, sum of sines n, rational (m/n), power (2 forms), Weibull, polynomial center-and-scale; library entries with guesses and reference tests against SciPy (`UnivariateSpline`/`make_smoothing_spline`, `CubicSpline`, `PchipInterpolator`, `curve_fit`). | L | — |
| FIT-11c | **Robust fits, bounds and bands**: Off/LAR/Bisquare via IRLS (reference: MATLAB `fit` robust options / statsmodels RLM bisquare, tuning 4.685), robust weights per point; lower/start/upper/fix editing in the parameters panel; band choice (none, confidence, prediction; level; simultaneous or pointwise) in curve panel and on Keep. | M–L | — |
| FIT-11d | **Compare and diagnose**: table columns SSE, adjusted R², RMSE, DFE, Akaike weight, editable row names; suggested outliers (studentised residual, leverage) with "Exclude suggested" and "Try robust" (row actions); exclusion rules list; correlation matrix with warnings; SSE contour for two parameters; diagnostics line (Durbin–Watson, runs test, Shapiro–Wilk); validation data. | L | FIT-11c (robust row action) |
| FIT-11e | **Evaluate**: value, derivatives, integral, inverse at X values from a column or a list into a result sheet, recorded so it follows refits; "Copy as MCP call" for a row. | M | — |

Order: FIT-11a and FIT-11b in parallel (graph overlay vs analysis library and model list), then
FIT-11c, then FIT-11d and FIT-11e.

## 4. Decisions

- Interactive changes never fit during a drag; a fit starts on release (auto fit) or on Fit.
- Exclusions, rules, robust mode, bounds and band settings are per row and part of the record.
- Nonparametric fits (spline, interpolant) are rows like any other but report no parameters,
  no AIC/BIC and no confidence intervals for coefficients; their bands come from the
  residual variance (spline) or are not shown (interpolant).
- Text in the UI describes what a setting does in Novaplot's own words; product names appear
  only in this design note and in reference tests.
