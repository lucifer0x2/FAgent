# App icon

Two hands frame a blue view that looks back with two eyes: the frame is the agent. Drawn in FAgent and exported from there; the
files here are the exports, unchanged, except for the one made smaller.

| File | Used for |
| --- | --- |
| `app-icon-1024.png` | `FAgent.app` (`scripts/release/package.sh`). The body is 824 px wide, as macOS wants it |
| `app-icon-256.png` | The Dock while the app runs (`src/platform/macos.rs`): the one above, by `sips -z 256 256` |
| `app-icon.svg` | The same drawing, for packages and other sizes |
| `app-icon-small.svg` | The mark in the tab bar: drawn on a grid of 32, with its edges on whole pixels |
| `menu-bar.svg` | The menu bar or tray: drawn on a grid of 18, black, for a template image |

`src/mark.rs` holds the paths of the last two and draws them in the size that is shown.
