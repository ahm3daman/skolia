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

/// Pen and pencil colours; the first is the pen's to start with.
pub const INK: [[u8; 3]; 5] = [
    [36, 34, 44],
    [122, 78, 214],
    [214, 64, 56],
    [38, 140, 96],
    [40, 100, 200],
];

/// Marker colours, stronger than the highlights: the marker is see-through.
pub const MARKERS: [[u8; 3]; 5] = [
    [255, 214, 10],
    [70, 214, 120],
    [255, 110, 160],
    [70, 170, 255],
    [255, 150, 40],
];

/// The outline round the words of the side note last clicked.
pub const NOTE_MARK: [u8; 3] = [122, 78, 214];

/// The notebook's paper and what is ruled on it, as on a white page.
pub const NOTEBOOK_PAPER: [u8; 3] = [255, 253, 246];
pub const NOTEBOOK_RULE: [u8; 3] = [206, 218, 236];

/// The pencil's starting colour.
pub const GRAPHITE: [u8; 3] = [92, 92, 100];

/// `rgb` as it looks on a dark page whose white became `background` and black `foreground`:
/// lightness flipped, hue kept, as the engine does to the page itself.
pub fn inverted(rgb: [u8; 3], (background, foreground): (u8, u8)) -> [u8; 3] {
    let [r, g, b] = rgb.map(i32::from);
    let flip = 255 - r.max(g).max(b) - r.min(g).min(b);
    let range = i32::from(foreground) - i32::from(background);
    [r, g, b].map(|c| (i32::from(background) + (c + flip) * range / 255).clamp(0, 255) as u8)
}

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

    /// How something drawn `rgb` on a white page looks in this mode.
    pub fn shown(self, rgb: [u8; 3]) -> [u8; 3] {
        match self.inverted_levels() {
            Some(levels) => inverted(rgb, levels),
            None => {
                let tint = self.tint();
                [0, 1, 2].map(|i| (u16::from(rgb[i]) * u16::from(tint[i]) / 255) as u8)
            }
        }
    }

    /// What the reading ruler lays over all but its band, as RGB and opacity.
    pub fn ruler_dim(self) -> [u8; 4] {
        match self {
            PageMode::Paper => [30, 32, 44, 100],
            PageMode::Sepia => [58, 40, 16, 100],
            PageMode::Dim => [0, 0, 0, 110],
            // The page is nearly black already: it is the light text that must fade.
            PageMode::Dark => [10, 10, 12, 150],
        }
    }

    /// For a mode that needs its own inverted render, the grey levels white and black become.
    pub fn inverted_levels(self) -> Option<(u8, u8)> {
        (self == PageMode::Dark).then_some((32, 210))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_ink_turns_light_on_a_dark_page_and_colours_keep_their_hue() {
        assert_eq!(inverted([0, 0, 0], (32, 210)), [210, 210, 210]);
        assert_eq!(inverted([255, 255, 255], (32, 210)), [32, 32, 32]);
        let [r, g, b] = inverted([200, 40, 40], (32, 210));
        assert!(r > g && g == b);
    }
}
