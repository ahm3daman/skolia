//! One module per pane. Panes take `&State` (or `&mut State`) and paint; they call no services.

mod area;
pub mod bring_notes;
pub(crate) mod brush_panel;
pub(crate) mod dock;
mod ink;
pub(crate) mod ink_gpu;
pub(crate) mod layout;
pub mod library;
pub mod link_card;
mod note_body;
pub mod note_boxes;
pub mod note_editor;
mod note_filters;
mod notebook;
mod notebook_clips;
pub(crate) mod notebook_window;
pub mod notes_panel;
mod overlays;
pub mod palette;
pub mod place_marks;
pub mod quick_open;
mod scroll;
mod select;
pub mod selection_bar;
pub mod sidebar;
pub(crate) mod toolbar;
pub mod viewer;
