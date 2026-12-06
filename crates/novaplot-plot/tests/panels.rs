//! Panel grids: the axes of one panel stay out of its neighbours.

use std::collections::HashMap;
use std::sync::Arc;

use novaplot_core::props::ObjectPath;
use novaplot_plot::{BuiltScene, DataSource, Graph, Plot, SceneOptions, build_scene};
use novaplot_render::kurbo::Rect;
use novaplot_render::{ObjectId, bounds_of};

/// In-memory columns of book "B".
#[derive(Default)]
struct Data(HashMap<String, Arc<[f64]>>);

impl Data {
    fn with(mut self, column: &str, values: &[f64]) -> Self {
        self.0.insert(column.into(), values.into());
        self
    }
}

impl DataSource for Data {
    fn values(&self, _book: &str, column: &str) -> Option<Arc<[f64]>> {
        self.0.get(column).cloned()
    }
}

/// Bounds of what was drawn for `path`, if anything.
fn bounds(b: &BuiltScene, path: &str) -> Option<Rect> {
    let path = ObjectPath::parse(path);
    let i = b.ids.iter().position(|p| *p == path)?;
    bounds_of(&b.scene, ObjectId(i as u64))
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

/// Issue #17: in a 2 × 2 grid without linked axes, the Y tick labels and title of the right
/// column stay out of the left column, and the X axis of the top row out of the bottom row.
#[test]
fn unlinked_grid_leaves_room_for_the_axes() {
    let data = Data::default()
        .with("X", &[2.0, 4.0, 8.0, 16.0])
        .with("Y", &[-0.025, 0.012, 0.018, 0.021])
        .with("Z", &[12000.0, 18000.0, 25000.0, 21000.0]);
    let mut g = Graph::default();
    let panels = g.arrange_panels(2, 2, false, false);
    assert_eq!(panels.len(), 4);
    for (k, &li) in panels.iter().enumerate() {
        let l = &mut g.layers[li];
        let y = if k % 2 == 0 { "Y" } else { "Z" };
        l.plots.push(Plot::new("B", "X", y, 0));
        l.axes.left.title.text = format!("A rather long Y axis title of panel {k} (units)");
        l.axes.bottom.title.text = format!("X title of panel {k} (s)");
    }
    let b = build_scene(&g, &data, &SceneOptions::default());
    let rect = |k: usize| b.layers[panels[k]].rect;
    for (right, left) in [(1, 0), (3, 2), (1, 2), (3, 0)] {
        for part in ["labels", "title"] {
            let r = bounds(&b, &format!("layer:{}/axes/left/{part}", panels[right]))
                .unwrap_or_else(|| panic!("left {part} of panel {right} drawn"));
            assert!(
                !overlaps(r, rect(left)),
                "left {part} of panel {right} {r:?} overlaps panel {left} {:?}",
                rect(left)
            );
        }
    }
    for (top, bottom) in [(0, 2), (1, 3), (0, 3), (1, 2)] {
        for part in ["labels", "title"] {
            let r = bounds(&b, &format!("layer:{}/axes/bottom/{part}", panels[top]))
                .unwrap_or_else(|| panic!("bottom {part} of panel {top} drawn"));
            assert!(
                !overlaps(r, rect(bottom)),
                "bottom {part} of panel {top} {r:?} overlaps panel {bottom} {:?}",
                rect(bottom)
            );
        }
    }
    // The plot areas themselves stay apart and inside the page.
    for k in 0..4 {
        for j in k + 1..4 {
            assert!(!overlaps(rect(k), rect(j)));
        }
        assert!(
            rect(k).width() > 50.0 && rect(k).height() > 50.0,
            "{:?}",
            rect(k)
        );
    }
}
