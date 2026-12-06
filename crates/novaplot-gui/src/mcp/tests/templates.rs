//! `templates`: save the project as a template, list the templates, start a new project
//! from one.

use super::*;

/// A headless host whose templates live in its own data folder.
struct WithTemplates(Session, PathBuf);

impl Host for WithTemplates {
    fn session(&mut self) -> &mut Session {
        &mut self.0
    }
    fn templates_dir(&self) -> Option<PathBuf> {
        Some(self.1.clone())
    }
}

/// Save writes the project into the templates folder under the given name (the project keeps
/// its own file); list shows it; new refuses unsaved changes, and with discard_changes gives
/// an untitled project with the template's documents.
#[test]
fn save_list_and_start_from_a_template() {
    let data = temp_folder("templates");
    let mut h = WithTemplates(Session::new(Project::demo()), data.clone());
    let graphs = h.0.project.graphs.len();

    let (e, list) = tool(&mut h, "templates", json!({ "action": "list" }));
    assert!(!e, "{list}");
    assert_eq!(serde_json::from_str::<Json>(&list).unwrap(), json!([]));

    let (e, msg) = tool(
        &mut h,
        "templates",
        json!({ "action": "save", "name": "Spectra" }),
    );
    assert!(!e && msg.contains("Saved the template Spectra"), "{msg}");
    let file = crate::start_view::templates_dir(&data).join("Spectra.novaplot");
    assert!(file.exists());
    assert_eq!(h.0.file, None, "the project keeps its own file");

    let (e, list) = tool(&mut h, "templates", json!({ "action": "list" }));
    assert!(!e, "{list}");
    let list: Json = serde_json::from_str(&list).unwrap();
    assert_eq!(list[0]["name"], "Spectra");
    assert_eq!(list[0]["path"], file.display().to_string());
    assert!(list[0]["modified"].as_u64().is_some(), "{list}");

    // Change the project: new refuses, the project stays.
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "Unsaved", "columns": [{ "name": "A", "values": [1, 2] }] }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "templates",
        json!({ "action": "new", "name": "Spectra" }),
    );
    assert!(e && msg.contains("unsaved changes"), "{msg}");
    assert!(h.0.project.workbooks.iter().any(|w| w.name == "Unsaved"));

    let (e, msg) = tool(
        &mut h,
        "templates",
        json!({ "action": "new", "name": "Nope" }),
    );
    assert!(
        e && msg.contains("There is no template 'Nope'") && msg.contains("Spectra"),
        "{msg}"
    );

    let (e, msg) = tool(
        &mut h,
        "templates",
        json!({ "action": "new", "name": "Spectra", "discard_changes": true }),
    );
    assert!(!e && msg.contains("from the template"), "{msg}");
    assert_eq!(h.0.file, None, "untitled");
    assert!(h.0.is_modified());
    assert_eq!(h.0.project.graphs.len(), graphs);
    assert!(h.0.project.workbooks.iter().all(|w| w.name != "Unsaved"));
    assert!(h.0.history.undo_label().is_none(), "no undo history");
    assert!(file.exists(), "the template stays");
    let _ = std::fs::remove_dir_all(&data);
}

/// Without a project name and without 'name', the template is called "Template"; an unknown
/// action and an atomic batch are refused.
#[test]
fn template_names_and_refusals() {
    let data = temp_folder("templates-names");
    let mut project = Project::empty();
    project.name = "  ".into();
    let mut h = WithTemplates(Session::new(project), data.clone());
    let (e, msg) = tool(&mut h, "templates", json!({ "action": "save" }));
    assert!(!e, "{msg}");
    assert!(
        crate::start_view::templates_dir(&data)
            .join("Template.novaplot")
            .exists()
    );
    let (e, msg) = tool(&mut h, "templates", json!({ "action": "copy" }));
    assert!(e && msg.contains("use list, save or new"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "run_batch",
        json!({ "atomic": true, "steps": [{ "tool": "templates", "arguments": { "action": "list" } }] }),
    );
    assert!(e && msg.contains("templates cannot be undone"), "{msg}");
    let _ = std::fs::remove_dir_all(&data);
}
