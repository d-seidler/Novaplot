//! Import, export, project files, folder limits, examples and issue reports through MCP.

use super::*;

/// list_examples lists the guide's examples; open_example adds the workbook and graphs as
/// one undo step and refuses unknown ids without changing anything.
#[test]
fn examples_list_and_open() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, list) = tool(&mut h, "list_examples", json!({}));
    assert!(!e, "{list}");
    let list: Json = serde_json::from_str(&list).unwrap();
    let fit = list
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == "nonlinear-fit")
        .expect("nonlinear-fit listed");
    assert_eq!(fit["chapter"], "Fitting");
    assert_eq!(fit["in_menu"], "analysis.fit");
    let (books, graphs) = (h.0.project.workbooks.len(), h.0.project.graphs.len());
    let undo = h.0.history.undo_len();
    let (e, msg) = tool(&mut h, "open_example", json!({ "id": "nope" }));
    assert!(e && msg.contains("nope"), "{msg}");
    assert_eq!(h.0.project.workbooks.len(), books);
    let (e, msg) = tool(&mut h, "open_example", json!({ "id": "nonlinear-fit" }));
    assert!(!e, "{msg}");
    assert!(h.0.project.workbooks.len() > books);
    assert!(h.0.project.graphs.len() > graphs);
    assert_eq!(h.0.history.undo_len(), undo + 1);
}

/// All worked workflows are listed and open through the headless example tool.
#[test]
fn workflow_examples_are_available_to_ai_clients() {
    let mut h = Headless(Session::new(Project::empty()));
    let (error, list) = tool(&mut h, "list_examples", json!({}));
    assert!(!error, "{list}");
    let list: Json = serde_json::from_str(&list).unwrap();
    for (id, command) in [
        ("fit-workbench", "analysis.fit_workbench"),
        ("analysis-pane", "analysis.smooth"),
        ("results-panel", "view.results_panel"),
        ("row-filters", "worksheet.filter"),
        ("graph-styles", "format.apply_style"),
    ] {
        assert!(
            list.as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == id && e["in_menu"] == command)
        );
        let (error, message) = tool(&mut h, "open_example", json!({"id": id}));
        assert!(!error, "{message}");
        assert!(!h.0.project.workbooks.is_empty());
        assert_eq!(h.0.history.undo_len(), 1);
        h.0.execute("edit.undo").unwrap();
        assert!(h.0.project.workbooks.is_empty());
        assert!(h.0.project.graphs.is_empty());
    }
}

