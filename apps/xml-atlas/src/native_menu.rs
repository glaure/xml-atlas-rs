//! The system's menu bar at the top of the screen on macOS (WIN-18, D55), made from the same
//! items the window's menus draw (`menu_model.rs`). `plan` turns the items into a [`Shape`]
//! and the commands its entries ask for; `appkit.rs` shows the shape with `muda` on macOS.
//! Elsewhere [`Native`] only keeps the shape it is given, so that the rest can be tested.

mod shape;

#[cfg(target_os = "macos")]
mod appkit;

use egui::KeyboardShortcut;

use crate::lang::Lang;
use crate::menu_model::{Command, Item, Menu};

#[cfg(target_os = "macos")]
pub use appkit::Native;
pub use shape::{Node, Role, Shape, Standard, Top};
#[cfg(not(target_os = "macos"))]
pub use stub::Native;

/// What the system's menu bar shows, and what each of its entries asks for: `commands[id]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub shape: Shape,
    pub commands: Vec<Command>,
}

/// What the app last made the system's menu from: the language, the items, and the plan.
pub type Shown = (Lang, Vec<(Menu, Vec<Item>)>, Plan);

/// The entries macOS keeps in the application menu: *About* from Help, *Settings…* and *Quit*
/// from File.
const MOVED: [Command; 3] = [Command::About, Command::Settings, Command::Quit];

/// The system's menu bar for `menus`, each menu with its items, in the bar's order.
pub fn plan(lang: Lang, menus: &[(Menu, Vec<Item>)]) -> Plan {
    let mut builder = Builder::default();
    let mut moved = Vec::new();
    let mut tops = Vec::new();
    let mut help = None;
    for (menu, items) in menus {
        let (rest, taken) = split_off(items);
        moved.extend(taken);
        let (text, role) = match menu {
            Menu::File => (lang.menu_file(), Role::Plain),
            Menu::Edit => (lang.menu_edit(), Role::Plain),
            Menu::View => (lang.menu_view(), Role::Plain),
            Menu::Navigate => (lang.menu_navigate(), Role::Plain),
            Menu::Tools => (lang.menu_tools(), Role::Plain),
            Menu::Help => (lang.menu_help(), Role::Help),
        };
        let top = Top {
            role,
            text: text.to_owned(),
            items: builder.nodes(&tidy(rest)),
        };
        if *menu == Menu::Help {
            help = Some(top);
        } else {
            tops.push(top);
        }
    }
    let standard = |kind, text: &str| Node::Standard {
        kind,
        text: text.to_owned(),
    };
    let entry = |command: Command| moved.iter().find(|i| entry_of(i, &command));
    let add = |builder: &mut Builder, application: &mut Vec<Node>, command: Command| {
        if let Some(item) = entry(command) {
            builder.node(item, application);
        }
    };
    let mut application = Vec::new();
    add(&mut builder, &mut application, Command::About);
    application.push(Node::Separator);
    add(&mut builder, &mut application, Command::Settings);
    application.push(Node::Separator);
    application.push(standard(Standard::Services, lang.menu_app_services()));
    application.push(Node::Separator);
    application.push(standard(Standard::Hide, lang.menu_app_hide()));
    application.push(standard(Standard::HideOthers, lang.menu_app_hide_others()));
    application.push(standard(Standard::ShowAll, lang.menu_app_show_all()));
    application.push(Node::Separator);
    add(&mut builder, &mut application, Command::Quit);
    let mut shape = vec![Top {
        role: Role::Application,
        text: "XML Atlas".to_owned(),
        items: application,
    }];
    shape.extend(tops);
    shape.push(Top {
        role: Role::Window,
        text: lang.menu_window().to_owned(),
        items: vec![
            standard(Standard::Minimize, lang.menu_window_minimize()),
            standard(Standard::Zoom, lang.menu_window_zoom()),
            Node::Separator,
            standard(Standard::BringAllToFront, lang.menu_window_front()),
        ],
    });
    shape.extend(help);
    Plan {
        shape,
        commands: builder.commands,
    }
}

