//! Round-trip checks for model commands and the lifetime of a project's history.

use novaplot_core::props::ObjectPath;
use novaplot_session::{Project, Session, file::manifest_json};

fn assert_undoable(s: &mut Session, action: &str, edit: impl FnOnce(&mut Session)) {
    let before = s.project.clone();
    let steps = s.history.undo_len();
    edit(s);
    let after = s.project.clone();
    assert_ne!(before, after, "{action} did not change its fixture");
    assert_eq!(s.history.undo_len(), steps + 1, "{action}");
    let label = s.history.undo_label().unwrap().to_owned();
    assert!(!label.trim().is_empty(), "{action}");
    for (cmd, expected) in [("edit.undo", before), ("edit.redo", after)] {
        assert!(s.execute(cmd).unwrap().ends_with(&label), "{action}");
        assert_eq!(
            manifest_json(&s.project).unwrap(),
            manifest_json(&expected).unwrap(),
            "{action}: {cmd}"
        );
        assert_eq!(
            s.project.workbooks, expected.workbooks,
            "{action}: {cmd} column data"
        );
    }
}

fn assert_file_round_trip(project: &Project) {
    let bytes = novaplot_session::file::to_bytes(project).unwrap();
    let loaded = novaplot_session::file::from_bytes(&bytes).unwrap();
    assert_eq!(
        manifest_json(&loaded).unwrap(),
        manifest_json(project).unwrap()
    );
    assert_eq!(&loaded, project);
}

#[test]
fn copied_and_reassigned_sparse_ids_preserve_order_and_snapshot_isolation() {
    use novaplot_core::DocId;
    let mut p = Project::empty();
    for (i, id) in [u64::MAX, 1, 0, u64::MAX, 1 << 46].into_iter().enumerate() {
        let mut w = novaplot_session::empty_workbook(&format!("Sheet{i}"));
        w.doc.id = DocId(id);
        p.workbooks.push(w);
    }
    p.assign_ids();
    let ids = |p: &Project| p.workbooks.iter().map(|w| w.doc.id.0).collect::<Vec<_>>();
    assert_eq!(ids(&p), [u64::MAX, 1, 2, 3, 1 << 46]);
    let original = p.clone();
    p.workbooks[0].doc.id = DocId(2);
    p.workbooks[2].doc.id = DocId(u64::MAX);
    p.workbooks.swap(0, 4);
    p.workbooks.remove(1);
    p.assign_ids();
    assert_eq!(ids(&p), [1 << 46, u64::MAX, 3, 2]);
    for (i, w) in p.workbooks.iter().enumerate() {
        assert_eq!(p.sheet_pos(w.doc.id), Some(i));
        assert!(std::ptr::eq(p.sheet(w.doc.id).unwrap(), w));
    }
    assert!(std::ptr::eq(&original.workbooks[4], &p.workbooks[0]));
    assert_file_round_trip(&p);
    assert_file_round_trip(&original);
}

#[test]
fn edits_share_the_other_document_versions_in_file_order() {
    let mut s = Session::new(Project::demo());
    s.duplicate_graph(0).unwrap();
    s.duplicate_workbook(0).unwrap();
    s.new_note("", Some("First"), "one").unwrap();
    s.new_note("", Some("Second"), "two").unwrap();
    s.project.kept_folders.push("Lab".into());
    let original = s.project.clone();
    for step in 0..3 {
        let before = s.project.clone();
        assert_undoable(&mut s, "edit one document", |s| match step {
            0 => {
                s.rename_graph(1, "Second graph").unwrap();
            }
            1 => {
                s.set_note_text(1, "revised").unwrap();
            }
            _ => {
                s.set_cells(
                    1,
                    &[novaplot_session::CellEdit {
                        column: 0,
                        row: 1,
                        text: "100".into(),
                    }],
                )
                .unwrap();
            }
        });
        for i in 0..2 {
            assert_eq!(
                std::ptr::eq(&before.graphs[i], &s.project.graphs[i]),
                step != 0 || i != 1
            );
            assert_eq!(
                std::ptr::eq(&before.notes[i], &s.project.notes[i]),
                step != 1 || i != 1
            );
            assert_eq!(
                std::ptr::eq(&before.workbooks[i], &s.project.workbooks[i]),
                step != 2 || i != 1
            );
        }
        assert!(std::ptr::eq(
            &before.kept_folders[0],
            &s.project.kept_folders[0]
        ));
        assert_file_round_trip(&s.project);
    }
    let id = original.graphs[0].doc.id;
    s.transact("Reorder graphs", None, |s| {
        s.project.graphs.swap(0, 1);
        Ok(())
    })
    .unwrap();
    assert_eq!(s.project.graph_pos(id), Some(1));
    assert!(std::ptr::eq(
        s.project.graph(id).unwrap(),
        &original.graphs[0]
    ));
    assert_file_round_trip(&s.project);
    assert_file_round_trip(&original);
}

