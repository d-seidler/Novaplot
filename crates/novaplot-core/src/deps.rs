//! Reactive dependency graph (`docs/ARCHITECTURE.md` §2.3).
//!
//! Column formulas, analysis operations and plots form a directed acyclic graph. Each node names
//! its inputs; when a source changes, [`DepGraph::mark_changed`] marks its direct dependents
//! dirty and [`DepGraph::recompute`] brings everything up to date in topological order.
//!
//! - **Early cutoff:** a node whose recomputed output did not change ([`Outcome::Unchanged`])
//!   does not dirty its dependents, so editing a cell only recomputes what actually changes.
//! - **Recalculation modes:** [`Mode::Auto`] recomputes automatically,
//!   [`Mode::Manual`] only shows that it is outdated until [`DepGraph::request`] is called, and
//!   [`Mode::Frozen`] never recomputes (its output is kept as is).
//! - **Cycles** are rejected when inputs are set, with the cycle as a path, and the graph is
//!   left unchanged.
//! - **Cancellable:** [`DepGraph::recompute`] checks a cancel flag between nodes; what was not
//!   reached stays dirty, so the next call continues where it stopped.
//!
//! The graph knows nothing about what a node computes. It is generic over the key type `K`
//! (e.g. a column or operation ID); the caller does the actual work in the callback.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::hash::Hash;

use serde::{Deserialize, Serialize};

/// When a node is recomputed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Mode {
    /// Recompute as soon as an input changes.
    #[default]
    Auto,
    /// Mark as outdated when an input changes; recompute only on request.
    Manual,
    /// Never recompute; the current output is kept.
    Frozen,
}

/// Whether a node's output is up to date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Up to date.
    Clean,
    /// Will be recomputed by the next [`DepGraph::recompute`].
    Dirty,
    /// A [`Mode::Manual`] node whose inputs changed; waits for [`DepGraph::request`].
    Outdated,
    /// The last recomputation failed with this message.
    Failed(String),
}

/// Result of recomputing one node, returned by the [`DepGraph::recompute`] callback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The output changed; dependents must be recomputed.
    Changed,
    /// The output is identical to before; dependents stay as they are.
    Unchanged,
    /// The computation failed. Dependents are recomputed too, so they can show the error.
    Failed(String),
}

/// Setting inputs would create a cycle. Displays as `circular dependency: C → B → C`
/// (read "C uses B, which uses C").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleError<K> {
    /// The cycle, starting and ending at the node whose inputs were set:
    /// `[node, input, …, node]`, where each entry uses the next one as input.
    pub path: Vec<K>,
}

impl<K: fmt::Display> fmt::Display for CycleError<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "circular dependency: ")?;
        for (i, k) in self.path.iter().enumerate() {
            if i > 0 {
                write!(f, " → ")?;
            }
            write!(f, "{k}")?;
        }
        Ok(())
    }
}

impl<K: fmt::Debug + fmt::Display> std::error::Error for CycleError<K> {}

/// Summary of one [`DepGraph::recompute`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report<K> {
    /// Nodes the callback was called for, in the order it was called.
    pub recomputed: Vec<K>,
    /// Nodes that failed, with the message.
    pub failed: Vec<(K, String)>,
    /// True if the cancel flag stopped the run before everything was up to date.
    pub cancelled: bool,
}

#[derive(Debug, Clone)]
struct Node<K> {
    key: K,
    mode: Mode,
    state: State,
    /// Slots of the inputs, in the order given.
    inputs: Vec<usize>,
    /// Slots of the nodes that use this one as input.
    dependents: Vec<usize>,
    /// A manual node was requested and is recomputed by the next run.
    requested: bool,
}

/// A dependency graph over keys `K`. See the [module documentation](self).
#[derive(Debug, Clone)]
pub struct DepGraph<K> {
    slots: Vec<Option<Node<K>>>,
    index: HashMap<K, usize>,
    free: Vec<usize>,
}

impl<K> Default for DepGraph<K> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            index: HashMap::new(),
            free: Vec::new(),
        }
    }
}

