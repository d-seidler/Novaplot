//! Ordered document collections used by live projects, workers and history snapshots.

use novaplot_core::{DocId, DocInfo};
use std::ops::{Deref, DerefMut, Index, IndexMut};
use std::sync::Arc;

/// A project document with a persistent file identity.
pub trait Document: Clone {
    /// Identity and filing information.
    fn info(&self) -> &DocInfo;
    /// Mutable identity and filing information.
    fn info_mut(&mut self) -> &mut DocInfo;
}

macro_rules! document {
    ($ty:ty) => {
        impl Document for $ty {
            fn info(&self) -> &DocInfo {
                &self.doc
            }
            fn info_mut(&mut self) -> &mut DocInfo {
                &mut self.doc
            }
        }
    };
}
document!(crate::Workbook);
document!(novaplot_plot::Graph);
document!(crate::Note);

// Compressed binary radix tree. A branch tests the highest bit that differs
// between its two children. Depth is bounded by the width of a document ID.
#[derive(Clone, Debug)]
enum Node<T> {
    // Keep branch allocations small even for a graph with a large inline representation.
    Leaf(DocId, Box<T>),
    Branch { bit: u64, children: [Arc<Self>; 2] },
}

fn side(key: DocId, bit: u64) -> usize {
    usize::from(key.0 & bit != 0)
}

impl<T: Clone> Node<T> {
    fn leaf(&self, key: DocId) -> (DocId, &T) {
        match self {
            Self::Leaf(k, value) => (*k, value),
            Self::Branch { bit, children } => children[side(key, *bit)].leaf(key),
        }
    }

    fn value_mut(&mut self, key: DocId) -> &mut T {
        match self {
            Self::Leaf(k, value) => {
                debug_assert_eq!(*k, key);
                value
            }
            Self::Branch { bit, children } => {
                Arc::make_mut(&mut children[side(key, *bit)]).value_mut(key)
            }
        }
    }

    // The caller has found the leaf along this path and its first difference from key.
    fn insert(root: &mut Arc<Self>, key: DocId, value: T, split: u64) {
        if matches!(root.as_ref(), Self::Branch { bit, .. } if *bit > split) {
            let Self::Branch { bit, children } = Arc::make_mut(root) else {
                unreachable!()
            };
            Self::insert(&mut children[side(key, *bit)], key, value, split);
        } else {
            let mut children = [Arc::clone(root), Arc::new(Self::Leaf(key, Box::new(value)))];
            if side(key, split) == 0 {
                children.swap(0, 1);
            }
            *root = Arc::new(Self::Branch {
                bit: split,
                children,
            });
        }
    }

    fn remove_child(root: &mut Arc<Self>, key: DocId) -> T {
        let Self::Branch { bit, children } = Arc::make_mut(root) else {
            unreachable!()
        };
        let i = side(key, *bit);
        if matches!(children[i].as_ref(), Self::Leaf(..)) {
            let sibling = children[1 - i].clone();
            let leaf = std::mem::replace(&mut children[i], sibling.clone());
            *root = sibling;
            Self::into_value(leaf)
        } else {
            Self::remove_child(&mut children[i], key)
        }
    }

    fn into_value(leaf: Arc<Self>) -> T {
        let Self::Leaf(_, value) = Arc::unwrap_or_clone(leaf) else {
            unreachable!()
        };
        *value
    }

    // Skip identical subtrees on both sides of a snapshot swap. When a structural
    // edit changes a branch's split, visit all leaves below it on each side.
    fn visit_unshared<'a>(
        node: &'a Arc<Self>,
        other: Option<&Arc<Self>>,
        visit: &mut impl FnMut(DocId, &'a T),
    ) {
        if other.is_some_and(|o| Arc::ptr_eq(node, o)) {
            return;
        }
        match node.as_ref() {
            Self::Leaf(key, value) => visit(*key, value),
            Self::Branch { bit, children } => {
                let peers = match other.map(Arc::as_ref) {
                    Some(Self::Branch { bit: b, children }) if bit == b => Some(children),
                    _ => None,
                };
                for (i, child) in children.iter().enumerate() {
                    Self::visit_unshared(child, peers.map(|p| &p[i]), visit);
                }
            }
        }
    }

