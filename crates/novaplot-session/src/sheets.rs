//! Several worksheets per workbook (DAT-12): add, rename and delete sheets.
//!
//! Sheets are entries of [`Project::workbooks`](crate::Project::workbooks) (see
//! [`Workbook`](crate::Workbook)): the first sheet carries the workbook name, further sheets
//! `[Book]Sheet`. Plots refer to a sheet by that name; formulas use `Sheet!col(A)` for another
//! sheet of the same workbook and `[Book]Sheet!col(A)` for a sheet of another workbook.

use std::collections::HashMap;

use novaplot_expr::{ColumnRef, Expr, ExprKind};

use crate::project::{sheet_address, split_sheet};
use crate::{OpResult, Project, Session, Workbook, empty_workbook, integrity};

/// A sheet copied with [`Session::copy_sheet`], for [`Session::paste_sheet`]. Not the system
/// clipboard.
#[derive(Debug, Clone)]
pub struct SheetClipboard {
    /// The copied sheet (data, metadata, roles and formulas) under its original name.
    pub sheet: Workbook,
    /// The project's sheets when it was copied, to resolve the references of its formulas.
    names: Directory,
}

/// The sheets of a project as (unique name, sheet name): enough to resolve formula references.
type Directory = Vec<(String, String)>;

fn directory(p: &Project) -> Directory {
    p.workbooks
        .iter()
        .map(|w| (w.name.clone(), w.sheet_name().to_owned()))
        .collect()
}

impl Session {
    /// Duplicates sheet `index` (columns, metadata, roles and formulas) into a new sheet of
    /// the same workbook right after it, named like it with a number (`Sheet1 (2)`), and
    /// makes it active. Formulas of the copy that refer to the sheet itself refer to the copy;
    /// references to other sheets stay. Plots are not copied. Returns the copy's index.
    pub fn duplicate_sheet(&mut self, index: usize) -> OpResult<usize> {
        let wb = self.workbook(index)?;
        let clip = SheetClipboard {
            sheet: wb.clone(),
            names: directory(&self.project),
        };
        self.insert_sheet(&clip, index, "Duplicate sheet")
    }

    /// Copies sheet `index` to the sheet clipboard ([`paste_sheet`](Self::paste_sheet)).
    pub fn copy_sheet(&mut self, index: usize) -> OpResult {
        let wb = self.workbook(index)?;
        let msg = format!(
            "Copied sheet {} of {}. Paste it into a workbook with Paste sheet.",
            wb.sheet_name(),
            wb.book_name()
        );
        self.sheet_clipboard = Some(SheetClipboard {
            sheet: wb.clone(),
            names: directory(&self.project),
        });
        Ok(msg)
    }

    /// Pastes the copied sheet ([`copy_sheet`](Self::copy_sheet)) into the workbook of sheet
    /// `after`, right after that sheet, and makes it active. It keeps its name unless the
    /// workbook already has a sheet of that name (then `Name (2)`, …). Formulas of the copy that
    /// refer to the copied sheet itself refer to the new sheet; references to other sheets
    /// stay. Returns the new sheet's index.
    pub fn paste_sheet(&mut self, after: usize) -> OpResult<usize> {
        self.workbook(after)?;
        let clip = self
            .sheet_clipboard
            .clone()
            .ok_or("Copy a sheet first (Copy sheet).")?;
        self.insert_sheet(&clip, after, "Paste sheet")
    }

    /// Inserts `sheet` (formulas relative to the current project) after sheet `after` into its
    /// workbook as one undo step, named like `sheet` (numbered if taken); returns its index.
    pub(crate) fn insert_new_sheet(
        &mut self,
        sheet: Workbook,
        after: usize,
        label: &str,
    ) -> OpResult<usize> {
        let clip = SheetClipboard {
            sheet,
            names: directory(&self.project),
        };
        self.insert_sheet(&clip, after, label)
    }

