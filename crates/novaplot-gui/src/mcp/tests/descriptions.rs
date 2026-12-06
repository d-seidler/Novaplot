//! Tool descriptions: every parameter is described and every changing tool says whether it is
//! an undo step, so a client can use the tools without guessing.

use super::*;

/// Collects `prefix.name` of every property in `schema` (recursively through object
/// properties and array items) that has no description.
fn undescribed(schema: &Json, prefix: &str, out: &mut Vec<String>) {
    let Some(props) = schema["properties"].as_object() else {
        return;
    };
    for (name, p) in props {
        let at = format!("{prefix}.{name}");
        if p["description"]
            .as_str()
            .is_none_or(|d| d.trim().is_empty())
        {
            out.push(at.clone());
        }
        undescribed(p, &at, out);
        undescribed(&p["items"], &format!("{at}[]"), out);
    }
}

/// Every parameter of every tool, nested ones included, has a description.
#[test]
fn every_parameter_is_described() {
    let mut missing = Vec::new();
    for t in tool_list(true) {
        let name = t["name"].as_str().unwrap();
        undescribed(&t["inputSchema"], name, &mut missing);
    }
    assert!(
        missing.is_empty(),
        "{} parameters without a description:\n{}",
        missing.len(),
        missing.join("\n")
    );
}

/// Every tool that is not read-only says in its description whether (and how) it is an undo
/// step.
#[test]
fn every_changing_tool_states_its_undo_behaviour() {
    let mut missing = Vec::new();
    for t in tool_list(true) {
        if t["annotations"]["readOnlyHint"] == true {
            continue;
        }
        let d = t["description"].as_str().unwrap().to_lowercase();
        if !d.contains("undo") {
            missing.push(t["name"].as_str().unwrap().to_owned());
        }
    }
    assert!(
        missing.is_empty(),
        "Tools whose description does not say whether they are an undo step: {}",
        missing.join(", ")
    );
}
