# Design references (read these before any UI work)

These are the owner's chosen looks and demos. They are references, not code to copy: rebuild them in egui using theme tokens.

## looks/ — mockups
Four layouts, each light and dark, plus the settings picker. PNGs are screenshots at 1280x800; `*.dc.html` are the sources (plain HTML and CSS inside a design-canvas wrapper; read them to get exact colours, fonts, radii and spacing; they will not render properly without that canvas runtime). `canvas.json` lists the boards.

- Main (.png/.dc.html) = Paper Desk, light. MainDark = Paper Desk, dark. Warm paper tones, serif body, calm.
- NightLabLight / NightLab = Night Lab, light / dark. Dense, technical, panel-heavy.
- Sketchbook / SketchbookDark = Sketchbook, light / dark. Hand-drawn borders, sticky-note side notes, handwriting accents. The owner's favourite for the demo.
- Focus / FocusDark = Focus, light / dark. Minimal chrome, content first.
- Appearance = the picker where layout and theme are chosen separately.

The mockups show the working name "MY SHELF" in the logo. The app is called Skolia.

## videos/
- `skolia-feature-tour.mp4` (112 s, Sketchbook light): 14 features in order — quick open, select and extend with the plus handle, named highlight colours, comments and text boxes, pen and brushes, side notes, equation to LaTeX, link previews and back, marks, scanned books and OCR, look it up, reading ruler and split view, command palette and hotkeys, switching look.
- `skolia-fonts-and-notebook.mp4` (46 s): UI font choices, resizable notebook, notebook in its own tab, side by side.
You cannot watch video; use `frames/` instead.

## frames/
One mid-scene still per scene. `tour-01` quick open, `tour-02` select/extend, `tour-03` highlights, `tour-04` comments, `tour-05` pen, `tour-06` side notes, `tour-07` equation to LaTeX, `tour-08` previews, `tour-09` marks, `tour-10` OCR, `tour-11` look it up, `tour-12` reading aids and split view, `tour-13` palette and hotkeys, `tour-14` look switcher (00 and 15 are title and end cards). `notebook-01` fonts, `-02` big panel, `-03` own tab, `-04` side by side (00 and 05 are cards).

## feature-map/
`feature-map.html` is a snapshot of the feature map page. The living version is `docs/FEATURE_MAP.md`, generated from `docs/features.json`.

## Fonts to bundle
UI: Nunito, Inter, IBM Plex Sans, Atkinson Hyperlegible, Lexend (all OFL; download once, commit to `assets/fonts/`). Hand fonts: Patrick Hand, Caveat, Kalam. Reading serif in Paper Desk: Source Serif 4.
