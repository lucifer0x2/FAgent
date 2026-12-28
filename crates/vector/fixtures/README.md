# Icons for tests

`icons.json` holds 14 icons from public icon packages: what real path data looks like, and the
pictures that the painters have to agree on. Tests in several crates and in `web/` read it, so its
keys stay as they are:

| Key | Value |
| --- | --- |
| `name`, `source`, `license` | Which icon, from which package and version, and its SPDX license |
| `viewBox` | `[x, y, width, height]` |
| `strokeWidth` | Only on icons that are stroked, with round caps and joins; the others are filled |
| `fillRule` | Only when it is `evenodd` |
| `d` | All shapes as one path |
| `parts` | Only on icons with several paints: the shapes of `d` with their `fill` or `opacity`, bottom first |

| `name` | Package | License |
| --- | --- | --- |
| `lucide-*` | [Lucide](https://lucide.dev) 0.545.0 | ISC; parts from Feather, MIT |
| `hero-*` | [Heroicons](https://heroicons.com) 2.2.0 | MIT |
| `tabler-calendar` | [Tabler Icons](https://tabler.io/icons) 3.35.0, `calendar-event` | MIT |
| `material-home` | [Material Design Icons](https://fonts.google.com/icons) 0.14.15 | Apache-2.0 |
| `bootstrap-gear` | [Bootstrap Icons](https://icons.getbootstrap.com) 1.13.1 | MIT |
| `phosphor-*` | [Phosphor Icons](https://phosphoricons.com) 2.1.1 | MIT |
| `simple-github` | [Simple Icons](https://simpleicons.org) 15.0.0; the mark is a trademark of GitHub, Inc. | CC0-1.0 |
| `twemoji-rocket` | [Twemoji](https://github.com/jdecked/twemoji) 15.0.0, `1f680`, © Twitter, Inc. and other contributors | CC BY 4.0 |

The copyright notices are in the license file of each package. Changed from the files: shapes are
joined into one path, circles are written as arcs, and one-color icons have no color.
