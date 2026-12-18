# Phase 6 — Interface

**Goal:** Command palette, hotkeys, layouts, themes and fonts.

**Phase gate (all must be true before the next phase):** Every action is reachable from Ctrl K and remappable; 4 layouts x light/dark and 5 fonts switch live.

## Tasks (in order)

### F6.1 · Collapsible panes and focus mode
- Done when: Every pane collapses; Esc toggles focus mode.
- Status: planned

### F6.2 · Command palette
- Done when: Ctrl K runs any named action and shows its shortcut.
- Status: planned

### F6.3 · Remappable hotkeys
- Done when: Named actions, keybindings.toml, a settings page; conflicts are flagged.
- Status: planned

### F6.4 · Four layouts x light/dark themes
- Done when: Paper Desk, Night Lab, Sketchbook, Focus; light, dark, follow Windows; switch live (Ctrl Alt Y / D).
- Status: planned

### F6.5 · Interface fonts
- Done when: Nunito, Inter, IBM Plex Sans, Atkinson Hyperlegible, Lexend or any Windows font; separate typed-note hand font; text size.
- Status: planned

## Notes for Claude

- All actions are registered in `crates/keymap` with a stable id; palette, menus and hotkeys read from there.
- Themes are token files (colours, radii, shadows, fonts) shared by all four layouts; layouts only arrange panes.
- Match the mockups on the design canvas; ask the `ui-critic` agent to compare screenshots with them.

## End of phase
- Run the `phase-review` skill: demo checklist, review, ADRs, feature map, Notion sync.