#[test]
fn replacement_round_trips_partial_chunks_masks_validity_and_categories() {
    use novaplot_data::{Column, ColumnData, ColumnMeta, DEFAULT_CHUNK_LEN, Value};
    use novaplot_session::{ReduceRows, ReshapeOp, ReshapeSpec};

    let end = DEFAULT_CHUNK_LEN + 2;
    let mut order: Vec<_> = (0..=end).map(|i| i as f64).collect();
    order.swap(0, 1);
    let key = Column::from_f64(order).with_meta(ColumnMeta::named("A"));
    let mut labels = Column::from_categories((0..=end).map(|i| ["low", "high"][i % 2]))
        .with_meta(ColumnMeta::named("B"));
    labels.set(end, Value::Missing).unwrap();
    labels.set_masked_range(DEFAULT_CHUNK_LEN - 1..DEFAULT_CHUNK_LEN + 1, true);
    let mut p = Project::empty();
    let mut sheet = novaplot_session::empty_workbook("Signals");
    sheet.columns = vec![key, labels];
    p.workbooks.push(sheet);
    let mut s = Session::new(p);
    let before = s.project.clone();
    assert_undoable(&mut s, "Sort rows", |s| {
        s.sort_rows(0, 0, false).unwrap();
    });
    let sorted = &s.project.workbooks[0].columns[1];
    let codes = |c: &Column| match c.data() {
        ColumnData::Categorical { codes, .. } => codes.clone(),
        _ => panic!("expected categorical data"),
    };
    assert_eq!(
        codes(sorted).shared_chunks_with(&codes(&before.workbooks[0].columns[1])),
        1
    );
    assert_eq!(sorted.get(0).unwrap(), Value::Category("high".into()));
    assert_eq!(sorted.get(end).unwrap(), Value::Missing);
    assert!(sorted.is_masked(DEFAULT_CHUNK_LEN));
    assert_file_round_trip(&s.project);

    assert_undoable(&mut s, "Reduce rows", |s| {
        s.reshape_sheet(&ReshapeSpec {
            book: 0,
            replace: true,
            op: ReshapeOp::ReduceRows(ReduceRows::EveryNth(2)),
        })
        .unwrap();
    });
    let reduced = &s.project.workbooks[0].columns[1];
    assert_eq!(reduced.len(), end / 2 + 1);
    assert_eq!(reduced.get(end / 2).unwrap(), Value::Missing);
    assert!(reduced.is_masked(DEFAULT_CHUNK_LEN / 2));
    assert_eq!(
        reduced.categories(),
        before.workbooks[0].columns[1].categories()
    );
    assert_file_round_trip(&s.project);

    let path =
        std::env::temp_dir().join(format!("novaplot-undo-chunks-{}.arrow", std::process::id()));
    let mut next = before.workbooks[0].columns.clone();
    next[1].set(1, Value::Category("new".into())).unwrap();
    novaplot_io::export_arrow(&next, &path).unwrap();
    // Start from the original full sheet. Reload replaces the mask with that of the import.
    let mut s = Session::new(before);
    assert_undoable(&mut s, "Replace data file", |s| {
        s.replace_source(0, &path).unwrap();
    });
    std::fs::remove_file(path).unwrap();
    let reloaded = &s.project.workbooks[0].columns[1];
    assert_eq!(reloaded.len(), end + 1);
    assert_eq!(reloaded.categories(), next[1].categories());
    assert_eq!(reloaded.get(1).unwrap(), Value::Category("new".into()));
    assert_eq!(reloaded.get(end).unwrap(), Value::Missing);
    assert!(!reloaded.is_masked(DEFAULT_CHUNK_LEN));
    assert_file_round_trip(&s.project);
}

