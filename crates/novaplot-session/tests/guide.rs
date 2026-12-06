//! The analysis guide (`docs/guide`) and the examples behind it.
//!
//! `guide_is_current` fails when `GUIDE.md`, a figure or a dataset differs from what the
//! examples generate. Regenerate with `NOVAPLOT_UPDATE_GUIDE=1 cargo test -p novaplot-session --test guide`;
//! this also writes the PDF (built on demand, not committed) to `target/guide/` and renders
//! preview PNGs of some of its pages there.

use std::collections::HashMap;
use std::path::PathBuf;

use novaplot_plot::document::{DocImage, layout_document};
use novaplot_session::examples::{CHAPTERS, GUIDE_PDF, dataset_csv, guide_doc_options, guide_pdf};
use novaplot_session::{Project, Session, example_csv, example_scenes, examples, guide};

fn guide_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/guide")
}

/// Renders the title page, the contents and a few content pages of the PDF guide into
/// `target/guide/page-<n>.png` for a visual check.
fn preview_pages(md: &str) {
    let scenes: HashMap<String, novaplot_render::Scene> = examples()
        .iter()
        .flat_map(|ex| example_scenes(ex.id))
        .collect();
    let doc = layout_document(md, &guide_doc_options(), &|p| {
        scenes.get(p).cloned().map(DocImage::Scene)
    })
    .expect("the guide lays out");
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/guide");
    std::fs::create_dir_all(&out).unwrap();
    let n = doc.pages.len();
    let extra: Vec<usize> = std::env::var("NOVAPLOT_GUIDE_PAGES")
        .ok()
        .map(|s| s.split(',').filter_map(|p| p.trim().parse().ok()).collect())
        .unwrap_or_default();
    for k in [0, 1, n / 2, n - 2].into_iter().chain(extra) {
        if let Some(page) = doc.pages.get(k) {
            let png = novaplot_render::render_png(page, 100.0, None).unwrap();
            std::fs::write(out.join(format!("page-{k}.png")), png).unwrap();
        }
    }
    let headings: Vec<String> = doc
        .headings
        .iter()
        .filter(|h| h.level <= 2)
        .map(|h| format!("{} {} {}", h.page, h.number, h.title))
        .collect();
    std::fs::write(out.join("pages.txt"), headings.join("\n")).unwrap();
}

#[test]
fn guide_is_current() {
    let files = guide().expect("the guide builds");
    let dir = guide_dir();
    if std::env::var_os("NOVAPLOT_UPDATE_GUIDE").is_some() {
        for (path, bytes) in &files {
            let p = dir.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, bytes).unwrap();
        }
        preview_pages(std::str::from_utf8(&files[0].1).unwrap());
        return;
    }
    // The figures are generated on macOS. Elsewhere the C library's exp/log can differ in the
    // last bits, which moves an optimised curve (e.g. the ARIMA forecast) by a fraction of a
    // pixel; there the figures only have to exist. Text and datasets must match everywhere.
    let exact = |path: &str| cfg!(target_os = "macos") || !path.ends_with(".png");
    let stale: Vec<&str> = files
        .iter()
        .filter(|(path, bytes)| {
            let on_disk = std::fs::read(dir.join(path)).ok();
            if exact(path) {
                on_disk.as_ref() != Some(bytes)
            } else {
                on_disk.is_none()
            }
        })
        .map(|(path, _)| path.as_str())
        .collect();
    assert!(
        stale.is_empty(),
        "docs/guide is out of date ({}). Run: NOVAPLOT_UPDATE_GUIDE=1 cargo test -p novaplot-session --test guide",
        stale.join(", ")
    );
}