impl<K: Clone + Eq + Hash> DepGraph<K> {
    /// An empty graph.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of nodes.
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// True if the graph has no nodes.
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// True if `key` is a node.
    pub fn contains(&self, key: &K) -> bool {
        self.index.contains_key(key)
    }

    /// Adds `key` as a node without inputs (a source such as an imported column), or does
    /// nothing if it exists. New nodes are clean.
    pub fn add(&mut self, key: K) {
        self.slot_or_insert(key);
    }

    /// Sets the inputs of `key`, adding missing nodes (as sources). The node becomes dirty
    /// (or outdated in manual mode), because its formula changed.
    ///
    /// Fails without changing the graph if this would create a cycle, including `key`
    /// depending on itself.
    pub fn set_inputs(
        &mut self,
        key: &K,
        inputs: impl IntoIterator<Item = K>,
    ) -> Result<(), CycleError<K>> {
        let inputs: Vec<K> = inputs.into_iter().collect();
        if let Some(path) = self.cycle_path(key, &inputs) {
            return Err(CycleError { path });
        }
        let slot = self.slot_or_insert(key.clone());
        let mut new_inputs = Vec::with_capacity(inputs.len());
        for input in inputs {
            let i = self.slot_or_insert(input);
            if !new_inputs.contains(&i) {
                new_inputs.push(i);
            }
        }
        let old = std::mem::take(&mut self.node_mut(slot).inputs);
        for i in old {
            self.node_mut(i).dependents.retain(|&d| d != slot);
        }
        for &i in &new_inputs {
            self.node_mut(i).dependents.push(slot);
        }
        self.node_mut(slot).inputs = new_inputs;
        self.invalidate(slot);
        Ok(())
    }

    /// Removes `key` and its edges. Its dependents become dirty (their input is gone) and are
    /// returned, so the caller can report broken references.
    pub fn remove(&mut self, key: &K) -> Vec<K> {
        let Some(slot) = self.index.remove(key) else {
            return Vec::new();
        };
        let node = self.slots[slot].take().expect("indexed slot is occupied");
        self.free.push(slot);
        for i in node.inputs {
            self.node_mut(i).dependents.retain(|&d| d != slot);
        }
        let mut affected = Vec::with_capacity(node.dependents.len());
        for d in node.dependents {
            self.node_mut(d).inputs.retain(|&i| i != slot);
            self.invalidate(d);
            affected.push(self.node(d).key.clone());
        }
        affected
    }

    /// The inputs of `key`, in the order they were set.
    pub fn inputs(&self, key: &K) -> Vec<K> {
        self.keys_of(key, |n| &n.inputs)
    }

    /// The nodes that use `key` directly as input.
    pub fn dependents(&self, key: &K) -> Vec<K> {
        self.keys_of(key, |n| &n.dependents)
    }

    /// Every node that depends on `key` directly or indirectly, in topological order.
    pub fn downstream(&self, key: &K) -> Vec<K> {
        let Some(&start) = self.index.get(key) else {
            return Vec::new();
        };
        let reach = self.reachable(start);
        self.topo_order()
            .into_iter()
            .filter(|s| *s != start && reach.contains(s))
            .map(|s| self.node(s).key.clone())
            .collect()
    }

    /// The recalculation mode of `key` (auto for unknown keys).
    pub fn mode(&self, key: &K) -> Mode {
        self.index
            .get(key)
            .map_or(Mode::default(), |&s| self.node(s).mode)
    }

    /// Sets the recalculation mode. Unfreezing or switching an outdated manual node to auto
    /// makes it dirty, so it catches up.
    pub fn set_mode(&mut self, key: &K, mode: Mode) {
        let Some(&slot) = self.index.get(key) else {
            return;
        };
        let node = self.node_mut(slot);
        let old = std::mem::replace(&mut node.mode, mode);
        if old == mode {
            return;
        }
        node.requested = false;
        node.state = match (mode, &node.state) {
            (Mode::Frozen, State::Dirty | State::Outdated) => State::Outdated,
            (Mode::Frozen, s) => s.clone(),
            (Mode::Manual, State::Dirty) => State::Outdated,
            (Mode::Manual, s) => s.clone(),
            (Mode::Auto, State::Outdated) => State::Dirty,
            (Mode::Auto, _) if old == Mode::Frozen => State::Dirty,
            (Mode::Auto, s) => s.clone(),
        };
    }