/// A key as the system's menu parses it: `cmd+shift+S`, `cmd+Comma`, `F1`.
pub fn accelerator(shortcut: &KeyboardShortcut) -> String {
    let m = shortcut.modifiers;
    let mut parts = Vec::new();
    if m.command || m.mac_cmd {
        parts.push("cmd");
    }
    if m.ctrl {
        parts.push("ctrl");
    }
    if m.alt {
        parts.push("alt");
    }
    if m.shift {
        parts.push("shift");
    }
    parts.push(shortcut.logical_key.name());
    parts.join("+")
}

/// Whether `item` is an entry that asks for `command`.
fn entry_of(item: &Item, command: &Command) -> bool {
    matches!(item, Item::Entry { command: c, .. } if c == command)
}

/// The items without the ones macOS moves, and those.
fn split_off(items: &[Item]) -> (Vec<Item>, Vec<Item>) {
    items
        .iter()
        .cloned()
        .partition(|i| !MOVED.iter().any(|c| entry_of(i, c)))
}

/// Without a separator first, last or next to another.
fn tidy(items: Vec<Item>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for item in items {
        let separator = matches!(item, Item::Separator);
        if separator && matches!(out.last(), None | Some(Item::Separator)) {
            continue;
        }
        out.push(item);
    }
    if matches!(out.last(), Some(Item::Separator)) {
        out.pop();
    }
    out
}

#[derive(Default)]
struct Builder {
    commands: Vec<Command>,
}

impl Builder {
    fn nodes(&mut self, items: &[Item]) -> Vec<Node> {
        let mut out = Vec::new();
        for item in items {
            self.node(item, &mut out);
        }
        out
    }

    /// An id for an entry that, when chosen, asks for `command`.
    fn id(&mut self, command: Command) -> usize {
        self.commands.push(command);
        self.commands.len() - 1
    }

    fn node(&mut self, item: &Item, out: &mut Vec<Node>) {
        match item {
            Item::Separator => out.push(Node::Separator),
            Item::Entry {
                label,
                key,
                why,
                command,
                ..
            } => {
                let id = self.id(command.clone());
                out.push(Node::Action {
                    id,
                    text: label.to_string(),
                    key: key.as_ref().map(accelerator),
                    enabled: why.is_none(),
                    checked: None,
                });
            }
            Item::Switch {
                toggle,
                label,
                key,
                on,
                why,
                ..
            } => {
                // A choice of the system's menu turns the switch the other way.
                let id = self.id(Command::Switch(*toggle, !*on));
                out.push(Node::Action {
                    id,
                    text: label.to_string(),
                    key: key.as_ref().map(accelerator),
                    enabled: why.is_none(),
                    checked: Some(*on),
                });
            }
            Item::Choice {
                choice,
                label,
                selected,
            } => {
                let id = self.id(Command::Choose(choice.clone()));
                out.push(Node::Action {
                    id,
                    text: label.to_string(),
                    key: None,
                    enabled: true,
                    checked: Some(*selected),
                });
            }
            Item::Pick {
                label,
                detail,
                command,
                ..
            } => {
                let id = self.id(command.clone());
                let text = match detail {
                    Some(detail) => format!("{label}  {}", detail.trim()),
                    None => label.clone(),
                };
                out.push(Node::Action {
                    id,
                    text,
                    key: None,
                    enabled: true,
                    checked: None,
                });
            }
            Item::Submenu { label, why, items } => {
                let items = self.nodes(&tidy(items.clone()));
                out.push(Node::Submenu {
                    text: label.to_string(),
                    enabled: why.is_none(),
                    items,
                });
            }
            // The system's menu has no indentation: the group stands among the others.
            Item::Indented(items) => {
                for item in items {
                    self.node(item, out);
                }
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod stub {
    use super::Shape;

    /// Where there is no system menu bar: it keeps the shape it is given, and what a test
    /// chooses in it.
    #[derive(Default)]
    pub struct Native {
        pub shown: Option<Shape>,
        chosen: Vec<usize>,
    }

    impl Native {
        pub fn new(_wake: impl Fn() + Send + Sync + 'static) -> Self {
            Self::default()
        }

        pub fn set(&mut self, shape: &Shape) {
            self.shown = Some(shape.clone());
        }

        pub fn keep(&mut self) {}

        pub fn events(&mut self) -> Vec<usize> {
            std::mem::take(&mut self.chosen)
        }

        /// A test chooses the entry `id`.
        #[cfg(test)]
        pub fn choose(&mut self, id: usize) {
            self.chosen.push(id);
        }
    }
}
