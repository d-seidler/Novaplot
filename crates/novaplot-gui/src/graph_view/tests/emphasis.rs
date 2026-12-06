//! Emphasis of the selection (SI-03): the selected plots drawn again over the veil.

use super::super::emphasis::{plots_scene, selected_plots};
use super::*;

/// Alpha of the pixel at page point `p` of `img`, rasterised for the whole page at `s` pixels
/// per point.
fn alpha_at(img: &RgbaImage, p: Point, s: f64) -> u8 {
    let (x, y) = ((p.x * s) as u32, (p.y * s) as u32);
    let i = ((y.min(img.height() - 1) * img.width() + x.min(img.width() - 1)) * 4 + 3) as usize;
    img.data()[i]
}

/// Selected paths inside a plot count for that plot; other parts are not plots.
#[test]
fn selected_paths_name_their_plots() {
    let paths = [
        ObjectPath::parse("layer:0/plot:1"),
        ObjectPath::parse("layer:2/plot:0/label"),
        ObjectPath::parse("layer:0/plot:1"),
        ObjectPath::parse("layer:1"),
        ObjectPath::parse("layer:0/legend"),
        ObjectPath::parse("page"),
    ];
    assert_eq!(selected_plots(&paths), [(0, 1), (2, 0)]);
}

/// The scene drawn over the veil holds only the selected plot: at a data point of another plot
/// it is transparent (so that plot stays veiled, lighter than before), at its own points it is
/// drawn in its own colours.
#[test]
fn only_the_selected_plot_is_drawn_over_the_veil() {
    let project = Project::demo();
    let graph = &project.graphs[0];
    assert!(graph.layers[0].plots.len() >= 2, "the demo has two plots");
    let s = 2.0;
    let built = Built::new(graph, &project, s);
    let page = built.page();
    let full = rasterize(&built.scene.scene, page, s).unwrap();
    let only0 = rasterize(&plots_scene(&built, &[(0, 0)]), page, s).unwrap();
    let only1 = rasterize(&plots_scene(&built, &[(0, 1)]), page, s).unwrap();
    assert_eq!(
        alpha_at(&only0, Point::new(1.0, 1.0), s),
        0,
        "transparent page"
    );

    // Pixels (alpha) of each raster, in the same order.
    let alpha = |img: &RgbaImage| {
        img.data()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3])
            .collect::<Vec<_>>()
    };
    let (full, a0, a1) = (alpha(&full), alpha(&only0), alpha(&only1));
    let drawn = |a: &[u8]| a.iter().filter(|&&v| v > 0).count();
    assert!(drawn(&a0) > 100 && drawn(&a1) > 50, "both plots are drawn");
    assert!(
        a0.iter().zip(&full).all(|(&p, &f)| p == 0 || f > 0),
        "the redrawn plot covers only pixels the figure draws too"
    );
    // Plot 1's own pixels stay veiled when only plot 0 is emphasised (where plot 0's line
    // does not cross them).
    let veiled = a1
        .iter()
        .zip(&a0)
        .filter(|&(&p1, &p0)| p1 > 0 && p0 == 0)
        .count();
    assert!(
        veiled * 2 > drawn(&a1),
        "plot 1 is mostly not redrawn: {veiled} of {} pixels",
        drawn(&a1)
    );
    assert!(
        drawn(&a0) < drawn(&full) / 2,
        "the rest of the page is left out"
    );
}

/// With emphasis on and a plot selected, the view draws (and caches) the redrawn plots; the
/// project is untouched.
#[test]
fn emphasis_draws_over_the_raster() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let mut v = View::new();
    s.select(0, ObjectPath::parse("layer:0/plot:0")).unwrap();
    v.sync(&s);
    assert!(!v.state.emphasised());
    v.state.emphasis_default = true;
    assert!(v.state.emphasised(), "the preference makes it the default");
    v.state.emphasis = Some(false);
    assert!(!v.state.emphasised(), "switched off for this selection");
    v.state.emphasis = Some(true);
    let ev = v.run(vec![vec![], vec![]]);
    assert!(ev.is_empty(), "{ev:?}");
    assert!(!s.is_modified());
}