    /// The state of `key` (`None` for unknown keys).
    pub fn state(&self, key: &K) -> Option<&State> {
        self.index.get(key).map(|&s| &self.node(s).state)
    }

    /// True if `key` will change in the next [`recompute`](Self::recompute): it is dirty itself
    /// or a dirty node upstream may change it.
    pub fn is_pending(&self, key: &K) -> bool {
        let Some(&slot) = self.index.get(key) else {
            return false;
        };
        let node = self.node(slot);
        if self.will_run(node) {
            return true;
        }
        if node.mode != Mode::Auto {
            return false;
        }
        // Changes only travel through auto nodes; a manual or frozen node that is not
        // requested stops them.
        let mut seen = HashSet::from([slot]);
        let mut stack = node.inputs.clone();
        while let Some(s) = stack.pop() {
            if !seen.insert(s) {
                continue;
            }
            let n = self.node(s);
            if self.will_run(n) {
                return true;
            }
            if n.mode == Mode::Auto {
                stack.extend(n.inputs.iter().copied());
            }
        }
        false
    }

    /// Records that the output of `key` changed outside the graph (e.g. the user edited cells
    /// of a source column). Its dependents become dirty; `key` itself stays clean.
    pub fn mark_changed(&mut self, key: &K) {
        if let Some(&slot) = self.index.get(key) {
            self.propagate(slot);
        }
    }

    /// Marks `key` itself dirty, e.g. because its formula text changed without changing
    /// inputs. Manual nodes become outdated, frozen nodes are unaffected.
    pub fn invalidate_node(&mut self, key: &K) {
        if let Some(&slot) = self.index.get(key) {
            self.invalidate(slot);
        }
    }

    /// Requests a one-time recomputation of a manual (or frozen) node in the next
    /// [`recompute`](Self::recompute).
    pub fn request(&mut self, key: &K) {
        if let Some(&slot) = self.index.get(key) {
            let node = self.node_mut(slot);
            match node.mode {
                Mode::Auto => node.state = State::Dirty,
                Mode::Manual | Mode::Frozen => node.requested = true,
            }
        }
    }

    /// Every node in topological order (inputs before dependents; deterministic).
    pub fn topological(&self) -> Vec<K> {
        self.topo_order()
            .into_iter()
            .map(|s| self.node(s).key.clone())
            .collect()
    }

    /// Recomputes every dirty auto node and every requested node in topological order,
    /// calling `compute` for each. `cancel` is checked before each node; when it returns true
    /// the run stops and the remaining nodes stay dirty.
    pub fn recompute(
        &mut self,
        mut compute: impl FnMut(&K) -> Outcome,
        cancel: impl Fn() -> bool,
    ) -> Report<K> {
        let mut report = Report {
            recomputed: Vec::new(),
            failed: Vec::new(),
            cancelled: false,
        };
        for slot in self.topo_order() {
            if !self.will_run(self.node(slot)) {
                continue;
            }
            if cancel() {
                report.cancelled = true;
                break;
            }
            let key = self.node(slot).key.clone();
            let outcome = compute(&key);
            let node = self.node_mut(slot);
            node.requested = false;
            let changed = match outcome {
                Outcome::Changed => {
                    node.state = State::Clean;
                    true
                }
                Outcome::Unchanged => {
                    node.state = State::Clean;
                    false
                }
                Outcome::Failed(msg) => {
                    node.state = State::Failed(msg.clone());
                    report.failed.push((key.clone(), msg));
                    true
                }
            };
            report.recomputed.push(key);
            if changed {
                self.propagate(slot);
            }
        }
        report
    }

    fn will_run(&self, node: &Node<K>) -> bool {
        node.requested || (node.mode == Mode::Auto && node.state == State::Dirty)
    }

    /// Marks the direct dependents of `slot` dirty (respecting their modes).
    fn propagate(&mut self, slot: usize) {
        let dependents = self.node(slot).dependents.clone();
        for d in dependents {
            self.invalidate(d);
        }
    }

