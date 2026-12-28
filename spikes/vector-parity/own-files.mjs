// SVG files for what Google's icons do not have, one thing each; files.mjs draws them. All are 24×24 px.
const file = (inside, root = `viewBox="0 0 24 24"`) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" ${root}>\n  ${inside}\n</svg>\n`;
const INK = "#17324d";
const line = `fill="none" stroke="${INK}"`;
const files = {};

// Two sharp corners and two open ends.
for (const cap of ["butt", "round", "square"])
  for (const join of ["miter", "round", "bevel"])
    files[`stroke-${cap}-${join}`] = file(
      `<path d="M4.5 19V6.5l7.5 9 7.5-9V19" ${line} stroke-width="3" stroke-linecap="${cap}" stroke-linejoin="${join}"/>`,
    );

const DASHED = `${line} stroke-width="2"`;
Object.assign(files, {
  "stroke-defaults": file(`<path d="M3 5h18L3 12l18 7" ${line}/>`),
  "dash-circle": file(`<circle cx="12" cy="12" r="8.5" ${DASHED} stroke-dasharray="3 2"/>`),
  "dash-one-number": file(`<rect x="3" y="4" width="18" height="16" ${DASHED} stroke-dasharray="2.5"/>`),
  "dash-round": file(`<path d="M3 5h18v7H3v7h18" ${DASHED} stroke-linecap="round" stroke-linejoin="round" stroke-dasharray="1 4"/>`),
  "dash-square": file(`<path d="M3 6h18M3 18C9 9 15 9 21 18" ${DASHED} stroke-linecap="square" stroke-dasharray="2,5"/>`),
});

// An arc, curves, and lines along and across the axes.
const SHAPE = `d="M4 4h6v3a3 3 0 0 0 6 0V4h2c2 3 2 6 0 8s-3 4-8 4H4z"`;
const kinds = {
  translate: "translate(1.37 2.21)",
  scale: "scale(1.15)",
  uneven: "scale(1.2 .8)",
  mirror: "translate(24 0) scale(-1 1)",
  rotate: "rotate(12) translate(2 -2)",
  "rotate-about": "rotate(-33 12 12)",
  skewX: "skewX(12)",
  skewY: "skewY(12) translate(0 -1)",
  matrix: "matrix(.9 .3 -.3 .9 4 -1)",
};
for (const [name, list] of Object.entries(kinds)) {
  files[`fill-${name}`] = file(`<path ${SHAPE} transform="${list}" fill="${INK}"/>`);
  // Uneven ones are refused on a stroke.
  if (!["uneven", "skewX", "skewY"].includes(name))
    files[`line-${name}`] = file(`<path ${SHAPE} transform="${list}" ${line} stroke-width="1.7"/>`);
}

