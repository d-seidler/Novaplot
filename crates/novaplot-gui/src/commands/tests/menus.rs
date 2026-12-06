//! Tests of the menu bar built from the command registry.

use super::*;

/// The nine menus of the roadmap (A7) and the Window menu (MW-2), each with commands, and
/// every command reachable from the menu bar.
#[test]
fn every_command_is_in_a_menu() {
    let labels: Vec<&str> = Menu::ALL.iter().map(|m| m.label()).collect();
    assert_eq!(
        labels,
        [
            "File",
            "Edit",
            "View",
            "Data",
            "Plot",
            "Format",
            "Analysis",
            "Statistics",
            "Window",
            "Help"
        ]
    );
    let mut reachable = HashSet::new();
    for menu in Menu::ALL {
        let items = menu.items();
        assert!(!items.is_empty(), "{menu:?} is empty");
        assert!(!matches!(items[0], MenuItem::Separator));
        for item in items {
            match item {
                MenuItem::Command(c) => {
                    reachable.insert(c.id);
                }
                MenuItem::Submenu(title, cmds) => {
                    assert!(cmds.len() > 1, "submenu {title} of {menu:?} has one entry");
                    reachable.extend(cmds.iter().map(|c| c.id));
                }
                MenuItem::Separator => {}
            }
        }
    }
    for c in COMMANDS {
        assert!(
            reachable.contains(c.id),
            "{} is not reachable from a menu",
            c.id
        );
    }
}

/// File › New holds the four kinds of new things; a command can stand in two menus and is
/// still registered once.
#[test]
fn submenus_and_second_places() {
    let new: Vec<Cmd> = Menu::File
        .items()
        .into_iter()
        .find_map(|i| match i {
            MenuItem::Submenu("New", cmds) => Some(cmds.iter().map(|c| c.cmd).collect()),
            _ => None,
        })
        .expect("File › New");
    assert_eq!(
        new,
        [
            Cmd::NewProject,
            Cmd::AddSheet,
            Cmd::NewGraph,
            Cmd::NewWorkbook,
            Cmd::NewNote,
            Cmd::NewFolder
        ]
    );
    let g = spec(Cmd::NewGraph);
    assert!(g.in_menu(Menu::File) && g.in_menu(Menu::Plot));
    assert_eq!(g.menu(), Menu::File);
    assert_eq!(
        COMMANDS.iter().filter(|c| c.cmd == Cmd::NewGraph).count(),
        1
    );
    assert_eq!(
        spec(Cmd::SignalFft).menu_path(),
        "Analysis › Signal › FFT spectrum…"
    );
    assert_eq!(spec(Cmd::StatsArima).submenu(), Some("Time series"));
    let stats = Menu::Statistics.items();
    let separators = stats
        .iter()
        .filter(|i| matches!(i, MenuItem::Separator))
        .count();
    assert_eq!(separators, 5, "six groups");
}