    // Keys are sorted, so each branch receives just the requested paths.
    fn mutable_leaves<'a>(
        root: &'a mut Arc<Self>,
        keys: &[(DocId, usize)],
        out: &mut Vec<(usize, &'a mut T)>,
    ) {
        if keys.is_empty() {
            return;
        }
        match Arc::make_mut(root) {
            Self::Leaf(k, value) => {
                debug_assert_eq!(keys[0].0, *k);
                out.push((keys[0].1, value));
            }
            Self::Branch {
                bit,
                children: [left, right],
            } => {
                let split = keys.partition_point(|(k, _)| side(*k, *bit) == 0);
                Self::mutable_leaves(left, &keys[..split], out);
                Self::mutable_leaves(right, &keys[split..], out);
            }
        }
    }
}

/// Immutable document versions keyed by ID, with a separately shared file/UI order.
#[derive(Clone, Debug)]
pub struct Documents<T> {
    root: Option<Arc<Node<T>>>,
    order: Arc<Vec<DocId>>,
    // Direct edits may change the public DocInfo, including its id, until assign_ids runs.
    canonical: bool,
    temporary: u64,
}

impl<T> Default for Documents<T> {
    fn default() -> Self {
        Self {
            root: None,
            order: Arc::default(),
            canonical: true,
            temporary: u64::MAX,
        }
    }
}

impl<T: Document> Documents<T> {
    /// Counts new tree paths, boxed documents and the independent order allocation.
    pub(crate) fn storage_bytes(
        &self,
        seen: &mut std::collections::HashSet<usize>,
        mut heap: impl FnMut(&T, &mut std::collections::HashSet<usize>) -> usize,
    ) -> usize {
        fn walk<T>(
            node: &Arc<Node<T>>,
            seen: &mut std::collections::HashSet<usize>,
            heap: &mut impl FnMut(&T, &mut std::collections::HashSet<usize>) -> usize,
        ) -> usize {
            if !seen.insert(Arc::as_ptr(node) as usize) {
                return 0;
            }
            2 * size_of::<usize>()
                + size_of::<Node<T>>()
                + match node.as_ref() {
                    Node::Leaf(_, value) => size_of::<T>() + heap(value, seen),
                    Node::Branch { children, .. } => {
                        children.iter().map(|n| walk(n, seen, heap)).sum()
                    }
                }
        }
        let order = if seen.insert(Arc::as_ptr(&self.order) as usize) {
            2 * size_of::<usize>()
                + size_of::<Vec<DocId>>()
                + self.order.capacity() * size_of::<DocId>()
        } else {
            0
        };
        order
            + self
                .root
                .as_ref()
                .map_or(0, |root| walk(root, seen, &mut heap))
    }

    /// Number of documents.
    pub fn len(&self) -> usize {
        self.order.len()
    }
    /// Whether there are no documents.
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    fn keyed(&self, key: DocId) -> Option<&T> {
        let (found, value) = self.root.as_ref()?.leaf(key);
        (found == key).then_some(value)
    }

