//! Suggest a model (QOL-04): every library function is fitted to the curve with a bounded
//! number of iterations, and the functions are ranked by AIC (best first). Functions whose fit
//! fails (no finite χ² or AIC, too few points) are left out. Nothing in the project changes.
//!
//! The fit workbench starts the ranking when it opens on a curve
//! ([`Session::workbench_suggest_in_background`]); when it arrives, the best model becomes the
//! workbench's model unless the user has picked one ([`FitWorkbench::model_picked`]).
//!
//! [`FitWorkbench::model_picked`]: crate::fit_workbench::FitWorkbench::model_picked
//!
//! Library functions that are the same model in another parameterisation
//! ([`EQUIVALENT`]) appear once: the first of them in the ranking. With the preference
//! [`suggest_user_functions`](crate::prefs::Preferences::suggest_user_functions) the
//! project's user functions are ranked too (from their start values). With auto fit on, the
//! preselected model is fitted when the ranking arrives.

use novaplot_analysis::fit::{FitOptions, UserFunction, UserModel, Weights, fit_with_progress};
use novaplot_analysis::library::{LibraryModel, functions};
use novaplot_core::DocId;

use crate::fitting::FitData;
use crate::jobs::{Apply, JobId, JobKind, Progress};
use crate::user_functions::USER_PREFIX;
use crate::{FitRequest, OpResult, Session};

/// Groups of library functions that describe the same curves in another parameterisation
/// (Gauss by area or by amplitude; an exponential with offset by time constant, rate or
/// base). A ranking keeps only the best of each group.
pub const EQUIVALENT: &[&[&str]] = &[
    &["Gauss", "GaussAmp"],
    &["ExpDec1", "Exponential", "Asymptotic1"],
];

/// The group of [`EQUIVALENT`] functions that `id` belongs to, if any.
fn equivalence_group(id: &str) -> Option<usize> {
    EQUIVALENT.iter().position(|g| g.contains(&id))
}

/// Iterations of each quick fit.
pub const SUGGEST_ITERATIONS: usize = 200;

/// Number of models the workbench offers as chips.
pub const SUGGESTED: usize = 3;

/// AICs closer than this count as equal; the earlier library function ranks first (so Gauss
/// before its amplitude form, ExpDec1 before Exponential).
const AIC_TIE: f64 = 1e-3;

/// A library function ranked for a curve.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelRank {
    /// Function id (`Gauss`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// AIC of the quick fit (smaller is better).
    pub aic: f64,
    /// R² of the quick fit.
    pub r_squared: f64,
    /// Number of parameters.
    pub params: usize,
}

/// Ranks the library functions and the functions of `user` for `data` by the AIC of a quick
/// fit (best first; of [`EQUIVALENT`] library functions only the best is kept); stops with
/// an error when `progress` is cancelled. User functions that cannot be compiled are left
/// out; they rank after library functions of the same AIC.
pub fn rank_models(
    data: &FitData,
    user: &[UserFunction],
    progress: &Progress,
) -> OpResult<Vec<ModelRank>> {
    let weights = data.sigma.clone().map_or(Weights::None, Weights::Sigma);
    let options = FitOptions {
        max_iterations: SUGGEST_ITERATIONS,
        ..FitOptions::default()
    };
    // Keep suggestions to the general-purpose models. The extended families provide
    // explicit control over the term count or degrees when chosen in the model list.
    let all: Vec<_> = functions().iter().filter(|f| !f.single_only()).collect();
    let total = (all.len() + user.len()) as f64;
    let mut ranks: Vec<(usize, ModelRank)> = Vec::new();
    for (k, f) in user.iter().enumerate() {
        progress.check()?;
        let start = k as f64 / total;
        let Ok(compiled) = f.compile() else {
            continue;
        };
        if data.x.len() <= f.params.len() {
            continue;
        }
        let Ok(r) = progress.analysis(start, start + 1.0 / total, |p| {
            fit_with_progress(
                &UserModel::new(&compiled, &data.x),
                &data.y,
                &weights,
                &f.specs(),
                &options,
                Some(p),
            )
            .map_err(|e| e.to_string())
        }) else {
            progress.check()?;
            continue;
        };
        if r.chi2.is_finite() && r.aic.is_finite() {
            ranks.push((
                all.len() + k,
                ModelRank {
                    id: format!("{USER_PREFIX}{}", f.id),
                    name: f.name.clone(),
                    aic: r.aic,
                    r_squared: r.r_squared,
                    params: f.params.len(),
                },
            ));
        }
    }
    for (i, f) in all.into_iter().enumerate() {
        progress.check()?;
        let start = (user.len() + i) as f64 / total;
        if data.x.len() <= f.params.len() {
            continue;
        }
        let specs = f.default_specs(&data.x, &data.y);
        let Ok(r) = progress.analysis(start, start + 1.0 / total, |p| {
            fit_with_progress(
                &LibraryModel::new(f, &data.x),
                &data.y,
                &weights,
                &specs,
                &options,
                Some(p),
            )
            .map_err(|e| e.to_string())
        }) else {
            progress.check()?;
            continue;
        };
        if r.chi2.is_finite() && r.aic.is_finite() {
            ranks.push((
                i,
                ModelRank {
                    id: f.id.into(),
                    name: f.name.into(),
                    aic: r.aic,
                    r_squared: r.r_squared,
                    params: f.params.len(),
                },
            ));
        }
    }
    ranks.sort_by(|a, b| a.1.aic.total_cmp(&b.1.aic));
    // Within a tie, library order (each swap removes one inversion, so this ends).
    let mut k = 1;
    while k < ranks.len() {
        let (a, b) = (&ranks[k - 1], &ranks[k]);
        if (b.1.aic - a.1.aic).abs() < AIC_TIE && b.0 < a.0 {
            ranks.swap(k - 1, k);
            k = (k - 1).max(1);
        } else {
            k += 1;
        }
    }
    let mut seen = Vec::new();
    Ok(ranks
        .into_iter()
        .map(|(_, r)| r)
        .filter(|r| match equivalence_group(&r.id) {
            Some(g) if seen.contains(&g) => false,
            Some(g) => {
                seen.push(g);
                true
            }
            None => true,
        })
        .collect())
}

