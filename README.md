# trackdoor
Trackdoor is a cross platform GPX file editor.

## Running

```sh
cargo run --release -- [file.gpx]
```

The map needs an internet connection. It has only been tried on Linux with
Wayland.

## Editing

| Action | How |
| --- | --- |
| Pan and zoom | Drag the map, scroll |
| Move a point | Drag it in **Select** mode |
| Insert a point | Double-click a line in **Select** mode |
| Draw a track | **Add track**, then click the map |
| Add a waypoint | Click in **Waypoint** mode |
| Delete the selection | `Delete` or `Backspace` |
| Undo, redo | `Ctrl+Z`, `Ctrl+Shift+Z` or `Ctrl+Y` |
| New, open, save, save as | `Ctrl+N`, `Ctrl+O`, `Ctrl+S`, `Ctrl+Shift+S` |

Saving keeps what Trackdoor doesn't edit, such as extensions for heart rate.
The file's indentation is rewritten.
