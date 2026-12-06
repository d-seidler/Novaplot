//! `export_graph` with `return_image`: the graph comes back as image content, without a file.

use super::*;

/// `tools/call` of export_graph with `args`; the whole result object.
fn export(h: &mut Headless, args: Json) -> Json {
    call(
        h,
        "tools/call",
        json!({ "name": "export_graph", "arguments": args }),
    )["result"]
        .clone()
}

#[test]
fn graph_comes_back_as_png_without_a_file() {
    let mut h = Headless(Session::new(Project::demo()));
    let r = export(&mut h, json!({ "graph": 0, "return_image": true }));
    assert_eq!(r["isError"], false, "{r}");
    let content = r["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "text");
    assert!(
        content[0]["text"].as_str().unwrap().contains("96 dpi"),
        "{r}"
    );
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["mimeType"], "image/png");
    let b64 = content[1]["data"].as_str().unwrap();
    // A PNG starts with \x89PNG, base64 "iVBORw0KGgo".
    assert!(b64.starts_with("iVBORw0KGgo"), "{}", &b64[..16]);

    // Smaller with a smaller dpi; a path is still written.
    let dir = std::env::temp_dir().join(format!("novaplot-mcp-image-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("g.svg");
    let small = export(
        &mut h,
        json!({ "graph": 0, "return_image": true, "dpi": 30, "path": path.to_str().unwrap() }),
    );
    assert_eq!(small["isError"], false, "{small}");
    assert!(small["content"][1]["data"].as_str().unwrap().len() < b64.len());
    assert!(path.exists());
    let _ = std::fs::remove_dir_all(&dir);

    // An empty path (older cached schemas require one) writes nothing.
    let r = export(
        &mut h,
        json!({ "graph": 0, "return_image": true, "path": "" }),
    );
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["content"][1]["type"], "image");

    // Without return_image a path is still required; absurd sizes are refused.
    let r = export(&mut h, json!({ "graph": 0 }));
    assert_eq!(r["isError"], true);
    let r = export(
        &mut h,
        json!({ "graph": 0, "return_image": true, "dpi": 20000 }),
    );
    assert_eq!(r["isError"], true);
    assert!(
        r["content"][0]["text"].as_str().unwrap().contains("pixels"),
        "{r}"
    );
}
