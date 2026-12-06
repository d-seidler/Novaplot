//! Native dialog defaults and clipboard events that can be checked without a display server.

use super::*;

#[test]
fn save_dialog_defaults_follow_the_open_project() {
    let mut app = empty_app();
    app.session.project.name = "Ångström".into();
    let name = "Ångström.novaplot".to_owned();
    assert_eq!(app.save_dialog_defaults(), (None, name.clone()));
    app.session.file = Some("old.novaplot".into());
    assert_eq!(app.save_dialog_defaults(), (None, name.clone()));
    let dir = std::env::temp_dir().join("Data sets");
    app.session.file = Some(dir.join("old.novaplot"));
    assert_eq!(app.save_dialog_defaults(), (Some(dir.as_path()), name));
}

#[test]
fn clipboard_text_round_trips_between_windows() {
    let mut sender = test_app();
    sender.open(Tab::Graph(0));
    sender.session.execute("graph.add_text").unwrap();
    let label = "θ = 5°\nφ, χ, µ and Å";
    sender.session.project.graphs[0]
        .annotations
        .last_mut()
        .unwrap()
        .text = label.into();
    let out = frame(&mut sender, input(vec![egui::Event::Copy]));
    let copied = out
        .platform_output
        .commands
        .into_iter()
        .find_map(|cmd| match cmd {
            egui::OutputCommand::CopyText(text) => Some(text),
            _ => None,
        })
        .expect("copy must send the text to the platform");

    let mut receiver = test_app();
    receiver.open(Tab::Graph(0));
    let count = receiver.session.project.graphs[0].annotations.len();
    run_frame(&mut receiver, vec![egui::Event::Paste(copied)]);
    let texts = &receiver.session.project.graphs[0].annotations;
    assert_eq!(texts.len(), count + 1);
    assert_eq!(texts[count].text, label);
}
