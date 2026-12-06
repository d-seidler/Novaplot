//! Format 9 changes only the plot metadata. Its fixture shares the archived sheets and
//! base manifest with format 8 and stores the new colour bar as a readable JSON fragment.
use super::*;

pub(super) fn fixture_bytes() -> Vec<u8> {
    edit_manifest(include_bytes!("../data/project/v8.novaplot"), |m| {
        m["version"] = 9.into();
        let modifiers = &mut m["graphs"][0]["layers"][0]["plots"][0]["modifiers"];
        modifiers["color_bar"] =
            serde_json::from_str(include_str!("../data/project/v9-colour-bar.json")).unwrap();
        modifiers["log_scale"] = true.into();
    })
}

pub(super) fn set_fixture_bar(p: &mut Project) {
    let m = &mut p.graphs[0].layers[0].plots[0].modifiers;
    m.log_scale = true;
    m.color_bar = novaplot_plot::ColorBar {
        position: novaplot_plot::ColorBarPosition::Free,
        horizontal: true,
        offset_x: 36.0,
        offset_y: -12.0,
        length: Some(96.0),
        width: 8.0,
        show_ticks: false,
        title: "Intensity".into(),
        number_format: novaplot_plot::NumberFormat::Scientific,
        ..Default::default()
    };
}

/// Format 8 uses the full plot edge, visible ticks and linear colour mapping.
#[test]
fn old_colour_bar_keeps_its_preset_and_auto_length() {
    for position in ["Right", "Bottom"] {
        let bytes = edit_manifest(include_bytes!("../data/project/v8.novaplot"), |m| {
            m["graphs"][0]["layers"][0]["plots"][0]["modifiers"]["color_bar"] =
                serde_json::json!({"position":position, "width":16.0});
        });
        let p = file::from_bytes(&bytes).unwrap();
        let m = &p.graphs[0].layers[0].plots[0].modifiers;
        assert_eq!(m.color_bar.position.label(), position);
        assert!(m.color_bar.length.is_none() && m.color_bar.show_ticks && !m.log_scale);
        assert_eq!(m.color_bar.width, 16.0);
    }
}