    pub(crate) fn same_versions(&self, other: &Self) -> bool {
        match (&self.root, &other.root) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    pub(crate) fn shares_storage(&self, other: &Self) -> bool {
        self.same_versions(other) && Arc::ptr_eq(&self.order, &other.order)
    }

    /// Visits candidate changes in ID order, skipping tree paths shared with the other snapshot.
    pub(crate) fn visit_unshared<'a>(&'a self, other: &Self, mut visit: impl FnMut(&'a T)) {
        if let Some(root) = &self.root {
            Node::visit_unshared(root, other.root.as_ref(), &mut |_, value| visit(value));
        }
    }

    /// Looks up a document by its file identity.
    pub fn by_id(&self, id: DocId) -> Option<&T> {
        if id.is_unset() {
            return None;
        }
        if self.canonical {
            self.keyed(id)
        } else {
            self.iter().find(|v| v.info().id == id)
        }
    }

    /// Current file/UI position of a document.
    pub fn position(&self, id: DocId) -> Option<usize> {
        if id.is_unset() {
            return None;
        }
        if self.canonical {
            self.keyed(id)?;
            self.order.iter().position(|k| *k == id)
        } else {
            self.iter().position(|doc| doc.info().id == id)
        }
    }
    /// Document at a file/UI index.
    pub fn get(&self, index: usize) -> Option<&T> {
        self.keyed(*self.order.get(index)?)
    }
    /// Edits one document, copying its shared path on first write.
    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        let key = *self.order.get(index)?;
        self.canonical = false;
        Some(Arc::make_mut(self.root.as_mut()?).value_mut(key))
    }
    /// Iterates in file order.
    pub fn iter(&self) -> DocumentIter<'_, T> {
        DocumentIter {
            docs: self,
            ids: self.order.iter(),
        }
    }
    /// Visits every document for editing in file order.
    pub fn iter_mut(&mut self) -> std::vec::IntoIter<&mut T> {
        self.matching_mut(|_| true)
    }

    pub(crate) fn matching_mut(
        &mut self,
        matches: impl Fn(&T) -> bool,
    ) -> std::vec::IntoIter<&mut T> {
        let mut keys: Vec<_> = self
            .order
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, key)| matches(self.keyed(*key).unwrap()))
            .map(|(i, key)| (key, i))
            .collect();
        keys.sort_unstable_by_key(|&(key, _)| key);
        let mut values = Vec::with_capacity(keys.len());
        if let Some(root) = &mut self.root {
            Node::mutable_leaves(root, &keys, &mut values);
        }
        if !values.is_empty() {
            self.canonical = false;
        }
        values.sort_unstable_by_key(|&(i, _)| i);
        values
            .into_iter()
            .map(|(_, value)| value)
            .collect::<Vec<_>>()
            .into_iter()
    }
    pub(crate) fn overlay_info<'a>(
        &mut self,
        other: &Self,
        lookup: impl Fn(DocId) -> Option<&'a DocInfo>,
        overlay: impl Fn(&mut DocInfo, &DocInfo),
    ) {
        let Some(root) = &self.root else { return };
        let mut edits = Vec::new();
        Node::visit_unshared(root, other.root.as_ref(), &mut |key, doc| {
            let mine = doc.info();
            if let Some(theirs) = lookup(mine.id)
                && mine != theirs
            {
                let mut next = mine.clone();
                overlay(&mut next, theirs);
                if &next != mine {
                    edits.push((key, next));
                }
            }
        });
        for (key, next) in edits {
            *Arc::make_mut(self.root.as_mut().unwrap())
                .value_mut(key)
                .info_mut() = next;
        }
    }
    /// First document in file order.
    pub fn first(&self) -> Option<&T> {
        self.get(0)
    }
    /// Last document in file order.
    pub fn last(&self) -> Option<&T> {
        self.get(self.len().checked_sub(1)?)
    }
    /// Edits the last document in file order.
    pub fn last_mut(&mut self) -> Option<&mut T> {
        self.get_mut(self.len().checked_sub(1)?)
    }
    /// Exchanges two positions, sharing all document versions.
    pub fn swap(&mut self, a: usize, b: usize) {
        Arc::make_mut(&mut self.order).swap(a, b);
    }
    pub(crate) fn reorder(&mut self, order: &[usize]) {
        self.order = Arc::new(order.iter().map(|&i| self.order[i]).collect());
    }
    /// Appends a document.
    pub fn push(&mut self, value: T) {
        self.insert(self.len(), value);
    }
    /// Inserts at a file/UI index. New and copied documents receive their final IDs at commit.
    pub fn insert(&mut self, index: usize, value: T) {
        let mut key = value.info().id;
        if self.keyed(key).is_some() {
            self.canonical = false;
            while self.keyed(DocId(self.temporary)).is_some() {
                self.temporary -= 1;
            }
            key = DocId(self.temporary);
        }
        Arc::make_mut(&mut self.order).insert(index, key);
        self.insert_key(key, value);
    }
    fn insert_key(&mut self, key: DocId, value: T) {
        if let Some(root) = &mut self.root {
            let (existing, _) = root.leaf(key);
            let differing = existing.0 ^ key.0;
            Node::insert(root, key, value, 1 << differing.ilog2());
        } else {
            self.root = Some(Arc::new(Node::Leaf(key, Box::new(value))));
        }
    }
    fn remove_key(&mut self, key: DocId) -> T {
        let root = self.root.as_mut().unwrap();
        if matches!(root.as_ref(), Node::Leaf(..)) {
            Node::into_value(self.root.take().unwrap())
        } else {
            Node::remove_child(root, key)
        }
    }
    /// Removes the document at a file/UI index.
    pub fn remove(&mut self, index: usize) -> T {
        let key = Arc::make_mut(&mut self.order).remove(index);
        self.remove_key(key)
    }
    /// Drops trailing documents.
    pub fn truncate(&mut self, len: usize) {
        while self.len() > len {
            self.remove(self.len() - 1);
        }
    }
    /// Drops all documents.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    // assign_ids has made the public IDs unique. Remove all displaced keys first
    // so swaps, duplicated IDs and legacy files with unset IDs work identically.
    pub(crate) fn rekey(&mut self) {
        if self.canonical {
            return;
        }
        let changed: Vec<_> = self
            .order
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(i, k)| {
                let id = self[i].info().id;
                (id != k).then_some((i, k, id))
            })
            .collect();
        let moved: Vec<_> = changed
            .into_iter()
            .map(|(i, k, id)| (i, id, self.remove_key(k)))
            .collect();
        for (i, id, value) in moved {
            Arc::make_mut(&mut self.order)[i] = id;
            self.insert_key(id, value);
        }
        self.canonical = true;
        self.temporary = u64::MAX;
    }
}

