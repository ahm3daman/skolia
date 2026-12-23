//! Named user actions and their default keys. Buttons and menus call these, never logic directly.
//! Minimal table for Phase 1; grows through later phases, remapping arrives in Phase 6.

/// A user-triggerable action, named rather than hard-coded at the call site.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionId {
    FileOpen,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    FitWidth,
    FitPage,
    Find,
    FindNext,
    FindPrevious,
    FindClose,
    Back,
    Forward,
    /// The next letter pressed stands for the place on screen.
    SetMark,
    /// The next letter pressed goes to its place.
    GoToMark,
    /// Shows where a link goes, on hover or right-click, without going there.
    PreviewLink,
    QuickOpen,
    /// The library window: every file opened before, with folders, tags and search.
    Library,
    LibrarySearch,
    LibraryAll,
    LibraryOpen,
    /// The folder and tags of a document.
    LibraryFolder,
    LibraryTags,
    LibraryRemove,
    PagePaper,
    PageSepia,
    PageDim,
    PageDark,
    RotateRight,
    RotateLeft,
    Copy,
    SearchSelection,
    /// Looks the selected words up on a website, in the system browser.
    SearchArxiv,
    SearchScholar,
    SearchWikipedia,
    SearchWeb,
    /// Comment on the selected or highlighted words.
    Comment,
    AddTextBox,
    /// Highlight a rectangle dragged out on a page.
    AddAreaHighlight,
    /// Shows or hides the side notes.
    SideNotes,
    /// Shows or hides the pane of bookmarks and thumbnails.
    Sidebar,
    /// Turns the notes panel to the typed notes, or to the handwriting notebook.
    TypedNotes,
    Notebook,
    /// What the notebook's pages are printed with.
    PaperRuled,
    PaperGrid,
    PaperDotted,
    PaperBlank,
    /// A second view beside the first, of the same document until another is opened in it;
    /// again, it closes the one not in use.
    SplitView,
    /// Uses the other of two views.
    OtherView,
    /// Closes one of two views.
    CloseView,
    /// Shows or hides the reading ruler, and moves it by a line.
    Ruler,
    RulerDown,
    RulerUp,
    /// The notebook's pane, and how it is laid out beside the document.
    NotebookPane,
    NotebookSide,
    NotebookTab,
    NotebookWindow,
    /// Turns from one tab to the other.
    NotebookFlip,
    /// A picture of a box on a page: put in the notebook, gone back from, taken out.
    SendToNotebook,
    GoToSource,
    RemovePicture,
    /// A typed side note on the page or the selection.
    AddSideNote,
    SaveNote,
    CancelNote,
    EditNote,
    DeleteNote,
    /// The colour and tags of a side note.
    NoteColor,
    NoteTags,
    /// What the list of side notes is narrowed to.
    FilterColor,
    FilterTag,
    FilterPage,
    ClearFilters,
    RemoveComment,
    RemoveTextBox,
    /// Puts the LaTeX of a boxed equation on the clipboard.
    EquationToLatex,
    CancelEquation,
    /// Highlight the selection in palette colour 1-9.
    Highlight(u8),
    AddColor,
    RemoveColor,
    RemoveHighlight,
    /// The same, for a highlight that carries a comment.
    RemoveHighlightAndNote,
    DismissError,
    /// Reads the pages that have no text and saves their words into the PDF.
    MakeSearchable,
    CancelSearchable,
    /// Puts away the message saying how that went.
    DismissMessage,
    /// Picks up a brush, or puts it down if it is in hand.
    BrushPen,
    BrushPencil,
    BrushMarker,
    BrushEraser,
    /// Erases while held; a pen button is set to send it.
    PenErase,
}

