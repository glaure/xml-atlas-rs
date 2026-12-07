//! The menus as data (WIN-18, D55): what each of the six menus holds, with no drawing in it.
//! The window's menu bar draws these items with egui (`app/menus.rs`); the system's menu on
//! macOS will draw the same items, so the two cannot differ.

use std::borrow::Cow;
use std::path::PathBuf;

use egui::KeyboardShortcut;

use crate::settings::{Layout, Style, ThemeChoice};
use crate::split_view::Side;
use crate::tree::TreeCommand;

/// Why an entry does not apply; `None` when it does.
pub type WhyNot = Option<&'static str>;

/// The six menus of WIN-14, in the order of the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    File,
    Edit,
    View,
    Navigate,
    Tools,
    Help,
}

impl Menu {
    pub const ALL: [Menu; 6] = [
        Menu::File,
        Menu::Edit,
        Menu::View,
        Menu::Navigate,
        Menu::Tools,
        Menu::Help,
    ];
}

/// One entry of a menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A command: its name, its key, why it does not apply, a hint shown while it does.
    Entry {
        label: Cow<'static, str>,
        key: Option<KeyboardShortcut>,
        why: WhyNot,
        hint: &'static str,
        command: Command,
    },
    /// A switch, drawn as a check box. `on` is how it stands now.
    Switch {
        toggle: Toggle,
        label: Cow<'static, str>,
        key: Option<KeyboardShortcut>,
        on: bool,
        why: WhyNot,
        hint: &'static str,
    },
    /// One of several choices, drawn as a radio button.
    Choice {
        choice: Choice,
        label: Cow<'static, str>,
        selected: bool,
    },
    /// An entry of a list that closes the menu it is in, such as a recent file: its name,
    /// the detail beside it (weak), and what shows on hover.
    Pick {
        label: String,
        detail: Option<String>,
        hover: Option<String>,
        command: Command,
    },
    Submenu {
        label: Cow<'static, str>,
        why: WhyNot,
        items: Vec<Item>,
    },
    /// Items drawn one step in, as the references' two preview switches are.
    Indented(Vec<Item>),
    Separator,
}

/// The switches of the menus: each sets one thing to a new value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    /// The tree, text and problems list of WIN-19.
    Tree,
    Text,
    Problems,
    Attributes,
    ExpandOnClick,
    Grid,
    Diagram,
    CellPane,
    /// Word wrap of the tab; its value is the tab's to decide (TEXT-23).
    Wrap,
    /// The formatted view of the tab (TEXT-24).
    Formatted,
    Toolbar,
    References,
    ReferencePreview,
    PreviewTree,
}

/// The choices of the menus: each picks one value of a setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Layout(Layout),
    Theme(ThemeChoice),
    Style(Style),
}

/// The text view's clipboard commands (TEXT-17, TEXT-18).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// The bookmark commands (TREE-15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Toggle,
    Next,
    Previous,
    Clear,
}

/// What a menu entry asks for. Every entry has one, and `App::run_menu_command` runs it.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    New,
    NewJson,
    NewToml,
    Open,
    OpenRecent(PathBuf),
    ClearRecent,
    Save,
    SaveAs,
    SaveAsUtf8,
    Close,
    Settings,
    Quit,
    Undo,
    Redo,
    Clip(Clip),
    Find,
    FindNext,
    FindPrevious,
    FindInElement,
    Replace,
    Element(TreeCommand),
    ResetLayout,
    CollapseTree,
    Split(Side),
    CloseView,
    Font,
    SaveThemeCopy,
    OpenThemesFolder,
    Switch(Toggle, bool),
    Choose(Choice),
    DrillUp,
    DrillDown,
    GoToReference,
    GoToLine,
    NextTab,
    PreviousTab,
    Bookmark(Mark),
    XPath,
    Compare,
    CompareTabs,
    CompareRevision,
    Merge,
    Format,
    Compact,
    FormatOptions,
    RulesFiles,
    Guide,
    Updates,
    About,
}

impl Item {
    /// A plain entry, with no hint.
    pub fn entry(
        label: impl Into<Cow<'static, str>>,
        key: Option<KeyboardShortcut>,
        why: WhyNot,
        command: Command,
    ) -> Item {
        Item::hinted(label, key, why, "", command)
    }

    /// An entry that shows `hint` on hover while it applies.
    pub fn hinted(
        label: impl Into<Cow<'static, str>>,
        key: Option<KeyboardShortcut>,
        why: WhyNot,
        hint: &'static str,
        command: Command,
    ) -> Item {
        Item::Entry {
            label: label.into(),
            key,
            why,
            hint,
            command,
        }
    }

    pub fn switch(
        toggle: Toggle,
        label: &'static str,
        on: bool,
        why: WhyNot,
        hint: &'static str,
    ) -> Item {
        Item::Switch {
            toggle,
            label: Cow::Borrowed(label),
            key: None,
            on,
            why,
            hint,
        }
    }

    pub fn submenu(label: &'static str, why: WhyNot, items: Vec<Item>) -> Item {
        Item::Submenu {
            label: Cow::Borrowed(label),
            why,
            items,
        }
    }

    pub fn choice(choice: Choice, label: impl Into<Cow<'static, str>>, selected: bool) -> Item {
        Item::Choice {
            choice,
            label: label.into(),
            selected,
        }
    }

    /// The key this item shows, if it has one.
    #[cfg(test)]
    pub fn key(&self) -> Option<KeyboardShortcut> {
        match self {
            Item::Entry { key, .. } | Item::Switch { key, .. } => *key,
            _ => None,
        }
    }

    /// The name this item shows.
    #[cfg(test)]
    pub fn label(&self) -> Option<&str> {
        match self {
            Item::Entry { label, .. }
            | Item::Switch { label, .. }
            | Item::Choice { label, .. }
            | Item::Submenu { label, .. } => Some(label),
            Item::Pick { label, .. } => Some(label),
            Item::Indented(_) | Item::Separator => None,
        }
    }

    /// The items inside this one, for a submenu or an indented group.
    #[cfg(test)]
    pub fn children(&self) -> &[Item] {
        match self {
            Item::Submenu { items, .. } | Item::Indented(items) => items,
            _ => &[],
        }
    }
}