#[test]
fn sheet_view_changes_round_trip() {
    let mut s = Session::new(Project::demo());
    assert_undoable(&mut s, "Freeze panes", |s| {
        s.freeze_panes(0, 2, 1).unwrap();
    });
    assert_undoable(&mut s, "Freeze header rows only", |s| {
        s.freeze_header_rows_only(0).unwrap();
    });
    // A is already ascending: choosing a sort key alone is an undoable edit.
    assert_undoable(&mut s, "Sort by A", |s| {
        s.sort_rows(0, 0, false).unwrap();
    });
    assert_file_round_trip(&s.project);
    let depth = s.history.undo_len();
    s.freeze_header_rows_only(0).unwrap();
    s.sort_rows(0, 0, false).unwrap();
    assert_eq!(s.history.undo_len(), depth);
    assert_undoable(&mut s, "Sort by B descending", |s| {
        s.sort_rows(0, 1, true).unwrap();
    });
    assert_undoable(&mut s, "Unfreeze panes", |s| {
        s.freeze_panes(0, 0, 0).unwrap();
    });
    assert!(!s.project.workbooks[0].view.freeze_headers_only);
}

#[test]
fn model_commands_round_trip() {
    for id in [
        "file.new",
        "graph.new",
        "graph.new_workbook",
        "column.add",
        "sheet.add",
        "sheet.duplicate",
        "sheet.paste",
        "rows.mask",
        "rows.unmask",
        "edit.delete",
        "edit.duplicate",
        "edit.paste_plot",
        "plot.add_inset",
        "graph.add_layer",
        "graph.add_right_y",
        "graph.add_panel",
        "graph.stack_panels",
        "graph.fit_layers",
        "graph.panels_2x1",
        "graph.panels_1x2",
        "graph.panels_2x2",
        "graph.panels_3x1",
        "axis.add_break",
        "axis.add_tick_row",
        "graph.legend",
        "graph.grid",
        "graph.rescale",
        "graph.add_text",
        "plot.line",
        "plot.scatter",
        "plot.line_symbol",
        "plot.column",
        "plot.area",
    ] {
        let mut s = Session::new(Project::demo());
        let path = match id {
            "plot.line" => "layer:0/plot:1",
            "axis.add_break" | "axis.add_tick_row" => "layer:0/axes/bottom",
            _ => "layer:0/plot:0",
        };
        s.select(0, ObjectPath::parse(path)).unwrap();
        match id {
            "sheet.paste" => {
                s.execute("sheet.copy").unwrap();
            }
            "edit.paste_plot" => {
                s.execute("edit.copy_plot").unwrap();
            }
            "rows.mask" | "rows.unmask" => {
                s.select_rows(0, [0, 2]).unwrap();
                if id == "rows.unmask" {
                    s.execute("rows.mask").unwrap();
                }
            }
            "graph.stack_panels" => {
                s.execute("graph.panels_1x2").unwrap();
            }
            "graph.fit_layers" => {
                s.set_property(0, &ObjectPath::parse("layer:0"), "left", 95.0.into(), None)
                    .unwrap();
            }
            "graph.rescale" => {
                s.set_property(
                    0,
                    &ObjectPath::parse("layer:0/axes/bottom"),
                    "min",
                    5.0.into(),
                    None,
                )
                .unwrap();
            }
            _ => {}
        }
        assert_undoable(&mut s, id, |s| {
            s.execute(id).unwrap();
        });
    }
}

#[test]
fn selected_graph_parts_round_trip() {
    for &id in novaplot_session::ARRANGE_COMMANDS {
        let mut s = Session::new(Project::demo());
        s.project.graphs[0].annotations = [(20.0, 30.0), (50.0, 50.0), (70.0, 80.0)]
            .into_iter()
            .map(|(x, y)| novaplot_plot::TextLabel {
                text: "Label".into(),
                x,
                y,
                ..Default::default()
            })
            .collect();
        let paths = if id.contains("bring") || id.contains("send") {
            vec![ObjectPath::parse("text:1")]
        } else {
            (0..3)
                .map(|i| ObjectPath::parse(&format!("text:{i}")))
                .collect()
        };
        s.select_all(0, paths).unwrap();
        if id == "graph.ungroup" {
            s.execute("graph.group").unwrap();
        }
        assert_undoable(&mut s, id, |s| {
            s.execute(id).unwrap();
        });
    }
}