/// `guide_pdf` (what the help tab saves) builds, deterministically, into a reasonably small file.
/// With `NOVAPLOT_UPDATE_GUIDE` it is also written to `target/guide/`.
#[test]
fn guide_pdf_builds() {
    // Both builds at once: the test takes the time of one (N-1).
    let (pdf, again) = std::thread::scope(|s| {
        let again = s.spawn(guide_pdf);
        (guide_pdf(), again.join().expect("the second build runs"))
    });
    let pdf = pdf.expect("the PDF builds");
    assert!(pdf.starts_with(b"%PDF"));
    assert!(pdf.len() < 15_000_000, "{} bytes", pdf.len());
    assert!(
        again.expect("the PDF builds again") == pdf,
        "the PDF is not deterministic"
    );
    if std::env::var_os("NOVAPLOT_UPDATE_GUIDE").is_some() {
        let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/guide");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join(GUIDE_PDF), &pdf).unwrap();
    }
}

/// The committed datasets (compiled in) are the generated ones.
#[test]
fn committed_datasets_match_the_generator() {
    for ex in examples() {
        assert_eq!(
            Some(example_csv(ex.id)),
            dataset_csv(ex.id).as_deref(),
            "data/{}.csv is stale",
            ex.id
        );
    }
}

/// Every example opens as one undo step with a workbook and graphs, leaves the tool's result
/// in the project, and shows only finite numbers; undo restores the empty project.
#[test]
fn every_example_opens_as_one_undo_step() {
    for ex in examples() {
        let mut s = Session::new(Project::empty());
        let o = s
            .open_example(ex.id)
            .unwrap_or_else(|e| panic!("{}: {e}", ex.id));
        assert_eq!(s.history.undo_steps(), 1, "{}", ex.id);
        assert!(!s.project.workbooks.is_empty(), "{}", ex.id);
        assert!(!o.graphs.is_empty(), "{}: no figure", ex.id);
        assert_eq!(o.graphs.len(), o.captions.len(), "{}", ex.id);
        assert!(!o.tables.is_empty(), "{}: no results table", ex.id);
        assert!(!o.values.is_empty(), "{}", ex.id);
        for v in &o.values {
            assert!(v.is_finite(), "{}: result {v}", ex.id);
        }
        for t in &o.tables {
            for r in &t.rows {
                assert_eq!(r.len(), t.header.len(), "{}: {}", ex.id, t.title);
            }
        }
        let rows = s.project.workbooks[o.book].rows();
        assert!(rows > 0 && rows <= 2000, "{}: {rows} rows", ex.id);
        let cols = &s.project.workbooks[o.book].columns;
        assert!(
            cols.iter().all(|c| !c.meta.long_name.is_empty()),
            "{}",
            ex.id
        );
        s.execute("edit.undo").unwrap();
        assert!(
            s.project.workbooks.is_empty() && s.project.graphs.is_empty(),
            "{}",
            ex.id
        );
    }
}

