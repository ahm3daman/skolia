//! Theme tokens. For now the page modes; layouts, UI colours and fonts arrive in Phase 6.

/// The highlight colours in the design, as `(name, RGB)`; the reader can rename and recolour
/// them.
pub const HIGHLIGHTS: [(&str, [u8; 3]); 3] = [
    ("Definition", [255, 224, 120]),
    ("Result", [168, 230, 196]),
    ("Doubt", [255, 178, 188]),
];

/// Starting colours for the ones the reader adds.
pub const MORE_HIGHLIGHTS: [[u8; 3]; 6] = [
    [176, 208, 255],
    [220, 190, 250],
    [255, 204, 150],
    [160, 232, 236],
    [210, 235, 140],
    [214, 214, 214],
];

/// How the pages themselves are coloured.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PageMode {
    #[default]
    Paper,
    Sepia,
    Dim,
    Dark,
}

impl PageMode {
    pub const ALL: [PageMode; 4] = [
        PageMode::Paper,
        PageMode::Sepia,
        PageMode::Dim,
        PageMode::Dark,
    ];

    /// The RGB the page is multiplied by when drawn.
    pub fn tint(self) -> [u8; 3] {
        match self {
            PageMode::Paper | PageMode::Dark => [255, 255, 255],
            PageMode::Sepia => [244, 232, 208],
            PageMode::Dim => [170, 170, 170],
        }
    }

    /// For a mode that needs its own inverted render, the grey levels white and black become.
    pub fn inverted_levels(self) -> Option<(u8, u8)> {
        (self == PageMode::Dark).then_some((32, 210))
    }
}