#[test]
fn rejected_group_preserves_the_existing_redo_branch() {
    let mut s = Session::new(Project::demo());
    s.execute("column.add").unwrap();
    let after = s.project.clone();
    s.execute("edit.undo").unwrap();
    let before = s.project.clone();
    let cursor = (s.history.state_id(), s.history.generation());
    let revision = s.revision();
    let rejected: Result<(), String> = s.group("Change documents", |s| {
        s.execute("graph.add_text")?;
        Err("Rejected second change".into())
    });
    assert!(rejected.is_err());
    assert_eq!(s.project, before);
    assert_eq!((s.history.state_id(), s.history.generation()), cursor);
    let rejected: Result<(), String> = s.transact("Apply result", None, |s| {
        s.group("Change documents", |s| {
            s.execute("graph.add_text")?;
            s.execute("column.add")
        })?;
        Err("Rejected final change".into())
    });
    assert!(rejected.is_err());
    assert_eq!(s.project, before);
    assert_eq!(s.history.undo_len(), 0);
    assert_eq!((s.history.state_id(), s.history.generation()), cursor);
    assert_eq!(s.revision(), revision);
    s.execute("edit.redo").unwrap();
    assert_eq!(s.project, after);
}

#[test]
fn clients_with_the_same_merge_key_own_distinct_transitions() {
    use novaplot_session::HistoryActor;
    let mut s = Session::new(Project::demo());
    let origin = s.history.state_id();
    let sheet = s.project.workbooks[0].doc.id;
    let resize = |s: &mut Session, id, width| {
        s.history.set_actor(HistoryActor::Mcp { id });
        s.set_column_width(0, 0, Some(width)).unwrap();
        s.history.state_id()
    };
    let first = resize(&mut s, 9, 120.);
    let merged = resize(&mut s, 9, 150.);
    let second = resize(&mut s, 7, 180.);
    let entries: Vec<_> = s.history.entries().collect();
    assert_eq!(entries.len(), 2);
    assert_eq!((entries[0].before, entries[0].after), (origin, merged));
    assert_eq!((entries[1].before, entries[1].after), (merged, second));
    assert_eq!(entries[0].documents[0].id, sheet);
    assert_eq!(entries[0].actor, HistoryActor::Mcp { id: 9 });
    assert_eq!(entries[1].actor, HistoryActor::Mcp { id: 7 });
    assert_eq!(s.history.generation(), 3);
    assert!(s.undo_to_state(first, 3).is_err());
    s.undo_to_state(merged, 3).unwrap();
    assert_eq!(
        s.project.workbooks[0].columns[0].meta.display.width,
        Some(150.)
    );
    let fork = resize(&mut s, 7, 110.);
    assert_ne!(fork, second);
    assert!(s.undo_to_state(second, s.history.generation()).is_err());
    assert_eq!(s.history.redo_len(), 0);
}

#[test]
fn guarded_jump_repairs_the_same_selection_as_repeated_undo() {
    let mut s = Session::new(Project::demo());
    s.select_all(
        0,
        vec![
            ObjectPath::parse("layer:0/plot:0"),
            ObjectPath::parse("layer:0/plot:1"),
        ],
    )
    .unwrap();
    let selected = s.selected();
    let initial = s.history.state_id();
    s.execute("edit.duplicate").unwrap();
    s.execute("edit.delete").unwrap();
    let last = s.history.state_id();
    let tip = s.project.clone();
    let tip_selection = s.selected();
    s.undo_to_state(initial, s.history.generation()).unwrap();
    assert_eq!(s.selected(), selected);
    s.undo_to_state(last, s.history.generation()).unwrap();
    assert_eq!(s.project, tip);
    assert_eq!(s.selected(), tip_selection);
}

#[test]
fn grouped_entries_remember_deleted_and_renamed_documents() {
    let mut s = Session::new(Project::demo());
    let n = s.new_note("", Some("Lab notes"), "").unwrap();
    let note = s.project.notes[n].doc.id;
    let graph = s.project.graphs[0].doc.id;
    s.group("Revise experiment", |s| {
        s.delete_note(n)?;
        s.edit_graph("Rename graph", |g, _| {
            g.name = "Spectra".into();
            Ok(String::new())
        })
    })
    .unwrap();
    let entry = s.history.entries().last().unwrap().clone();
    assert_eq!(entry.label, "Revise experiment");
    let docs: Vec<_> = entry
        .documents
        .iter()
        .map(|d| (d.id, d.name.as_str()))
        .collect();
    assert_eq!(docs, [(graph, "Spectra"), (note, "Lab notes")]);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.history.entries().last(), Some(&entry));
}