Object.assign(files, {
  "nested-transforms": file(
    `<g transform="translate(2 1)"><g transform="rotate(8)"><circle cx="9" cy="8" r="5" transform="scale(1.1)" ${line} stroke-width="1.5" stroke-dasharray="3 1.5"/>
    <rect x="4" y="16" width="14" height="4" rx="1.5" fill="${INK}"/></g></g>`,
  ),
  "several-colors": file(
    `<path d="M3 3h18v6H3z" fill="#d92d20"/><path d="M3 9h18v6H3z"/><path d="M3 15h18v6H3z" fill="gold"/>
    <circle cx="12" cy="12" r="4.5" fill="rgb(255 255 255)" stroke="hsl(210 80% 40%)" stroke-width="1.5"/>`,
  ),
  "opacity-shapes": file(
    `<circle cx="9" cy="9" r="6.5" fill="#d92d20" opacity=".5"/><circle cx="15" cy="9" r="6.5" fill="#175cd3" fill-opacity="40%"/>
    <circle cx="12" cy="15" r="6.5" fill="rgba(2, 122, 72, .6)"/>`,
  ),
  "opacity-one-color": file(
    `<circle cx="9" cy="12" r="6.5" fill="${INK}" opacity=".5"/><circle cx="15" cy="12" r="6.5" fill="${INK}" opacity=".5"/>`,
  ),
  "opacity-fill-and-stroke": file(
    `<rect x="5" y="5" width="14" height="14" fill="#d92d20" stroke="#175cd3" stroke-width="5" opacity=".5"/>`,
  ),
  "opacity-of-each-paint": file(
    `<rect x="5" y="5" width="14" height="14" fill="#d92d20" fill-opacity=".4" stroke="#175cd3" stroke-width="5" stroke-opacity=".6"/>`,
  ),
  "opacity-same-paint": file(
    `<rect x="5" y="5" width="14" height="14" fill="${INK}" stroke="${INK}" stroke-width="5" opacity=".5"/>`,
  ),
  // Dark: Chromium rounds the layer of a group by one level, which is over 1 % of a faint color.
  "opacity-group-apart": file(
    `<g opacity=".6" fill="#000000"><rect x="3" y="3" width="8" height="18"/><rect x="13" y="3" width="8" height="18"/></g>`,
  ),
  "opacity-group-overlap": file(
    `<g opacity=".5"><circle cx="9" cy="12" r="6.5" fill="${INK}"/><circle cx="15" cy="12" r="6.5" fill="${INK}"/></g>`,
  ),
  // The fill has only its own opacity, on top of that of everything.
  "opacity-part-in-whole": file(
    `<g opacity=".7"><rect x="3" y="3" width="13" height="13" fill="#d92d20" opacity=".6"/>
    <rect x="9" y="9" width="11" height="11" fill="#fdb022" stroke="#175cd3" stroke-width="2"/></g>`,
  ),
  // Under a third shape, which keeps the two from being everything.
  "opacity-part-apart": file(
    `<g opacity=".6" fill="#000000"><rect x="2" y="2" width="8" height="20"/><rect x="12" y="2" width="10" height="20"/></g>
    <circle cx="11" cy="12" r="5" fill="#d92d20"/>`,
  ),
  evenodd: file(
    `<path d="M2 2h20v20H2zM6 6h12v12H6zM9 9h6v6H9z" fill-rule="evenodd" fill="${INK}"/>`,
  ),
  "star-evenodd": file(`<polygon points="12,2 18.2,21 2,9.3 22,9.3 5.8,21" fill="${INK}" fill-rule="evenodd"/>`),
  "star-nonzero": file(`<polygon points="12,2 18.2,21 2,9.3 22,9.3 5.8,21" fill="${INK}"/>`),
  "polygon-stroked": file(`<polygon points="12 3 21 19 3 19" fill="#fdb022" stroke="${INK}" stroke-width="2"/>`),
  polyline: file(`<polyline points="3,17 9,9 14,14 21,5" ${line} stroke-width="2.5"/>`),
  lines: file(
    `<g stroke="${INK}" stroke-width="2"><line x1="4" y1="5" x2="20" y2="5"/><line x1="4" y1="11" x2="20" y2="19" stroke-linecap="round"/></g>`,
  ),
  "rect-rounded": file(`<rect x="2.5" y="4.25" width="19" height="15.5" rx="4" fill="${INK}"/>`),
  "rect-rounded-uneven": file(`<rect x="2" y="4" width="20" height="16" rx="8" ry="3" fill="${INK}"/>`),
  "rect-pill": file(`<rect x="2" y="7" width="20" height="10" rx="99" ${line} stroke-width="2"/>`),
  ellipse: file(`<ellipse cx="12" cy="12" rx="9.5" ry="5" fill="#fdb022" stroke="${INK}" stroke-width="1.5"/>`),
  curves: file(`<path d="m2 12q3-9 6 0t6 0c0-5 4-5 4 0s4 5 4 0" ${line} stroke-width="1.5"/>`),
  style: file(
    `<g style="fill:none; stroke:${INK}; stroke-width:2px; stroke-linecap:round" stroke="#ff0000"><path d="M4 6h16" stroke-width="9"/>
    <path d="M6 13h12v6H6z" style="fill:#fdb022;stroke-linejoin:round;transform:rotate(-4deg)"/></g>`,
  ),
  "view-box": file(`<path d="M-40-40h80L0 40z" fill="${INK}"/><circle r="12" fill="#fff"/>`, `viewBox="-50 -50 100 100"`),
  // Not square: whole and in the middle, as browsers place it.
  "view-box-wide": file(`<rect x="2" y="2" width="44" height="20" rx="4" ${line} stroke-width="3"/>`, `viewBox="0 0 48 24"`),
  // Icon sets draw dots so. The stroke is wider than the circle and covers all of its inside.
  dot: file(`<circle cx="12" cy="12" r=".5" fill="${INK}" stroke="${INK}" stroke-width="2"/>`),
  "dot-two-colors": file(`<circle cx="12" cy="12" r=".5" fill="#d92d20" stroke="${INK}" stroke-width="2"/>`),
  "dot-stroke-only": file(`<circle cx="12" cy="12" r=".5" ${line} stroke-width="2"/>`),
  // As drawing programs write them. The clip is a rectangle around all ink, up to its edge: Figma's in
  // its file, and one that is turned with the shapes inside.
  "clip-figma": file(
    `<g clip-path="url(#clip0_1_2)"><path d="M12 3L21 19H3L12 3Z" fill="#fdb022"/>
    <path d="M1 22H23" stroke="${INK}" stroke-width="2" stroke-linecap="round"/></g>
  <defs><clipPath id="clip0_1_2"><rect width="24" height="24" fill="white" transform="translate(0 0.000976562)"/></clipPath></defs>`,
    `viewBox="0 0 24 24" fill="none"`,
  ),
  "clip-turned": file(
    `<clipPath id="a"><path d="M4 5h16v14H4z"/></clipPath>
  <g style="clip-path:url(#a)" transform="rotate(20 12 12)"><rect x="5" y="6" width="14" height="12" fill="#fdb022" stroke="${INK}" stroke-width="2"/></g>`,
  ),
  "notes-inkscape": file(
    `<sodipodi:namedview id="base" pagecolor="#ff0000"><inkscape:grid type="xygrid"/></sodipodi:namedview>
  <defs><inkscape:perspective id="p" inkscape:vp_x="0 : 12 : 1"/></defs>
  <g inkscape:groupmode="layer" inkscape:label="Layer 1"><path d="M3 4h18l-9 16z" sodipodi:nodetypes="cccc" style="fill:${INK};fill-opacity:1;stroke:none;stroke-width:0.264583px;paint-order:markers fill stroke"/></g>`,
    `viewBox="0 0 24 24" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"`,
  ),
  "doctype-illustrator": `<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
${file(
    `<polygon fill="${INK}" points="12,3 21,19 3,19 "/>`,
    `viewBox="0 0 24 24" x="0px" y="0px" enable-background="new 0 0 24 24" xml:space="preserve"`,
  )}`,
});

