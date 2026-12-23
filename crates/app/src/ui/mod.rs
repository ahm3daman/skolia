//! One module per pane. Panes take `&State` (or `&mut State`) and paint; they call no services.

mod area;
pub mod bring_notes;
mod brush_panel;
mod ink;
pub(crate) mod ink_gpu;
pub(crate) mod layout;
pub mod library;
mod note_body;
pub mod note_boxes;
pub mod note_editor;
mod note_filters;
mod notebook;
pub mod notes_panel;
mod overlays;
pub mod palette;
pub mod quick_open;
mod select;
pub mod selection_bar;
pub mod sidebar;
pub(crate) mod toolbar;
pub mod viewer;
