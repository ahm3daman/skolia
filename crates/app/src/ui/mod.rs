//! One module per pane. Panes take `&State` (or `&mut State`) and paint; they call no services.

pub mod sidebar;
pub mod viewer;