    /// Inserts a copy of `clip.sheet` after sheet `after` (into its workbook), one undo step.
    fn insert_sheet(
        &mut self,
        clip: &SheetClipboard,
        after: usize,
        label: &str,
    ) -> OpResult<usize> {
        let book = self.workbook(after)?.book_name().to_owned();
        let taken: Vec<String> = self
            .project
            .sheets_of(after)
            .iter()
            .map(|&i| self.project.workbooks[i].sheet_name().to_owned())
            .collect();
        let sheet = unique_sheet_name(clip.sheet.sheet_name(), &taken);
        let original = clip.sheet.name.clone();
        let mut copy = clip.sheet.clone();
        copy.name = sheet_address(&book, &sheet);
        copy.sheet = String::new();
        let at = after + 1;
        self.transact(label, None, |s| {
            s.project.workbooks.insert(at, copy);
            let now = directory(&s.project);
            let new_owner = s.project.workbooks[at].name.clone();
            for c in &mut s.project.workbooks[at].columns {
                if let Some(f) = &c.meta.formula
                    && let Some(g) =
                        retarget_formula(f, &clip.names, &original, &now, &new_owner, |t| {
                            if t == original {
                                new_owner.clone()
                            } else {
                                t.to_owned()
                            }
                        })
                {
                    c.meta.formula = Some(g);
                }
            }
            s.formulas.recalculate_all(&mut s.project, None);
            Ok(format!("Added sheet {sheet} to {book}."))
        })?;
        self.active_book = Some(at);
        Ok(at)
    }

    /// Moves sheet `index` to position `position` (0 = first) among the sheets of the
    /// workbook that sheet `target` belongs to: reorders the sheets of a workbook, or moves a
    /// sheet to another workbook (renamed `Name (2)` if that workbook has a sheet of its name;
    /// a workbook whose only sheet moves away disappears). The first sheet carries the
    /// workbook name, so when it changes, sheets are renamed; plots and formula references
    /// follow every renamed sheet. Makes the moved sheet active and returns its new index.
    pub fn move_sheet(&mut self, index: usize, target: usize, position: usize) -> OpResult<usize> {
        let wb = self.workbook(index)?;
        let from_book = wb.book_name().to_owned();
        let to_book = self.workbook(target)?.book_name().to_owned();
        let p = &self.project;
        let mut source: Vec<usize> = p.sheets_of(index);
        source.retain(|&i| i != index);
        let same = from_book == to_book;
        let mut dest: Vec<usize> = if same {
            source.clone()
        } else {
            p.sheets_of(target)
        };
        let position = position.min(dest.len());
        let unchanged =
            same && p.sheets_of(index).iter().position(|&i| i == index) == Some(position);
        if unchanged {
            return Ok(index);
        }
        let taken: Vec<String> = dest
            .iter()
            .map(|&i| p.workbooks[i].sheet_name().to_owned())
            .collect();
        let moved_sheet = if same {
            wb.sheet_name().to_owned()
        } else {
            unique_sheet_name(wb.sheet_name(), &taken)
        };
        dest.insert(position, index);
        // New names: the first sheet of a workbook carries the workbook name.
        let mut renames: HashMap<String, String> = HashMap::new();
        let mut sheet_names: HashMap<usize, String> = HashMap::new();
        let mut groups: Vec<(String, Vec<usize>)> = vec![(to_book.clone(), dest)];
        if !same && !source.is_empty() {
            groups.push((from_book.clone(), source));
        }
        for (book, list) in &groups {
            for (k, &i) in list.iter().enumerate() {
                let w = &p.workbooks[i];
                let sheet = if i == index {
                    moved_sheet.clone()
                } else {
                    w.sheet_name().to_owned()
                };
                let name = if k == 0 {
                    book.clone()
                } else {
                    sheet_address(book, &sheet)
                };
                if name != w.name {
                    renames.insert(w.name.clone(), name);
                }
                sheet_names.insert(i, sheet);
            }
        }
        // New order: each changed workbook's sheets together, where the workbook began.
        let group_of = |i: usize| groups.iter().position(|(_, l)| l.contains(&i));
        let mut order: Vec<usize> = Vec::new();
        let mut emitted = vec![false; groups.len()];
        for i in 0..p.workbooks.len() {
            let g = if i == index && !same {
                // The old place of the moved sheet belongs to its old workbook.
                match groups.iter().position(|(b, _)| *b == from_book) {
                    Some(g) => Some(g),
                    None => continue,
                }
            } else {
                group_of(i)
            };
            match g {
                Some(g) if !emitted[g] => {
                    emitted[g] = true;
                    order.extend(&groups[g].1);
                }
                Some(_) => {}
                None => order.push(i),
            }
        }
        let new_index = order.iter().position(|&i| i == index).expect("moved sheet");
        let old_names = directory(p);
        let old_owner: HashMap<String, String> = renames
            .iter()
            .map(|(o, n)| (n.clone(), o.clone()))
            .collect();
        self.transact("Move sheet", None, |s| {
            for (&i, sheet) in &sheet_names {
                let w = &mut s.project.workbooks[i];
                if let Some(n) = renames.get(&w.name) {
                    w.name = n.clone();
                }
                w.sheet = if w.is_first_sheet() {
                    sheet.clone()
                } else {
                    String::new()
                };
            }
            s.project.workbooks.reorder(&order);
            integrity::rename_sheet_refs(s, |n| renames.get(n).cloned());
            let now = directory(&s.project);
            s.project.rewrite_formulas(|w, f| {
                let owner = old_owner.get(&w.name).unwrap_or(&w.name);
                retarget_formula(f, &old_names, owner, &now, &w.name, |t| {
                    renames.get(t).cloned().unwrap_or_else(|| t.to_owned())
                })
            });
            s.formulas.recalculate_all(&mut s.project, None);
            Ok(())
        })?;
        self.fix_up();
        self.active_book = Some(new_index);
        Ok(new_index)
    }