    fn invalidate(&mut self, slot: usize) {
        let node = self.node_mut(slot);
        node.state = match node.mode {
            Mode::Auto => State::Dirty,
            Mode::Manual | Mode::Frozen => State::Outdated,
        };
    }

    /// Kahn's algorithm; ties broken by slot index, so the order is deterministic.
    fn topo_order(&self) -> Vec<usize> {
        let mut indegree: Vec<usize> = self
            .slots
            .iter()
            .map(|n| n.as_ref().map_or(0, |n| n.inputs.len()))
            .collect();
        let mut ready: std::collections::BTreeSet<usize> = self
            .slots
            .iter()
            .enumerate()
            .filter(|(i, n)| n.is_some() && indegree[*i] == 0)
            .map(|(i, _)| i)
            .collect();
        let mut order = Vec::with_capacity(self.len());
        while let Some(s) = ready.pop_first() {
            order.push(s);
            for &d in &self.node(s).dependents {
                indegree[d] -= 1;
                if indegree[d] == 0 {
                    ready.insert(d);
                }
            }
        }
        debug_assert_eq!(order.len(), self.len(), "dependency graph has a cycle");
        order
    }

    fn reachable(&self, start: usize) -> HashSet<usize> {
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some(s) = queue.pop_front() {
            for &d in &self.node(s).dependents {
                if seen.insert(d) {
                    queue.push_back(d);
                }
            }
        }
        seen
    }

    /// If giving `key` these inputs closes a cycle, the cycle as `[key, input, …, key]`.
    fn cycle_path(&self, key: &K, inputs: &[K]) -> Option<Vec<K>> {
        if inputs.contains(key) {
            return Some(vec![key.clone(), key.clone()]);
        }
        let &start = self.index.get(key)?;
        // A cycle exists if an input is downstream of `key`. Find the shortest such path
        // key → … → input along dependent edges, then close it.
        let targets: HashSet<usize> = inputs
            .iter()
            .filter_map(|k| self.index.get(k))
            .copied()
            .collect();
        let mut parent: HashMap<usize, usize> = HashMap::new();
        let mut queue = VecDeque::from([start]);
        while let Some(s) = queue.pop_front() {
            for &d in &self.node(s).dependents {
                if d == start || parent.contains_key(&d) {
                    continue;
                }
                parent.insert(d, s);
                if targets.contains(&d) {
                    let mut chain = vec![d];
                    let mut cur = d;
                    while cur != start {
                        cur = parent[&cur];
                        chain.push(cur);
                    }
                    // chain = [input, …, key], each entry uses the next; `key` will use `input`.
                    let mut path: Vec<K> = vec![key.clone()];
                    path.extend(chain.iter().map(|&s| self.node(s).key.clone()));
                    return Some(path);
                }
                queue.push_back(d);
            }
        }
        None
    }

    fn keys_of(&self, key: &K, edges: impl Fn(&Node<K>) -> &Vec<usize>) -> Vec<K> {
        self.index.get(key).map_or_else(Vec::new, |&s| {
            edges(self.node(s))
                .iter()
                .map(|&i| self.node(i).key.clone())
                .collect()
        })
    }

    fn slot_or_insert(&mut self, key: K) -> usize {
        if let Some(&s) = self.index.get(&key) {
            return s;
        }
        let node = Node {
            key: key.clone(),
            mode: Mode::Auto,
            state: State::Clean,
            inputs: Vec::new(),
            dependents: Vec::new(),
            requested: false,
        };
        let slot = match self.free.pop() {
            Some(s) => {
                self.slots[s] = Some(node);
                s
            }
            None => {
                self.slots.push(Some(node));
                self.slots.len() - 1
            }
        };
        self.index.insert(key, slot);
        slot
    }

    fn node(&self, slot: usize) -> &Node<K> {
        self.slots[slot].as_ref().expect("live slot")
    }

    fn node_mut(&mut self, slot: usize) -> &mut Node<K> {
        self.slots[slot].as_mut().expect("live slot")
    }
}