export const ownFiles = files;

/** Files that would become another picture, and what the error says of them. */
export const refusedFiles = {
  "part-with-two-paints": {
    markup: file(
      `<rect x="2" y="2" width="10" height="10" fill="${INK}"/>
  <rect x="9" y="9" width="12" height="12" fill="#d92d20" stroke="#175cd3" stroke-width="3" opacity=".5"/>`,
    ),
    says: "opacity on <rect> on line 3 is not supported: a fill would show through its stroke",
  },
  "part-that-overlaps": {
    markup: file(
      `<g opacity=".5"><circle cx="8" cy="9" r="6" fill="${INK}"/><circle cx="14" cy="9" r="6" fill="${INK}"/></g>
  <rect x="2" y="18" width="20" height="4" fill="${INK}"/>`,
    ),
    says: "opacity on <g> on line 2 is not supported: shapes that overlap would show through each other",
  },
  // The stroke reaches over the edge, although the line does not.
  "clip-that-cuts": {
    markup: file(
      `<clipPath id="a"><rect width="24" height="24"/></clipPath>
  <path d="M1 23h22" stroke="${INK}" stroke-width="4" clip-path="url(#a)"/>`,
    ),
    says: "clip-path on <path> on line 3 is not supported: a vector cannot cut, and shapes inside reach over the edge",
  },
};

/** The first `opacity` of these files fades all of them. Chromium rounds that by a level of 255, which
 * is over 1 % of a faint color, so files.mjs draws them without it and fades the picture itself. */
export const fadedFiles = {
  "opacity-fill-and-stroke": ".5", "opacity-same-paint": ".5", "opacity-group-overlap": ".5",
  "opacity-part-in-whole": ".7",
};

/** What Chromium itself draws wrong, as the standard has it: a stroke that reaches over the middle of
 * its circle leaves no hole there, in which a fill could be seen. */
const DISC = file(`<circle cx="12" cy="12" r="1.5" fill="${INK}"/>`);
export const standard = { "dot-stroke-only": DISC, "dot-two-colors": DISC };
