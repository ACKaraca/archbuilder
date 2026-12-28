//! Every command that takes a file asks for it the same way, from the menus and from the buttons:
//! the window asks the platform for the command's dialog (which says how to type the path when no
//! dialog shows).

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use arc_app::shell::{Request, ToolItem};
use arc_ui::{Intent, MenuItem};
use common::Ui;

fn menu_commands(items: &[MenuItem], out: &mut BTreeSet<String>) {
    for item in items {
        match item {
            MenuItem::Command { command } => {
                out.insert(command.clone());
            }
            MenuItem::Submenu { items, .. } => menu_commands(items, out),
            _ => {}
        }
    }
}

/// The file dialogs asked for since the last call.
fn asked(ui: &mut Ui) -> Vec<String> {
    ui.frame(Vec::new(), Vec::new());
    std::mem::take(&mut ui.requests)
        .into_iter()
        .filter_map(|r| match r {
            Request::PathDialog { then, .. } => Some(then.command),
            _ => None,
        })
        .collect()
}

#[test]
fn every_file_command_of_the_menus_and_buttons_asks_for_its_file() {
    let mut ui = Ui::new("file-actions");
    let config = archbuilder::config(1).unwrap();
    let mut offered = BTreeSet::new();
    menu_commands(config.menu.items(), &mut offered);
    offered.extend(
        config
            .command_tabs
            .iter()
            .flat_map(|t| t.groups.iter().flat_map(|g| &g.items))
            .filter_map(|item| match item {
                ToolItem::IconButton { line, .. } => Some(line.clone()),
                _ => None,
            }),
    );
    let dialogs: BTreeSet<&str> = archbuilder::path_dialogs().iter().map(|d| d.0).collect();
    // Nothing that is offered takes a file without having a dialog for it.
    let registry = &ui.app.product().headless().registry;
    for command in &offered {
        // The `path` of the first belongs to the export, which shares the parameters; the others
        // read the file the underlay or link came from when no other is given.
        if [
            archbuilder_commands::analytical::ANALYTICAL_SOLVE,
            archbuilder_io::underlay::UNDERLAY_RELOAD,
            archbuilder_io::link::LINK_RELOAD,
            archbuilder_io::follow::FOLLOW,
            archbuilder_io::follow::TAKE_OVER,
            archbuilder_io::scan_terrain::FROM_SCAN,
        ]
        .contains(&command.as_str())
        {
            continue;
        }
        let takes_path =
            arc_command::line::parse_line(registry, &BTreeMap::new(), &format!("{command} path=x"))
                .ok()
                .flatten()
                .is_some_and(|p| p.params.contains_key("path"));
        assert!(
            !takes_path || dialogs.contains(command.as_str()) || command.starts_with("app."),
            "{command} takes a file and has no dialog"
        );
    }
    let mut checked = 0;
    for command in offered.iter().filter(|c| dialogs.contains(c.as_str())) {
        ui.frame(Vec::new(), vec![Intent::new(command.as_str())]);
        assert_eq!(asked(&mut ui), [command.as_str()], "menu");
        let prompt = ui.prompt();
        assert!(
            !prompt.starts_with("Command"),
            "{command} from the menu: {prompt}"
        );
        ui.line(command);
        assert_eq!(asked(&mut ui), [command.as_str()], "button");
        let prompt = ui.prompt();
        assert!(
            !prompt.starts_with("Command"),
            "{command} from a button: {prompt}"
        );
        ui.key(arc_ui::egui::Key::Escape);
        ui.key(arc_ui::egui::Key::Escape);
        checked += 1;
    }
    assert!(checked >= 12, "{checked} of {offered:?}");
}

#[test]
fn a_template_for_a_document_with_elements_is_refused_with_the_reason() {
    let mut ui = Ui::new("template-refused");
    ui.draw_walls();
    ui.frame(
        Vec::new(),
        vec![Intent::new(archbuilder_io::standards::NEW_FROM_TEMPLATE)],
    );
    assert!(asked(&mut ui).is_empty());
    let said = ui.labels();
    assert!(said.contains("template"), "{said}");
    assert!(!said.contains("parameter"), "{said}");
}