/// list_reports, read_report (with screenshot and extracted project) and
/// set_report_status work headless, also under folder limits that leave the reports folder
/// out; open_project may open a project read_report extracted.
#[test]
fn ai_can_list_read_and_close_reports() {
    let dir = std::env::temp_dir().join(format!("novaplot-mcp-reports-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut source = Session::new(Project::demo());
    source.project.name = "Reported".into();
    let mut input = reports::ReportInput {
        kind: reports::ReportKind::Bug,
        title: "Legend & axis #1".into(),
        description: "It overlaps.".into(),
        include_project: true,
        include_history: true,
        screenshot: Some(vec![0x89, b'P', b'N', b'G']),
        ..Default::default()
    };
    let t0 = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_794_389_405);
    let bug = reports::create(&dir, &input, &source, t0).unwrap();
    input.kind = reports::ReportKind::Feature;
    input.title = "More colours".into();
    input.include_project = false;
    input.screenshot = None;
    let later = t0 + std::time::Duration::from_secs(60);
    let feature = reports::create(&dir, &input, &source, later).unwrap();

    let other = dir.join("work");
    std::fs::create_dir_all(&other).unwrap();
    let fa = FileAccess::new(vec![other.clone()], vec![other]).unwrap();
    let mut h = WithReports(Session::new(Project::demo()), dir.clone(), Some(fa));

    let (e, text) = tool(&mut h, "list_reports", json!({}));
    assert!(!e, "{text}");
    let list: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(list[0]["id"], feature.id.as_str());
    assert_eq!(list[1]["id"], bug.id.as_str());
    assert_eq!(list[1]["kind"], "bug");
    assert_eq!(list[1]["status"], "open");
    assert_eq!(list[1]["has_screenshot"], true);
    assert_eq!(list[1]["has_project"], true);
    assert_eq!(list[0]["has_project"], false);

    // With the screenshot as image content.
    let r = call(
        &mut h,
        "tools/call",
        json!({ "name": "read_report", "arguments": { "id": bug.id, "screenshot": true } }),
    );
    let content = &r["result"]["content"];
    assert_eq!(r["result"]["isError"], false, "{r}");
    let report: Json = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["title"], "Legend & axis #1");
    assert_eq!(report["description"], "It overlaps.");
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["data"], base64(&[0x89, b'P', b'N', b'G']));
    let project = report["project_file"].as_str().unwrap().to_owned();
    // Without: text only.
    let r = call(
        &mut h,
        "tools/call",
        json!({ "name": "read_report", "arguments": { "id": feature.id } }),
    );
    assert_eq!(r["result"]["content"].as_array().unwrap().len(), 1);
    let (_, text) = tool(&mut h, "read_report", json!({ "id": feature.id }));
    assert!(text.contains("\"project_file\": null"), "{text}");

    // The extracted project opens despite the folder limits; other files do not.
    let (e, msg) = tool(&mut h, "open_project", json!({ "path": project }));
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.name, "Reported");
    let outside = std::env::temp_dir().join("novaplot-not-allowed.novaplot");
    let (e, _) = tool(&mut h, "open_project", json!({ "path": outside }));
    assert!(e);

    let (e, msg) = tool(
        &mut h,
        "set_report_status",
        json!({ "id": bug.id, "status": "done" }),
    );
    assert!(!e, "{msg}");
    let (_, text) = tool(&mut h, "list_reports", json!({ "status": "open" }));
    let open: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(open.as_array().unwrap().len(), 1);
    assert_eq!(open[0]["id"], feature.id.as_str());
    let (_, text) = tool(&mut h, "list_reports", json!({ "status": "done" }));
    assert!(text.contains(&bug.id));

    for (name, args) in [
        ("read_report", json!({ "id": "../x" })),
        ("read_report", json!({})),
        (
            "set_report_status",
            json!({ "id": bug.id, "status": "closed" }),
        ),
        (
            "set_report_status",
            json!({ "id": "nope", "status": "done" }),
        ),
        ("list_reports", json!({ "status": 3 })),
    ] {
        let (e, msg) = tool(&mut h, name, args.clone());
        assert!(e, "{name} {args}: {msg}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ai_can_save_and_open_projects() {
    let dir = std::env::temp_dir().join(format!("novaplot-mcp-file-{}", std::process::id()));
    let path = dir.join("ai.novaplot");
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(&mut h, "save_project", json!({}));
    assert!(e && msg.contains("file name"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "save_project",
        json!({ "path": dir.join("ai").to_str().unwrap() }),
    );
    assert!(!e && msg.contains("ai.novaplot"), "{msg}");
    tool(
        &mut h,
        "set_column_formula",
        json!({ "workbook": 0, "formula": "B * 2" }),
    );
    let (e, msg) = tool(
        &mut h,
        "open_project",
        json!({ "path": path.to_str().unwrap() }),
    );
    assert!(e && msg.contains("unsaved changes"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "open_project",
        json!({ "path": path.to_str().unwrap(), "discard_changes": true }),
    );
    assert!(!e, "{msg}");
    assert_eq!(
        h.0.project.workbooks[0].columns.len(),
        4,
        "the unsaved column is gone"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn legacy_project_opens_and_saves_without_overwriting_either_file() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("study.uniplot");
    let new = old.with_extension("novaplot");
    let original = include_bytes!("../../../../novaplot-session/tests/data/project/v1.novaplot");
    std::fs::write(&old, original).unwrap();
    let mut h = Headless(Session::new(Project::empty()));
    let (error, msg) = tool(&mut h, "open_project", json!({"path": old}));
    assert!(!error, "{msg}");
    std::fs::write(&new, b"existing").unwrap();
    let (error, msg) = tool(&mut h, "save_project", json!({}));
    assert!(error && msg.contains("already exists"), "{msg}");
    assert_eq!(std::fs::read(&new).unwrap(), b"existing");
    assert_eq!(h.0.file.as_ref(), Some(&old));
    std::fs::remove_file(&new).unwrap();
    let (error, msg) = tool(&mut h, "save_project", json!({}));
    assert!(!error && msg.contains("original"), "{msg}");
    assert_eq!(h.0.file.as_ref(), Some(&new));
    assert_eq!(std::fs::read(&old).unwrap(), original);
    assert_eq!(novaplot_session::file::load(&new).unwrap(), h.0.project);
}

/// File tools need absolute paths (a relative one would land in whatever directory the
/// server runs in) and do not overwrite existing files unless asked to.
#[test]
fn file_tools_refuse_relative_paths_and_silent_overwrites() {
    let dir = std::env::temp_dir().join(format!("novaplot-mcp-ow-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = Headless(Session::new(Project::demo()));
    for (t, args) in [
        ("export_graph", json!({ "graph": 0, "path": "plot.svg" })),
        ("save_project", json!({ "path": "p.novaplot" })),
        ("open_project", json!({ "path": "p.novaplot" })),
        ("import_file", json!({ "path": "d.csv" })),
        ("preview_import", json!({ "path": "d.csv" })),
    ] {
        let (e, msg) = tool(&mut h, t, args);
        assert!(e && msg.contains("absolute"), "{t}: {msg}");
    }
    let svg = dir.join("g.svg");
    std::fs::write(&svg, "keep").unwrap();
    let args = json!({ "graph": 0, "path": svg.to_str().unwrap() });
    let (e, msg) = tool(&mut h, "export_graph", args.clone());
    assert!(e && msg.contains("overwrite"), "{msg}");
    assert_eq!(std::fs::read_to_string(&svg).unwrap(), "keep");
    let mut ow = args;
    ow["overwrite"] = json!(true);
    let (e, msg) = tool(&mut h, "export_graph", ow);
    assert!(!e, "{msg}");
    assert_ne!(std::fs::read_to_string(&svg).unwrap(), "keep");

    let other = dir.join("other.novaplot");
    std::fs::write(&other, "keep").unwrap();
    let (e, msg) = tool(
        &mut h,
        "save_project",
        json!({ "path": dir.join("other").to_str().unwrap() }),
    );
    assert!(e && msg.contains("overwrite"), "{msg}");
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "keep");
    // Saving again to the project's own file needs no permission.
    let own = dir.join("own.novaplot");
    let (e, msg) = tool(
        &mut h,
        "save_project",
        json!({ "path": own.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "save_project",
        json!({ "path": own.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(&mut h, "save_project", json!({}));
    assert!(!e, "{msg}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn folder_limits_follow_links_and_refuse_dot_dot() {
    let dir = temp_folder("roots");
    let (root, outside) = (dir.join("root"), dir.join("outside"));
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(root.join("in.csv"), "1").unwrap();
    std::fs::write(outside.join("secret.csv"), "1").unwrap();
    let fa = FileAccess::new(vec![root.clone()], vec![root.clone()]).unwrap();
    let ok = |p: PathBuf, a| fa.check(&p, a).map_err(|e| format!("{}: {e}", p.display()));
    // Inside, existing or new (also in new subfolders), and '..' that stays inside.
    ok(root.join("in.csv"), Access::Read).unwrap();
    ok(root.join("new.svg"), Access::Write).unwrap();
    ok(root.join("a/b/new.svg"), Access::Write).unwrap();
    ok(root.join("sub/../in.csv"), Access::Read).unwrap();
    ok(root.join("sub/../new.svg"), Access::Write).unwrap();
    // Outside, by name or by '..'.
    for p in [
        outside.join("secret.csv"),
        root.join("../outside/secret.csv"),
        root.join("../outside/new.svg"),
        root.join("nope/../../outside/new.svg"),
        // Unix cannot open a path through a folder that does not exist; Windows removes
        // "nope/.." before resolving and opens root/in.csv, which is inside (checked below).
        #[cfg(unix)]
        root.join("nope/../in.csv"),
    ] {
        let e = ok(p.clone(), Access::Write).unwrap_err();
        assert!(
            e.contains("Refused") && e.contains("Nothing was changed"),
            "{e}"
        );
    }
    #[cfg(windows)]
    ok(root.join("nope/../in.csv"), Access::Read).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&outside, root.join("link")).unwrap();
        symlink(outside.join("missing.svg"), root.join("dangling.svg")).unwrap();
        for p in [
            root.join("link/secret.csv"),
            root.join("link/new.svg"),
            root.join("dangling.svg"),
        ] {
            let e = ok(p.clone(), Access::Write).unwrap_err();
            assert!(e.contains("Refused"), "{e}");
        }
        // A link inside the root leading to another place inside is fine.
        symlink(root.join("sub"), root.join("sublink")).unwrap();
        ok(root.join("sublink/new.svg"), Access::Write).unwrap();
    }
    // A kind of access without any root is refused altogether.
    let read_only = FileAccess::new(vec![root.clone()], vec![]).unwrap();
    let e = read_only
        .check(&root.join("new.svg"), Access::Write)
        .unwrap_err();
    assert!(e.contains("--write-root"), "{e}");
    read_only.check(&root.join("in.csv"), Access::Read).unwrap();
    assert!(FileAccess::new(vec![dir.join("missing")], vec![]).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// preview_import shows what import_file creates with the same options, and reports what
/// auto-detection chose; bad options are refused by both without importing anything.
#[test]
fn import_options_and_preview() {
    let dir = temp_folder("import-options");
    let f = dir.join("m.txt");
    std::fs::write(&f, "junk\n% rate: 5\nTime;U\ns;V\n0,5;1\n1,5;0002\n").unwrap();
    let path = f.to_str().unwrap();
    let mut h = Headless(Session::new(Project::empty()));
    let opts = json!({ "path": path, "skip_lines": 1, "comment": "%", "header_rows": 2,
                           "delimiter": "semicolon", "decimal": "comma", "encoding": "utf-8",
                           "column_types": ["auto", "text"] });
    let (e, msg) = tool(&mut h, "preview_import", opts.clone());
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(
        r["detected"],
        json!({ "delimiter": "semicolon", "decimal": "comma", "header_rows": 2,
                    "encoding": "utf-8", "column_types": ["number", "text"] })
    );
    assert_eq!(r["rows"], json!([[0.5, "1"], [1.5, "0002"]]));
    assert_eq!(r["columns"][1]["long_name"], "U");
    assert_eq!(r["columns"][1]["units"], "V");
    assert_eq!(r["metadata"], json!([{ "key": "rate", "value": "5" }]));
    assert_eq!(r["complete"], json!(true));
    assert!(
        h.0.project.workbooks.is_empty(),
        "a preview changes nothing"
    );

    // Auto-detection says what it chose.
    let (e, msg) = tool(
        &mut h,
        "preview_import",
        json!({ "path": path, "skip_lines": 1, "max_rows": 1 }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["detected"]["delimiter"], "semicolon");
    assert_eq!(r["detected"]["decimal"], "comma");
    assert_eq!(r["detected"]["header_rows"], 2);
    assert_eq!(r["rows"], json!([[0.5, 1.0]]));

    let (e, msg) = tool(&mut h, "import_file", opts.clone());
    assert!(!e, "{msg}");
    let wb = &h.0.project.workbooks[0];
    assert_eq!(wb.columns[1].meta.units, "V");
    assert_eq!(
        wb.columns[1].get(1).unwrap(),
        novaplot_data::Value::text("0002")
    );

    for (key, v, why) in [
        ("delimiter", json!("ab"), "delimiter"),
        ("delimiter", json!(1), "delimiter"),
        ("decimal", json!("x"), "decimal"),
        ("encoding", json!("koi8"), "encoding"),
        ("column_types", json!(["blob"]), "column_types"),
        ("column_types", json!("text"), "column_types"),
        ("header_rows", json!(-1), "header_rows"),
        ("header_rows", json!(1000), "header_rows"),
        ("skip_lines", json!("2"), "skip_lines"),
        ("comment", json!(5), "comment"),
        ("max_rows", json!(0), "max_rows"),
        ("max_rows", json!(5000), "max_rows"),
    ] {
        for t in ["preview_import", "import_file"] {
            if key == "max_rows" && t == "import_file" {
                continue;
            }
            let mut args = opts.clone();
            args[key] = v.clone();
            let (e, msg) = tool(&mut h, t, args);
            assert!(e && msg.contains(why), "{t} {key}={v}: {msg}");
        }
    }
    assert_eq!(h.0.project.workbooks.len(), 1);
    let xlsx = dir.join("x.xlsx");
    let (e, msg) = tool(
        &mut h,
        "preview_import",
        json!({ "path": xlsx.to_str().unwrap() }),
    );
    assert!(e && msg.contains("text files"), "{msg}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn export_tools_write_vector_formats_batches_office_and_data() {
    let dir = temp_folder("export-tools");
    let mut p = Project::demo();
    let mut g = p.graphs[0].clone();
    g.name = "Second".into();
    p.graphs.push(g);
    let mut h = Headless(Session::new(p));
    let at = |f: &str| dir.join(f).to_str().unwrap().to_owned();

    // EPS at 8 cm, EMF at page size.
    let (e, msg) = tool(
        &mut h,
        "export_graph",
        json!({ "graph": 0, "path": at("g.eps"), "width_cm": 8.0 }),
    );
    assert!(!e && msg.contains("8.0 ×"), "{msg}");
    assert!(
        std::fs::read(dir.join("g.eps"))
            .unwrap()
            .starts_with(b"%!PS-Adobe")
    );
    let (e, msg) = tool(
        &mut h,
        "export_graph",
        json!({ "graph": 0, "path": at("g.emf") }),
    );
    assert!(!e, "{msg}");

    // Batch: one file per graph, refused when a target exists.
    let out = dir.join("batch");
    let args = json!({ "path": out.to_str().unwrap(), "format": "svg", "pattern": "{n}-{graph}" });
    let (e, msg) = tool(&mut h, "export_all_graphs", args.clone());
    assert!(
        !e && msg.contains("1-Graph1.svg") && msg.contains("2-Second.svg"),
        "{msg}"
    );
    let (e, msg) = tool(&mut h, "export_all_graphs", args.clone());
    assert!(e && msg.contains("overwrite"), "{msg}");
    // Rendering and publication leave exactly the requested files for the client.
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 2);
    assert!(
        std::fs::read_to_string(out.join("2-Second.svg"))
            .unwrap()
            .contains("<svg")
    );
    let mut one = args;
    one["graphs"] = json!(["Second"]);
    one["format"] = json!("emf");
    let (e, msg) = tool(&mut h, "export_all_graphs", one);
    assert!(!e && msg.contains("1-Second.emf"), "{msg}");

    // Office files.
    let (e, msg) = tool(&mut h, "send_to_office", json!({ "path": at("g.pptx") }));
    assert!(!e && msg.contains("2 graph(s)"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "send_to_office",
        json!({ "path": at("g.docx"), "graphs": [1] }),
    );
    assert!(!e && msg.contains("1 graph(s)"), "{msg}");

    // Data: format from the extension, JSON layout as argument.
    for f in ["d.csv", "d.parquet", "d.feather", "d.ndjson", "d.xlsx"] {
        let (e, msg) = tool(
            &mut h,
            "export_sheet",
            json!({ "workbook": 0, "path": at(f) }),
        );
        assert!(!e, "{f}: {msg}");
        assert!(!novaplot_io::import_all(&dir.join(f)).unwrap().is_empty());
    }
    let (e, msg) = tool(
        &mut h,
        "export_sheet",
        json!({ "workbook": 0, "path": at("c.json"), "layout": "columns" }),
    );
    assert!(!e && msg.contains("columns"), "{msg}");
    assert!(
        std::fs::read_to_string(dir.join("c.json"))
            .unwrap()
            .starts_with('{')
    );

    // Bad arguments give messages, no files.
    for (t, args, why) in [
        (
            "export_graph",
            json!({ "graph": 0, "path": at("x.gif") }),
            ".eps",
        ),
        (
            "export_graph",
            json!({ "graph": 0, "path": at("x.pdf"), "width_cm": -1 }),
            "width",
        ),
        (
            "export_graph",
            json!({ "graph": 0, "path": at("x.pdf"), "width_cm": 5, "width_in": 2 }),
            "not both",
        ),
        (
            "export_graph",
            json!({ "graph": 0, "path": at("x.pdf"), "width_in": "wide" }),
            "number",
        ),
        (
            "export_all_graphs",
            json!({ "path": at("b2"), "format": "gif" }),
            "Unknown format",
        ),
        (
            "export_all_graphs",
            json!({ "path": at("b2"), "format": "pdf", "graphs": [7] }),
            "No graph",
        ),
        (
            "export_all_graphs",
            json!({ "path": at("b2"), "format": "pdf", "graphs": "all" }),
            "array",
        ),
        (
            "export_all_graphs",
            json!({ "path": at("b2"), "format": "png", "dpi": 0 }),
            "DPI",
        ),
        ("send_to_office", json!({ "path": at("x.odp") }), ".pptx"),
        (
            "export_sheet",
            json!({ "workbook": 0, "path": at("x.doc") }),
            ".csv",
        ),
        (
            "export_sheet",
            json!({ "workbook": 0, "path": at("x.csv"), "layout": "columns" }),
            "only for JSON",
        ),
        (
            "export_sheet",
            json!({ "workbook": 0, "path": at("x.json"), "layout": 3 }),
            "records",
        ),
        (
            "export_sheet",
            json!({ "workbook": 9, "path": at("x.csv") }),
            "workbook",
        ),
    ] {
        let (e, msg) = tool(&mut h, t, args.clone());
        assert!(e && msg.contains(why), "{t} {args}: {msg}");
    }
    for f in ["x.gif", "x.pdf", "b2", "x.odp", "x.doc", "x.csv", "x.json"] {
        assert!(!dir.join(f).exists(), "{f} written");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_tools_respect_folder_limits() {
    let dir = temp_folder("limits");
    let (rd, wr, out) = (dir.join("read"), dir.join("write"), dir.join("out"));
    for d in [&rd, &wr, &out] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(rd.join("d.csv"), "x,y\n1,2\n2,3\n").unwrap();
    std::fs::write(out.join("d.csv"), "x,y\n1,2\n").unwrap();
    let fa = FileAccess::new(vec![rd.clone()], vec![wr.clone()]).unwrap();
    let mut h = Limited(Session::new(Project::demo()), fa);
    let p = |d: &PathBuf, f: &str| d.join(f).to_str().unwrap().to_owned();
    let (e, msg) = tool(&mut h, "import_file", json!({ "path": p(&rd, "d.csv") }));
    assert!(!e, "{msg}");
    let books = h.0.project.workbooks.len();
    let (e, msg) = tool(&mut h, "import_file", json!({ "path": p(&out, "d.csv") }));
    assert!(e && msg.contains("--read-root"), "{msg}");
    assert_eq!(h.0.project.workbooks.len(), books);
    // Reading is not writing, and the other way round.
    let (e, msg) = tool(&mut h, "import_file", json!({ "path": p(&wr, "d.csv") }));
    assert!(e && msg.contains("--read-root"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "export_graph",
        json!({ "graph": 0, "path": p(&wr, "g.svg") }),
    );
    assert!(!e, "{msg}");
    for (t, args) in [
        (
            "export_graph",
            json!({ "graph": 0, "path": p(&rd, "g.svg") }),
        ),
        (
            "export_graph",
            json!({ "graph": 0, "path": p(&wr, "../out/g.svg") }),
        ),
        ("save_project", json!({ "path": p(&out, "p.novaplot") })),
        (
            "open_project",
            json!({ "path": p(&wr, "p.novaplot"), "discard_changes": true }),
        ),
    ] {
        let (e, msg) = tool(&mut h, t, args);
        assert!(e && msg.contains("Refused"), "{t}: {msg}");
    }
    assert!(!rd.join("g.svg").exists() && !out.join("g.svg").exists());
    assert!(!out.join("p.novaplot").exists());
    // Saving without a path writes the project's own file, which must be allowed too.
    h.0.file = Some(out.join("own.novaplot"));
    let (e, msg) = tool(&mut h, "save_project", json!({}));
    assert!(e && msg.contains("--write-root"), "{msg}");
    assert!(!out.join("own.novaplot").exists());
    let (e, msg) = tool(&mut h, "save_project", json!({ "path": p(&wr, "p") }));
    assert!(!e && wr.join("p.novaplot").exists(), "{msg}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Issue #7: the explicit workbook name applies to one file and to several files.
#[test]
fn import_file_accepts_a_workbook_name() {
    let dir = temp_folder("import-name");
    let a = dir.join("a.csv");
    let b = dir.join("b.csv");
    for path in [&a, &b] {
        std::fs::write(path, "x,y\n1,2\n").unwrap();
    }
    for args in [
        json!({ "path": a, "name": "Foo" }),
        json!({ "paths": [a,b], "name": "Foo" }),
        json!({ "paths": [a,b], "folder": "Sample", "layout": "columns", "name": "Foo" }),
    ] {
        let mut h = Headless(Session::new(Project::empty()));
        h.0.execute("file.new").unwrap();
        let (error, message) = tool(&mut h, "import_file", args.clone());
        assert!(!error && message.contains("Foo"), "{message}");
        let book = &h.0.project.workbooks[0];
        assert_eq!(book.name, "Foo");
        assert_eq!(book.doc.folder, args["folder"].as_str().unwrap_or(""));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// QOL-10/QOL-11: import_file takes several files (one workbook, a column block each), a
/// plot type for a new graph and a named import filter saved by the user.
#[test]
fn import_several_files_with_a_filter_into_a_graph() {
    let dir = temp_folder("import-several");
    let a = dir.join("r1.txt");
    let b = dir.join("r2.txt");
    std::fs::write(&a, "x;y\n0;1,5\n1;2,5\n").unwrap();
    std::fs::write(&b, "x;y\n0;3,5\n1;4,5\n").unwrap();
    let mut h = Headless(Session::new(Project::empty()));
    h.0.prefs.set_import_filter(
        "semi",
        json!({ "delimiter": 59, "decimal": "comma", "layout": "columns" }),
    );
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "paths": [a.to_str().unwrap(), b.to_str().unwrap()], "filter": "semi", "plot": "scatter" }),
    );
    assert!(!e, "{msg}");
    let p = &h.0.project;
    assert_eq!(p.workbooks.len(), 1);
    assert_eq!(p.workbooks[0].columns.len(), 4);
    assert_eq!(p.workbooks[0].columns[3].meta.long_name, "r2");
    assert_eq!(
        p.workbooks[0].columns[3].get(0).ok(),
        Some(novaplot_data::Value::F64(3.5))
    );
    assert_eq!(p.graphs[0].layers[0].plots.len(), 2);
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": a.to_str().unwrap(), "filter": "nope" }),
    );
    assert!(e && msg.contains("semi"), "{msg}");
    std::fs::remove_dir_all(&dir).unwrap();
}