    /// Adds an empty sheet (columns A(X) and B(Y)) after the last sheet of the workbook that
    /// sheet `book` belongs to, and makes it active. Returns its index.
    pub fn add_sheet(&mut self, book: usize, name: Option<&str>) -> OpResult<usize> {
        let wb = self.workbook(book)?;
        let book_name = wb.book_name().to_owned();
        let sheets = self.project.sheets_of(book);
        let taken: Vec<String> = sheets
            .iter()
            .map(|&i| self.project.workbooks[i].sheet_name().to_owned())
            .collect();
        let sheet = match name.map(str::trim) {
            Some(n) => {
                check_sheet_name(n, &taken)?;
                n.to_owned()
            }
            None => (1..)
                .map(|k| format!("Sheet{k}"))
                .find(|s| !taken.contains(s))
                .expect("a free name"),
        };
        let at = sheets
            .iter()
            .max()
            .map_or(self.project.workbooks.len(), |m| m + 1);
        let new = empty_workbook(&sheet_address(&book_name, &sheet));
        self.transact("Add sheet", None, |s| {
            s.project.workbooks.insert(at, new);
            Ok(format!("Added sheet {sheet} to {book_name}."))
        })?;
        self.active_book = Some(at);
        Ok(at)
    }

    /// Renames sheet `index`. Plots and `Sheet!` references in formulas follow.
    pub fn rename_sheet(&mut self, index: usize, new: &str) -> OpResult {
        let new = new.trim();
        let wb = self.workbook(index)?;
        let old = wb.sheet_name().to_owned();
        if new == old {
            return Ok(String::new());
        }
        let book = wb.book_name().to_owned();
        let first = wb.is_first_sheet();
        let old_name = wb.name.clone();
        let taken: Vec<String> = self
            .project
            .sheets_of(index)
            .into_iter()
            .filter(|&i| i != index)
            .map(|i| self.project.workbooks[i].sheet_name().to_owned())
            .collect();
        check_sheet_name(new, &taken)?;
        self.transact("Rename sheet", None, |s| {
            s.project.rename_note_links(|_, doc, target| {
                if doc != crate::DocRef::Sheet(index) {
                    return None;
                }
                if target.contains('/') {
                    Some(format!("{book}/{new}"))
                } else {
                    (!first).then(|| sheet_address(&book, new))
                }
            });
            let wb = &mut s.project.workbooks[index];
            if first {
                wb.sheet = new.to_owned();
            } else {
                wb.name = sheet_address(&book, new);
                let new_name = wb.name.clone();
                integrity::rename_sheet_refs(s, |s| (s == old_name).then(|| new_name.clone()));
            }
            s.project.rewrite_formulas(|wb, f| {
                rename_sheet_in_formula(f, wb.book_name(), &book, &old, new)
            });
            Ok(format!("Renamed sheet {old} of {book} to {new}."))
        })
    }

