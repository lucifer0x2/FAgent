/**
 * Display texts of a server scene's diagnostics for a page that draws the scene itself. The
 * server's note that its Chromium PNG lacks vectors is about that file only: the preview draws
 * them, and the viewer reports what its own canvas leaves out.
 */
export const pageDiagnostics = (values: unknown[]): string[] =>
  values.map(diagnosticLabel).filter((label) => !/^VECTOR_NOT_DRAWN\b/.test(label));

/**
 * The same for the HTML preview, which also draws the properties that Canvas2D leaves out of a
 * server's PNG and of the viewer's own canvas.
 */
export const previewDiagnostics = (values: unknown[]): string[] =>
  pageDiagnostics(values).filter((label) => !/^CANVAS_NOT_DRAWN\b/.test(label));

/** Compact display text; the structured evidence stays in the scene/job response. */
export function diagnosticLabel(value: unknown): string {
  if (typeof value === "string") return value;
  if (!value || typeof value !== "object") return "Design diagnostic";
  const issue = value as {
    code?: unknown;
    message?: unknown;
    nodeId?: unknown;
    reportedNodes?: unknown;
    omittedNodes?: unknown;
  };
  const code =
    typeof issue.code === "string" ? issue.code : "Design diagnostic";
  const node = typeof issue.nodeId === "string" ? ` (${issue.nodeId})` : "";
  const message = typeof issue.message === "string" ? `: ${issue.message}` : "";
  // Omission summaries carry counts (and provenance); only the counts are shown.
  const counts =
    typeof issue.reportedNodes === "number" &&
    typeof issue.omittedNodes === "number"
      ? `: ${issue.reportedNodes} reported, ${issue.omittedNodes} omitted`
      : "";
  return `${code}${node}${message || counts}`;
}
