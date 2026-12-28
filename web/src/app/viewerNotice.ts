/** Which diagnostics the notice bar shows. Pure. */
import type { SceneView } from "../hooks/useScene";
import { ENGINE_FALLBACK } from "../engine/client";
import { WASM_FALLBACK } from "../scene/service";
import { VECTOR_NOT_DRAWN } from "../scene/undrawnVectors";

/**
 * The text of the notice bar, or nothing. A renderer fallback and vectors that Canvas2D leaves
 * out show even when the person switched the bar off (`optIn` false): the canvas is not what
 * the design says. Both show side by side; a fallback replaces the lesser notices.
 */
export function viewerNotice(
  view: Pick<SceneView, "missing" | "diagnostics">,
  project: { error?: string; notice?: string },
  optIn: boolean,
): string {
  const find = (...prefixes: string[]) =>
    view.diagnostics.find((message) =>
      prefixes.some((prefix) => message.startsWith(prefix)),
    );
  const fallback = find(WASM_FALLBACK, ENGINE_FALLBACK);
  const vectors = find(VECTOR_NOT_DRAWN);
  if (!optIn && !fallback && !vectors) return "";
  const lead = project.error || fallback;
  const others = view.diagnostics.filter((message) => message !== vectors);
  const optional =
    view.missing.join(" · ") || others.join(" · ") || project.notice;
  return [lead, vectors, !lead && optIn && optional]
    .filter(Boolean)
    .join(" · ");
}
