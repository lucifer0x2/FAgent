/** The path that a text runs along, as SVG has it: `<textPath>` turns each glyph like the renderer. Pure. */
import type { SceneNode } from "../../../renderer/types.ts";
import type { Markup } from "./vectorContent.ts";

/** The `<path>` of a text in px of its box, and what its `<textPath>` says; nothing without one. */
export function textPathMarkup({ textPath, bounds }: SceneNode, id: string) {
  if (!textPath) return;
  const { path, viewBox, offset } = textPath;
  const attributes: Record<string, string> = { id, d: path };
  if (viewBox) {
    const [left, top, across, down] = viewBox;
    const scale = Math.min(bounds.width / across, bounds.height / down);
    // Shown whole and centered, as a vector is.
    const x = (bounds.width - across * scale) / 2 - left * scale;
    const y = (bounds.height - down * scale) / 2 - top * scale;
    if (!(scale > 0)) return;
    attributes.transform = `matrix(${scale} 0 0 ${scale} ${x} ${y})`;
  }
  const way: Markup = { tag: "path", attributes };
  return {
    defs: { tag: "defs", attributes: {}, children: [way] } satisfies Markup,
    attributes: { href: `#${id}`, startOffset: String(offset) },
  };
}