impl ActionId {
    /// The shortcut shown in menus until Phase 6 adds remapping. Empty for an action with no
    /// default key yet (reachable only from a button, until a menu/palette exists).
    pub fn default_shortcut(self) -> &'static str {
        match self {
            ActionId::FileOpen => "Ctrl+O",
            ActionId::ZoomIn => "Ctrl++",
            ActionId::ZoomOut => "Ctrl+-",
            ActionId::ZoomReset => "Ctrl+0",
            ActionId::FitWidth
            | ActionId::FitPage
            | ActionId::PreviewLink
            | ActionId::LibrarySearch
            | ActionId::LibraryAll
            | ActionId::LibraryOpen
            | ActionId::LibraryFolder
            | ActionId::LibraryTags
            | ActionId::LibraryRemove
            | ActionId::PagePaper
            | ActionId::PageSepia
            | ActionId::PageDim
            | ActionId::PageDark
            | ActionId::RotateRight
            | ActionId::RotateLeft
            | ActionId::SearchSelection
            | ActionId::SearchArxiv
            | ActionId::SearchScholar
            | ActionId::SearchWikipedia
            | ActionId::SearchWeb
            | ActionId::Comment
            | ActionId::AddTextBox
            | ActionId::AddAreaHighlight
            | ActionId::SideNotes
            | ActionId::Sidebar
            | ActionId::TypedNotes
            | ActionId::Notebook
            | ActionId::PaperRuled
            | ActionId::PaperGrid
            | ActionId::PaperDotted
            | ActionId::PaperBlank
            | ActionId::CloseView
            | ActionId::NotebookPane
            | ActionId::NotebookSide
            | ActionId::NotebookTab
            | ActionId::NotebookWindow
            | ActionId::SendToNotebook
            | ActionId::GoToSource
            | ActionId::RemovePicture
            | ActionId::AddSideNote
            | ActionId::EditNote
            | ActionId::DeleteNote
            | ActionId::NoteColor
            | ActionId::NoteTags
            | ActionId::FilterColor
            | ActionId::FilterTag
            | ActionId::FilterPage
            | ActionId::ClearFilters
            | ActionId::RemoveComment
            | ActionId::RemoveTextBox
            | ActionId::CancelEquation
            | ActionId::AddColor
            | ActionId::RemoveColor
            | ActionId::RemoveHighlight
            | ActionId::RemoveHighlightAndNote
            | ActionId::MakeSearchable
            | ActionId::CancelSearchable
            | ActionId::DismissMessage
            | ActionId::DismissError => "",
            ActionId::Highlight(slot) => ["", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
                .get(usize::from(slot))
                .copied()
                .unwrap_or(""),
            ActionId::Copy => "Ctrl+C",
            ActionId::EquationToLatex => "Ctrl+Shift+L",
            ActionId::SplitView => "Ctrl+\\",
            ActionId::OtherView => "F6",
            ActionId::Ruler => "F7",
            ActionId::RulerDown => "Down",
            ActionId::RulerUp => "Up",
            ActionId::NotebookFlip => "Ctrl+Tab",
            ActionId::SaveNote => "Ctrl+Enter",
            ActionId::CancelNote => "Esc",
            ActionId::Find => "Ctrl+F",
            ActionId::FindNext => "F3",
            ActionId::FindPrevious => "Shift+F3",
            ActionId::FindClose => "Esc",
            ActionId::Back => "Alt+Left",
            ActionId::Forward => "Alt+Right",
            ActionId::SetMark => "M",
            ActionId::GoToMark => "'",
            ActionId::QuickOpen => "Ctrl+P",
            ActionId::Library => "Ctrl+L",
            ActionId::BrushPen => "P",
            ActionId::BrushPencil => "Shift+P",
            ActionId::BrushMarker => "Shift+M",
            ActionId::BrushEraser => "E",
            ActionId::PenErase => "X",
        }
    }

