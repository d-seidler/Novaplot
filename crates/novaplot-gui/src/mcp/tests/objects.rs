//! Tools for the parts of a graph: lengths with units in `set_properties` (QOL-89).

use super::*;

/// `set_properties` takes a length as text with its unit; numbers stay points.
#[test]
fn set_properties_takes_lengths_with_units() {
    let mut h = Headless(Session::new(Project::demo()));
    let width = |h: &Headless| match ObjectPath::parse("layer:0/plot:0/line")
        .get(&h.0.project.graphs[0], "width")
    {
        Ok(Value::Float(w)) => w,
        v => panic!("{v:?}"),
    };
    for (value, pt) in [
        (json!("2 mm"), 2.0 * 72.0 / 25.4),
        (json!("0.1in"), 7.2),
        (json!("1 pc"), 12.0),
        (json!("3"), 3.0),
        (json!(1.5), 1.5),
    ] {
        let (e, msg) = tool(
            &mut h,
            "set_properties",
            json!({ "graph": 0, "changes": [
                { "path": "layer:0/plot:0/line", "key": "width", "value": value } ]}),
        );
        assert!(!e, "{msg}");
        assert!((width(&h) - pt).abs() < 1e-9, "{value}: {}", width(&h));
    }
    let (e, msg) = tool(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [
            { "path": "layer:0/plot:0/line", "key": "width", "value": "2 km" } ]}),
    );
    assert!(e && msg.contains("not a length"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [
            { "path": "layer:0/plot:0/line", "key": "width", "value": "5 cm" } ]}),
    );
    assert!(
        e && msg.contains("outside"),
        "range is checked in points: {msg}"
    );
}