/// Owner of the ranking job.
const OWNER: &str = "fit_suggest";

impl Session {
    /// The library functions ranked for plot `plot` of layer `layer` of graph `graph` (the
    /// points `request` selects: its weights and X range; its function does not matter), best
    /// first by AIC. Nothing changes.
    pub fn fit_suggest(
        &self,
        graph: usize,
        layer: usize,
        plot: usize,
        request: &FitRequest,
    ) -> OpResult<Vec<ModelRank>> {
        let data = self.fit_data(graph, layer, plot, request)?;
        if data.x.is_empty() {
            return Err("The curve has no points to fit.".into());
        }
        rank_models(&data, &self.suggested_user_functions(), &Progress::new())
    }

    /// The user functions a ranking includes: all of the project's with the preference
    /// [`suggest_user_functions`](crate::prefs::Preferences::suggest_user_functions), else
    /// none.
    fn suggested_user_functions(&self) -> Vec<UserFunction> {
        if self.prefs.get().suggest_user_functions {
            self.project.user_functions.to_vec()
        } else {
            Vec::new()
        }
    }

    /// Ranks the models for the workbench's curve here and now and applies the ranking (see
    /// [`workbench_suggest_in_background`](Self::workbench_suggest_in_background)); with
    /// auto fit on, the preselected model is fitted here and now too. Returns the message.
    pub fn workbench_suggest(&mut self) -> OpResult<String> {
        let (g, l, p, request) = self.suggest_target()?;
        let graph = self.project.graphs[g].doc.id;
        let ranks = self.fit_suggest(g, l, p, &request)?;
        let (msg, fit) = apply_suggestions(self, graph, ranks)?;
        if let Some(request) = fit {
            self.workbench_try(request)?;
        }
        Ok(msg)
    }

    /// Ranks the models for the workbench's curve in the background; when the ranking
    /// arrives it becomes [`suggestions`](crate::fit_workbench::FitWorkbench::suggestions),
    /// and its best model the workbench's model unless the user has picked one; with auto
    /// fit on, that model is then fitted in the background. A newer ranking cancels an
    /// older one.
    pub fn workbench_suggest_in_background(&mut self) -> OpResult<JobId> {
        let (g, l, p, request) = self.suggest_target()?;
        let graph = self.project.graphs[g].doc.id;
        let user = self.suggested_user_functions();
        let docs = self.fit_documents(g, &[(l, p)])?;
        let id = self.spawn_job(
            "Suggest a model",
            JobKind::Preview(OWNER.into()),
            &docs,
            move |project, progress| {
                let data = crate::fitting::fit_data_of(project, g, l, p, &request)?;
                let ranks = rank_models(&data, &user, progress)?;
                Ok(Box::new(move |s: &mut Session| {
                    let (msg, fit) = apply_suggestions(s, graph, ranks)?;
                    if let Some(request) = fit {
                        s.workbench_try_in_background(request)?;
                    }
                    Ok(msg)
                }) as Apply)
            },
        );
        if let Some(w) = self.fit_workbench.as_mut() {
            w.suggesting = Some(id);
        }
        Ok(id)
    }

