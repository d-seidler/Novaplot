use std::cell::RefCell;
use std::collections::HashMap;

use novaplot_core::deps::{CycleError, DepGraph, Mode, Outcome, State};
use proptest::prelude::*;

/// A → B → C, A → C (C = f(A, B)).
fn diamond() -> DepGraph<&'static str> {
    let mut g = DepGraph::new();
    g.add("A");
    g.set_inputs(&"B", ["A"]).unwrap();
    g.set_inputs(&"C", ["A", "B"]).unwrap();
    g.recompute(|_| Outcome::Changed, || false);
    g
}

fn run(g: &mut DepGraph<&'static str>) -> Vec<&'static str> {
    g.recompute(|_| Outcome::Changed, || false).recomputed
}

#[test]
fn topological_order_and_edges() {
    let g = diamond();
    assert_eq!(g.topological(), ["A", "B", "C"]);
    assert_eq!(g.inputs(&"C"), ["A", "B"]);
    assert_eq!(g.dependents(&"A"), ["B", "C"]);
    assert_eq!(g.downstream(&"A"), ["B", "C"]);
    assert!(g.downstream(&"C").is_empty());
}

#[test]
fn change_recomputes_downstream_once_in_order() {
    let mut g = diamond();
    g.mark_changed(&"A");
    assert!(g.is_pending(&"C"));
    assert_eq!(g.state(&"A"), Some(&State::Clean));
    assert_eq!(run(&mut g), ["B", "C"]);
    assert!(!g.is_pending(&"C"));
    assert!(run(&mut g).is_empty());
}

#[test]
fn early_cutoff_stops_unchanged_outputs() {
    let mut g = DepGraph::new();
    g.set_inputs(&"B", ["A"]).unwrap();
    g.set_inputs(&"C", ["B"]).unwrap();
    run(&mut g);
    g.mark_changed(&"A");
    let r = g.recompute(|_| Outcome::Unchanged, || false);
    assert_eq!(r.recomputed, ["B"]);
    assert_eq!(g.state(&"C"), Some(&State::Clean));
}

#[test]
fn cycles_are_rejected_and_graph_unchanged() {
    let mut g = diamond();
    let err = g.set_inputs(&"A", ["C"]).unwrap_err();
    assert_eq!(err.path.first(), Some(&"A"));
    assert_eq!(err.path.last(), Some(&"A"));
    // Each entry uses the next as input.
    for w in err.path.windows(2).skip(1) {
        assert!(g.inputs(&w[0]).contains(&w[1]), "{w:?}");
    }
    assert_eq!(err.to_string(), "circular dependency: A → C → A");
    assert!(g.inputs(&"A").is_empty());
    assert_eq!(g.state(&"A"), Some(&State::Clean));

    let err = g.set_inputs(&"B", ["B"]).unwrap_err();
    assert_eq!(
        err,
        CycleError {
            path: vec!["B", "B"]
        }
    );
    assert_eq!(g.inputs(&"B"), ["A"]);
}

#[test]
fn longer_cycle_path() {
    let mut g = DepGraph::new();
    g.set_inputs(&"B", ["A"]).unwrap();
    g.set_inputs(&"C", ["B"]).unwrap();
    g.set_inputs(&"D", ["C"]).unwrap();
    let err = g.set_inputs(&"A", ["X", "D"]).unwrap_err();
    assert_eq!(err.path, ["A", "D", "C", "B", "A"]);
}

#[test]
fn rewiring_inputs_moves_edges() {
    let mut g = diamond();
    g.set_inputs(&"C", ["B"]).unwrap();
    assert_eq!(g.dependents(&"A"), ["B"]);
    assert_eq!(g.state(&"C"), Some(&State::Dirty));
    run(&mut g);
    g.mark_changed(&"A");
    assert_eq!(run(&mut g), ["B", "C"]);
    // Duplicate inputs count once.
    g.set_inputs(&"C", ["B", "B"]).unwrap();
    assert_eq!(g.inputs(&"C"), ["B"]);
}

#[test]
fn manual_mode_waits_for_request() {
    let mut g = diamond();
    g.set_mode(&"B", Mode::Manual);
    g.mark_changed(&"A");
    // C still recomputes from A, B does not; B is only marked outdated.
    assert_eq!(run(&mut g), ["C"]);
    assert_eq!(g.state(&"B"), Some(&State::Outdated));
    assert!(!g.is_pending(&"B"));
    g.request(&"B");
    assert!(g.is_pending(&"C"));
    assert_eq!(run(&mut g), ["B", "C"]);
    assert_eq!(g.state(&"B"), Some(&State::Clean));
}

#[test]
fn frozen_nodes_keep_output_and_catch_up_when_unfrozen() {
    let mut g = DepGraph::new();
    g.set_inputs(&"B", ["A"]).unwrap();
    g.set_inputs(&"C", ["B"]).unwrap();
    run(&mut g);
    g.set_mode(&"B", Mode::Frozen);
    g.mark_changed(&"A");
    assert!(!g.is_pending(&"C"));
    assert!(run(&mut g).is_empty());
    assert_eq!(g.state(&"B"), Some(&State::Outdated));
    g.set_mode(&"B", Mode::Auto);
    assert_eq!(run(&mut g), ["B", "C"]);
}

#[test]
fn failures_are_reported_and_propagate() {
    let mut g = diamond();
    g.mark_changed(&"A");
    let r = g.recompute(
        |k| {
            if *k == "B" {
                Outcome::Failed("division by zero".into())
            } else {
                Outcome::Changed
            }
        },
        || false,
    );
    assert_eq!(r.recomputed, ["B", "C"]);
    assert_eq!(r.failed, [("B", "division by zero".to_string())]);
    assert_eq!(
        g.state(&"B"),
        Some(&State::Failed("division by zero".into()))
    );
    // A fixed input clears the failure.
    g.mark_changed(&"A");
    run(&mut g);
    assert_eq!(g.state(&"B"), Some(&State::Clean));
}

#[test]
fn cancel_leaves_rest_dirty_and_resumes() {
    let mut g = diamond();
    g.mark_changed(&"A");
    let calls = RefCell::new(0);
    let r = g.recompute(
        |_| {
            *calls.borrow_mut() += 1;
            Outcome::Changed
        },
        || *calls.borrow() >= 1,
    );
    assert!(r.cancelled);
    assert_eq!(r.recomputed, ["B"]);
    assert_eq!(g.state(&"C"), Some(&State::Dirty));
    assert_eq!(run(&mut g), ["C"]);
}

#[test]
fn remove_dirties_dependents_and_reuses_slots() {
    let mut g = diamond();
    assert_eq!(g.remove(&"B"), ["C"]);
    assert!(!g.contains(&"B"));
    assert_eq!(g.inputs(&"C"), ["A"]);
    assert_eq!(g.state(&"C"), Some(&State::Dirty));
    // A new node reuses B's slot but must still come after its inputs.
    g.set_inputs(&"D", ["C"]).unwrap();
    assert_eq!(g.topological(), ["A", "C", "D"]);
    assert!(g.remove(&"nope").is_empty());
}

proptest! {
    /// Random edits never produce a cycle; topological order respects every edge; after a
    /// recompute nothing auto is pending, and every node downstream of a change was
    /// recomputed after its inputs.
    #[test]
    fn random_graphs(edits in prop::collection::vec((0u8..12, prop::collection::vec(0u8..12, 0..4)), 1..40),
                     changed in 0u8..12) {
        let mut g: DepGraph<u8> = DepGraph::new();
        for (node, inputs) in &edits {
            let before: HashMap<u8, Vec<u8>> = g.topological().into_iter().map(|k| (k, g.inputs(&k))).collect();
            if g.set_inputs(node, inputs.iter().copied()).is_err() {
                let after: HashMap<u8, Vec<u8>> = g.topological().into_iter().map(|k| (k, g.inputs(&k))).collect();
                prop_assert_eq!(before, after);
            }
        }
        let order = g.topological();
        prop_assert_eq!(order.len(), g.len());
        let pos: HashMap<u8, usize> = order.iter().enumerate().map(|(i, k)| (*k, i)).collect();
        for k in &order {
            for i in g.inputs(k) {
                prop_assert!(pos[&i] < pos[k]);
            }
        }
        run_all(&mut g);
        g.mark_changed(&changed);
        let r = g.recompute(|_| Outcome::Changed, || false);
        let expected = g.downstream(&changed);
        prop_assert_eq!(r.recomputed, expected);
        for k in &order {
            prop_assert!(!g.is_pending(k));
        }
    }
}

fn run_all(g: &mut DepGraph<u8>) {
    g.recompute(|_| Outcome::Changed, || false);
}