    /// Deletes sheet `index`. Deleting the only sheet deletes the workbook. When the first
    /// sheet is deleted, the next one becomes the first. Plots of the deleted sheet are removed
    /// (error and label columns and tick-label rows of it are dropped); formulas that used it
    /// report an error when they are recalculated, also `[Book]col(A)` in other workbooks,
    /// which would otherwise silently read the promoted sheet.
    pub fn delete_sheet(&mut self, index: usize) -> OpResult {
        let wb = self.workbook(index)?;
        let sheets = self.project.sheets_of(index);
        if sheets.len() == 1 {
            return self.delete_workbook(index);
        }
        let book = wb.book_name().to_owned();
        let sheet = wb.sheet_name().to_owned();
        let deleted = wb.name.clone();
        let promoted = (wb.is_first_sheet()).then(|| sheets[1]);
        self.transact("Delete sheet", None, |s| {
            let mut renamed = None;
            if let Some(p) = promoted {
                let next = &mut s.project.workbooks[p];
                let next_sheet = next.sheet_name().to_owned();
                renamed = Some((next.name.clone(), book.clone()));
                next.name = book.clone();
                next.sheet = next_sheet;
            }
            s.project.workbooks.remove(index);
            let plots = integrity::remove_column_refs(&mut s.project, &deleted, |_| true);
            if let Some((from, to)) = &renamed {
                integrity::rename_sheet_refs(s, |s| (s == from).then(|| to.clone()));
                // `[Book]col(A)` means the first sheet: pin it to the deleted one.
                s.project
                    .rewrite_formulas(|_, f| pin_first_sheet_in_formula(f, &book, &sheet));
            }
            s.formulas.recalculate_all(&mut s.project, None);
            let mut msg = format!("Deleted sheet {sheet} of {book}. Undo restores it.");
            if plots > 0 {
                msg.push_str(&format!(" Removed {plots} plot(s) of it."));
            }
            Ok(msg)
        })?;
        self.fix_up();
        if let Some(i) = self.active_book
            && self
                .project
                .workbooks
                .get(i)
                .is_none_or(|w| w.book_name() != book)
        {
            self.active_book = self.project.sheet_index(&book, None);
        }
        Ok(format!(
            "Deleted sheet {sheet} of {book}. Undo restores it."
        ))
    }
}

fn check_sheet_name(name: &str, taken: &[String]) -> OpResult<()> {
    if name.is_empty() || name.contains(['[', ']', '!']) {
        return Err("A sheet name cannot be empty or contain [, ] or !.".into());
    }
    if taken.iter().any(|t| t == name) {
        return Err(format!("This workbook already has a sheet named {name}."));
    }
    Ok(())
}

/// `name` if it is not in `taken`, else `name (2)`, `name (3)`, … (an existing ` (n)` suffix
/// of `name` is replaced).
pub(crate) fn unique_sheet_name(name: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == name) {
        return name.to_owned();
    }
    let base = name
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
        .filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(name, |(b, _)| b);
    (2..)
        .map(|k| format!("{base} ({k})"))
        .find(|s| !taken.contains(s))
        .expect("a free name")
}

