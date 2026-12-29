# Trackdoor

Desktop GPX editor in Rust with egui and MapLibre. One binary crate.

CI (`.github/workflows/ci.yml`) builds and tests on Linux, macOS and Windows with
Clippy warnings as errors. It never opens the app, so a pass says nothing about
whether the map draws.

## Checks

```sh
cargo fmt --check
cargo clippy --all-targets
cargo test                                    # offline, opens no window
cargo test gpx::tests::broken_files_are_refused   # one test
```

## Dependencies

- Keep `eframe` on 0.37: `maplibre-egui` 0.4.0 is built against egui 0.37.
- egui 0.37 differs from older APIs (`App::ui`, `Panel::top(..).show(ui, ..)`,
  `Id::unique`, `ctx.request_screenshot`). Check the source in
  `~/.cargo/registry/src/` rather than relying on memory.
- `maplibre-egui` only claims macOS support. It works here on Linux/Wayland, so
  verify the map by running it after changing map or renderer dependencies.

## Invariants

- **GPX (`src/gpx/`)**: the XML tree *is* the document, so unknown data such as
  Garmin extensions survives saving. Don't replace it with typed structs or the
  `gpx` crate, which drops `<extensions>`. Build element names with
  `Document::tag` (files may use a namespace prefix) and insert elements in GPX
  schema order.
- **Edits**: change the document only through `Editor::edit`, which drives undo
  and the modified flag. Pass a `Group` for continuous changes (drag, typing)
  and call `end_group` when they finish.
- **Cache**: `App` draws and hit-tests from `lines`. Call `refresh()` after an
  edit if the same frame reads them.
- **Camera (`src/map.rs`)**: the map's own gestures are off and `Projection`
  owns pan and zoom. Screen conversion assumes Web Mercator with 512 px tiles,
  no rotation and no pitch.
- **Drawing**: lines are MapLibre GeoJSON layers; points and waypoints are
  painted with egui on top.

## Testing the UI

Unit tests don't cover `src/app.rs`. To drive the real app, temporarily
implement `eframe::App::raw_input_hook` to inject events and use
`ctx.request_screenshot` to capture the window.

- Clear `raw.events` of real input first; the user's mouse otherwise mixes into
  the script and looks like an app bug.
- This opens a window on the user's desktop. Use files in `/tmp/opencode`, since
  `Ctrl+S` overwrites the opened file.
- Remove the hook before committing.