impl<T: Document + PartialEq> PartialEq for Documents<T> {
    fn eq(&self, other: &Self) -> bool {
        if Arc::ptr_eq(&self.order, &other.order) && self.same_versions(other) {
            return true;
        }
        self.len() == other.len()
            && self
                .iter()
                .zip(other.iter())
                .all(|(a, b)| std::ptr::eq(a, b) || a == b)
    }
}

impl<T: Document> Index<usize> for Documents<T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        self.get(i).expect("document index out of bounds")
    }
}
impl<T: Document> IndexMut<usize> for Documents<T> {
    fn index_mut(&mut self, i: usize) -> &mut T {
        self.get_mut(i).expect("document index out of bounds")
    }
}
impl<T: Document> From<Vec<T>> for Documents<T> {
    fn from(values: Vec<T>) -> Self {
        values.into_iter().collect()
    }
}
impl<T: Document> FromIterator<T> for Documents<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut out = Self::default();
        out.extend(iter);
        out
    }
}
impl<T: Document> Extend<T> for Documents<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        for v in iter {
            self.push(v);
        }
    }
}
/// Documents in the order used by project files and the UI.
#[derive(Clone)]
pub struct DocumentIter<'a, T> {
    docs: &'a Documents<T>,
    ids: std::slice::Iter<'a, DocId>,
}
impl<'a, T: Document> Iterator for DocumentIter<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<Self::Item> {
        self.docs.keyed(*self.ids.next()?)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.ids.size_hint()
    }
    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        self.docs.keyed(*self.ids.nth(n)?)
    }
}
impl<T: Document> DoubleEndedIterator for DocumentIter<'_, T> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.docs.keyed(*self.ids.next_back()?)
    }
}
impl<T: Document> ExactSizeIterator for DocumentIter<'_, T> {}
impl<'a, T: Document> IntoIterator for &'a Documents<T> {
    type Item = &'a T;
    type IntoIter = DocumentIter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<'a, T: Document> IntoIterator for &'a mut Documents<T> {
    type Item = &'a mut T;
    type IntoIter = std::vec::IntoIter<&'a mut T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

/// Project metadata collection shared by snapshots until its first mutation.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(transparent)]
pub struct SharedVec<T>(Arc<Vec<T>>);
impl<T> Default for SharedVec<T> {
    fn default() -> Self {
        Self(Arc::default())
    }
}
impl<T> From<Vec<T>> for SharedVec<T> {
    fn from(v: Vec<T>) -> Self {
        Self(Arc::new(v))
    }
}
impl<T> FromIterator<T> for SharedVec<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Self::from(Vec::from_iter(iter))
    }
}
impl<T> Deref for SharedVec<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        &self.0
    }
}
impl<T: Clone> DerefMut for SharedVec<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        Arc::make_mut(&mut self.0)
    }
}
impl<T: PartialEq> PartialEq for SharedVec<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}
impl<'a, T> IntoIterator for &'a SharedVec<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<'a, T: Clone> IntoIterator for &'a mut SharedVec<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
