//! Next-step hints (SI-14): a tool that made a step with hints lists the offered commands.

use super::*;

/// import_file ends with the next steps the window offers; a tool without a step does not,
/// and the preference turns them off.
#[test]
fn import_file_lists_the_next_steps() {
    let dir = temp_folder("next-steps");
    let f = dir.join("run.csv");
    std::fs::write(&f, "t,v\n1,2\n2,4\n3,8\n").unwrap();
    let mut h = Headless(Session::new(Project::default()));
    let (e, msg) = tool(&mut h, "import_file", json!({ "path": f }));
    assert!(!e, "{msg}");
    assert!(
        msg.ends_with("Next: Quick plot (plot.smart), Plot setup… (plot.setup)"),
        "{msg}"
    );
    let (e, msg) = tool(&mut h, "list_commands", json!({}));
    assert!(!e, "{msg}");
    assert!(!msg.contains("Next: "), "{msg}");
    h.0.prefs.edit(|p| p.next_step_hints = false);
    let (e, msg) = tool(&mut h, "import_file", json!({ "path": f }));
    assert!(!e, "{msg}");
    assert!(!msg.contains("Next: "), "{msg}");
    std::fs::remove_dir_all(&dir).ok();
}

/// A JSON answer (fit_plot keeps a fit) lists the next steps as `next`.
#[test]
fn a_kept_fit_lists_its_next_steps_as_json() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": "Graph1", "plot": "layer:0/plot:2", "function": "ExpDec1" }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["next"][0]["command"], "analysis.fit_result_box");
    assert_eq!(r["next"][1]["label"], "Fit all plots of the layer");
    assert!(r["parameters"].is_array(), "{msg}");
}