/// The unique name of the sheet a formula reference points to, for a formula in sheet
/// `owner` (as `formulas::resolve` does): `col(A)` is the own sheet, `Sheet!col(A)` a sheet
/// of the own workbook, `[Book]col(A)` the first sheet of `Book`.
fn resolve_sheet(names: &Directory, owner: &str, r: &ColumnRef) -> Option<String> {
    let book = match (&r.book, &r.sheet) {
        (None, None) => return Some(owner.to_owned()),
        (book, _) => book.as_deref().unwrap_or(split_sheet(owner).0),
    };
    names
        .iter()
        .find(|(name, sheet)| match &r.sheet {
            None => name == book,
            Some(s) => split_sheet(name).0 == book && sheet == s,
        })
        .map(|(name, _)| name.clone())
}

/// Rewrites a formula that lived in sheet `old_owner` of a project with the sheets `old` and
/// now lives in sheet `new_owner` of a project with the sheets `new`, so that every reference
/// points to `target(the sheet it pointed to)`. References that still do are kept as written;
/// the others get a `Sheet!` or `[Book]Sheet!` qualifier. References that pointed nowhere stay.
/// `None` if nothing changed.
fn retarget_formula(
    formula: &str,
    old: &Directory,
    old_owner: &str,
    new: &Directory,
    new_owner: &str,
    target: impl Fn(&str) -> String,
) -> Option<String> {
    rewrite_refs(formula, |r| {
        let to = target(&resolve_sheet(old, old_owner, r)?);
        if resolve_sheet(new, new_owner, r).as_deref() == Some(to.as_str()) {
            return None;
        }
        let (_, sheet) = new.iter().find(|(n, _)| *n == to)?;
        let book = split_sheet(&to).0;
        let mut r = r.clone();
        r.book = (book != split_sheet(new_owner).0).then(|| book.to_owned());
        r.sheet = Some(sheet.clone());
        Some(r)
    })
}

/// Rewrites `Sheet!` qualifiers that point to sheet `old` of workbook `book` in a formula
/// that lives in workbook `own`.
fn rename_sheet_in_formula(
    formula: &str,
    own: &str,
    book: &str,
    old: &str,
    new: &str,
) -> Option<String> {
    rewrite_refs(formula, |r| {
        (r.sheet.as_deref() == Some(old) && r.book.as_deref().unwrap_or(own) == book).then(|| {
            let mut r = r.clone();
            r.sheet = Some(new.to_owned());
            r
        })
    })
}

/// Rewrites `[book]col(A)` (the first sheet of `book`) to `[book]sheet!col(A)`.
fn pin_first_sheet_in_formula(formula: &str, book: &str, sheet: &str) -> Option<String> {
    rewrite_refs(formula, |r| {
        (r.book.as_deref() == Some(book) && r.sheet.is_none()).then(|| {
            let mut r = r.clone();
            r.sheet = Some(sheet.to_owned());
            r
        })
    })
}

/// Replaces the column references of a formula for which `f` returns a new reference,
/// keeping the rest of the text. `None` if nothing changed.
fn rewrite_refs(formula: &str, f: impl Fn(&ColumnRef) -> Option<ColumnRef>) -> Option<String> {
    let expr = novaplot_expr::parse(formula).ok()?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    expr.walk(&mut |e: &Expr| {
        if let ExprKind::ColumnRef(r) = &e.kind
            && let Some(r) = f(r)
        {
            edits.push((
                e.span.start..e.span.end,
                Expr::new(ExprKind::ColumnRef(r), e.span).to_string(),
            ));
        }
    });
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = formula.to_owned();
    for (range, text) in edits {
        out.replace_range(range, &text);
    }
    Some(out)
}
