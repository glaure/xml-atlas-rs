//! The system's menu bar on macOS, built with `muda` from a [`Shape`] (WIN-18, D55). Nothing
//! here knows the program: it takes a shape, shows it, and says which entry was chosen.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use muda::accelerator::Accelerator;
use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

use super::shape::{Node, Role, Shape, Standard};

/// How often the menu is handed to the system again although nothing changed: winit makes a
/// menu of its own when the program has started, and ours must be the one that is left.
const REINSTALLS: u8 = 3;

pub struct Native {
    menu: Menu,
    shown: Option<Shape>,
    reinstall: u8,
    events: Receiver<usize>,
}

impl Native {
    /// `wake` is called, from the main thread, when an entry was chosen.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (tx, events) = channel();
        let handler: Arc<dyn Fn(MenuEvent) + Send + Sync> = Arc::new(move |event: MenuEvent| {
            if let Ok(id) = event.id.0.parse::<usize>() {
                let _ = tx.send(id);
                wake();
            }
        });
        MenuEvent::set_event_handler(Some(handler));
        Self {
            menu: Menu::new(),
            shown: None,
            reinstall: REINSTALLS,
            events,
        }
    }

    /// Shows `shape`, if it is not what is shown already.
    pub fn set(&mut self, shape: &Shape) {
        if self.shown.as_ref() != Some(shape) {
            self.rebuild(shape);
            self.shown = Some(shape.clone());
            self.reinstall = REINSTALLS;
        }
    }

    /// Called every frame: hands the menu to the system again in the first frames.
    pub fn keep(&mut self) {
        if self.reinstall > 0 {
            self.reinstall -= 1;
            self.menu.init_for_nsapp();
        }
    }

    /// The entries chosen since the last call.
    pub fn events(&mut self) -> Vec<usize> {
        self.events.try_iter().collect()
    }

    fn rebuild(&mut self, shape: &Shape) {
        while self.menu.remove_at(0).is_some() {}
        for top in shape {
            let submenu = Submenu::new(&top.text, true);
            for node in &top.items {
                append(&submenu, node);
            }
            if let Err(e) = self.menu.append(&submenu) {
                log::warn!("menu: cannot add {}: {e}", top.text);
            }
            match top.role {
                Role::Window => submenu.set_as_windows_menu_for_nsapp(),
                Role::Help => submenu.set_as_help_menu_for_nsapp(),
                Role::Application | Role::Plain => {}
            }
        }
    }
}

fn append(parent: &Submenu, node: &Node) {
    let added = match node {
        Node::Action {
            id,
            text,
            key,
            enabled,
            checked,
        } => {
            let accelerator = key.as_deref().and_then(|k| k.parse::<Accelerator>().ok());
            match checked {
                Some(checked) => parent.append(&CheckMenuItem::with_id(
                    id.to_string(),
                    text,
                    *enabled,
                    *checked,
                    accelerator,
                )),
                None => parent.append(&MenuItem::with_id(
                    id.to_string(),
                    text,
                    *enabled,
                    accelerator,
                )),
            }
        }
        Node::Submenu {
            text,
            enabled,
            items,
        } => {
            let submenu = Submenu::new(text, *enabled);
            for item in items {
                append(&submenu, item);
            }
            parent.append(&submenu)
        }
        Node::Separator => parent.append(&PredefinedMenuItem::separator()),
        Node::Standard { kind, text } => {
            let text = Some(text.as_str());
            let item = match kind {
                Standard::Services => PredefinedMenuItem::services(text),
                Standard::Hide => PredefinedMenuItem::hide(text),
                Standard::HideOthers => PredefinedMenuItem::hide_others(text),
                Standard::ShowAll => PredefinedMenuItem::show_all(text),
                Standard::Minimize => PredefinedMenuItem::minimize(text),
                Standard::Zoom => PredefinedMenuItem::zoom(text),
                Standard::BringAllToFront => PredefinedMenuItem::bring_all_to_front(text),
            };
            parent.append(&item)
        }
    };
    if let Err(e) = added {
        log::warn!("menu: cannot add an entry: {e}");
    }
}
