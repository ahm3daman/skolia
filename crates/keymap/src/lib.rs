//! Named user actions and their default keys. Buttons and menus call these, never logic directly.
//! Minimal table for Phase 1; grows through later phases, remapping arrives in Phase 6.

/// A user-triggerable action, named rather than hard-coded at the call site.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionId {
    FileOpen,
}

impl ActionId {
    /// The shortcut shown in menus until Phase 6 adds remapping.
    pub fn default_shortcut(self) -> &'static str {
        match self {
            ActionId::FileOpen => "Ctrl+O",
        }
    }

    /// The label shown in menus and the (future) command palette.
    pub fn label(self) -> &'static str {
        match self {
            ActionId::FileOpen => "Open file…",
        }
    }
}