#[test]
fn cursor_move_evicts_the_oldest_past_before_any_redo() {
    let mut p = Project::empty();
    p.notes.push(novaplot_session::Note {
        name: "Run log".into(),
        text: "x".repeat(200_000),
        ..Default::default()
    });
    let mut s = Session::new(p);
    s.transact("Remove note", None, |s| {
        s.project.notes.clear();
        Ok(())
    })
    .unwrap();
    let mut states = vec![(s.history.state_id(), s.project.clone())];
    for i in 1..=4 {
        s.transact("Rename", None, |s| {
            s.project.name = format!("Experiment {i}");
            Ok(())
        })
        .unwrap();
        states.push((s.history.state_id(), s.project.clone()));
    }
    s.history.set_memory_limit(100_000);
    s.undo_to_state(states[2].0, s.history.generation())
        .unwrap();
    assert_eq!(
        (
            s.history.undo_len(),
            s.history.redo_len(),
            s.history.trimmed()
        ),
        (2, 2, 1)
    );
    for (id, project) in states.iter().rev().chain(&states) {
        s.undo_to_state(*id, s.history.generation()).unwrap();
        assert_eq!(s.history.state_id(), *id);
        assert_eq!(s.project, *project);
        assert_eq!(
            s.history.retained_bytes(),
            s.history.memory_estimate(&s.project)
        );
    }
}

#[test]
fn cursor_move_trims_past_then_future_and_keeps_the_oversize_redo() {
    let mut s = Session::new(Project::empty());
    s.transact("Name project", None, |s| {
        s.project.name = "Experiment".into();
        Ok(())
    })
    .unwrap();
    let small = s.project.clone();
    let target = s.history.state_id();
    s.transact("Add notes", None, |s| {
        s.project.notes.push(novaplot_session::Note {
            name: "Run log".into(),
            text: "x".repeat(200_000),
            ..Default::default()
        });
        Ok(())
    })
    .unwrap();
    let big = s.project.clone();
    let big_id = s.history.state_id();
    s.history.set_memory_limit(100_000);
    for i in 1..4 {
        s.transact("Rename", None, |s| {
            s.project.name = format!("Experiment {i}");
            Ok(())
        })
        .unwrap();
    }
    assert_eq!(
        s.history.trimmed(),
        0,
        "the live note is free across all renames"
    );
    s.undo_to_state(target, s.history.generation()).unwrap();
    assert_eq!(s.project, small);
    assert_eq!(
        (
            s.history.undo_len(),
            s.history.redo_len(),
            s.history.trimmed()
        ),
        (0, 1, 4)
    );
    assert_eq!(
        (s.history.oldest_state_id(), s.history.newest_state_id()),
        (target, big_id)
    );
    assert_eq!(s.history.over_budget_step().unwrap().label, "Add notes");
    assert!(s.history.retained_bytes() >= 200_000);
    s.execute("edit.redo").unwrap();
    assert_eq!(s.project, big);
    assert!(s.history.over_budget_step().is_none());
    assert!(s.history.retained_bytes() < 100_000);
}

#[test]
fn merged_edit_reconciles_against_its_latest_root() {
    let mut s = Session::new(Project::demo());
    s.project.workbooks[0].columns[0] = novaplot_data::Column::from_f64(vec![0.; 50_000]);
    s.history.set_memory_limit(100_000);
    s.transact("First", None, |s| {
        s.project.name = "First".into();
        Ok(())
    })
    .unwrap();
    let before = s.project.clone();
    s.transact("Replace", Some("sample"), |s| {
        s.project.name = "Second".into();
        Ok(())
    })
    .unwrap();
    assert_eq!(s.history.undo_len(), 2);
    s.transact("Replace", Some("sample"), |s| {
        s.project.workbooks[0].columns[0] = novaplot_data::Column::from_f64(vec![1.]);
        Ok(())
    })
    .unwrap();
    assert_eq!((s.history.undo_len(), s.history.trimmed()), (1, 1));
    assert_eq!(s.history.over_budget_step().unwrap().label, "Replace");
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project, before);
}

#[test]
fn trimming_refuses_old_observations_and_preserves_every_retained_state() {
    let mut s = Session::new(Project::demo());
    s.history.set_memory_limit(1);
    let start = s.history.state_id();
    let mut states = vec![(start, s.project.clone())];
    for i in 1..=4 {
        s.set_cells(
            0,
            &[novaplot_session::CellEdit {
                column: 0,
                row: i,
                text: format!("-{i}"),
            }],
        )
        .unwrap();
        assert!(s.history.memory_estimate(&s.project) > 1);
        states.push((s.history.state_id(), s.project.clone()));
    }
    let generation = s.history.generation();
    let trimmed = s.history.trimmed();
    assert!(trimmed > 0);
    assert!(s.undo_to_state(start, generation).is_err());
    assert!(s.undo_to_state(s.history.oldest_state_id(), 0).is_err());
    assert_eq!(s.history.generation(), generation);
    let retained = &states[trimmed..];
    for (id, expected) in retained.iter().rev().chain(retained) {
        s.undo_to_state(*id, s.history.generation()).unwrap();
        assert_eq!(s.history.state_id(), *id);
        assert_eq!(
            manifest_json(&s.project).unwrap(),
            manifest_json(expected).unwrap()
        );
        assert_eq!(s.project.workbooks, expected.workbooks);
    }
}