    /// The workbench's curve and request.
    fn suggest_target(&self) -> OpResult<(usize, usize, usize, FitRequest)> {
        let w = self
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?;
        let g = self
            .project
            .graph_pos(w.target.graph)
            .ok_or("The graph of the fit workbench no longer exists.")?;
        Ok((g, w.target.layer, w.target.plot, w.request.clone()))
    }
}

/// Stores `ranks` in the workbench of `graph` and preselects the best model if the user has
/// not picked one. Returns the message and, when a model was preselected and auto fit is on,
/// the request to fit.
fn apply_suggestions(
    s: &mut Session,
    graph: DocId,
    ranks: Vec<ModelRank>,
) -> OpResult<(String, Option<FitRequest>)> {
    let w = s
        .fit_workbench
        .as_mut()
        .filter(|w| w.target.graph == graph)
        .ok_or("The fit workbench was closed.")?;
    w.suggesting = None;
    w.suggestions = ranks;
    let Some(best) = w.suggestions.first() else {
        return Err("No library model could be fitted to this curve.".into());
    };
    let best = best.id.clone();
    let preselect = !w.model_picked;
    if preselect && w.request.function != best {
        w.request.select_model(best);
        w.request.params = None;
    }
    let fit = (preselect && w.auto_fit).then(|| w.request.clone());
    let names: Vec<&str> = w
        .suggestions
        .iter()
        .take(SUGGESTED)
        .map(|m| m.id.as_str())
        .collect();
    let msg = format!(
        "Suggested models (by AIC of a quick fit): {}.",
        names.join(", ")
    );
    Ok((msg, fit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    /// A session with one curve y = f(x) (x from 0 to 10, 201 points) plus a small
    /// deterministic noise, and the workbench open on it with Line as the model.
    fn session(f: impl Fn(f64) -> f64) -> Session {
        use novaplot_data::{Column, ColumnMeta, ColumnRole};
        let x: Vec<f64> = (0..=200).map(|i| i as f64 * 0.05).collect();
        // Pseudo-random noise in [−0.5, 0.5) (a linear congruential generator).
        let mut seed: u64 = 12345;
        let mut noise = || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        let y: Vec<f64> = x.iter().map(|&x| f(x) + 0.02 * noise()).collect();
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
        s.workbench_open(0, 0, 0, "Line").unwrap();
        s
    }

    fn first(f: impl Fn(f64) -> f64) -> (String, Vec<ModelRank>) {
        let mut s = session(f);
        let before = s.project.clone();
        s.workbench_suggest().unwrap();
        assert_eq!(s.project, before, "ranking changes nothing");
        let w = s.fit_workbench.as_ref().unwrap();
        assert_eq!(w.request.function, w.suggestions[0].id, "best preselected");
        (w.suggestions[0].id.clone(), w.suggestions.clone())
    }

    /// QOL-04: a Gaussian peak ranks Gauss first, an exponential decay ExpDec1, a damped sine
    /// SineDamp; the ranking is sorted by AIC.
    #[test]
    fn typical_curves_rank_their_model_first() {
        type Curve = fn(f64) -> f64;
        let cases: [(&str, Curve); 3] = [
            ("Gauss", |x| {
                1.0 + 5.0 / (1.5 * (std::f64::consts::PI / 2.0).sqrt())
                    * (-2.0 * ((x - 5.0) / 1.5f64).powi(2)).exp()
            }),
            ("ExpDec1", |x| 0.5 + 4.0 * (-x / 2.0).exp()),
            ("SineDamp", |x| {
                0.2 + 3.0 * (-x / 4.0).exp() * (std::f64::consts::PI * (x - 0.5) / 1.2).sin()
            }),
        ];
        for (want, f) in cases {
            let (best, ranks) = first(f);
            assert_eq!(best, want, "{ranks:?}");
            assert!(
                ranks.windows(2).all(|w| w[0].aic <= w[1].aic + AIC_TIE),
                "{want}: {ranks:?}"
            );
            assert!(ranks.len() >= SUGGESTED, "{want}: {ranks:?}");
        }
    }

    /// A model the user picked stays; the ranking runs in the background and can be
    /// cancelled.
    #[test]
    fn picked_model_stays_and_background_ranking_arrives() {
        let mut s = session(|x| 0.5 + 4.0 * (-x / 2.0).exp());
        let mut r = s.fit_workbench.as_ref().unwrap().request.clone();
        r.function = "Lorentz".into();
        s.workbench_set_request(r).unwrap();
        assert!(s.fit_workbench.as_ref().unwrap().model_picked);
        let id = s.workbench_suggest_in_background().unwrap();
        assert_eq!(s.fit_workbench.as_ref().unwrap().suggesting, Some(id));
        let start = std::time::Instant::now();
        while s.fit_workbench.as_ref().unwrap().suggestions.is_empty() {
            assert!(start.elapsed().as_secs() < 60);
            s.poll_jobs();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let w = s.fit_workbench.as_ref().unwrap();
        assert_eq!(w.suggestions[0].id, "ExpDec1");
        assert_eq!(w.request.function, "Lorentz", "the user's pick stays");
        assert_eq!(w.suggesting, None);

        let cancelled = Progress::new();
        cancelled.cancel();
        let data = s.fit_data(0, 0, 0, &FitRequest::default()).unwrap();
        assert!(rank_models(&data, &[], &cancelled).is_err());
    }

    /// Equivalent library models appear once: the best of each group.
    #[test]
    fn equivalent_models_are_suggested_once() {
        let (_, ranks) = first(|x| 0.5 + 4.0 * (-x / 2.0).exp());
        for group in EQUIVALENT {
            let n = ranks
                .iter()
                .filter(|r| group.contains(&r.id.as_str()))
                .count();
            assert!(n <= 1, "{group:?} in {ranks:?}");
        }
        assert!(
            !ranks
                .iter()
                .any(|r| r.id == "Exponential" || r.id == "Asymptotic1")
        );
        let (best, ranks) = first(|x| 1.0 + 3.0 * (-(x - 5.0).powi(2) / 2.0).exp());
        assert!(best == "Gauss" || best == "GaussAmp", "{ranks:?}");
        assert_eq!(
            ranks.iter().filter(|r| r.id.starts_with("Gauss")).count(),
            1,
            "{ranks:?}"
        );
    }

    /// With auto fit on, the preselected model is fitted when the ranking arrives; a model
    /// the user picked is not.
    #[test]
    fn auto_fit_fits_the_preselected_model() {
        let mut s = session(|x| 0.5 + 4.0 * (-x / 2.0).exp());
        s.workbench_set_auto_fit(true).unwrap();
        s.workbench_suggest().unwrap();
        let w = s.fit_workbench.as_ref().unwrap();
        assert_eq!(w.rows.len(), 1);
        assert_eq!(w.rows[0].function, "ExpDec1");
        assert!(!w.model_picked);

        let mut s = session(|x| 0.5 + 4.0 * (-x / 2.0).exp());
        let id = s
            .workbench_set_auto_fit(true)
            .and_then(|()| s.workbench_suggest_in_background());
        let id = id.unwrap();
        let start = std::time::Instant::now();
        while s.fit_workbench.as_ref().unwrap().rows.is_empty() {
            assert!(
                start.elapsed().as_secs() < 60,
                "ranking {id:?} and fit arrive"
            );
            s.poll_jobs();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            s.fit_workbench.as_ref().unwrap().rows[0].function,
            "ExpDec1"
        );

        let mut s = session(|x| 0.5 + 4.0 * (-x / 2.0).exp());
        s.workbench_set_auto_fit(true).unwrap();
        let mut r = s.fit_workbench.as_ref().unwrap().request.clone();
        r.function = "Lorentz".into();
        s.workbench_set_request(r).unwrap();
        s.workbench_suggest().unwrap();
        assert!(s.fit_workbench.as_ref().unwrap().rows.is_empty());
    }

    /// User functions are ranked only with the preference on.
    #[test]
    fn user_functions_are_ranked_on_request() {
        use novaplot_analysis::fit::UserParam;
        let mut s = session(|x| 0.5 + 4.0 * (-x / 2.0).exp());
        s.define_user_function(UserFunction::new(
            "decay",
            "c + a*exp(-x/t)",
            vec![
                UserParam::new("c", 0.4),
                UserParam::new("a", 3.0),
                UserParam::new("t", 1.5),
            ],
        ))
        .unwrap();
        let ranks = s.fit_suggest(0, 0, 0, &FitRequest::default()).unwrap();
        assert!(!ranks.iter().any(|r| r.id.starts_with(USER_PREFIX)));
        s.prefs.edit(|p| p.suggest_user_functions = true);
        let ranks = s.fit_suggest(0, 0, 0, &FitRequest::default()).unwrap();
        let user = ranks.iter().find(|r| r.id == "user:decay").expect("ranked");
        assert_eq!(user.params, 3);
        // The same model as ExpDec1 ties with it and ranks after the library function.
        let lib = ranks.iter().position(|r| r.id == "ExpDec1").unwrap();
        let usr = ranks.iter().position(|r| r.id == "user:decay").unwrap();
        assert!(lib < usr, "{ranks:?}");
    }
}
