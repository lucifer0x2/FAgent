# SVG files for tests

14 icons of [Material Design Icons](https://github.com/google/material-design-icons) by Google,
license Apache-2.0, exactly as they are in that repository at commit `10ecc147`: what files that
agents hand over look like. The tests of `markup.rs` read them.

The current ones, from `symbols/web/<icon>/materialsymbols<style>/<icon>_24px.svg`, have the view box
`0 -960 960 960`:

| File | Icon | Style | What it has |
| --- | --- | --- | --- |
| `home-symbol.svg` | `home` | `rounded` | |
| `search-symbol.svg` | `search` | `rounded` | |
| `settings-symbol.svg` | `settings` | `outlined` | A path that begins with `m` |
| `favorite-symbol.svg` | `favorite`, file `favorite_fill1_24px.svg` | `rounded` | |
| `delete-symbol.svg` | `delete` | `sharp` | |

The older ones, from `src/<category>/<icon>/materialicons<style>/24px.svg`, draw on 24×24 and have an
invisible square each:

| File | Category | Icon | Style | What it has |
| --- | --- | --- | --- | --- |
| `home.svg` | `action` | `home` | none | |
| `home-twotone.svg` | `action` | `home` | `twotone` | `opacity=".3"` on a path |
| `palette-outlined.svg` | `image` | `palette` | `outlined` | Circles in groups |
| `palette-twotone.svg` | `image` | `palette` | `twotone` | The same with `opacity=".3"` |
| `star-half.svg` | `toggle` | `star_half` | none | Commas and spaces in path data |
| `savings-twotone.svg` | `action` | `savings` | `twotone` | `opacity=".3"` on a group |
| `open-in-full.svg` | `action` | `open_in_full` | none | A polygon |
| `battery-50-twotone.svg` | `device` | `battery_50` | `twotone` | `fill-opacity=".3"` |
| `users-round.svg` | `action` | `supervised_user_circle` | `round` | |

Not in any of them, so tests write it themselves: strokes, dashes, transforms, `style`, several
colors.
