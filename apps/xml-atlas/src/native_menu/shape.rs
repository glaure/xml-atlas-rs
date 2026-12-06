//! What the system's menu bar looks like, with nothing of the program in it (WIN-18, D55): the
//! menus, their entries as text, keys and states, and an id for each entry that can be chosen.
//! `native_menu.rs` makes it from the menus' data; `appkit.rs` builds the system's menu from
//! it on macOS.

/// A menu bar: the menus, the application's first.
pub type Shape = Vec<Top>;

/// One menu of the bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    pub role: Role,
    pub text: String,
    pub items: Vec<Node>,
}

/// What a menu is to the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The first, named for the program.
    Application,
    Plain,
    /// The system lists its windows in it.
    Window,
    /// The system puts its search field in it.
    Help,
}

/// An entry of a menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// An entry that can be chosen: `id` comes back with the choice, `key` is in the text the
    /// system's menu parses, `checked` is the state of a switch or a choice.
    Action {
        id: usize,
        text: String,
        key: Option<String>,
        enabled: bool,
        checked: Option<bool>,
    },
    Submenu {
        text: String,
        enabled: bool,
        items: Vec<Node>,
    },
    Separator,
    /// An entry the system does itself, in the program's language.
    Standard {
        kind: Standard,
        text: String,
    },
}

/// The entries the system does itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standard {
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Minimize,
    Zoom,
    BringAllToFront,
}