#[test]
fn saved_session_keeps_history_and_reopening_starts_a_new_one() {
    let path = std::env::temp_dir().join(format!(
        "novaplot-undo-audit-{}.novaplot",
        std::process::id()
    ));
    let mut s = Session::new(Project::demo());
    s.execute("column.add").unwrap();
    s.save(Some(&path)).unwrap();
    let saved = manifest_json(&s.project).unwrap();
    s.execute("edit.undo").unwrap();
    assert_eq!(s.history.redo_len(), 1);
    assert!(s.is_modified());
    s.execute("edit.redo").unwrap();
    assert!(!s.is_modified());
    assert_eq!(manifest_json(&s.project).unwrap(), saved);
    s.execute("edit.undo").unwrap();
    s.execute("graph.add_text").unwrap();
    assert!(s.is_modified());
    assert_eq!(s.history.redo_len(), 0);
    s.open(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(manifest_json(&s.project).unwrap(), saved);
    assert_eq!((s.history.undo_len(), s.history.redo_len()), (0, 0));
    assert_undoable(&mut s, "column.add", |s| {
        s.execute("column.add").unwrap();
    });
}

#[test]
fn save_as_closes_a_merge_and_keeps_the_written_state_reachable() {
    let dir = std::env::temp_dir().join(format!("novaplot-save-merge-{}", std::process::id()));
    let mut s = Session::new(Project::demo());
    s.save(Some(&dir.join("Original"))).unwrap();
    s.set_column_width(0, 0, Some(120.)).unwrap();
    s.save(Some(&dir.join("Resized"))).unwrap();
    let saved = s.history.state_id();
    let path = dir.join("Resized.novaplot");
    let written = novaplot_session::file::load(&path).unwrap();
    s.set_column_width(0, 0, Some(180.)).unwrap();
    assert_eq!(s.history.undo_len(), 2);
    assert!(s.is_modified());
    // Fail before file replacement. The previous save point and its file remain usable.
    std::fs::create_dir(path.with_extension("novaplot.tmp")).unwrap();
    assert!(s.save(None).is_err());
    assert!(s.is_modified());
    assert_eq!(novaplot_session::file::load(&path).unwrap(), written);
    s.undo_to_state(saved, s.history.generation()).unwrap();
    assert!(!s.is_modified());
    assert_eq!(s.project, written);
    s.undo_to(0).unwrap();
    assert_eq!(s.project.name, "Resized");
    assert_eq!(s.file.as_deref(), Some(path.as_path()));
    assert!(s.is_modified());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn trimmed_saved_state_does_not_make_the_oldest_retained_state_clean() {
    let mut s = Session::new(Project::demo());
    let saved = s.history.state_id();
    s.history.set_memory_limit(0);
    for i in 1..=4 {
        s.transact("Replace sample", None, |s| {
            s.project.workbooks[0].columns[0] = novaplot_data::Column::from_f64(vec![f64::from(i)]);
            Ok(())
        })
        .unwrap();
    }
    assert!(s.history.trimmed() > 0);
    assert!(s.undo_to_state(saved, s.history.generation()).is_err());
    s.undo_to(0).unwrap();
    assert!(s.is_modified());
}

#[test]
fn selection_follows_the_surviving_graph_across_an_index_change() {
    let mut s = Session::new(Project::demo());
    s.add_graph(s.project.graphs[0].clone());
    let path = ObjectPath::parse("layer:0/plot:0");
    s.select(1, path.clone()).unwrap();
    let selected_id = s.project.graphs[1].doc.id;
    s.delete_graph(0).unwrap();
    s.select(0, path.clone()).unwrap();
    s.undo_to(1).unwrap();
    assert_eq!(s.active_graph, Some(1));
    assert_eq!(s.project.graphs[1].doc.id, selected_id);
    assert_eq!(s.selection, path);
    s.execute("edit.redo").unwrap();
    assert_eq!((s.active_graph, s.selection), (Some(0), path));
}