/// Tools in the menu leave their result: the fit sheets, or a new column after the source.
#[test]
fn menu_tools_leave_their_result() {
    for ex in examples().into_iter().filter(|e| e.in_menu.is_some()) {
        let mut s = Session::new(Project::empty());
        let o = s.open_example(ex.id).unwrap();
        let data = &s.project.workbooks[o.book];
        let sheets: Vec<&str> = s.project.workbooks.iter().map(|w| w.sheet_name()).collect();
        match ex.in_menu.unwrap() {
            "analysis.fit_workbench" => {
                for sheet in ["FitNL1", "GlobalFit1", "FitSurf1"] {
                    assert!(sheets.contains(&sheet), "{sheets:?}");
                }
                assert!(o.values[0] < o.values[2], "Gauss has the lower AIC");
                assert!((o.values[4] - 0.5).abs() < 0.001);
                assert_eq!(o.values[4], o.values[5], "shared centre");
                assert!((o.values[6] - 1.0).abs() < 1e-8);
                assert!((o.values[7] - 10.0).abs() < 1e-8);
                s.workbench_refit(o.graphs[0], 0, 2).unwrap();
                let fit = s.fit_workbench.as_ref().unwrap();
                assert_eq!(fit.target.plot, 0, "refit uses the original scan");
                assert_eq!(fit.request.function, "Gauss");
            }
            "analysis.fit" => {
                assert!(sheets.contains(&"FitNL1"), "{}: {sheets:?}", ex.id);
                assert!(sheets.contains(&"FitNLCurve1"), "{}", ex.id);
            }
            "analysis.interpolate" => {
                let grid = s
                    .project
                    .workbooks
                    .iter()
                    .find(|w| w.sheet_name() == "Grid")
                    .expect("grid sheet");
                assert_eq!(grid.columns.len(), 3, "{}", ex.id);
            }
            "analysis.smooth" if ex.id == "analysis-pane" => {
                let plot = &s.project.graphs[o.graphs[0]].layers[0].plots[1];
                assert_eq!(plot.source, data.name);
                assert_eq!(data.columns[2].meta.short_name, plot.y_column);
                assert_eq!(s.project.operations.len(), 1);
                assert_eq!(s.project.operations[0].options["window"], 7);
                assert_ne!(
                    o.values[1], o.values[2],
                    "the wider window changes the result"
                );
            }
            "analysis.smooth" => {
                assert!(
                    data.columns
                        .iter()
                        .filter(|c| c.meta.long_name.ends_with("smoothed"))
                        .count()
                        == 3
                );
            }
            "analysis.differentiate" => {
                assert!(
                    data.columns
                        .iter()
                        .any(|c| c.meta.units == "m/s" && c.meta.long_name.ends_with("derivative"))
                );
            }
            "analysis.integrate" => {
                assert!(
                    data.columns
                        .iter()
                        .any(|c| c.meta.long_name.ends_with("integral"))
                );
            }
            "analysis.stats_columns" => {
                assert!(sheets.contains(&"DescStats1"), "{}: {sheets:?}", ex.id);
            }
            "view.results_panel" => {
                assert!(sheets.contains(&"DescStats1"), "{sheets:?}");
                assert_eq!(s.project.operations[0].inputs.range, Some([2.0, 6.0]));
                assert_eq!(o.values[..2], [5.0, 12.0]);
            }
            "worksheet.filter" => {
                assert_eq!(s.filter_counts(o.book).unwrap(), Some((5, 9)));
                assert_eq!(
                    s.project.source_values(&data.name, "A").unwrap(),
                    [2., 3., 4., 5., 6.]
                );
                s.clear_row_filters(o.book).unwrap();
                assert_eq!(
                    s.project
                        .source_values(&s.project.workbooks[o.book].name, "A")
                        .unwrap()
                        .len(),
                    9
                );
            }
            "format.apply_style" => {
                assert_eq!(s.project.styles.len(), 1);
                let graphs = &s.project.graphs;
                assert_eq!(graphs.len(), 2);
                assert!(graphs.iter().all(|graph| graph.page.width == 89.0));
                assert_eq!(graphs[0].layers[0].plots[0].y_column, "B");
                assert_eq!(graphs[1].layers[0].plots[0].y_column, "C");
                assert!(s.prefs.get().default_style.is_none());
            }
            "analysis.normalize" => {
                assert!(
                    data.columns
                        .iter()
                        .any(|c| c.meta.long_name.ends_with("normalized"))
                );
            }
            cmd if cmd.starts_with("statistics.") => {
                // A report sheet of the Statistics menu with its conclusion.
                assert!(
                    s.project.workbooks.iter().any(|w| w
                        .metadata
                        .iter()
                        .any(|(k, v)| k == "conclusion" && !v.is_empty())),
                    "{}: {sheets:?}",
                    ex.id
                );
            }
            "peaks.baseline" => {
                assert!(
                    data.columns
                        .iter()
                        .any(|c| c.meta.long_name == "Intensity corrected"),
                    "{}",
                    ex.id
                );
            }
            "signal.filter" => {
                // IIR, FIR and FFT low-pass, each inserted after the signal.
                assert_eq!(
                    data.columns
                        .iter()
                        .filter(|c| c.meta.long_name == "Signal low-pass")
                        .count(),
                    3,
                    "{}",
                    ex.id
                );
            }
            "signal.wavelet_denoise" => {
                assert!(
                    data.columns
                        .iter()
                        .any(|c| c.meta.long_name == "Signal denoised"),
                    "{}",
                    ex.id
                );
            }
            cmd if cmd.starts_with("signal.") || cmd.starts_with("peaks.") => {
                let sheet = match cmd {
                    "signal.spectrogram" => "STFT1",
                    "signal.cwt" => "CWT1",
                    "signal.fft" => "FFT1",
                    "signal.psd" => "PSD1",
                    "signal.correlate" => "Corr1",
                    "signal.snr" => "SNR1",
                    "peaks.find" => "Peaks1",
                    "peaks.integrate" => "PeakArea1",
                    _ => "PeakFit1",
                };
                assert!(sheets.contains(&sheet), "{}: {sheets:?}", ex.id);
            }
            "xrd.peak_table" => {
                for sheet in ["XrdPeaks1", "XrdLattice1", "XrdRocking1", "XrdSeries1"] {
                    assert!(sheets.contains(&sheet), "{}: {sheets:?}", ex.id);
                }
                assert!(
                    o.graphs
                        .iter()
                        .any(|&g| s.project.graphs[g].layers[0].axes.top.labels.visible),
                    "{}: no d-spacing top axis",
                    ex.id
                );
            }
            "plot.find_pole" => {
                // The callout of Find pole on the pole figure.
                assert!(
                    o.graphs
                        .iter()
                        .any(|&g| !s.project.graphs[g].shapes.is_empty()),
                    "{}",
                    ex.id
                );
            }
            "file.import" => {
                assert!(
                    s.project
                        .workbooks
                        .iter()
                        .any(|w| w.metadata.iter().any(|(k, _)| k == "wavelength alpha1")),
                    "{}: {sheets:?}",
                    ex.id
                );
                assert!(
                    s.project
                        .workbooks
                        .iter()
                        .any(|w| w.name.starts_with("logger")),
                    "{}: {sheets:?}",
                    ex.id
                );
            }
            other => panic!("{}: unexpected menu command {other}", ex.id),
        }
    }
}

