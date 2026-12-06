//! Tests of the frame tools: `move_frame` (raise, undo of closing) and `arrange_frames`.

use super::*;
use novaplot_session::{DocId, FrameState};

/// The demo project with two more graphs: four frames at the top level, ids in project
/// order (workbook, Graph1, the copies).
fn four_frames() -> (Headless, Vec<DocId>) {
    let mut h = Headless(Session::new(Project::demo()));
    for _ in 0..2 {
        let (e, msg) = tool(
            &mut h,
            "document",
            json!({ "kind": "graph", "graph": 0, "action": "duplicate" }),
        );
        assert!(!e, "{msg}");
    }
    h.0.place_frames("");
    let ids = h.0.project.frame_docs("");
    assert_eq!(ids.len(), 4);
    (h, ids)
}

fn frame(h: &Headless, id: DocId) -> novaplot_session::Frame {
    h.0.project.frame(id).unwrap()
}

#[test]
fn create_graph_places_plots_at_canvas_origin_in_one_step() {
    for kind in ["line", "auto"] {
        let mut h = Headless(Session::new(Project::demo()));
        let (err, msg) = tool(
            &mut h,
            "create_graph",
            json!({
                "workbook": 0, "y": ["B", "C"], "kind": kind, "frame_origin": [-17, 26]
            }),
        );
        assert!(!err, "{msg}");
        let g = h.0.project.graphs.last().unwrap();
        assert_eq!(g.layers[0].plots.len(), 2);
        assert_eq!(&g.doc.frame.unwrap().rect[..2], &[-17, 26], "{kind}");
        assert_eq!(h.0.history.undo_len(), 1);
    }
}

#[test]
fn raise_puts_a_frame_on_top_without_an_undo_step() {
    let (mut h, ids) = four_frames();
    let steps = h.0.history.undo_len();
    let (e, msg) = tool(
        &mut h,
        "move_frame",
        json!({ "doc": ids[0].0, "raise": true }),
    );
    assert!(!e, "{msg}");
    let top = ids.iter().map(|&d| frame(&h, d).z).max().unwrap();
    assert_eq!(frame(&h, ids[0]).z, top);
    assert!(ids[1..].iter().all(|&d| frame(&h, d).z < top));
    assert_eq!(h.0.history.undo_len(), steps);

    // Closing through move_frame is one undo step, as its description says.
    tool(
        &mut h,
        "move_frame",
        json!({ "doc": ids[1].0, "state": "hidden" }),
    );
    assert_eq!(h.0.history.undo_len(), steps + 1);
}

#[test]
fn tile_fills_the_area_without_overlap() {
    let (mut h, ids) = four_frames();
    let (e, msg) = tool(
        &mut h,
        "arrange_frames",
        json!({ "action": "tile_horizontal", "area": { "x": 100, "y": 50, "w": 1600, "h": 1000 } }),
    );
    assert!(!e, "{msg}");
    assert_eq!(msg, "Tiled 4 frames.");
    let rects: Vec<[i32; 4]> = ids.iter().map(|&d| frame(&h, d).rect).collect();
    for (i, a) in rects.iter().enumerate() {
        assert!(
            a[0] >= 100 && a[1] >= 50 && a[0] + a[2] <= 1700 && a[1] + a[3] <= 1050,
            "{a:?} lies inside the area"
        );
        for b in &rects[i + 1..] {
            let overlap = a[0] < b[0] + b[2]
                && b[0] < a[0] + a[2]
                && a[1] < b[1] + b[3]
                && b[1] < a[1] + a[3];
            assert!(!overlap, "{a:?} and {b:?} overlap");
        }
    }
}

#[test]
fn close_is_one_undo_step_and_show_all_brings_frames_back() {
    let (mut h, ids) = four_frames();
    let steps = h.0.history.undo_len();
    let (e, msg) = tool(
        &mut h,
        "arrange_frames",
        json!({ "action": "close", "docs": [ids[1].0, ids[2].0] }),
    );
    assert!(!e, "{msg}");
    assert_eq!(msg, "Closed 2 frames; the documents stay in the project.");
    assert_eq!(h.0.history.undo_len(), steps + 1);
    assert_eq!(frame(&h, ids[2]).state, FrameState::Hidden);
    tool(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert!(
        ids.iter()
            .all(|&d| frame(&h, d).state == FrameState::Normal)
    );
    tool(&mut h, "run_command", json!({ "id": "edit.redo" }));
    let (e, msg) = tool(&mut h, "arrange_frames", json!({ "action": "show_all" }));
    assert!(!e, "{msg}");
    assert_eq!(msg, "Showed 2 closed frames again.");
}

#[test]
fn align_needs_docs_and_moves_only_those() {
    let (mut h, ids) = four_frames();
    for (args, want) in [
        (
            json!({ "action": "align_left", "docs": [ids[0].0] }),
            "align and distribute need 'docs' (two or more frame ids).",
        ),
        (
            json!({ "action": "align_top", "docs": [ids[0].0, 99999] }),
            "There is no document with id 99999.",
        ),
        (json!({ "action": "close" }), "close needs 'docs'"),
        (
            json!({ "action": "cascade", "folder": "Empty" }),
            "There is no frame to arrange in folder Empty.",
        ),
    ] {
        let (e, msg) = tool(&mut h, "arrange_frames", args);
        assert!(e && msg.contains(want), "{msg}");
    }
    let untouched = frame(&h, ids[3]).rect;
    let (e, msg) = tool(
        &mut h,
        "arrange_frames",
        json!({ "action": "align_top", "docs": [ids[1].0, ids[2].0] }),
    );
    assert!(!e, "{msg}");
    assert_eq!(frame(&h, ids[1]).rect[1], frame(&h, ids[2]).rect[1]);
    assert_eq!(frame(&h, ids[3]).rect, untouched);
}