    /// The label shown in menus and the (future) command palette.
    pub fn label(self) -> &'static str {
        match self {
            ActionId::FileOpen => "Open file…",
            ActionId::ZoomIn => "Zoom in",
            ActionId::ZoomOut => "Zoom out",
            ActionId::ZoomReset => "Actual size",
            ActionId::FitWidth => "Fit width",
            ActionId::FitPage => "Fit page",
            ActionId::Find => "Find",
            ActionId::FindNext => "Find next",
            ActionId::FindPrevious => "Find previous",
            ActionId::FindClose => "Close find",
            ActionId::Back => "Back",
            ActionId::Forward => "Forward",
            ActionId::SetMark => "Set mark",
            ActionId::GoToMark => "Go to mark",
            ActionId::PreviewLink => "Link preview",
            ActionId::QuickOpen => "Quick open",
            ActionId::Library => "Library",
            ActionId::LibrarySearch => "Search titles, file names and notes",
            ActionId::LibraryAll => "All documents",
            ActionId::LibraryOpen => "Open",
            ActionId::LibraryFolder => "Folder",
            ActionId::LibraryTags => "Tags, comma separated",
            ActionId::LibraryRemove => "Remove from library",
            ActionId::PagePaper => "Paper",
            ActionId::PageSepia => "Sepia",
            ActionId::PageDim => "Dim",
            ActionId::PageDark => "Dark",
            ActionId::RotateRight => "Rotate page right",
            ActionId::RotateLeft => "Rotate page left",
            ActionId::Copy => "Copy",
            ActionId::SearchSelection => "Search",
            ActionId::SearchArxiv => "Search arXiv",
            ActionId::SearchScholar => "Search Google Scholar",
            ActionId::SearchWikipedia => "Search Wikipedia",
            ActionId::SearchWeb => "Search Google",
            ActionId::Comment => "Comment",
            ActionId::AddTextBox => "Text box",
            ActionId::AddAreaHighlight => "Area highlight",
            ActionId::SideNotes => "Notes",
            ActionId::Sidebar => "side panel",
            ActionId::TypedNotes => "Typed",
            ActionId::Notebook => "Handwritten",
            ActionId::PaperRuled => "Ruled",
            ActionId::PaperGrid => "Grid",
            ActionId::PaperDotted => "Dotted",
            ActionId::PaperBlank => "Blank",
            ActionId::SplitView => "Split view",
            ActionId::OtherView => "Other view",
            ActionId::CloseView => "Close view",
            ActionId::Ruler => "Ruler",
            ActionId::RulerDown => "Ruler down a line",
            ActionId::RulerUp => "Ruler up a line",
            ActionId::NotebookPane => "Notebook",
            ActionId::NotebookSide => "Side by side",
            ActionId::NotebookTab => "As tab",
            ActionId::NotebookWindow => "Move to window",
            ActionId::NotebookFlip => "Other tab",
            ActionId::SendToNotebook => "Send to notebook",
            ActionId::GoToSource => "Go to its place",
            ActionId::RemovePicture => "Remove picture",
            ActionId::AddSideNote => "Note",
            ActionId::SaveNote => "Save",
            ActionId::CancelNote => "Cancel",
            ActionId::EditNote => "Edit",
            ActionId::DeleteNote => "Delete",
            ActionId::NoteColor => "Colour",
            ActionId::NoteTags => "Tags, comma separated",
            ActionId::FilterColor => "Show only",
            ActionId::FilterTag => "Any tag",
            ActionId::FilterPage => "Page",
            ActionId::ClearFilters => "Clear filters",
            ActionId::RemoveComment => "Remove comment",
            ActionId::RemoveTextBox => "Remove text box",
            ActionId::EquationToLatex => "LaTeX",
            ActionId::Highlight(_) => "Highlight",
            ActionId::AddColor => "Add colour",
            ActionId::RemoveColor => "Remove colour",
            ActionId::RemoveHighlight => "Remove highlight",
            ActionId::RemoveHighlightAndNote => "Remove highlight and its comment",
            ActionId::DismissError | ActionId::DismissMessage => "Dismiss",
            ActionId::MakeSearchable => "Make searchable",
            ActionId::CancelSearchable | ActionId::CancelEquation => "Cancel",
            ActionId::BrushPen => "Pen",
            ActionId::BrushPencil => "Pencil",
            ActionId::BrushMarker => "Marker",
            ActionId::BrushEraser => "Eraser",
            ActionId::PenErase => "Erase while held",
        }
    }
}