#[test]
fn registry_is_consistent() {
    let all = examples();
    assert!(all.len() >= 15);
    let mut ids: Vec<&str> = all.iter().map(|e| e.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), all.len(), "ids are unique");
    for ex in &all {
        assert!(CHAPTERS.contains(&ex.category), "{}", ex.id);
        assert!(!ex.what.is_empty() && !ex.when.is_empty() && !ex.data.is_empty());
        match ex.in_menu {
            Some(cmd) => assert!(
                [
                    "analysis.",
                    "statistics.",
                    "signal.",
                    "peaks.",
                    "xrd.",
                    "plot.",
                    "file.",
                    "view.",
                    "worksheet.",
                    "format.",
                ]
                .iter()
                .any(|p| cmd.starts_with(p))
                    && !ex.steps.is_empty()
            ),
            None => assert!(!ex.coming.is_empty(), "{}", ex.id),
        }
    }
    // Chapters appear in order.
    let order: Vec<usize> = all
        .iter()
        .map(|e| CHAPTERS.iter().position(|c| *c == e.category).unwrap())
        .collect();
    assert!(order.windows(2).all(|w| w[0] <= w[1]));
    assert!(example_scenes("no-such-example").is_empty());
    assert_eq!(example_scenes("nonlinear-fit").len(), 2);
}

/// The markdown uses only the contract's subset: every page has a figure and a table, every
/// image refers to a generated figure.
#[test]
fn guide_markdown_follows_the_contract() {
    let files = guide().unwrap();
    let md = String::from_utf8(files[0].1.clone()).unwrap();
    let pages: Vec<&str> = md.split("\n## ").skip(1).collect();
    for ex in examples() {
        let page = pages
            .iter()
            .find(|p| p.starts_with(ex.title))
            .unwrap_or_else(|| panic!("no page for {}", ex.id));
        assert!(page.contains(&format!("](fig/{}.png)", ex.id)), "{}", ex.id);
        assert!(page.contains("\n|---"), "{}: no table", ex.id);
    }
    for line in md.lines().filter(|l| l.starts_with("![")) {
        let path = &line[line.find("](").unwrap() + 2..line.len() - 1];
        assert!(files.iter().any(|(p, _)| p == path), "{path}");
    }
    assert!(!md.contains("<"), "no HTML");
}
